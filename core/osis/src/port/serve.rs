//! The client port, node side (spec/wire.md §11.2 kinds 24-29, spec/sync-transport.md §6): sync
//! carries Auth, Call, Sub and Unsub on its sessions (`osis_sync::PortEvent`) and the handle
//! answers them here, off the node lock, as ordinary calls on itself or, for a client
//! session, on a handle acting as the client's actor (notes/client-port.md §3). One request at a
//! time, in order: the one loop feeding the node's inputs serves them (`Reads::step`).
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
use crate::handle::{Locked, Reads};
use crate::read::ReadAs;
use crate::watch::{Digest, Hearing, Kept, Reading, digest, lock};
use osis_base::{ActorId, Ak, Tid, Value};
use osis_proto::api::{Outcome, Payload};
use osis_proto::limits::{MAX_CONNS_PER_CLIENT, MAX_SUBS};
use osis_proto::{Code, Msg};
use osis_schema::Path;
use osis_sync::{ConnId, PortEvent};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A resend's mark on a write nonce (spec/sync-transport.md §6 Write nonces).
pub(crate) const RESENT: u64 = 1 << 62;

/// Who a session acts as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Who {
    /// The node itself (a main session, on the unix socket).
    Main,
    /// A client's actor, by the hash of the secret its Auth sent.
    Client { actor: ActorId, hash: [u8; 32] },
}

impl Who {
    /// Whose write nonces these are: a client's sessions share its actor's.
    fn ident(self) -> Option<ActorId> {
        match self {
            Who::Main => None,
            Who::Client { actor, .. } => Some(actor),
        }
    }
}

/// One connection's port session.
struct Session {
    who: Who,
    id: [u8; 16],
    subs: BTreeMap<u32, Listens>,
    /// The rows that wait (`filter::WAIT`), by subscription id; with `subs` at most `MAX_SUBS`.
    waits: BTreeMap<u32, Task>,
}

impl Session {
    /// Drops subscription or wait `id`; what goes is returned, to drop off the lock.
    fn unsub(&mut self, id: u32) -> (Option<Listens>, Option<Task>) {
        (self.subs.remove(&id), self.waits.remove(&id))
    }
}

/// What a subscription of a session is here; dropped off the lock.
enum Listens {
    Fires { _h: Hearing },
    Watch(std::sync::Arc<Served>),
}

/// A client's watch: the rows it reads, each followed here as a read of a watch is. It pushes what reads otherwise, and
/// answers what the client reads anew with that: all of it of one moment, in one order. Only rows that something moved are
/// read again.
pub(crate) struct Served {
    /// Its name at the dispatcher.
    id: u64,
    of: std::sync::Weak<crate::handle::Inner>,
    who: Who,
    conn: ConnId,
    sub: osis_sync::session::RequestId,
    /// The most bytes of one Notify.
    limit: usize,
    rows: std::sync::Mutex<Rows>,
}

#[derive(Default)]
struct Rows {
    by: BTreeMap<u64, Row>,
    /// Whose row each followed read is.
    of: HashMap<u64, u64>,
    /// Those not read yet.
    new: BTreeSet<u64>,
}

/// A row a watch reads, what it read for it, and the outcome last told.
struct Row {
    method: u64,
    args: Value,
    told: Option<Digest>,
    kept: Kept,
}

impl Rows {
    fn add(&mut self, key: u64, method: u64, args: Value) {
        self.remove(key);
        self.by.insert(key, Row { method, args, told: None, kept: Kept::default() });
        self.new.insert(key);
    }

    fn remove(&mut self, key: u64) {
        self.new.remove(&key);
        for id in self.by.remove(&key).iter().flat_map(|r| r.kept.ids()) {
            self.of.remove(&id);
        }
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        if let Some(i) = self.of.upgrade() {
            i.dispatch.serve_no_more(self.id);
        }
    }
}

impl Served {
    /// The outcomes that differ from those told, which they then are, all as of one view: of the rows not read yet, and
    /// those that something they read moved by then.
    fn catch_up(&self, db: &Reads, rows: &mut Rows, limit: usize) -> Vec<(u64, Value)> {
        let mut out = BTreeMap::new();
        let mut todo = std::mem::take(&mut rows.new);
        loop {
            let (seen, moved) = db.moved_of(self.id);
            todo.extend(moved.iter().filter_map(|r| rows.of.get(&r.id)));
            for k in std::mem::take(&mut todo) {
                let Some(x) = rows.by.get_mut(&k) else { continue };
                osis_base::costs::count("port: row read", 1);
                let r = Reading::served(self.id, seen.clone());
                let o = outcome(read_row(&db.reading(r.clone()), x.method, x.args.clone(), limit));
                out.insert(k, if reply(o.clone()).encode().len() > limit { Outcome::too_large(limit) } else { o }.to_value());
                let old = std::mem::replace(&mut x.kept, r.take());
                for id in old.ids() {
                    rows.of.remove(&id);
                }
                rows.of.extend(x.kept.ids().map(|id| (id, k)));
                // not of this view: every row is brought to a later one
                if r.again.load(std::sync::atomic::Ordering::Acquire) {
                    todo.insert(k);
                }
            }
            if todo.is_empty() {
                break;
            }
        }
        out.into_iter().filter(|(k, v)| {
            let now = Some(digest(v));
            rows.by.get_mut(k).is_some_and(|x| std::mem::replace(&mut x.told, now) != now)
        }).collect()
    }

    /// On the dispatcher: pushes what reads otherwise.
    pub(crate) fn tell(&self, inner: &std::sync::Arc<crate::handle::Inner>) {
        let db = crate::Osis::internal(inner.clone(), None);
        // held over the push: the client is told in the order this read
        let mut rows = lock(&self.rows);
        let moved = self.catch_up(&handle(&db, self.who), &mut rows, self.limit);
        if !moved.is_empty() {
            push(&db, self.conn, self.sub, self.limit, moved.to_wire());
        }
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
    nonces: BTreeMap<(Option<ActorId>, [u8; 16]), Nonces>,
    uses: u64,
}

impl std::fmt::Debug for Port {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Port({} sessions)", self.sessions.len())
    }
}

impl Port {
    /// No client has used this port: a world copy's node (`internals::test_copy_node`) starts
    /// with a fresh one.
    pub fn unused(&self) -> bool {
        self.main.is_empty() && self.sessions.is_empty() && self.nonces.is_empty()
    }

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
    fn prune(&mut self, current: &BTreeMap<ActorId, [u8; 32]>) -> Vec<Session> {
        let live = |w: Who| match w {
            Who::Main => true,
            Who::Client { actor, hash } => current.get(&actor) == Some(&hash),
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

/// Serves the client port's events one step took from sync, in order (`Reads::step`): the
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
fn request(db: &Reads, conn: ConnId, id: osis_sync::session::RequestId, m: Msg) {
    respond(db, conn, id, m, &mut |l, m| answer(l, conn, id, m));
}

/// The answer to request `id` on `conn`, given to `answer` under the node lock.
fn respond(db: &Reads, conn: ConnId, id: osis_sync::session::RequestId, m: Msg, answer: &mut dyn FnMut(&mut Locked, Msg)) {
    // a Sub registers and answers under one hold: no Notify of it goes before its Reply
    if let Msg::Sub { max_reply, filter, .. } = m {
        return sub(db, conn, id, max_reply, filter, answer);
    }
    // answered in one order with what its watch pushes
    let m = match m {
        Msg::Call { max_reply, method: method::WATCH_READ, args, .. } => return watch_read(db, conn, max_reply, args, answer),
        m => m,
    };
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
fn auth(db: &Reads, conn: ConnId, secret: Option<[u8; 32]>, id: [u8; 16]) -> Msg {
    let current = match clients(db) {
        Ok(c) => c,
        Err(e) => return reply(outcome_of(&e)),
    };
    let gone = db.locked(|l| l.port.prune(&current));
    drop(gone);
    let (main, had) = db.locked(|l| (l.port.main.contains(&conn), l.port.sessions.get(&conn).map(|s| s.who)));
    let who = match (secret, main) {
        (None, true) => Who::Main,
        (Some(s), false) if !matches!(had, Some(Who::Client { .. })) => {
            let hash = osis_base::hash::hash(&s);
            let Some(actor) = client_of(&current, &hash) else { return error(Code::REFUSED) };
            let (mine, all) = db.locked(|l| {
                let clients = || l.port.sessions.iter().filter(|(c, _)| **c != conn).filter_map(|(_, s)| s.who.ident());
                (clients().filter(|a| *a == actor).count(), clients().count())
            });
            if mine >= MAX_CONNS_PER_CLIENT || all >= MAX_CLIENTS {
                return error(Code::RATE_LIMITED);
            }
            Who::Client { actor, hash }
        }
        _ => return error(Code::REFUSED),
    };
    db.locked(|l| l.port.sessions.insert(conn, Session { who, id, subs: BTreeMap::new(), waits: BTreeMap::new() }));
    reply(Outcome::Ok { value: Value::List(Vec::new()) })
}

/// The `clients^.0` entries that authenticate now (`until` not passed): thing to secret hash.
/// The node's own read, whatever `db` acts as (a session's callback checks it).
fn clients(db: &Reads) -> Result<BTreeMap<ActorId, [u8; 32]>> {
    let now = db.inner.clock.now_wall_ms();
    let entries = ReadAs { limit: db.inner.limit, acting: None }.read(db, |r| r.get(db.inner.root, &osis_schema::core_types::CLIENTS))?.unwrap_or_default();
    Ok(entries.into_iter().filter(|(_, c)| c.until.is_none_or(|u| u.0 > now.0)).map(|(a, c)| (a, c.secret_hash)).collect())
}

/// The client's actor of `current` whose secret hash is `hash` (compared in constant time).
fn client_of(current: &BTreeMap<ActorId, [u8; 32]>, hash: &[u8; 32]) -> Option<ActorId> {
    current.iter().find(|(_, h)| same(&h[..], hash)).map(|(a, _)| *a)
}

/// The session on `conn`, checked now: a client session ends when its entry goes, its
/// secret hash changes or its `until` passes (spec/sync-transport.md §6 End of a client session).
fn session(db: &Reads, conn: ConnId) -> Result<Option<(Who, [u8; 16])>> {
    let Some((who, id)) = db.locked(|l| l.port.sessions.get(&conn).map(|s| (s.who, s.id))) else { return Ok(None) };
    if let Who::Client { actor, hash } = who
        && client_of(&clients(db)?, &hash) != Some(actor)
    {
        let gone = db.locked(|l| l.port.sessions.remove(&conn));
        drop(gone);
        return Ok(None);
    }
    Ok(Some((who, id)))
}

/// `session` for a request: what the peer is answered where there is none.
fn session_of(db: &Reads, conn: ConnId) -> std::result::Result<(Who, [u8; 16]), Msg> {
    session(db, conn).map_err(|e| reply(outcome_of(&e)))?.ok_or_else(|| error(Code::REFUSED))
}

/// The handle a session's rows run on.
fn handle(db: &Reads, who: Who) -> crate::Osis {
    match who {
        Who::Main => crate::Osis::internal(db.inner.clone(), None),
        Who::Client { actor, .. } => crate::Osis::internal(db.inner.clone(), Some(actor)),
    }
}

/// A Call: run as the session's actor, its reply within `max_reply`.
fn call(db: &Reads, conn: ConnId, max_reply: u64, method: u64, args: Vec<Value>) -> Msg {
    let (who, id) = match session_of(db, conn) {
        Ok(s) => s,
        Err(m) => return m,
    };
    let h = handle(db, who);
    let limit = usize::try_from(max_reply).unwrap_or(usize::MAX);
    let outcome = if who != Who::Main && !method::for_client(method) {
        outcome_of(&main_only())
    } else if matches!(method, method::WRITE | method::UNDO | method::REDO | method::REVERT) {
        write(db, &h, who, id, method, args)
    } else if method == method::WATCH_FORGET {
        outcome(watch_forget(db, conn, args))
    } else {
        outcome(row(&h, method, Value::List(args), limit))
    };
    if reply(outcome.clone()).encode().len() > limit {
        return reply(Outcome::too_large(limit));
    }
    reply(outcome)
}

/// What a client session asking for a row of the node's own state hears (spec/wire.md
/// §11.2: code 11).
fn main_only() -> Error {
    Error::Unsupported("not for a client's actor: the node's own state".into())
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
        method::WHOAMI => on(args, |()| Ok((h.author(), h.node_actor(), h.node_root(), h.settings_thing()?))),
        // every Notify for what changed before this goes before its Reply
        method::SETTLE => on(args, |()| {
            h.settle_here();
            Ok(())
        }),
        method::MAKE_LINK => on(args, |(t, role, kept_on, until, single_use)| h.make_link(t, role, kept_on, crate::LinkOpts { until, single_use })),
        method::LOCATOR => on(args, |(t,)| h.locator(t)),
        method::RETAINED_COPIES => on(args, |()| h.retained_copies()),
        method::DROP_RETAINED_COPY => on(args, |(t,)| h.drop_retained_copy(t)),
        method::SET_ROLE => on(args, |(t, actor, g, o)| h.set_role(t, actor, g, o)),
        method::MAKE_ACTOR => on(args, |(t,)| h.make_actor(t)),
        method::DESTROY => on(args, |(t,)| h.destroy(t)),
        method::PUBLISH_DIAL_ON => on(args, |(things,): (Vec<Tid>,)| h.publish_dial_on(&things)),
        method::ROTATE_PEER_ADDRESS => on(args, |()| h.rotate_peer_address()),
        method::CHOOSE_SIDE => on(args, |(commit, took)| h.choose_side(commit, took)),
        method::ADD_CLIENT => on(args, |(kept_on, until)| h.add_client(kept_on, until)),
        method::CLIENTS => on(args, |()| h.clients()),
        method::REMOVE_CLIENT => on(args, |(t,)| h.remove_client(t)),
        method::ROTATE_CLIENT_SECRET => on(args, |(t,)| h.rotate_client_secret(t)),
        _ => read_row(h, method, args, limit),
    }
}

/// A row that is a read, which a watch may read too.
fn read_row(r: &Reads, method: u64, args: Value, limit: usize) -> Result<Value> {
    match method {
        method::GET => on(args, |(t, k, p): (Tid, Ak, Path)| r.untyped(t, &k, &p)),
        method::ASPECTS => on(args, |(t,)| r.aspects(t)),
        method::ROLE_ON => on(args, |(t,)| r.role_on(t)),
        method::ACTORS => on(args, |(t,)| r.actors(t)),
        method::CREATED => on(args, |(t,)| r.created(t)),
        method::UNDO_TARGET => on(args, |(scope,)| r.undo_target(&scope)),
        method::REDO_TARGET => on(args, |(scope,)| r.redo_target(&scope)),
        method::STATUS => on(args, |(t,)| r.status(t)),
        method::LISTING => on(args, |(a, q): (Address, crate::CommitQuery)| Ok(fitted(r.listing_within(&a, &q, limit)?, limit))),
        method::LISTED_COMMIT => on(args, |(a, id)| r.listed_commit(&a, id)),
        method::BACKLINKS => on(args, |(t, q)| r.backlinks(t, &q)),
        method::KNOWS => on(args, |(a,)| r.knows(a)),
        method::LINKS => on(args, |()| r.links()),
        method::FORKS => on(args, |()| r.forks()),
        m => Err(Error::Unsupported(format!("unknown method {m}"))),
    }
}

/// `WATCH_READ`: a watch of this session's reads another row.
fn watch_read(db: &Reads, conn: ConnId, max_reply: u64, args: Vec<Value>, answer: &mut dyn FnMut(&mut Locked, Msg)) {
    let mut say = |m: Msg| db.locked(|l| answer(l, m));
    let who = match session_of(db, conn) {
        Ok((who, _)) => who,
        Err(m) => return say(m),
    };
    let (sub, key, method, args): (u64, u64, u64, Value) = match Form::from_wire(Value::List(args)) {
        Ok(x) => x,
        Err(e) => return say(reply(outcome_of(&e))),
    };
    if who != Who::Main && !method::for_client(method) {
        return say(reply(outcome_of(&main_only())));
    }
    let served = db.locked(|l| match l.port.sessions.get(&conn)?.subs.get(&u32::try_from(sub).ok()?)? {
        Listens::Watch(w) => Some(w.clone()),
        Listens::Fires { .. } => None,
    });
    let Some(served) = served else { return say(reply(outcome_of(&Error::Invalid("no such watch".into())))) };
    let limit = usize::try_from(max_reply).unwrap_or(usize::MAX);
    let mut rows = lock(&served.rows);
    rows.add(key, method, args);
    let mut moved = served.catch_up(&handle(db, who), &mut rows, limit);
    let own = moved.iter().position(|(k, _)| *k == key).map(|i| moved.swap_remove(i).1).unwrap_or_else(|| Value::List(Vec::new()));
    let m = reply(Outcome::Ok { value: (own, moved).to_wire() });
    // (all of it past the limit: the watch begins anew)
    if m.encode().len() > limit {
        say(reply(Outcome::too_large(limit)));
        drop(rows);
        return drop(db.locked(|l| lapse(l, conn, sub as u32)));
    }
    say(m);
}

/// `WATCH_FORGET`: a watch of this session's reads these no more.
fn watch_forget(db: &Reads, conn: ConnId, args: Vec<Value>) -> Result<Value> {
    let (sub, keys): (u64, Vec<u64>) = Form::from_wire(Value::List(args))?;
    let served = db.locked(|l| match l.port.sessions.get(&conn)?.subs.get(&u32::try_from(sub).ok()?)? {
        Listens::Watch(w) => Some(w.clone()),
        Listens::Fires { .. } => None,
    });
    if let Some(w) = served {
        let mut rows = lock(&w.rows);
        for k in keys {
            rows.remove(k);
        }
    }
    Ok(().to_wire())
}

/// `p` cut to what a Reply of at most `limit` bytes carries, `more` set when cut (a single
/// commit past it still goes: the Reply is then `TooLarge`).
fn fitted(mut p: crate::CommitPage, limit: usize) -> crate::CommitPage {
    let empty = crate::CommitPage { commits: Vec::new(), more: true };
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
/// own (`redeeming`), run on `h`.
fn wait_row(h: &crate::Osis, method: u64, args: Value) -> Result<Pending> {
    fn pending<R: Form>(f: impl std::future::Future<Output = Result<R>> + Send + 'static) -> Pending {
        Box::pin(async move { f.await.map(|r| r.to_wire()) })
    }
    match method {
        method::REDEEM => {
            let (l, held_from): (crate::Link, Tid) = Form::from_wire(args)?;
            Ok(pending(h.redeeming(&l, held_from)?))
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
fn write(db: &Reads, h: &crate::Osis, who: Who, id: [u8; 16], method: u64, mut args: Vec<Value>) -> Outcome {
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

/// What a Sub is (its filter, notes/client-port.md §2).
enum Asked {
    Watch,
    Fires(Tid, Ak),
    /// A row that waits: its method and arguments.
    Wait(u64, Value),
}

fn asked(f: Value) -> Result<Asked> {
    let mut f = list(f, "filter")?;
    let kind = f.first().and_then(Value::as_uint);
    let rest = Value::List(f.split_off(f.len().min(1)));
    match kind {
        Some(filter::WATCH) => <()>::from_wire(rest).map(|()| Asked::Watch),
        Some(filter::FIRES) => Form::from_wire(rest).map(|(t, ak)| Asked::Fires(t, ak)),
        Some(filter::WAIT) => {
            let [m, args] = fixed(rest, "filter")?;
            Ok(Asked::Wait(codec::uint(&m, "method")?, args))
        }
        _ => Err(Error::Unsupported("no such filter".into())),
    }
}

/// Pushes a delivery of subscription `id` on `conn`, where its session goes on. One with no room, or too large, lapses
/// it: the client subscribes again.
fn push(db: &Reads, conn: ConnId, id: osis_sync::session::RequestId, limit: usize, value: Value) {
    // (checked at every send: an ended one hears nothing more)
    let goes_on = session(db, conn);
    if matches!(goes_on, Ok(None)) {
        return;
    }
    let m = Msg::Notify { sub_id: id, payload: Payload::Delivery { value } };
    let fits = goes_on.is_ok() && m.encode().len() <= limit;
    drop(db.locked(|l| match l.node.port_push(conn, m, false).filter(|_| fits) {
        Some(o) => {
            l.out.extend(o);
            None
        }
        None => lapse(l, conn, id),
    }));
}

/// Ends subscription `id` on `conn` (given, dropped by the caller), the client told to subscribe again.
fn lapse(l: &mut Locked, conn: ConnId, id: osis_sync::session::RequestId) -> Option<Listens> {
    let gone = l.port.sessions.get_mut(&conn).and_then(|s| s.subs.remove(&id));
    let o = l.node.port_push(conn, Msg::Notify { sub_id: id, payload: Payload::Lapsed }, true).unwrap_or_default();
    l.out.extend(o);
    gone
}

/// Runs write row `method` (its arguments after the nonce) on `h`.
fn run_write(h: &crate::Osis, method: u64, args: Vec<Value>) -> Result<Value> {
    match method {
        method::WRITE => {
            let w = crate::write::Write::from_wire(h, args)?;
            Ok(w.commit()?.to_wire())
        }
        method::UNDO => on(Value::List(args), |(scope,)| h.undo(&scope)),
        method::REDO => on(Value::List(args), |(scope,)| h.redo(&scope)),
        _ => on(Value::List(args), |(c,)| h.revert(c)),
    }
}

/// A Sub: a watch, the fires of a signal or a row that waits, as the session's actor (notes/client-port.md §2
/// Subscriptions as pushes).
fn sub(db: &Reads, conn: ConnId, id: osis_sync::session::RequestId, max_reply: u64, f: Value, answer: &mut dyn FnMut(&mut Locked, Msg)) {
    let mut refuse = |m: Msg| db.locked(|l| answer(l, m));
    let who = match session_of(db, conn) {
        Ok((who, _)) => who,
        Err(m) => return refuse(m),
    };
    let a = match asked(f) {
        Ok(a) => a,
        Err(e) => return refuse(reply(outcome_of(&e))),
    };
    let h = handle(db, who);
    let limit = usize::try_from(max_reply).unwrap_or(usize::MAX);
    let listens = match a {
        // the node's own state (spec/wire.md §11.2: main only)
        Asked::Wait(..) if who != Who::Main => return refuse(reply(outcome_of(&main_only()))),
        Asked::Wait(m, args) => return start_wait(db, conn, id, &h, m, args, answer),
        Asked::Fires(t, ak) => {
            let to = std::sync::Arc::downgrade(&db.inner);
            Listens::Fires { _h: h.on_fire(t, crate::DynamicAspectKey::untyped(ak), move |c| {
                if let Some(i) = to.upgrade() {
                    push(&crate::Osis::internal(i, None), conn, id, limit, outcome(c.map(|c| c.to_wire())).to_value());
                }
            }) }
        }
        Asked::Watch => {
            let of = std::sync::Arc::downgrade(&db.inner);
            Listens::Watch(db.inner.dispatch.serve(|name| Served { id: name, of, who, conn, sub: id, limit, rows: Default::default() }))
        }
    };
    let gone = db.locked(|l| {
        if let Err(code) = room(l, conn, id) {
            answer(l, error(code));
            return Some(listens);
        }
        if let Some(s) = l.port.sessions.get_mut(&conn) {
            s.subs.insert(id, listens);
        }
        answer(l, reply(Outcome::Ok { value: Value::List(Vec::new()) }));
        None
    });
    drop(gone);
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
fn start_wait(db: &Reads, conn: ConnId, id: osis_sync::session::RequestId, h: &crate::Osis, m: u64, args: Value, answer: &mut dyn FnMut(&mut Locked, Msg)) {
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
pub(crate) fn answer_all(db: &Reads, conn: ConnId, main: bool, msgs: Vec<Msg>) -> Vec<Msg> {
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
