//! The client port, client side (spec/sync-transport.md §6, notes/client-port.md §1, §6): a
//! thin client's connection to its node (`Remote`, in `Locked::remote`), a client connection of
//! its scratch node's sync (`osis_sync::Node::connect`): it proves nothing and shares nothing, and
//! carries every call. A call blocks until its
//! Reply. A watch has one at the node that reads the same (`Far`): its answers are kept here, so its calls read them with
//! no request, and the node pushes what reads otherwise. What an `on_fire` hears enters this handle's dispatcher queue
//! (`Msg::Far`).
//!
//! **Reconnect** (spec/sync-transport.md §6): a connection that was up and ended is dialed again
//! at once under the same session id: Auth, then each write still unanswered is sent again,
//! marked, and what listens subscribes again. What a caller sees:
//! - a call while the connection is not up: `Network` at once, not sent (and a dial begins);
//! - a read in flight when it drops: `Network`;
//! - a write in flight when it drops: its one result once reconnected; `OutcomeUnknown` when the
//!   node no longer knows the session, or the redial fails;
//! - a watch: called when it drops, its reads `Network`, and again once back;
//! - an `on_fire`: `Err(Network)` when it drops, and again once back;
//! - a node that refuses the session (Auth answered Error): `Invalid` from `connect`, else `Closed` from every call, for good.
//!
//! State, in memory, all of it this process's: the calls and writes out (each
//! a caller blocked on it, so bounded by the callers), what listens (each a `Watch`
//! or `Hearing` the app holds).

use super::codec::{Form, list, outcome_from, result_of};
use super::method;
use crate::error::{Error, Result};
use crate::commits::Commit;
use crate::handle::{Inner, Locked, Osis, Reads};
use crate::share::Address;
use crate::watch::{Heard, Hearing, Msg as Queued, Reading, Watched, lock};
use osis_base::{ActorId, Ak, Tid, Value};
use osis_proto::api::Payload;
use osis_proto::{Code, Msg};
use osis_sync::ConnId;
use osis_sync::session::RequestId;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// Who a thin client is (`Osis::connect`): its node's answer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Thin {
    /// Who this session acts as.
    pub actor: ActorId,
    /// The node's own.
    pub node: ActorId,
    pub root: Tid,
}

/// The wait before dialing again a node whose connection could not be made while a watch is
/// on it. Minor: at 0 a node that is down is dialed in a tight loop; at infinity a watch on it
/// stays at `Err(Network)` until this process's next call there.
pub(crate) const REDIAL_MS: u64 = 1_000;

/// Where a connection stands.
#[derive(Clone, Debug)]
enum State {
    Dialing,
    /// Auth or WHOAMI out.
    Authing,
    Up,
    /// Not connected, and why calls fail meanwhile: `Network` (a call dials again) or
    /// `Closed` (for good).
    Down(Error),
}

/// What a request out is for.
enum Asked {
    Auth,
    Whoami,
    Call(Sender<Result<Value>>),
    /// A write, by nonce: its caller waits in `Remote::writes`.
    Write(u64),
    /// What listens, by its local id.
    Sub(u64),
    /// A watch's read of a row it did not read before, by its key (`Far`).
    Read(u64, u64, Sender<Result<Value>>),
    /// A row that waits (`filter::WAIT`), by its local id in `Remote::waits`.
    Wait(u64),
    Unsub,
}

/// A row that waits at the node: its subscription's id, and the future waiting for its outcome.
struct Waiter {
    sub: RequestId,
    tx: tokio::sync::oneshot::Sender<Result<Value>>,
}

/// A write row sent and not answered: its method and args (after the nonce) for a resend.
struct Pending {
    method: u64,
    args: Vec<Value>,
    tx: Sender<Result<Value>>,
}

/// What listens at the node.
struct Listens {
    filter: Value,
    /// Its subscription's id at the node, while live (given as the Sub is sent: requests are served in order).
    sub: Option<RequestId>,
}

/// What a signal's subscription at a node tells its hearing here.
#[derive(Clone, Debug)]
pub(crate) enum Pushed {
    /// A Notify's delivery: a commit, or why none.
    Delivery(Value),
    /// The connection was lost or came back, or the node refused the Sub: some may have been missed.
    Failed(Error),
}

/// What a watch's node told of what it reads.
#[derive(Default)]
pub(crate) struct Far {
    /// The key of each row it reads, by method and arguments.
    keys: BTreeMap<(u64, Vec<u8>), u64>,
    next: u64,
    answers: Arc<BTreeMap<u64, Result<Value>>>,
    /// Counts the times an answer changed.
    version: u64,
}

/// `Far` as a reading began, and what the reading asked for since.
#[derive(Default)]
pub(crate) struct Told {
    answers: Arc<BTreeMap<u64, Result<Value>>>,
    version: u64,
    asked: Mutex<BTreeMap<u64, Result<Value>>>,
    used: Mutex<BTreeSet<u64>>,
}

impl Far {
    pub(crate) fn told(&self) -> Told {
        Told { answers: self.answers.clone(), version: self.version, asked: Mutex::default(), used: Mutex::default() }
    }

    /// Takes what the node told.
    fn take(&mut self, told: Vec<(u64, Value)>) {
        // (what it reads no more is not kept)
        let read: BTreeSet<u64> = self.keys.values().copied().collect();
        let all = Arc::make_mut(&mut self.answers);
        for (k, v) in told.into_iter().filter(|(k, _)| read.contains(k)) {
            if all.insert(k, outcome_from(v)).is_some() {
                self.version += 1;
            }
        }
    }

    /// The node holds nothing of it any more, or cannot be asked: each row is asked for anew.
    fn lost(&mut self) {
        *self = Far { next: self.next, version: self.version + 1, ..Far::default() };
    }
}

impl Told {
    /// The reading ended: what the watch read before and this did not, the node need not read on.
    pub(crate) fn forget_rest(&self, db: &Reads, w: &Watched) {
        if db.has_store() {
            return;
        }
        let used = lock(&self.used);
        let gone: Vec<u64> = {
            let mut far = lock(&w.far);
            let gone: Vec<u64> = far.keys.values().filter(|k| !used.contains(k)).copied().collect();
            if gone.is_empty() {
                return;
            }
            far.keys.retain(|_, k| used.contains(k));
            let all = Arc::make_mut(&mut far.answers);
            gone.iter().for_each(|k| drop(all.remove(k)));
            gone
        };
        with(db, |cx, r| {
            if let Some(sub) = r.listens.get(&w.id).and_then(|l| l.sub) {
                cx.send(r, Msg::Call { id: 0, max_reply: super::SMALL_REPLY, method: method::WATCH_FORGET, args: vec![Value::uint(sub.into()), gone.to_wire()] }, Asked::Unsub);
            }
        });
    }
}

/// The node a thin client is of.
pub(crate) struct Remote {
    pub addr: Address,
    /// The bearer secret; none for a main session (the unix transport).
    secret: Option<crate::Secret>,
    session: [u8; 16],
    conn: Option<ConnId>,
    state: State,
    /// The connection reached Up since it was dialed: only such a one is dialed again at once
    /// when it ends.
    was_up: bool,
    who: Option<Thin>,
    calls: BTreeMap<RequestId, Asked>,
    nonce: u64,
    writes: BTreeMap<u64, Pending>,
    listens: BTreeMap<u64, Listens>,
    /// The rows that wait, by local id (the last one given in `waited`).
    waits: BTreeMap<u64, Waiter>,
    waited: u64,
    /// `log_in` waiting for it to come up.
    ready: Vec<tokio::sync::oneshot::Sender<Result<()>>>,
}

impl Remote {
    fn new(addr: Address, secret: Option<crate::Secret>, session: [u8; 16]) -> Remote {
        Remote { addr, secret, session, conn: None, state: State::Down(Error::Network("not connected".into())), was_up: false, who: None, calls: BTreeMap::new(), nonce: 0, writes: BTreeMap::new(), listens: BTreeMap::new(), waits: BTreeMap::new(), waited: 0, ready: Vec::new() }
    }
}

/// What a remote's handling reaches beside the remote: the node's sync and its outputs.
struct Cx<'a> {
    db: &'a Reads,
    node: &'a mut osis_sync::Node,
    out: &'a mut Vec<osis_sync::Out>,
}

/// Runs `f` on the node this thin client is of, with what it reaches; `None` on a node.
fn with<R>(db: &Reads, f: impl FnOnce(&mut Cx<'_>, &mut Remote) -> R) -> Option<R> {
    db.locked(|l| {
        let Locked { node, out, remote, .. } = l;
        Some(f(&mut Cx { db, node, out }, remote.as_mut()?))
    })
}

impl Cx<'_> {
    /// Has what listens as `local` hear that the connection was lost or came back.
    fn missed(&mut self, local: u64, e: Error) {
        let d = &self.db.inner.dispatch;
        match d.watch(local) {
            Some(w) => {
                lock(&w.far).lost();
                w.call_soon();
            }
            None => d.send(0, Queued::Far(local, Pushed::Failed(e))),
        }
    }

    /// Subscribes what listens as `local`.
    fn subscribe(&mut self, r: &mut Remote, local: u64) -> Result<()> {
        let Some(filter) = r.listens.get(&local).map(|l| l.filter.clone()) else { return Ok(()) };
        let id = self.request(r, Msg::Sub { id: 0, max_reply: super::VALUE_REPLY, filter }, Asked::Sub(local))?;
        if let Some(l) = r.listens.get_mut(&local) {
            l.sub = Some(id);
        }
        Ok(())
    }

    /// Dials `r` again if it is down for the network.
    fn dial(&mut self, r: &mut Remote) {
        if !matches!(r.state, State::Down(Error::Network(_))) {
            return;
        }
        let (c, out) = self.node.connect(r.addr.at.clone());
        self.out.extend(out);
        r.conn = Some(c);
        r.state = State::Dialing;
        r.was_up = false;
    }

    /// Sends `m` on `r`'s connection, for `asked`: the request's id; `Network` when the
    /// connection is gone.
    fn request(&mut self, r: &mut Remote, m: Msg, asked: Asked) -> Result<RequestId> {
        let lost = || Error::Network(format!("connection to {} lost", r.addr));
        let (id, out) = r.conn.and_then(|c| self.node.port_request(c, m)).ok_or_else(lost)?;
        self.out.extend(out);
        r.calls.insert(id, asked);
        Ok(id)
    }

    /// `request` where a connection gone is told otherwise (its loss fails what waits on it).
    fn send(&mut self, r: &mut Remote, m: Msg, asked: Asked) {
        let _ = self.request(r, m, asked);
    }

    /// `r` is up as `w`: what waited goes, writes without an answer again (marked) and the live
    /// watches subscribe again.
    fn came_up(&mut self, r: &mut Remote, w: Thin) {
        if r.who.is_some_and(|x| x.actor != w.actor) {
            return self.refused(r, Error::Closed);
        }
        r.who = Some(w);
        r.state = State::Up;
        r.was_up = true;
        for tx in r.ready.drain(..) {
            let _ = tx.send(Ok(()));
        }
        let resend: Vec<(u64, u64, Vec<Value>)> = r.writes.iter().map(|(n, p)| (*n, p.method, p.args.clone())).collect();
        for (n, method, args) in resend {
            let mut a = vec![Value::uint(n | super::serve::RESENT)];
            a.extend(args);
            self.send(r, Msg::Call { id: 0, max_reply: super::VALUE_REPLY, method, args: a }, Asked::Write(n));
        }
        let d = &self.db.inner.dispatch;
        r.listens.retain(|k, _| d.hears(*k) || d.watch(*k).is_some());
        for local in r.listens.iter().filter(|(_, l)| l.sub.is_none()).map(|(k, _)| *k).collect::<Vec<_>>() {
            let _ = self.subscribe(r, local);
            self.missed(local, Error::Network(format!("connection to {} came back", r.addr)));
        }
    }

    /// The node will not take this session: every call fails `e` from now on, and the
    /// connection closes.
    fn refused(&mut self, r: &mut Remote, e: Error) {
        let conn = r.conn.take();
        r.state = State::Down(Error::Closed);
        // (`connect` alone is told why: nobody else has the handle yet)
        for tx in r.ready.drain(..) {
            let _ = tx.send(Err(e.clone()));
        }
        self.fail_all(r, &Error::Closed, &Error::Closed);
        if let Some(c) = conn {
            let o = self.node.disconnect(c);
            self.out.extend(o);
        }
    }

    /// Every call, write, watch and waiter of `r` is told: calls and watches `e`, writes `w`.
    fn fail_all(&mut self, r: &mut Remote, e: &Error, w: &Error) {
        for tx in r.ready.drain(..) {
            let _ = tx.send(Err(e.clone()));
        }
        for (_, p) in std::mem::take(&mut r.writes) {
            let _ = p.tx.send(Err(w.clone()));
        }
        self.lost(r, e);
    }

    /// The calls out on `r`'s connection are unanswered: each fails `e` (writes stay, for a
    /// resend), and each watch hears `e`.
    fn lost(&mut self, r: &mut Remote, e: &Error) {
        for (_, a) in std::mem::take(&mut r.calls) {
            match a {
                Asked::Call(tx) => {
                    let _ = tx.send(Err(e.clone()));
                }
                Asked::Read(_, _, tx) => {
                    let _ = tx.send(Err(e.clone()));
                }
                _ => {}
            }
        }
        // what was done at the node stays done; the wait is not sent again
        for (_, w) in std::mem::take(&mut r.waits) {
            let _ = w.tx.send(Err(e.clone()));
        }
        let told: Vec<u64> = r.listens.iter_mut().filter_map(|(k, l)| l.sub.take().map(|_| *k)).collect();
        for local in told {
            self.missed(local, e.clone());
        }
    }

    /// Why `r` takes no call now; one down for the network is dialed again.
    fn usable(&mut self, r: &mut Remote) -> Result<()> {
        match &r.state {
            State::Up => Ok(()),
            State::Down(e @ Error::Network(_)) => {
                let e = e.clone();
                self.dial(r);
                Err(e)
            }
            State::Down(e) => Err(e.clone()),
            State::Dialing | State::Authing => Err(Error::Network(format!("connecting to {}", r.addr))),
        }
    }
}

/// Runs `f` on the remote holding client connection `conn`.
fn on_conn(db: &Reads, conn: ConnId, f: impl FnOnce(&mut Cx<'_>, &mut Remote)) {
    with(db, |cx, r| {
        if r.conn == Some(conn) {
            f(cx, r);
        }
    });
}

/// Runs `f` on this thin client's node; `Network` when there is none.
fn on_node<R>(db: &Reads, f: impl FnOnce(&mut Cx<'_>, &mut Remote) -> Result<R>) -> Result<R> {
    with(db, f).unwrap_or_else(|| Err(Error::Network("not connected".into())))
}

/// A client connection is up: its Auth goes.
pub(crate) fn up(db: &Reads, conn: ConnId) {
    on_conn(db, conn, |cx, r| {
        r.state = State::Authing;
        let m = Msg::Auth { id: 0, secret: r.secret.as_ref().map(|s| s.0.clone()), session_id: r.session };
        cx.send(r, m, Asked::Auth);
    });
}

/// The protocol Error answering a request, as the API's.
fn protocol(code: Code) -> Error {
    match code {
        Code::REFUSED => Error::Closed,
        Code::RATE_LIMITED => Error::Network("the node takes no more programs for now".into()),
        c => Error::Invalid(format!("the node does not take the request (code {})", c.0)),
    }
}

/// A request's answer as its result.
fn answered(m: Msg) -> Result<Value> {
    match m {
        Msg::Reply { outcome, .. } => result_of(outcome),
        Msg::Ok { .. } => Ok(Value::List(Vec::new())),
        Msg::Error { code, .. } => Err(protocol(code)),
        _ => Err(Error::Invalid("an answer of the wrong kind".into())),
    }
}

/// The answer to request `id` on client connection `conn`.
pub(crate) fn reply(db: &Reads, conn: ConnId, id: RequestId, m: Msg) {
    on_conn(db, conn, |cx, r| {
        let Some(asked) = r.calls.remove(&id) else { return };
        match asked {
            Asked::Auth => match answered(m) {
                Ok(_) => {
                    cx.send(r, Msg::Call { id: 0, max_reply: super::SMALL_REPLY, method: method::WHOAMI, args: Vec::new() }, Asked::Whoami);
                }
                Err(e) => {
                    let e = match e {
                        Error::Closed => Error::Invalid(format!("the node at {} does not take this secret", r.addr)),
                        e => e,
                    };
                    cx.refused(r, e);
                }
            },
            Asked::Whoami => match answered(m).and_then(who) {
                Ok(w) => cx.came_up(r, w),
                Err(e) => cx.refused(r, e),
            },
            Asked::Call(tx) => {
                let _ = tx.send(answered(m));
            }
            Asked::Write(nonce) => {
                if let Some(p) = r.writes.remove(&nonce) {
                    let _ = p.tx.send(answered(m));
                }
            }
            Asked::Sub(local) => {
                if let Err(e) = answered(m) {
                    r.listens.remove(&local);
                    cx.missed(local, e);
                }
            }
            // merged here, in the order the node told it
            Asked::Read(local, key, tx) => {
                let w = cx.db.inner.dispatch.watch(local);
                let got = answered(m).and_then(<(Value, Vec<(u64, Value)>)>::from_wire);
                let _ = tx.send(got.and_then(|(own, moved)| {
                    let a = outcome_from(own.clone());
                    if let Some(w) = w {
                        let mut far = lock(&w.far);
                        far.take(moved);
                        far.take(vec![(key, own)]);
                    }
                    a
                }));
            }
            Asked::Wait(local) => {
                if let Err(e) = answered(m)
                    && let Some(w) = r.waits.remove(&local)
                {
                    let _ = w.tx.send(Err(e));
                }
            }
            Asked::Unsub => {}
        }
    });
}

fn who(v: Value) -> Result<Thin> {
    let (actor, node, root): (ActorId, ActorId, Tid) = Form::from_wire(v)?;
    Ok(Thin { actor, node, root })
}

/// A connection ended (or its dial failed): one that was up is dialed again at once; one that
/// never came up leaves the remote down, its writes unknown.
pub(crate) fn closed(db: &Reads, conn: ConnId) {
    on_conn(db, conn, |cx, r| {
        let net = Error::Network(format!("connection to {} lost", r.addr));
        r.conn = None;
        if matches!(r.state, State::Down(_)) {
            return;
        }
        let again = r.was_up && matches!(r.state, State::Up);
        r.state = State::Down(net.clone());
        if again {
            cx.lost(r, &net);
            cx.dial(r);
            return;
        }
        cx.fail_all(r, &net, &Error::OutcomeUnknown);
        if !r.listens.is_empty() {
            redial_later(db);
        }
    });
}

/// Dials the node again after `REDIAL_MS`, for its watches (with a runtime).
fn redial_later(db: &Reads) {
    let weak = crate::handle::WeakOsis(std::sync::Arc::downgrade(&db.inner));
    db.inner.after(
        std::time::Duration::from_millis(REDIAL_MS),
        Box::new(move || {
            let Some(db) = weak.hold() else { return };
            let _ = on_node(&db, |cx, r| {
                if !r.listens.is_empty() {
                    cx.dial(r);
                }
                Ok(())
            });
        }),
    );
}

/// A Notify on client connection `conn`.
pub(crate) fn notify(db: &Reads, conn: ConnId, m: Msg) {
    let Msg::Notify { sub_id, payload } = m else { return };
    // tests count what a node tells (no Notify where nothing the acting actor reads changed)
    osis_base::costs::count("port: notify", 1);
    on_conn(db, conn, |cx, r| {
        if let Some(local) = r.waits.iter().find(|(_, w)| w.sub == sub_id).map(|(k, _)| *k) {
            let got = match payload {
                Payload::Delivery { value } => outcome_from(value),
                _ => Err(Error::Network("the node dropped the wait".into())),
            };
            if let Some(w) = r.waits.remove(&local) {
                let _ = w.tx.send(got);
            }
            return;
        }
        let Some(local) = r.listens.iter().find(|(_, l)| l.sub == Some(sub_id)).map(|(k, _)| *k) else { return };
        let d = &db.inner.dispatch;
        match (payload, d.watch(local)) {
            (Payload::Delivery { value }, Some(w)) => {
                let Ok(moved) = Vec::<(u64, Value)>::from_wire(value) else { return };
                lock(&w.far).take(moved);
                w.call_soon();
            }
            (Payload::Delivery { value }, None) if d.hears(local) => d.send(0, Queued::Far(local, Pushed::Delivery(value))),
            // the app dropped it
            (_, None) if !d.hears(local) => {
                r.listens.remove(&local);
                cx.send(r, Msg::Unsub { id: 0, sub_id }, Asked::Unsub);
            }
            // the node dropped it
            _ => {
                let _ = cx.subscribe(r, local);
                cx.missed(local, Error::Network("the node told more than it could send".into()));
            }
        }
    });
}

/// The app closed the handle: nothing more goes to the node.
pub(crate) fn close(db: &Reads) {
    with(db, |cx, r| cx.refused(r, Error::Closed));
}

/// A watch of this process ended: its node's goes too.
pub(crate) fn end_watch(inner: &Arc<Inner>, id: u64) {
    if inner.thin.get().is_none() {
        return;
    }
    with(&Osis::of(inner.clone(), None), |cx, r| {
        if let Some(sub_id) = r.listens.remove(&id).and_then(|l| l.sub) {
            cx.send(r, Msg::Unsub { id: 0, sub_id }, Asked::Unsub);
        }
    });
}

impl Reads {
    /// Waits for what a request's answer sends: on a test network by delivering what it queued,
    /// else blocking.
    fn wait_for<T>(&self, rx: Receiver<Result<T>>) -> Result<T> {
        if let crate::net::Wire::Manual { net, .. } = &self.inner.net {
            net.deliver();
            return rx.try_recv().unwrap_or_else(|_| Err(Error::Network("no answer".into())));
        }
        crate::net::blocking(|| rx.recv()).unwrap_or_else(|_| Err(Error::Network("connection closed".into())))
    }

    /// API call `method` at the node: `args` and its result in their `Form`s.
    pub(crate) fn forward<A: Form, R: Form>(&self, method: u64, args: A) -> Result<R> {
        if let Some(r) = &self.reading {
            return R::from_wire(self.ask(r, method, args.to_wire())?);
        }
        let args = list(args.to_wire(), "arguments")?;
        let (tx, rx) = channel();
        on_node(self, |cx, r| {
            cx.usable(r)?;
            cx.request(r, Msg::Call { id: 0, max_reply: super::VALUE_REPLY, method, args }, Asked::Call(tx)).map(drop)
        })?;
        R::from_wire(self.wait_for(rx)?)
    }

    /// Row `method` read for a watch's reading: as its node told it, or asked for, and told of from then on.
    fn ask(&self, r: &Reading, method: u64, args: Value) -> Result<Value> {
        // (it ended)
        r.seen(self)?;
        let w = r.watch().ok_or(Error::Closed)?;
        let name = (method, osis_base::cbor::encode(&args));
        let key = {
            let mut far = lock(&w.far);
            if let Some(k) = far.keys.get(&name).copied()
                && let Some(a) = r.far.answers.get(&k).cloned().or_else(|| lock(&r.far.asked).get(&k).cloned())
            {
                lock(&r.far.used).insert(k);
                return a;
            }
            far.next += 1;
            let k = far.next;
            far.keys.insert(name, k);
            k
        };
        lock(&r.far.used).insert(key);
        let (tx, rx) = channel();
        let sent = on_node(self, |cx, n| {
            n.listens.entry(w.id).or_insert_with(|| Listens { filter: (super::filter::WATCH,).to_wire(), sub: None });
            cx.usable(n)?;
            if n.listens.get(&w.id).is_some_and(|l| l.sub.is_none()) {
                cx.subscribe(n, w.id)?;
            }
            let sub = n.listens.get(&w.id).and_then(|l| l.sub).unwrap_or_default();
            let args = vec![Value::uint(sub.into()), Value::uint(key), Value::uint(method), args];
            cx.request(n, Msg::Call { id: 0, max_reply: super::VALUE_REPLY, method: method::WATCH_READ, args }, Asked::Read(w.id, key, tx)).map(drop)
        });
        let a = sent.and_then(|()| self.wait_for(rx));
        let mut far = lock(&w.far);
        if !far.answers.contains_key(&key) {
            // not answered: asked anew by the next reading
            far.keys.retain(|_, k| *k != key);
        }
        // what was read before it reads otherwise by now
        if a.is_ok() && far.version != r.far.version {
            r.again.store(true, std::sync::atomic::Ordering::Release);
        }
        lock(&r.far.asked).insert(key, a.clone());
        a
    }

    /// Write row `method` at the node under the next nonce (`args` after it), as
    /// `forward`: a write.
    pub(crate) fn remote_write<A: Form, R: Form>(&self, method: u64, args: A) -> Result<R> {
        let args = list(args.to_wire(), "arguments")?;
        let (tx, rx) = channel();
        on_node(self, |cx, r| {
            cx.usable(r)?;
            r.nonce += 1;
            let n = r.nonce;
            let mut a = vec![Value::uint(n)];
            a.extend(args.iter().cloned());
            r.writes.insert(n, Pending { method, args, tx });
            cx.request(r, Msg::Call { id: 0, max_reply: super::VALUE_REPLY, method, args: a }, Asked::Write(n)).map(drop).inspect_err(|_| {
                r.writes.remove(&n);
            })
        })?;
        R::from_wire(self.wait_for(rx)?)
    }

    /// Connects to the node at `addr` (`secret`: as a client's actor; none: a main session), and
    /// waits until it is up or refused.
    pub(crate) async fn log_in(&self, addr: Address, secret: Option<crate::Secret>) -> Result<Thin> {
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        let mut session = [0u8; 16];
        osis_crypto::Rng::fill_bytes(&mut osis_crypto::OsRng, &mut session);
        let mut r = Remote::new(addr, secret, session);
        r.ready.push(tx);
        self.locked(|l| l.remote = Some(r));
        with(self, |cx, r| cx.dial(r));
        let none = || Error::Network("no answer".into());
        match &self.inner.net {
            crate::net::Wire::Manual { net, .. } => {
                net.deliver();
                rx.try_recv().unwrap_or_else(|_| Err(none()))
            }
            // a oneshot receiver is a future any executor polls
            _ => rx.await.unwrap_or_else(|_| Err(none())),
        }?;
        with(self, |_, r| r.who).flatten().ok_or_else(none)
    }
}

/// A row that waits at a node (`Reads::remote_wait`): resolves with its one outcome; dropped
/// before that, it ends the wait at the node (an Unsub).
pub(crate) struct RemoteWait<R> {
    db: crate::handle::WeakOsis,
    local: u64,
    rx: tokio::sync::oneshot::Receiver<Result<Value>>,
    done: bool,
    _r: std::marker::PhantomData<fn() -> R>,
}

impl<R: Form> std::future::Future for RemoteWait<R> {
    type Output = Result<R>;
    fn poll(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Result<R>> {
        // on a test network nothing moves unless delivered
        if let Some(db) = self.db.hold()
            && let crate::net::Wire::Manual { net, .. } = &db.inner.net
        {
            net.deliver();
        }
        let got = match std::pin::Pin::new(&mut self.rx).poll(cx) {
            std::task::Poll::Pending => return std::task::Poll::Pending,
            std::task::Poll::Ready(Ok(r)) => r.and_then(R::from_wire),
            std::task::Poll::Ready(Err(_)) => Err(Error::Network("connection closed".into())),
        };
        self.done = true;
        std::task::Poll::Ready(got)
    }
}

impl<R> Drop for RemoteWait<R> {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        let Some(db) = self.db.hold() else { return };
        let local = self.local;
        let _ = on_node(&db, |cx, r| {
            if let Some(Waiter { sub: sub_id, .. }) = r.waits.remove(&local) {
                cx.send(r, Msg::Unsub { id: 0, sub_id }, Asked::Unsub);
            }
            Ok(())
        });
    }
}

impl Reads {
    /// Row `method` that waits, at the node (a Sub `[filter::WAIT, method, args]`): its
    /// outcome once the node has it. A connection lost first is `Network`; what was done at the
    /// node stays done, and nothing is sent again.
    pub(crate) fn remote_wait<A: Form, R: Form>(&self, method: u64, args: A) -> Result<RemoteWait<R>> {
        let filter = (super::filter::WAIT, method, args.to_wire()).to_wire();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let local = on_node(self, |cx, r| {
            cx.usable(r)?;
            r.waited += 1;
            let local = r.waited;
            // its id known as sent: the Notify is matched to it whatever comes first
            let sub = cx.request(r, Msg::Sub { id: 0, max_reply: super::SMALL_REPLY, filter }, Asked::Wait(local))?;
            r.waits.insert(local, Waiter { sub, tx });
            Ok(local)
        })?;
        Ok(RemoteWait { db: crate::handle::WeakOsis(std::sync::Arc::downgrade(&self.inner)), local, rx, done: false, _r: std::marker::PhantomData })
    }
}

impl Osis {
    /// `on_fire` at the node.
    pub(crate) fn hear_far(&self, t: Tid, ak: Ak, mut f: impl FnMut(Result<Commit>) + Send + 'static) -> Hearing {
        let d = &self.inner.dispatch;
        let h = d.hear(0, None, self.acting, Box::new(move |db, x| match x {
            Heard::Far(Pushed::Delivery(v)) => f(outcome_from(v).and_then(Commit::from_wire).map(|c| c.reporting(db))),
            Heard::Far(Pushed::Failed(e)) => f(Err(e)),
            Heard::Commit { .. } => {}
        }));
        let local = h.id();
        with(self, |cx, r| {
            r.listens.insert(local, Listens { filter: (super::filter::FIRES, t, ak).to_wire(), sub: None });
            if let Err(e) = cx.usable(r).and_then(|()| cx.subscribe(r, local)) {
                cx.missed(local, e);
            }
        });
        h
    }
}
