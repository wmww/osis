//! The client port, node side (spec/wire.md §11.2 kinds 24-29, spec/sync-transport.md §6): sync
//! carries Auth, Call, Sub and Unsub on its sessions (`osis_sync::PortEvent`) and the handle
//! answers them here, off the node lock, as ordinary calls on itself or, for a client
//! session, on a handle acting as the client's thing (notes/client-port.md §3). One request at a
//! time, in order: the one loop feeding the node's inputs serves them (`ReadOnly::step`).
//!
//! State, in `Locked` (memory only: a restart forgets it, and a client resending a write then
//! hears `OutcomeUnknown`): per connection, who its session acts as, its session id and its
//! subscriptions (at most `MAX_SUBS`, gone with the connection); per (identity, session id), the
//! last `WRITE_NONCES` write outcomes, as many sessions per identity as its connection cap, least
//! recently used going. Each Auth first drops the sessions that ended and the outcomes of every
//! client that can no longer authenticate, so the whole is bounded by the clients that can.

use super::codec::{self, Form, bad, fixed, list, outcome, outcome_of};
use crate::commits::Address;
use super::{MAX_CLIENTS, WRITE_NONCES, filter, method};
use crate::error::{Error, Result};
use crate::handle::{Locked, ReadOnly};
use crate::read::{ReadAs, Reader};
use crate::watch::{Delivery, Digest, Filter, ReadAt, Subscription, digest};
use osis_base::{Ak, Tid, Value};
use osis_proto::api::{Outcome, Payload};
use osis_proto::limits::{MAX_CONNS_PER_CLIENT, MAX_SUBS};
use osis_proto::{Code, Msg};
use osis_schema::Path;
use osis_sync::{ConnId, PortEvent};
use std::collections::{BTreeMap, BTreeSet};

/// A resend's mark on a write nonce (spec/sync-transport.md §6 Write nonces).
pub(crate) const RESENT: u64 = 1 << 62;

/// Who a session acts as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Who {
    /// The node itself (a main session, on the unix socket).
    Main,
    /// A client's thing, by the hash of the secret its Auth sent.
    Client { thing: Tid, hash: [u8; 32] },
}

impl Who {
    /// Whose write nonces these are: a client's sessions share its thing's.
    fn ident(self) -> Option<Tid> {
        match self {
            Who::Main => None,
            Who::Client { thing, .. } => Some(thing),
        }
    }
}

/// One connection's port session.
struct Session {
    who: Who,
    id: [u8; 16],
    subs: BTreeMap<u32, Subscription>,
    /// The rows that wait (`filter::WAIT`), by subscription id; with `subs` at most `MAX_SUBS`.
    waits: BTreeMap<u32, Task>,
}

impl Session {
    /// Drops subscription or wait `id`; what goes is returned, to drop off the lock.
    fn unsub(&mut self, id: u32) -> (Option<Subscription>, Option<Task>) {
        (self.subs.remove(&id), self.waits.remove(&id))
    }
}

/// The future of a row that waits: its result in its `Form`.
type Pending = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value>> + Send>>;

/// A row that waits, held for its session until it resolves (its one Notify), is dropped by an
/// Unsub or goes with its connection. `fut` is out while it is polled (`poll_task`); `again`:
/// woken meanwhile, so polled again.
struct Task {
    fut: Option<Pending>,
    again: bool,
}

/// One session's write outcomes (spec/sync-transport.md §6 Write nonces).
#[derive(Default)]
struct Nonces {
    outcomes: BTreeMap<u64, Outcome>,
    /// The highest nonce run.
    top: u64,
    /// A resend came that this node held no outcomes for: every later resend it does not
    /// remember is unknown too, until the session's next new write.
    forgot: bool,
    /// When it was last used, for the cap's least recently used.
    used: u64,
}

/// The client port's sessions on this node's connections.
#[derive(Default)]
pub(crate) struct Port {
    /// Connections over the unix transport (`Osis::step`).
    main: BTreeSet<ConnId>,
    sessions: BTreeMap<ConnId, Session>,
    nonces: BTreeMap<(Option<Tid>, [u8; 16]), Nonces>,
    uses: u64,
}

impl std::fmt::Debug for Port {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Port({} sessions)", self.sessions.len())
    }
}

impl Port {
    /// `conn` runs over the unix transport: its Auth without a secret makes a main session.
    pub fn main(&mut self, conn: ConnId) {
        self.main.insert(conn);
    }

    /// `conn` ended: its session and subscriptions go (its write outcomes stay, for a resend
    /// on the next connection).
    fn closed(&mut self, conn: ConnId) -> Option<Session> {
        self.main.remove(&conn);
        self.sessions.remove(&conn)
    }

    /// Drops the sessions that ended (`current`: the clients that authenticate now, by thing)
    /// and the write outcomes of every client not among them; returns the sessions, to drop off
    /// the lock (their subscriptions).
    fn prune(&mut self, current: &BTreeMap<Tid, [u8; 32]>) -> Vec<Session> {
        let live = |w: Who| match w {
            Who::Main => true,
            Who::Client { thing, hash } => current.get(&thing) == Some(&hash),
        };
        let ended: Vec<ConnId> = self.sessions.iter().filter(|(_, s)| !live(s.who)).map(|(c, _)| *c).collect();
        self.nonces.retain(|(ident, _), _| ident.is_none_or(|a| current.contains_key(&a)));
        ended.into_iter().filter_map(|c| self.sessions.remove(&c)).collect()
    }

    /// Tests: the sessions and the nonce sessions held.
    pub fn held(&self) -> (usize, usize) {
        (self.sessions.len(), self.nonces.len())
    }

    /// Tests: the rows that wait held, all sessions together.
    pub fn waits(&self) -> usize {
        self.sessions.values().map(|s| s.waits.len()).sum()
    }

    /// The write outcomes of `who`'s session `id`, made if `make`; the identity's least recently
    /// used session goes past its cap.
    fn nonces(&mut self, who: Who, id: [u8; 16], make: bool) -> Option<&mut Nonces> {
        let key = (who.ident(), id);
        self.uses += 1;
        if !self.nonces.contains_key(&key) {
            if !make {
                return None;
            }
            let cap = if who == Who::Main { MAX_CLIENTS } else { MAX_CONNS_PER_CLIENT };
            let mine: Vec<_> = self.nonces.iter().filter(|(k, _)| k.0 == key.0).map(|(k, n)| (n.used, *k)).collect();
            if mine.len() >= cap
                && let Some((_, old)) = mine.into_iter().min()
            {
                self.nonces.remove(&old);
            }
        }
        let n = self.nonces.entry(key).or_default();
        n.used = self.uses;
        Some(n)
    }
}

/// Serves the client port's events one step took from sync, in order (`ReadOnly::step`): the
/// requests served as the node's main handle, whatever handle stepped; the answers to this
/// process's own requests handed to its client connections (`client`).
pub(crate) fn serve(inner: &std::sync::Arc<crate::handle::Inner>, events: Vec<PortEvent>) {
    if events.is_empty() {
        return;
    }
    let db = crate::Osis::internal(inner.clone(), None);
    for ev in events {
        match ev {
            PortEvent::Closed(conn) => {
                let gone = db.locked(|l| l.port.closed(conn));
                drop(gone);
                super::client::closed(&db, conn);
            }
            PortEvent::Request(conn, id, m) => request(&db, conn, id, *m),
            PortEvent::Up(conn) => super::client::up(&db, conn),
            PortEvent::Reply(conn, id, m) => super::client::reply(&db, conn, id, *m),
            PortEvent::Notify(conn, m) => super::client::notify(&db, conn, *m),
        }
    }
}

fn error(code: Code) -> Msg {
    Msg::Error { id: 0, code }
}

fn reply(outcome: Outcome) -> Msg {
    Msg::Reply { id: 0, outcome }
}

/// Sends `m` as the answer to request `id` on `conn`.
fn answer(l: &mut Locked, conn: ConnId, id: osis_sync::session::RequestId, m: Msg) {
    let o = l.node.port_answer(conn, id, m);
    l.out.extend(o);
}

/// Answers request `id` on `conn`.
fn request(db: &ReadOnly, conn: ConnId, id: osis_sync::session::RequestId, m: Msg) {
    respond(db, conn, id, m, &mut |l, m| answer(l, conn, id, m));
}

/// The answer to request `id` on `conn`, given to `answer` under the node lock.
fn respond(db: &ReadOnly, conn: ConnId, id: osis_sync::session::RequestId, m: Msg, answer: &mut dyn FnMut(&mut Locked, Msg)) {
    // a Sub registers and answers under one hold: no Notify of it goes before its Reply
    if let Msg::Sub { max_reply, filter, .. } = m {
        return sub(db, conn, id, max_reply, filter, answer);
    }
    let a = match m {
        Msg::Auth { secret, session_id, .. } => auth(db, conn, secret.as_ref().map(|s| *s.expose()), session_id),
        Msg::Call { max_reply, method, args, .. } => call(db, conn, max_reply, method, args),
        Msg::Unsub { sub_id, .. } => {
            let gone = db.locked(|l| l.port.sessions.get_mut(&conn).map(|s| s.unsub(sub_id)));
            drop(gone);
            Msg::Ok { id: 0 }
        }
        _ => error(Code::UNSUPPORTED),
    };
    db.locked(|l| answer(l, a));
}

/// Auth (spec/wire.md §11.2): a main session on the unix transport without a secret; a
/// client session elsewhere with its bearer secret, once; at most `MAX_CONNS_PER_CLIENT`
/// sessions of one client and `MAX_CLIENTS` of all. Ended sessions go first: they hold no slot,
/// and a client that can no longer authenticate keeps no write outcomes, so what the port holds
/// is bounded by the clients that can (no timer needed: every later request of an ended
/// session is checked when it runs).
fn auth(db: &ReadOnly, conn: ConnId, secret: Option<[u8; 32]>, id: [u8; 16]) -> Msg {
    let current = clients(db);
    let gone = db.locked(|l| l.port.prune(&current));
    drop(gone);
    let (main, had) = db.locked(|l| (l.port.main.contains(&conn), l.port.sessions.get(&conn).map(|s| s.who)));
    let who = match (secret, main) {
        (None, true) => Who::Main,
        (Some(s), false) if !matches!(had, Some(Who::Client { .. })) => {
            let hash = osis_base::hash::hash(&s);
            let Some(thing) = holder(&current, &hash) else { return error(Code::REFUSED) };
            let (mine, all) = db.locked(|l| {
                let clients = || l.port.sessions.iter().filter(|(c, _)| **c != conn).filter_map(|(_, s)| s.who.ident());
                (clients().filter(|a| *a == thing).count(), clients().count())
            });
            if mine >= MAX_CONNS_PER_CLIENT || all >= MAX_CLIENTS {
                return error(Code::RATE_LIMITED);
            }
            Who::Client { thing, hash }
        }
        _ => return error(Code::REFUSED),
    };
    db.locked(|l| l.port.sessions.insert(conn, Session { who, id, subs: BTreeMap::new(), waits: BTreeMap::new() }));
    reply(Outcome::Ok { value: Value::List(Vec::new()) })
}

/// The `clients^.0` entries that authenticate now (`until` not passed): thing to secret hash.
/// The node's own read, whatever `db` acts as (a session's callback checks it).
fn clients(db: &ReadOnly) -> BTreeMap<Tid, [u8; 32]> {
    let now = db.inner.clock.now_wall_ms();
    let entries = ReadAs { limit: db.inner.limit, acting: None }.read(db, |r| r.get(db.inner.node_root, &osis_schema::core_types::CLIENTS)).ok().flatten().unwrap_or_default();
    entries.into_iter().filter(|(_, c)| c.until.is_none_or(|u| u.0 > now.0)).map(|(a, c)| (a.0, c.secret_hash)).collect()
}

/// The client's thing of `current` whose secret hash is `hash` (compared in constant time).
fn holder(current: &BTreeMap<Tid, [u8; 32]>, hash: &[u8; 32]) -> Option<Tid> {
    current.iter().find(|(_, h)| same(&h[..], hash)).map(|(a, _)| *a)
}

/// The client's thing of the `clients^.0` entry whose secret hash is `hash`, its `until` not
/// passed.
fn client_of(db: &ReadOnly, hash: &[u8; 32]) -> Option<Tid> {
    holder(&clients(db), hash)
}

/// The session on `conn`, checked now: a client session ends when its entry goes, its
/// secret hash changes or its `until` passes (spec/sync-transport.md §6 End of a client session).
fn session(db: &ReadOnly, conn: ConnId) -> Option<(Who, [u8; 16])> {
    let (who, id) = db.locked(|l| l.port.sessions.get(&conn).map(|s| (s.who, s.id)))?;
    if let Who::Client { thing, hash } = who
        && client_of(db, &hash) != Some(thing)
    {
        let gone = db.locked(|l| l.port.sessions.remove(&conn));
        drop(gone);
        return None;
    }
    Some((who, id))
}

/// The handle a session's rows run on.
fn handle(db: &ReadOnly, who: Who) -> crate::Osis {
    match who {
        Who::Main => crate::Osis::internal(db.inner.clone(), None),
        Who::Client { thing, .. } => crate::Osis::internal(db.inner.clone(), Some(thing)),
    }
}

/// A Call: run as the session's thing, its reply within `max_reply`.
fn call(db: &ReadOnly, conn: ConnId, max_reply: u64, method: u64, args: Vec<Value>) -> Msg {
    let Some((who, id)) = session(db, conn) else { return error(Code::REFUSED) };
    let h = handle(db, who);
    let limit = usize::try_from(max_reply).unwrap_or(usize::MAX);
    let outcome = if who != Who::Main && !method::for_client(method) {
        outcome_of(&main_only())
    } else if matches!(method, method::WRITE | method::UNDO | method::REDO | method::REVERT) {
        write(db, &h, who, id, method, args)
    } else {
        outcome(row(&h, method, Value::List(args), limit))
    };
    if reply(outcome.clone()).encode().len() > limit {
        return reply(Outcome::too_large(limit));
    }
    reply(outcome)
}

/// A thing a row names: one this node reads at another node is no answer of its own (the port
/// never waits on another node, notes/client-port.md §8): a main session's row is
/// `Unsupported`; a client's thing reads it as unknown (`readable_by` denies it).
fn here(h: &crate::Osis, t: Tid) -> Result<Tid> {
    match h.source(t)? {
        crate::sources::Source::Node(_) if h.acting.is_none() => Err(Error::Unsupported("a thing this node reads at another node: not through its port".into())),
        _ => Ok(t),
    }
}

/// What a client session asking for a row of the node's own state hears (spec/wire.md
/// §11.2: code 11).
fn main_only() -> Error {
    Error::Unsupported("not for a client's thing: the node's own state".into())
}

/// `here` for each of `things`.
fn here_all(h: &crate::Osis, things: &[Tid]) -> Result<()> {
    things.iter().try_for_each(|t| here(h, *t).map(drop))
}

/// Runs `f` on the thing `args` names (`here`), read as the session's thing.
fn thing<R: Form>(h: &crate::Osis, args: Value, f: impl FnOnce(&mut Reader<'_>, Tid) -> Result<R>) -> Result<Value> {
    on(args, |(t,)| {
        let t = here(h, t)?;
        h.read_local(|r| f(r, t))
    })
}

/// Runs `f` on `args` decoded as its arguments; its result encoded.
fn on<A: Form, R: Form>(args: Value, f: impl FnOnce(A) -> Result<R>) -> Result<Value> {
    f(A::from_wire(args)?).map(|r| r.to_wire())
}

/// A row that is one API call (notes/client-port.md §2): the call run on `h`, its arguments and
/// result in their `Form`s, so the port serves exactly what the API answers in process; its
/// reply at most `limit` bytes.
fn row(h: &crate::Osis, method: u64, args: Value, limit: usize) -> Result<Value> {
    match method {
        method::WHOAMI => on(args, |()| Ok((h.author(), h.node(), h.settings_thing()?))),
        method::GET => on(args, |(t, k, p): (Tid, Ak, Path)| {
            here(h, t)?;
            Ok(h.read_local(|r| r.get_path(t, &crate::DynamicAspectKey::untyped(k), &p)))
        }),
        method::ASPECTS => thing(h, args, |r, t| r.aspects(t)),
        method::HAS_CONTENT => thing(h, args, |r, t| r.knows(t)),
        method::HAS_RECORD => thing(h, args, |r, t| Ok(r.has_record(t))),
        method::GRANTS => thing(h, args, |r, t| Ok(r.grants(t))),
        method::ROLE_ON => thing(h, args, |r, t| r.role_on(t)),
        method::HOLDERS => thing(h, args, |r, t| Ok(crate::share::holders_in(r, t))),
        method::CREATED => thing(h, args, |r, t| Ok(r.created(t))),
        method::CHANGED => thing(h, args, |r, t| Ok(r.changed(t))),
        method::UNDO_TARGET | method::REDO_TARGET => on(args, |(scope,): (crate::Scope,)| {
            here_all(h, &Address::Writes(scope.clone()).things())?;
            if method == method::UNDO_TARGET { h.undo_target(&scope) } else { h.redo_target(&scope) }
        }),
        method::STATUS => on(args, |()| h.locked(|l| crate::syncing::status_in(l, h.acting))),
        method::NOW => on(args, |()| h.now()),
        // every Notify for what changed before this goes before its Reply
        method::SETTLE => on(args, |()| {
            h.settle_here();
            Ok(())
        }),
        method::LISTING => on(args, |(a, q): (Address, crate::CommitQuery)| {
            here_all(h, &a.things())?;
            Ok(fitted(h.listing_here(&a, &q, limit)?, limit))
        }),
        method::LISTED_COMMIT => on(args, |(a, id): (Address, crate::CommitId)| {
            here_all(h, &a.things())?;
            h.commit_told_here(&a, id, None)
        }),
        method::MAKE_LINK => on(args, |(t, role, admin, until, single_use): (Tid, crate::Role, Tid, Option<crate::Time>, bool)| h.make_link(t, role, admin, crate::LinkOpts { until, single_use })),
        method::LOCATOR => on(args, |(t,): (Tid,)| h.locator(t)),
        method::NODE_ROOT => on(args, |()| h.node_root()),
        method::BACKLINKS => on(args, |(t, q): (Tid, crate::BacklinkQuery)| h.backlinks(here(h, t)?, &q)),
        method::HOLDS => on(args, |(holder, t): (Tid, Tid)| h.holds(here(h, holder)?, t)),
        method::RETAINED_COPIES => on(args, |()| h.retained_copies()),
        method::DROP_RETAINED_COPY => on(args, |(t,): (Tid,)| h.drop_retained_copy(t)),
        method::GRANT => on(args, |(t, holder, role, o): (Tid, Tid, crate::Role, crate::GrantOpts)| h.grant(here(h, t)?, holder, role, o)),
        method::SET_ROLE => on(args, |(t, holder, role, o): (Tid, Tid, Option<crate::Role>, crate::SetRoleOpts)| h.set_role(here(h, t)?, holder, role, o)),
        method::LEAVE => on(args, |(holder, t, o): (Tid, Tid, crate::SetRoleOpts)| h.leave(holder, here(h, t)?, o)),
        method::KEYS => on(args, |(t,): (Tid,)| h.keys(t)),
        method::SET_ACTOR => on(args, |(t, actor): (Tid, bool)| h.set_actor(here(h, t)?, actor)),
        method::GRANT_KEYS => on(args, |(t, k, role, o): (Tid, crate::Keys, crate::Role, crate::GrantOpts)| h.grant_keys(here(h, t)?, &k, role, o)),
        method::LINKS => on(args, |()| h.links()),
        method::END_LINK => on(args, |(id,): (crate::LinkId,)| h.end_link(id)),
        method::PUBLISH_DIAL_ON => on(args, |(things,): (Vec<Tid>,)| h.publish_dial_on(&things)),
        method::ROTATE_PEER_ADDRESS => on(args, |()| h.rotate_peer_address()),
        method::DISPUTES => on(args, |()| h.disputes()),
        method::CHOOSE_SIDE => on(args, |(id, side): (crate::DisputeId, crate::Side)| h.choose_side(id, side)),
        method::ADD_CLIENT => on(args, |(admin, until): (Tid, Option<crate::Time>)| h.add_client(admin, until)),
        method::CLIENTS => on(args, |()| h.clients()),
        method::REMOVE_CLIENT => on(args, |(t,): (Tid,)| h.remove_client(t)),
        method::ROTATE_CLIENT_SECRET => on(args, |(t,): (Tid,)| h.rotate_client_secret(t)),
        m => Err(Error::Unsupported(format!("unknown method {m}"))),
    }
}

/// `p` cut to what a Reply of at most `limit` bytes carries, `more` set when cut (a single
/// commit past it still goes: the Reply is then `TooLarge`).
fn fitted(mut p: crate::CommitPage, limit: usize) -> crate::CommitPage {
    let empty = crate::CommitPage { commits: Vec::new(), more: true, complete: p.complete };
    // the Reply around the page, and the list header growing with its length
    let mut used = reply(Outcome::Ok { value: empty.to_wire() }).encode().len() + 9;
    let mut keep = 0;
    for c in &p.commits {
        used = used.saturating_add(osis_base::cbor::encoded_len(&c.to_wire()));
        if used > limit && keep > 0 {
            break;
        }
        keep += 1;
    }
    if keep < p.commits.len() {
        p.commits.truncate(keep);
        p.more = true;
    }
    p
}

/// A row that waits (`filter::WAIT`), as a future holding nothing of the node: the API call's
/// own (`syncing`, `redeeming`), run on `h`.
fn wait_row(h: &crate::Osis, method: u64, args: Value) -> Result<Pending> {
    fn boxed<R: Form>(f: impl std::future::Future<Output = Result<R>> + Send + 'static) -> Pending {
        Box::pin(async move { f.await.map(|r| r.to_wire()) })
    }
    match method {
        method::WAIT_SYNCED => {
            let (s,) = Form::from_wire(args)?;
            Ok(boxed(h.syncing(s)))
        }
        method::REDEEM => {
            let (l, joiner): (crate::Link, Tid) = Form::from_wire(args)?;
            Ok(boxed(h.redeeming(&l, joiner)?))
        }
        m => Err(Error::Unsupported(format!("no row that waits {m}"))),
    }
}

/// Wakes a row that waits: polls it again (`poll_task`).
struct TaskWake {
    db: std::sync::Weak<crate::handle::Inner>,
    conn: ConnId,
    id: osis_sync::session::RequestId,
}

impl std::task::Wake for TaskWake {
    fn wake(self: std::sync::Arc<Self>) {
        poll_task(&self);
    }
}

/// Polls the row that waits `w` names, where its waker fires (after the sync step that may
/// answer it, off the node lock); once resolved, its outcome goes as its one Notify, pushed
/// whatever the room (it is small, and at most `MAX_SUBS` wait per connection). A wake while it
/// is out being polled polls it again after.
fn poll_task(w: &std::sync::Arc<TaskWake>) {
    let Some(db) = crate::WeakOsis(w.db.clone()).hold() else { return };
    let waker = std::task::Waker::from(w.clone());
    loop {
        let out = db.locked(|l| {
            let t = l.port.sessions.get_mut(&w.conn)?.waits.get_mut(&w.id)?;
            t.again = t.fut.is_none();
            t.fut.take()
        });
        let Some(mut fut) = out else { return };
        let got = match fut.as_mut().poll(&mut std::task::Context::from_waker(&waker)) {
            std::task::Poll::Ready(r) => r,
            std::task::Poll::Pending => {
                let again = db.locked(|l| match l.port.sessions.get_mut(&w.conn).and_then(|s| s.waits.get_mut(&w.id)) {
                    Some(t) => {
                        t.fut = Some(fut);
                        std::mem::take(&mut t.again)
                    }
                    // dropped meanwhile (an Unsub, the connection's end)
                    None => false,
                });
                if again {
                    continue;
                }
                return;
            }
        };
        let value = outcome(got).to_value();
        let gone = db.locked(|l| {
            let gone = l.port.sessions.get_mut(&w.conn)?.waits.remove(&w.id)?;
            let o = l.node.port_push(w.conn, Msg::Notify { sub_id: w.id, payload: Payload::Delivery { value } }, true).unwrap_or_default();
            l.out.extend(o);
            Some(gone)
        });
        drop(gone);
        return;
    }
}

/// A write row (`WRITE`, `UNDO`, `REDO`, `REVERT`) by nonce (spec/sync-transport.md §6 Write nonces):
/// a remembered nonce gets its first outcome; a resend this node cannot tell from a repeat is
/// `OutcomeUnknown` and does not run.
fn write(db: &ReadOnly, h: &crate::Osis, who: Who, id: [u8; 16], method: u64, mut args: Vec<Value>) -> Outcome {
    let Some(nonce) = args.first().and_then(Value::as_uint) else { return outcome_of(&bad("write")) };
    args.remove(0);
    let (n, resent) = (nonce & !RESENT, nonce & RESENT != 0);
    if n == 0 || n >= RESENT {
        return outcome_of(&bad("write nonce"));
    }
    let known = db.locked(|l| -> std::result::Result<(), Outcome> {
        let unknown = || outcome_of(&Error::OutcomeUnknown);
        let Some(s) = l.port.nonces(who, id, !resent) else {
            // a resend of a session this node holds nothing of
            if let Some(s) = l.port.nonces(who, id, true) {
                s.forgot = true;
            }
            return Err(unknown());
        };
        if let Some(o) = s.outcomes.get(&n) {
            return Err(o.clone());
        }
        if resent && (s.forgot || n <= s.top) {
            return Err(unknown());
        }
        if !resent {
            s.forgot = false;
        }
        // set before it runs: a write that never answers is unknown to its resend
        s.top = s.top.max(n);
        Ok(())
    });
    if let Err(o) = known {
        return o;
    }
    let o = outcome(run_write(h, method, args));
    db.locked(|l| {
        if let Some(s) = l.port.nonces(who, id, true) {
            s.outcomes.insert(n, o.clone());
            while s.outcomes.len() > WRITE_NONCES {
                s.outcomes.pop_first();
            }
        }
    });
    o
}

/// What a Sub watches (its filter, notes/client-port.md §2).
enum Watched {
    Value(Tid, crate::DynamicAspectKey, Path),
    Thing(Tid),
    Grants(Tid),
    Status,
    Diagnostics,
    Commits(Address),
    Backlinks(Tid, crate::BacklinkQuery),
    Disputes,
    /// A row that waits: its method and arguments.
    Wait(u64, Value),
}

fn watched(f: Value) -> Result<Watched> {
    let mut f = list(f, "filter")?;
    let kind = f.first().and_then(Value::as_uint);
    let rest = Value::List(f.split_off(f.len().min(1)));
    let no_args = |w: Watched| <()>::from_wire(rest.clone()).map(|()| w);
    match kind {
        Some(filter::VALUE) => Form::from_wire(rest).map(|(t, k, p): (Tid, Ak, Path)| Watched::Value(t, crate::DynamicAspectKey::untyped(k), p)),
        Some(filter::THING) => Form::from_wire(rest).map(|(t,)| Watched::Thing(t)),
        Some(filter::GRANTS) => Form::from_wire(rest).map(|(t,)| Watched::Grants(t)),
        Some(filter::STATUS) => no_args(Watched::Status),
        Some(filter::DIAGNOSTICS) => no_args(Watched::Diagnostics),
        Some(filter::COMMITS) => Form::from_wire(rest).map(|(a,)| Watched::Commits(a)),
        Some(filter::BACKLINKS) => Form::from_wire(rest).map(|(t, q)| Watched::Backlinks(t, q)),
        Some(filter::DISPUTES) => no_args(Watched::Disputes),
        Some(filter::WAIT) => {
            let [m, args] = fixed(rest, "filter")?;
            Ok(Watched::Wait(codec::uint(&m, "method")?, args))
        }
        _ => Err(Error::Unsupported("no such filter".into())),
    }
}

/// What a subscription's callback makes of a delivery: the Notifies to push, each its value and
/// the `source` it goes as above `max_reply`.
type Tell = Box<dyn FnMut(&crate::Osis, Delivery) -> Vec<(Value, Value)> + Send>;


/// A Tell that, on each delivery `when` takes, reads `now` and tells it when it differs from what it
/// last told (`first` at the start).
fn told_on_change(first: &Value, source: Value, when: fn(&Delivery) -> bool, mut now: impl FnMut(&crate::Osis) -> Option<Value> + Send + 'static) -> Tell {
    let mut last = first.clone();
    Box::new(move |db, d| match when(&d).then(|| now(db)).flatten().filter(|v| *v != last) {
        Some(v) => {
            last = v.clone();
            vec![(v, source.clone())]
        }
        None => Vec::new(),
    })
}

/// `t`'s `ak` read as `db` reads, as a Notify of a thing filter when it reads otherwise than
/// `last` (absent when never told: a thing the session's thing may not read tells nothing).
fn aspect_told(db: &ReadOnly, last: &mut BTreeMap<Ak, Option<Digest>>, t: Tid, ak: Ak, origin: &crate::Origin, limit: Value) -> Option<(Value, Value)> {
    let value = db.read_as().read(db, |r| r.value(t, &ak));
    let now = digest(&value);
    if value.is_ok() && last.get(&ak).copied().unwrap_or(digest(&Ok(None))) == now {
        return None;
    }
    last.insert(ak.clone(), now);
    Some(((ak.clone(), value, *origin).to_wire(), Value::List(vec![ak.to_wire(), limit])))
}

/// The value a Sub's Reply carries and how it goes on: each kind read as `ra`, the session's
/// handle, which its Tell's deliveries read as too (a callback reads as its subscriber), so a
/// thing it may not read answers and tells exactly what a never known one does.
fn watch(l: &mut Locked, ra: ReadAs, w: Watched, limit: usize) -> Result<(Value, Filter, Tell)> {
    let mut r = ra.on(l.engine());
    let source = Value::uint(limit as u64);
    Ok(match w {
        Watched::Value(t, k, p) => {
            let ak = k.ak.clone();
            let read = ReadAt::new(move |r| r.get_path(t, &k, &p));
            let first = read.0(&mut r);
            let mut last = digest(&first);
            let tell: Tell = Box::new(move |_, d| {
                let Delivery::Aspect { value, origin, .. } = d else { return Vec::new() };
                let now = digest(&value);
                if value.is_ok() && now == last {
                    return Vec::new();
                }
                last = now;
                vec![((value, origin).to_wire(), source.clone())]
            });
            (first.to_wire(), Filter::Aspect(t, ak, read), tell)
        }
        Watched::Thing(t) => {
            let mut last = BTreeMap::new();
            let mut first = Vec::new();
            for ak in r.aspects(t)? {
                let v = r.value(t, &ak);
                last.insert(ak.clone(), digest(&v));
                first.push((ak.clone(), v).to_wire());
            }
            let tell: Tell = Box::new(move |db, d| match d {
                Delivery::Aspect { ak, origin, .. } => aspect_told(db, &mut last, t, ak, &origin, source.clone()).into_iter().collect(),
                // every aspect it told or holds now, read again
                Delivery::Reread => {
                    let mut aks: std::collections::BTreeSet<Ak> = last.keys().cloned().collect();
                    aks.extend(db.read_as().read(db, |r| r.aspects(t)).unwrap_or_default());
                    let origin = crate::Origin::Derived(crate::DerivedFrom::Recovered);
                    aks.into_iter().filter_map(|ak| aspect_told(db, &mut last, t, ak, &origin, source.clone())).collect()
                }
                _ => Vec::new(),
            });
            (Value::List(first), Filter::Thing(t), tell)
        }
        Watched::Grants(t) => {
            let first = r.grants(t).to_wire();
            let tell = told_on_change(&first, source, |d| matches!(d, Delivery::Grants | Delivery::Due), move |db| Some(db.read_as().read(db, |r| r.grants(t)).to_wire()));
            (first, Filter::Grants(t), tell)
        }
        Watched::Status => {
            let first = crate::syncing::status_in(l, ra.acting)?.to_wire();
            let tell = told_on_change(&first, source, |d| matches!(d, Delivery::Due), move |db| db.locked(|l| crate::syncing::status_in(l, db.acting)).ok().map(|s| s.to_wire()));
            (first, Filter::Status, tell)
        }
        Watched::Diagnostics => {
            let tell: Tell = Box::new(move |_, d| match d {
                Delivery::Diagnostic(x) => vec![(x.to_wire(), Value::List(Vec::new()))],
                _ => Vec::new(),
            });
            (Value::List(Vec::new()), Filter::Diagnostics, tell)
        }
        Watched::Commits(a) => {
            let at = a.clone();
            let tell: Tell = Box::new(move |db, d| crate::commits::commit_event(db, &at, d).map(|e| (e.to_wire(), Value::List(Vec::new()))).into_iter().collect());
            (Value::List(Vec::new()), Filter::Commits(a), tell)
        }
        Watched::Backlinks(t, q) => {
            r.e.watch_references();
            let first = r.backlinks(t, &q)?.to_wire();
            let filter = crate::backlinks::filter(t, q.aspect.as_ref(), ra.acting.is_some());
            // a page that fails to read (storage) tells nothing: the next change reads it again
            let tell = told_on_change(&first, source, |d| matches!(d, Delivery::Due), move |db| db.read_as().read(db, |r| r.backlinks(t, &q)).ok().map(|p| p.to_wire()));
            (first, filter, tell)
        }
        Watched::Disputes => {
            let tell: Tell = Box::new(move |db, d| match d {
                Delivery::Dispute(x) if crate::disputes::shown(db, &x) => vec![(x.to_wire(), Value::List(Vec::new()))],
                _ => Vec::new(),
            });
            (Value::List(Vec::new()), Filter::Disputes, tell)
        }
        // started by `sub` itself: no dispatcher filter
        Watched::Wait(..) => return Err(Error::Unsupported("a row that waits".into())),
    })
}

/// Pushes a delivery of subscription `id` on `conn`; one with no room lapses it (the client
/// subscribes again): `false`.
fn push(db: &ReadOnly, conn: ConnId, id: osis_sync::session::RequestId, limit: usize, value: Value, source: Value) -> bool {
    let mut m = Msg::Notify { sub_id: id, payload: Payload::Delivery { value } };
    if m.encode().len() > limit {
        m = Msg::Notify { sub_id: id, payload: Payload::TooLarge { source } };
    }
    db.locked(|l| match l.node.port_push(conn, m, false) {
        Some(o) => {
            l.out.extend(o);
            true
        }
        None => {
            let gone = l.port.sessions.get_mut(&conn).and_then(|s| s.subs.remove(&id));
            let o = l.node.port_push(conn, Msg::Notify { sub_id: id, payload: Payload::Lapsed }, true).unwrap_or_default();
            l.out.extend(o);
            drop(gone);
            false
        }
    })
}

/// Runs write row `method` (its arguments after the nonce) on `h`.
fn run_write(h: &crate::Osis, method: u64, args: Vec<Value>) -> Result<Value> {
    match method {
        method::WRITE => {
            let w = crate::write::Write::from_wire(h, args)?;
            here_all(h, &w.things())?;
            Ok(w.commit()?.to_wire())
        }
        method::UNDO | method::REDO => on(Value::List(args), |(scope,): (crate::Scope,)| {
            here_all(h, &Address::Writes(scope.clone()).things())?;
            if method == method::UNDO { h.undo(&scope) } else { h.redo(&scope) }
        }),
        _ => on(Value::List(args), |(c,): (crate::CommitId,)| h.revert(c)),
    }
}

/// A Sub: the filter's value now in its Reply and a Notify each time it reads otherwise, read
/// as the session's thing at each send (notes/client-port.md §2 Subscriptions as pushes).
fn sub(db: &ReadOnly, conn: ConnId, id: osis_sync::session::RequestId, max_reply: u64, f: Value, answer: &mut dyn FnMut(&mut Locked, Msg)) {
    let mut refuse = |m: Msg| db.locked(|l| answer(l, m));
    let Some((who, _)) = session(db, conn) else { return refuse(error(Code::REFUSED)) };
    let w = match watched(f) {
        Ok(w) => w,
        Err(e) => return refuse(reply(outcome_of(&e))),
    };
    let h = handle(db, who);
    let checked = match &w {
        Watched::Value(t, ..) | Watched::Thing(t) | Watched::Grants(t) | Watched::Backlinks(t, _) => here(&h, *t).map(drop),
        Watched::Commits(a) => here_all(&h, &a.things()),
        Watched::Status => Ok(()),
        // the node's own state (spec/wire.md §11.2: main only)
        Watched::Diagnostics | Watched::Disputes | Watched::Wait(..) if who != Who::Main => Err(main_only()),
        Watched::Diagnostics | Watched::Disputes | Watched::Wait(..) => Ok(()),
    };
    if let Err(e) = checked {
        return refuse(reply(outcome_of(&e)));
    }
    if let Watched::Wait(m, args) = w {
        return start_wait(db, conn, id, &h, m, args, answer);
    }
    let ra = h.read_as();
    let limit = usize::try_from(max_reply).unwrap_or(usize::MAX);
    db.locked(|l| {
        if let Err(code) = room(l, conn, id) {
            return answer(l, error(code));
        }
        let (first, filter, mut tell) = match watch(l, ra, w, limit) {
            Ok(x) => x,
            Err(e) => return answer(l, reply(outcome_of(&e))),
        };
        let initial = reply(Outcome::Ok { value: first });
        if initial.encode().len() > limit {
            return answer(l, reply(Outcome::too_large(limit)));
        }
        let cb = Box::new(move |db: &crate::Osis, d: Delivery| {
            let out = tell(db, d);
            // the session is checked at every send: an ended one hears nothing more
            if out.is_empty() || session(db, conn).is_none() {
                return;
            }
            for (value, source) in out {
                if !push(db, conn, id, limit, value, source) {
                    return;
                }
            }
        });
        let sub = h.subscribe_in(l, filter, false, cb);
        if let Some(s) = l.port.sessions.get_mut(&conn) {
            s.subs.insert(id, sub);
        }
        answer(l, initial);
    });
}

/// Whether `conn`'s session takes subscription or wait `id`: else the protocol Error's code.
fn room(l: &Locked, conn: ConnId, id: osis_sync::session::RequestId) -> std::result::Result<(), Code> {
    let Some(s) = l.port.sessions.get(&conn) else { return Err(Code::REFUSED) };
    if s.subs.contains_key(&id) || s.waits.contains_key(&id) {
        // a Sub reusing a live subscription's id (spec/wire.md §11.1)
        return Err(Code::MALFORMED);
    }
    if s.subs.len() + s.waits.len() >= MAX_SUBS {
        return Err(Code::RATE_LIMITED);
    }
    Ok(())
}

/// A row that waits (`filter::WAIT`): its future made and held for the session, the Reply `[]`
/// under the same hold, then polled; its outcome comes as one Notify (`poll_task`).
fn start_wait(db: &ReadOnly, conn: ConnId, id: osis_sync::session::RequestId, h: &crate::Osis, m: u64, args: Value, answer: &mut dyn FnMut(&mut Locked, Msg)) {
    let fut = match wait_row(h, m, args) {
        Ok(f) => f,
        Err(e) => return db.locked(|l| answer(l, reply(outcome_of(&e)))),
    };
    let held = db.locked(|l| {
        if let Err(code) = room(l, conn, id) {
            answer(l, error(code));
            return false;
        }
        if let Some(s) = l.port.sessions.get_mut(&conn) {
            s.waits.insert(id, Task { fut: Some(fut), again: false });
        }
        answer(l, reply(Outcome::Ok { value: Value::List(Vec::new()) }));
        true
    });
    if held {
        poll_task(&std::sync::Arc::new(TaskWake { db: std::sync::Arc::downgrade(&db.inner), conn, id }));
    }
}

/// Tests: answers `msgs` as the port does on one connection (`main`: over the unix transport),
/// without a transport; the replies in order.
pub(crate) fn answer_all(db: &ReadOnly, conn: ConnId, main: bool, msgs: Vec<Msg>) -> Vec<Msg> {
    if main {
        db.locked(|l| l.port.main(conn));
    }
    msgs.into_iter()
        .map(|m| {
            let id = match &m {
                Msg::Sub { id, .. } => *id,
                _ => 0,
            };
            let mut got = None;
            respond(db, conn, id, m, &mut |_, m| got = Some(m));
            got.unwrap_or_else(|| error(Code::UNSUPPORTED))
        })
        .collect()
}

/// Whether `a` equals `b`, compared in constant time.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
