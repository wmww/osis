//! Watching (notes/api.md Watching): one dispatcher per node runs every callback, in
//! commit order, after the commit is durable, never under a lock. Its driver is a thread osis
//! starts (`Dispatcher::Thread`) or whichever thread calls `Osis::settle` (`Dispatcher::Pump`,
//! woken by the app's callback); both run the same `Pump::step`. Engine events are drained into
//! the dispatcher's queue under the engine lock, each with a sequence number; a subscription
//! ignores messages queued before it registered, so a watch taken atomically with the current
//! value misses nothing and sees nothing twice. A call reads the aspect's latest state
//! (coalescing: later queued events for that aspect are folded in, and the call carries the
//! origin of the newest of them); a value equal to the last one delivered is skipped, an error
//! never is. A panicking callback becomes a `callback` notification; the dispatcher lives on.

use crate::error::{Error, Result};
use crate::handle::{Inner, Osis};
use crate::read::Stamp;
use osis_base::memo::Effects;
use osis_base::{ActorId, Ak, Tid, Value};
use crate::commit_id::CommitId;
use osis_engine::{Cause, Event, Origin as EventOrigin};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread::ThreadId;

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Why a watched value changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The first call of `on_change`, with the value at registration.
    Initial,
    /// A commit made on this node.
    Local(Stamp),
    /// A commit received from another node.
    Remote(Stamp),
    /// No new commit: something else changed what the aspect reads.
    Derived(DerivedFrom),
}

/// What changed a read when no new commit did (`Origin::Derived`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DerivedFrom {
    /// A write was found valid or invalid after all, as its author's roles became known.
    ValidityChanged,
    /// A write expired.
    Expired,
    /// A write was purged.
    Purged,
    /// More of an earlier commit arrived: another part of it, or a large value a read had missed.
    Arrived,
    /// This node lost read access.
    LostAccess,
    /// The node closure released the thing and this node forgot its copy.
    Released,
}

#[doc(hidden)]
impl From<Cause> for DerivedFrom {
    fn from(c: Cause) -> DerivedFrom {
        match c {
            Cause::Validity => DerivedFrom::ValidityChanged,
            Cause::Expiry => DerivedFrom::Expired,
            Cause::Purge => DerivedFrom::Purged,
            Cause::LateDelta | Cause::Fetched => DerivedFrom::Arrived,
            Cause::LostAccess => DerivedFrom::LostAccess,
            Cause::Released => DerivedFrom::Released,
        }
    }
}

/// One change of a value: an aspect's, or the one at the path a listener was registered at.
#[derive(Clone, Debug, PartialEq)]
pub struct Change<T> {
    /// The thing.
    pub tid: Tid,
    /// The aspect.
    pub ak: Ak,
    /// The value now, at the listener's path if it has one (`None`: absent, or not matching the
    /// type: a `mismatch` notification), or why it cannot be read (`TooLarge`, `Storage`).
    pub value: Result<Option<T>>,
    /// Why it changed.
    pub origin: Origin,
}

/// The aspect that holds a thing's grants.
const ROLES: &str = "roles.0";

/// What a subscription listens to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Filter {
    /// A value inside an aspect (`on_change` at an aspect or a path), read as its `get` reads it.
    Aspect(Tid, Ak, ReadAt),
    Thing(Tid),
    /// Per commit: the commits listed at an address (`on_write`, `on_fire`).
    Commits(crate::commits::Address),
    /// How sync stands (`on_status_change`): `Delivery::Due` after each sync step.
    Status,
    /// A text session's `on_merge`: called by the session, no message reaches it.
    Text,
    /// A watch at another node (`port::client`): its deliveries come addressed to it
    /// (`Msg::Deliver`).
    Remote,
    /// A thing's backlinks, on one aspect where given (`on_backlinks_change`): `Delivery::Due` as a row naming it moves.
    Backlinks(Tid, Option<Ak>),
}

/// Where a subscription is found by an event: one slot per way an event names what it changed.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Slot {
    Aspect(Tid, Ak),
    Thing(Tid),
    Grants(Tid),
    Commits(Tid, Ak),
    CommitsThing(Tid),
    Status,
    Backlinks(Tid, Option<Ak>),
}

impl Filter {
    /// The slots it is found at.
    fn slots(&self) -> Vec<Slot> {
        match self {
            Filter::Aspect(t, ak, _) if ak.as_str() == ROLES => vec![Slot::Aspect(*t, ak.clone()), Slot::Grants(*t)],
            Filter::Aspect(t, ak, _) => vec![Slot::Aspect(*t, ak.clone())],
            Filter::Thing(t) => vec![Slot::Thing(*t)],
            Filter::Commits(crate::commits::Address::Fired(t, ak) | crate::commits::Address::Versions(t, ak, _)) => vec![Slot::Commits(*t, ak.clone())],
            Filter::Commits(crate::commits::Address::Writes(s)) => match s {
                crate::commits::Scope::Thing(t) => vec![Slot::CommitsThing(*t)],
                crate::commits::Scope::Aspects(v) => v.iter().map(|(t, ak)| Slot::Commits(*t, ak.clone())).collect(),
            },
            Filter::Status => vec![Slot::Status],
            Filter::Text | Filter::Remote => Vec::new(),
            Filter::Backlinks(t, on) => vec![Slot::Backlinks(*t, on.clone())],
        }
    }

    /// The thing whose grants it listens to: they show only to a reader of it (`Reader::shows_grants`), so a role change
    /// anywhere may show or hide them.
    fn grants(&self) -> Option<Tid> {
        match self {
            Filter::Aspect(t, ak, _) if ak.as_str() == ROLES => Some(*t),
            _ => None,
        }
    }

    /// The things a commit listener is on, for the engine (`Engine::listen_commits`).
    fn commit_things(&self) -> Vec<Tid> {
        match self {
            Filter::Commits(a) => a.things(),
            _ => Vec::new(),
        }
    }
}

/// A value listener's memory of a value: not the value itself, whose bytes the shell need not
/// hold. `None`: an error, which is never equal.
pub(crate) type Digest = [u8; 32];

/// The digest of a read: a BLAKE3 hash of its canonical encoding.
pub(crate) fn digest(v: &Result<Option<Value>>) -> Option<Digest> {
    match v {
        Err(_) => None,
        Ok(None) => Some([0; 32]),
        Ok(Some(v)) => Some(*blake3::hash(&osis_base::cbor::encode(v)).as_bytes()),
    }
}

/// Tells `f` `now` unless it is the value `last` told: an error always, and the value after it
/// again (as a value watch's digest does).
pub(crate) fn tell_new<T: PartialEq + Clone>(last: &mut Option<T>, now: Result<T>, f: impl FnOnce(Result<T>)) {
    match now {
        Ok(v) if last.as_ref() == Some(&v) => {}
        Ok(v) => {
            *last = Some(v.clone());
            f(Ok(v));
        }
        Err(e) => {
            *last = None;
            f(Err(e));
        }
    }
}

/// How a value watch reads its value: what its `get` reads, the same address.
#[derive(Clone)]
pub(crate) struct ReadAt(pub Arc<ReadFn>);

type ReadFn = dyn Fn(&mut crate::read::Reader<'_>) -> Result<Option<Value>> + Send + Sync;

impl ReadAt {
    pub fn new(f: impl Fn(&mut crate::read::Reader<'_>) -> Result<Option<Value>> + Send + Sync + 'static) -> ReadAt {
        ReadAt(Arc::new(f))
    }
}

impl PartialEq for ReadAt {
    fn eq(&self, o: &ReadAt) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

impl Eq for ReadAt {}

impl std::fmt::Debug for ReadAt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReadAt")
    }
}

/// What a callback is called with.
#[derive(Clone, Debug)]
pub(crate) enum Delivery {
    Initial,
    /// `value` is the aspect read when the call was prepared; `origin` the last event whose
    /// effect it shows.
    Aspect { tid: Tid, ak: Ak, origin: Origin, value: Result<Option<Value>> },
    /// This commit may read otherwise at the filter's address; `fired`: an ephemeral signal's
    /// commit, which nobody holds, as it arrived.
    /// `tids`: the things of its parts at the address.
    Commit { id: CommitId, tids: Vec<Tid>, fired: Option<osis_engine::engine::listing::CommitRow> },
    /// A text session's merged text.
    Text { text: String, edits: Vec<crate::text::Splice> },
    /// What it listens to may read otherwise.
    Due,
    /// What a subscription at another node pushed (`port::client`).
    Remote(crate::port::client::Pushed),
}

pub(crate) enum Msg {
    Event(Event),
    /// A commit applied, durable or ephemeral, and who wrote it as its author (`Stamp::behind`).
    Written(Event, Vec<ActorId>),
    /// Sync stepped: status may read otherwise.
    Status,
    /// This followed read may answer otherwise (`track::reread`).
    Reread(u64),
    Initial(u64),
    /// A delivery for one subscription (a watch at another node).
    Deliver(u64, Delivery),
    Barrier(Sender<()>),
}

pub(crate) type Callback = Box<dyn FnMut(&Osis, Delivery) + Send>;
/// A listener called with what it listens for.
pub(crate) type CallbackOf<T> = Box<dyn FnMut(&Osis, T) + Send>;

pub(crate) struct Sub {
    id: u64,
    /// The first sequence number it hears.
    since: u64,
    filter: Filter,
    /// The subscribing handle's acting actor: its callback gets a handle reading as it.
    acting: Option<ActorId>,
    removed: AtomicBool,
    cb: Mutex<Callback>,
}

#[derive(Default)]
struct Registry {
    next: u64,
    subs: BTreeMap<u64, Arc<Sub>>,
    /// Who is found where: an event looks up the slots it names, O(log S + matched).
    index: BTreeMap<Slot, BTreeSet<u64>>,
    /// Commit listeners per thing, for the engine.
    commits_on: BTreeMap<Tid, usize>,
}

impl Registry {
    fn insert(&mut self, s: Arc<Sub>) {
        for slot in s.filter.slots() {
            self.index.entry(slot).or_default().insert(s.id);
        }
        for t in s.filter.commit_things() {
            *self.commits_on.entry(t).or_default() += 1;
        }
        self.subs.insert(s.id, s);
    }

    fn remove(&mut self, id: u64) -> Option<Arc<Sub>> {
        let s = self.subs.remove(&id)?;
        for slot in s.filter.slots() {
            if let Some(ids) = self.index.get_mut(&slot) {
                ids.remove(&id);
                if ids.is_empty() {
                    self.index.remove(&slot);
                }
            }
        }
        for t in s.filter.commit_things() {
            if let Some(n) = self.commits_on.get_mut(&t) {
                *n -= 1;
                if *n == 0 {
                    self.commits_on.remove(&t);
                }
            }
        }
        Some(s)
    }

    /// The subscriptions found at `slot`.
    fn each(&self, slot: &Slot, mut hit: impl FnMut(u64)) {
        for id in self.index.get(slot).into_iter().flatten() {
            drop(osis_base::costs::span("watch: considered"));
            hit(*id);
        }
    }

    fn sub(&self, id: u64, seq: u64) -> Option<Arc<Sub>> {
        self.subs.get(&id).filter(|s| s.since <= seq).cloned()
    }

}

/// Where watch callbacks run (`AppConfig::dispatch`).
#[derive(Clone, Default)]
pub enum Dispatcher {
    /// On a dispatcher thread the node starts (the default).
    #[default]
    Thread,
    /// On the thread that calls `Osis::settle` (an app's UI thread), which then runs every
    /// callback due. `wake` is called once when callbacks become due after the last `settle`
    /// began, on whatever thread queued them, after the node lock is released: it should
    /// only arrange for a `settle` soon (post an event to the UI loop).
    Pump(Arc<dyn Fn() + Send + Sync>),
}

impl std::fmt::Debug for Dispatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Dispatcher::Thread => "Thread",
            Dispatcher::Pump(_) => "Pump",
        })
    }
}

/// What the watch layer follows as `Effects` values, so that a change no event tells (an actor
/// expiring: a role or grants read follows the memo clock up to the next such time,
/// `Engine::clock_next`) is told (`Dispatch::moved`): each watched thing's grants
/// (`Filter::grants`, one key per thing and reader watching it, as that reader reads them) and each tracked read (`track`).
struct Follows {
    fx: Effects<Followed, Digest>,
    next: u64,
    reads: HashMap<u64, Arc<crate::track::Read>>,
    /// The reads named to the dispatcher and not made again yet.
    asked: BTreeSet<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Followed {
    /// A thing's grants, as its acting actor reads them (`None`: the node).
    Grants(Tid, Option<ActorId>),
    Read(u64),
}

impl Default for Follows {
    fn default() -> Follows {
        Follows { fx: Effects::new("watch: follows"), next: 0, reads: HashMap::new(), asked: BTreeSet::new() }
    }
}

/// State shared by the node, the dispatcher and subscriptions. Locks are taken in the order
/// engine, `follows`, `registry`.
#[derive(Default)]
pub(crate) struct Shared {
    follows: Mutex<Follows>,
    registry: Mutex<Registry>,
    /// The thread holding the engine lock, if any (a subscription dropped there must not wait
    /// for an in-flight call: that call may be waiting for the engine lock).
    pub locked_by: Mutex<Option<ThreadId>>,
    /// The thread running callbacks: the dispatcher thread, or the one inside a pumping
    /// `settle`.
    thread: Mutex<Option<ThreadId>>,
}

impl Shared {
    pub(crate) fn on_dispatcher(&self) -> bool {
        *lock(&self.thread) == Some(std::thread::current().id())
    }
}

/// The dispatcher's sending side, kept by the node, with the queue until a thread takes it
/// (`Dispatcher::Thread`) or for `settle` to pump (`Dispatcher::Pump`).
pub(crate) struct Dispatch {
    tx: Sender<(u64, Msg)>,
    pub shared: Arc<Shared>,
    pump: Mutex<Option<Pump>>,
    /// `Dispatcher::Pump`'s wake, whether it was owed since the last pump began, and whether
    /// it is owed but not yet called (`send` runs under the engine lock; `wake` after it).
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
    due: AtomicBool,
    owed: AtomicBool,
}

type Queue = Receiver<(u64, Msg)>;

impl Dispatch {
    pub fn new(mode: &Dispatcher) -> Dispatch {
        let (tx, rx) = channel();
        let wake = match mode {
            Dispatcher::Thread => None,
            Dispatcher::Pump(w) => Some(w.clone()),
        };
        Dispatch { tx, shared: Arc::default(), pump: Mutex::new(Some(Pump::new(rx))), wake, due: AtomicBool::new(false), owed: AtomicBool::new(false) }
    }

    /// A new dispatch of this one's kind, with no subscription (a world copy's node:
    /// `internals::test_copy_node`).
    pub fn fresh(&self) -> Dispatch {
        Dispatch::new(&match &self.wake {
            None => Dispatcher::Thread,
            Some(w) => Dispatcher::Pump(w.clone()),
        })
    }

    /// With `Dispatcher::Thread`, starts the dispatcher thread; it runs until the node
    /// closes.
    pub fn start(&self, db: Weak<Inner>) -> Result<()> {
        if self.wake.is_some() {
            return Ok(());
        }
        let Some(mut p) = lock(&self.pump).take() else { return Ok(()) };
        let sh = self.shared.clone();
        // the thread records itself before its first message, so no call runs unrecognized
        let (ready, started) = channel();
        std::thread::Builder::new()
            .name("osis-dispatch".into())
            .spawn(move || {
                *lock(&sh.thread) = Some(std::thread::current().id());
                let _ = ready.send(());
                while p.step(&sh, &db, true) {}
            })
            .map_err(|e| Error::Storage(e.to_string()))?;
        let _ = started.recv();
        Ok(())
    }

    /// Queues a message with sequence number `seq` (taken under the engine lock; the lock's
    /// one holding it calls `wake` once it released the lock).
    pub fn send(&self, seq: u64, m: Msg) {
        let _ = self.tx.send((seq, m));
        if self.wake.is_some() && !self.due.swap(true, Ordering::AcqRel) {
            self.owed.store(true, Ordering::Release);
        }
    }

    /// Calls `Dispatcher::Pump`'s wake if a `send` owes it; called with the engine lock released.
    pub fn wake(&self) {
        if let Some(w) = &self.wake
            && self.owed.swap(false, Ordering::AcqRel)
        {
            w();
        }
    }

    /// Whether a commit listener is on a thing, asked by the engine (`Engine::listen_commits`).
    pub fn commit_listened(&self) -> Arc<dyn Fn(&Tid) -> bool + Send + Sync> {
        let sh = Arc::downgrade(&self.shared);
        Arc::new(move |t| sh.upgrade().is_some_and(|sh| lock(&sh.registry).commits_on.contains_key(t)))
    }

    /// Live registrations (`Internals::watches`).
    pub fn registrations(&self) -> usize {
        lock(&self.shared.follows).reads.len() + lock(&self.shared.registry).subs.len()
    }

    /// Registers a callback for messages from sequence `since` on.
    /// `acting` is the subscribing handle's acting actor: the callback reads as it (`call`).
    pub fn register(&self, since: u64, filter: Filter, acting: Option<ActorId>, cb: Callback) -> Subscription {
        let mut follows = lock(&self.shared.follows);
        let mut r = lock(&self.shared.registry);
        r.next += 1;
        let id = r.next;
        if let Some(t) = filter.grants() {
            follows.fx.want(Followed::Grants(t, acting));
        }
        r.insert(Arc::new(Sub { id, since, filter, acting, removed: AtomicBool::new(false), cb: Mutex::new(cb) }));
        Subscription { shared: Arc::downgrade(&self.shared), id: Some(id) }
    }

    /// Follows the read `make` gives its name (`put` takes its first answer).
    pub fn follow(&self, make: impl FnOnce(u64) -> crate::track::Read) -> Arc<crate::track::Read> {
        let mut f = lock(&self.shared.follows);
        f.next += 1;
        let r = Arc::new(make(f.next));
        f.fx.want(Followed::Read(r.id));
        f.reads.insert(r.id, r.clone());
        r
    }

    /// Takes the answer of followed read `id`, made on a view of stamp `at` (`Effects::put`), and when the earliest end
    /// any followed answer turns on comes.
    pub fn put(&self, id: u64, now: Digest, read: osis_base::memo::Recorded, at: u64) -> (bool, Option<osis_base::Time>) {
        let fx = &mut lock(&self.shared.follows).fx;
        (fx.put(&Followed::Read(id), now, read, at), fx.next().map(osis_base::Time))
    }

    /// Follows read `id` no more.
    pub fn forget(&self, id: u64) {
        let mut f = lock(&self.shared.follows);
        f.fx.unwant(&Followed::Read(id));
        f.asked.remove(&id);
        drop(f.reads.remove(&id));
    }

    /// At the end of a hold of the engine lock: the watched grants that read otherwise, a change told by no event too (an
    /// actor expiring), and the tracked reads to make again, as something they read moved. Work in proportion to what moved
    /// what they read.
    pub fn moved(&self, e: &osis_engine::Engine) -> (Vec<Tid>, Vec<u64>) {
        let mut guard = lock(&self.shared.follows);
        let f = &mut *guard;
        let (mut things, mut ids) = (Vec::new(), Vec::new());
        for k in f.fx.due() {
            match &k {
                Followed::Grants(t, acting) => {
                    let moved = f.fx.settle(&k, || crate::track::digest(&e.view().ok().and_then(|v| crate::read::grants_shown(&v, *acting, *t))));
                    if let Some((Some(_), _)) = moved {
                        things.push(*t);
                    }
                }
                Followed::Read(id) => ids.extend(f.asked.insert(*id).then_some(*id)),
            }
        }
        (things, ids)
    }

    /// Whether subscription `id` is still registered.
    pub fn registered(&self, id: u64) -> bool {
        lock(&self.shared.registry).subs.contains_key(&id)
    }

    /// Whether a status listener is registered (sync steps tell it, `Msg::Status`).
    pub fn status_listened(&self) -> bool {
        lock(&self.shared.registry).index.contains_key(&Slot::Status)
    }

    /// Calls subscription `id` on this thread, which must be running callbacks.
    pub fn call_now(&self, inner: &Arc<Inner>, id: u64, d: Delivery) {
        let s = lock(&self.shared.registry).subs.get(&id).cloned();
        if let Some(s) = s {
            call(&Osis::internal(inner.clone(), s.acting), &s, d);
        }
    }

    /// Returns once every message queued so far has been dispatched: waits for the thread,
    /// or pumps on this one (after another thread's pump in progress). At once on the
    /// dispatcher.
    pub fn settle(&self, db: Weak<Inner>) {
        if self.shared.on_dispatcher() {
            return;
        }
        if self.wake.is_none() {
            let (tx, rx) = channel();
            if self.tx.send((0, Msg::Barrier(tx))).is_ok() {
                let _ = rx.recv();
            }
            return;
        }
        let mut q = lock(&self.pump);
        let Some(p) = q.as_mut() else { return };
        // a guard: a panic past `call`'s catch leaves no thread marked as the dispatcher
        struct Pumping<'a>(&'a Shared);
        impl Drop for Pumping<'_> {
            fn drop(&mut self) {
                *lock(&self.0.thread) = None;
            }
        }
        *lock(&self.shared.thread) = Some(std::thread::current().id());
        let _g = Pumping(&self.shared);
        // reset before draining: a message queued after the drain's last look wakes again
        self.due.swap(false, Ordering::AcqRel);
        while p.step(&self.shared, &db, false) {}
    }
}

/// The aspects an event changed, with the origin of its changes.
fn aspect_event(m: &Msg) -> Option<(&[(Tid, Ak)], Origin)> {
    match m {
        // a commit changing a read here opened a section of it: the path it states there is known
        Msg::Written(Event::Applied { id, origin, author, ts, received, changed, .. } | Event::Ephemeral { id, origin, author, ts, received, changed, .. }, behind) => {
            let s = Stamp::new(CommitId(*id), *author, behind.clone(), *ts, *received);
            Some((changed, if *origin == EventOrigin::Local { Origin::Local(s) } else { Origin::Remote(s) }))
        }
        Msg::Event(Event::Changed { cause, changed }) => Some((changed, Origin::Derived((*cause).into()))),
        _ => None,
    }
}

/// A call before its value is read.
enum Pre {
    Aspect { tid: Tid, ak: Ak, origin: Origin },
    Ready(Delivery),
}

/// The grants of `t` may read otherwise.
fn grants_of(t: Tid) -> Pre {
    Pre::Aspect { tid: t, ak: osis_schema::core_types::ROLES.name(), origin: Origin::Derived(DerivedFrom::ValidityChanged) }
}

/// Which subscriptions a message reaches: the slots it names looked up in the registry, in
/// subscription order, O(log S + matched).
fn targets(sh: &Shared, seq: u64, m: &Msg) -> Vec<(Arc<Sub>, Pre)> {
    if let Msg::Initial(id) = m {
        return lock(&sh.registry).subs.get(id).map(|s| (s.clone(), Pre::Ready(Delivery::Initial))).into_iter().collect();
    }
    if let Msg::Deliver(id, d) = m {
        return lock(&sh.registry).sub(*id, seq).map(|s| (s, Pre::Ready(d.clone()))).into_iter().collect();
    }
    let r = lock(&sh.registry);
    let due = |slots: &[Slot], d: Delivery| {
        let mut ids = BTreeSet::new();
        for slot in slots {
            r.each(slot, |id| {
                ids.insert(id);
            });
        }
        ids.into_iter().filter_map(|id| r.sub(id, seq)).map(|s| (s, Pre::Ready(d.clone()))).collect()
    };
    if let Some((changed, origin)) = aspect_event(m) {
        // a role change told by no `Event::Grants` (an expiry, a purge, lost access): its grants too
        let derived = matches!(m, Msg::Event(Event::Changed { .. }));
        let mut grants = BTreeSet::new();
        let mut hits: BTreeSet<(u64, usize)> = BTreeSet::new();
        for (i, (t, ak)) in changed.iter().enumerate() {
            r.each(&Slot::Aspect(*t, ak.clone()), |id| {
                hits.insert((id, i));
            });
            r.each(&Slot::Thing(*t), |id| {
                hits.insert((id, i));
            });
            if derived && osis_schema::core_types::is_role_aspect(ak.as_str()) {
                r.each(&Slot::Grants(*t), |id| {
                    grants.insert((*t, id));
                });
            }
        }
        let told = grants.into_iter().filter_map(|(t, id)| Some((r.sub(id, seq)?, grants_of(t))));
        return hits
            .into_iter()
            .filter_map(|(id, i)| {
                let (t, ak) = changed.get(i)?;
                Some((r.sub(id, seq)?, Pre::Aspect { tid: *t, ak: ak.clone(), origin: origin.clone() }))
            })
            .chain(told)
            .collect();
    }
    if let Msg::Event(Event::Commits(changes)) = m {
        let mut out = Vec::new();
        let mut hits: BTreeMap<u64, Vec<&osis_engine::CommitChange>> = BTreeMap::new();
        for c in changes.iter() {
            let mut look = |slot: &Slot| {
                r.each(slot, |id| {
                    hits.entry(id).or_default().push(c);
                });
            };
            look(&Slot::Commits(c.tid, c.ak.clone()));
            look(&Slot::CommitsThing(c.tid));
        }
        for (id, cs) in hits {
            let Some(s) = r.sub(id, seq) else { continue };
            let Filter::Commits(a) = &s.filter else { continue };
            // one call per commit, however many of its parts are at the address
            let mut told: BTreeMap<CommitId, (Vec<Tid>, Option<osis_engine::engine::listing::CommitRow>)> = BTreeMap::new();
            for c in cs {
                if a.holds(c.tid, &c.ak) {
                    let x = told.entry(CommitId(c.id)).or_default();
                    if !x.0.contains(&c.tid) {
                        x.0.push(c.tid);
                    }
                    if x.1.is_none() {
                        x.1 = c.fired.clone();
                    }
                }
            }
            out.extend(told.into_iter().map(|(id, (tids, fired))| (s.clone(), Pre::Ready(Delivery::Commit { id, tids, fired }))));
        }
        return out;
    }
    match m {
        Msg::Event(Event::Grants { thing } | Event::Created { thing }) => {
            let mut ids = Vec::new();
            r.each(&Slot::Grants(*thing), |id| ids.push(id));
            ids.into_iter().filter_map(|id| Some((r.sub(id, seq)?, grants_of(*thing)))).collect()
        }
        // a row names its target on one aspect: the watches of every aspect and of that one
        Msg::Event(Event::References(rows)) => due(&rows.iter().flat_map(|(t, ak)| [Slot::Backlinks(*t, None), Slot::Backlinks(*t, Some(ak.clone()))]).collect::<Vec<_>>(), Delivery::Due),
        Msg::Status => due(&[Slot::Status], Delivery::Due),
        _ => Vec::new(),
    }
}

/// The dispatcher's state: the queue, the messages taken from it early (a coalesced read shows
/// their effect), and what coalesced calls already showed.
pub(crate) struct Pump {
    rx: Queue,
    buf: VecDeque<(u64, Msg)>,
    // (subscription, tid, ak) -> last sequence number a coalesced call already showed
    covered: HashMap<(u64, Tid, Ak), u64>,
}

impl Pump {
    fn new(rx: Queue) -> Pump {
        Pump { rx, buf: VecDeque::new(), covered: HashMap::new() }
    }

    /// Dispatches the next message, waiting for one if `wait`; `false` when there was none
    /// (or the node closed).
    fn step(&mut self, sh: &Shared, db: &Weak<Inner>, wait: bool) -> bool {
        let next = match self.buf.pop_front() {
            Some(x) => Some(x),
            None if wait => self.rx.recv().ok(),
            None => self.rx.try_recv().ok(),
        };
        let Some((seq, m)) = next else { return false };
        if let Msg::Barrier(done) = m {
            let _ = done.send(());
            return true;
        }
        let Some(inner) = db.upgrade() else { return true };
        if let Msg::Reread(id) = m {
            let r = {
                let mut f = lock(&sh.follows);
                f.asked.remove(&id);
                f.reads.get(&id).cloned()
            };
            if let Some(r) = r {
                crate::track::reread(&inner, &r);
            }
            return true;
        }
        self.covered.retain(|_, c| *c >= seq);
        for (s, pre) in targets(sh, seq, &m) {
            // a callback reads as its subscriber, its value read included
            let db = Osis::internal(inner.clone(), s.acting);
            let d = match pre {
                Pre::Ready(d) => d,
                Pre::Aspect { tid, ak, mut origin } => {
                    let key = (s.id, tid, ak.clone());
                    if self.covered.contains_key(&key) {
                        continue;
                    }
                    // read under the engine lock, queueing every event whose effect it shows;
                    // the call carries the origin of the newest such event for this aspect
                    let (rx, buf) = (&self.rx, &mut self.buf);
                    let value = {
                        let _c = osis_base::costs::span("watch: value read");
                        match &s.filter {
                            Filter::Aspect(_, _, read) => db.read_with(|r| read.0(r), || buf.extend(rx.try_iter())),
                            _ => db.read_with(|r| r.value(tid, &ak), || buf.extend(rx.try_iter())),
                        }
                    };
                    let mut last = seq;
                    for (s2, m2) in &self.buf {
                        if let Some((changed, from)) = aspect_event(m2)
                            && changed.iter().any(|(t, a)| *t == tid && *a == ak)
                        {
                            origin = from;
                            last = *s2;
                        }
                    }
                    if last > seq {
                        self.covered.insert(key, last);
                    }
                    // a client is told who is behind an author as far as it may see
                    if let (Some(a), Origin::Local(st) | Origin::Remote(st)) = (s.acting, &mut origin) {
                        st.behind = db.shown().map(|v| crate::read::behind(&v, &st.id.0, Some(a))).unwrap_or_default();
                    }
                    Delivery::Aspect { tid, ak, origin, value }
                }
            };
            drop(osis_base::costs::span("watch: dispatched"));
            call(&db, &s, d);
        }
        true
    }
}

/// Runs one callback; a panic is caught and reported as a notification, and dispatch goes on. A
/// notification listener that panics on each is told again at each edit of the report: bounded
/// by the notifications' own coalescing.
fn call(db: &Osis, s: &Sub, d: Delivery) {
    if s.removed.load(Ordering::Acquire) {
        return;
    }
    let mut cb = lock(&s.cb);
    if s.removed.load(Ordering::Acquire) {
        return;
    }
    guarded(db, &format!("{:?}", s.filter), || cb(db, d));
}

/// Runs app code `f`, called for `what`: a panic is reported, and the thread lives on.
pub(crate) fn guarded(db: &Osis, what: &str, f: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err() {
        db.engine(|e| e.notify(osis_engine::Note::callback(format!("callback panicked ({what})"))));
    }
}

/// A registered callback; dropping this unsubscribes. Off the dispatcher thread, drop waits for a call
/// in flight, so no call starts or runs after it returns. Dropping it at once is a lint:
/// ```compile_fail
/// #![deny(unused_must_use)]
/// let db = osis::Osis::create(osis::Store::Memory(osis::MemStore::new()), osis::Config::default()).unwrap();
/// db.on_status_change(|_, _| {}).unwrap();
/// ```
// The exception: a thread holding the engine lock (inside `Internals::engine`) cannot wait, so a
// call may still be running then.
#[must_use = "dropping a Subscription unsubscribes at once"]
pub struct Subscription {
    shared: Weak<Shared>,
    id: Option<u64>,
}

impl Subscription {
    pub(crate) fn id(&self) -> Option<u64> {
        self.id
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let (Some(id), Some(sh)) = (self.id, self.shared.upgrade()) else { return };
        let mut follows = lock(&sh.follows);
        let mut r = lock(&sh.registry);
        let Some(s) = r.remove(id) else { return };
        if let Some(t) = s.filter.grants()
            && !r.index.get(&Slot::Grants(t)).is_some_and(|ids| ids.iter().any(|i| r.subs.get(i).is_some_and(|o| o.acting == s.acting)))
        {
            follows.fx.unwant(&Followed::Grants(t, s.acting));
        }
        drop((r, follows));
        s.removed.store(true, Ordering::Release);
        let me = std::thread::current().id();
        if !sh.on_dispatcher() && *lock(&sh.locked_by) != Some(me) {
            drop(lock(&s.cb));
        }
    }
}

impl std::fmt::Debug for Subscription {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Subscription({:?})", self.id)
    }
}
