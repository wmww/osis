//! Shared test helpers: deterministic nodes, waiting on channels (never on time).

use osis::internals::Internals as _;
use osis::internals::WriteDb as _;
use osis::internals::schema::core_types as ct;
use osis::{ActorId, Ak, Aspect, Codec, Osis, Reads, Result, Signal, Tid, Time, Value, Watch, Write};
use osis::internals::MemStore;
use osis::internals::{ManualClock};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Duration;

pub const T0: u64 = 1_700_000_000_000;

pub fn clock() -> Arc<ManualClock> {
    Arc::new(ManualClock::new(Time(T0)))
}

pub fn cfg(seed: u64, store: MemStore, clock: &Arc<ManualClock>) -> osis::internals::Opening {
    let mut c = osis::internals::Opening::new(osis::internals::Place::Memory(store), None);
    c.knobs.seed = Some(seed);
    c.knobs.clock = Some(clock.clone());
    // `OSIS_NODE_TRACE=all|<only>`: each node's trace on stderr, headed by its seed
    // (notes/sync-test-harness.md, Trace)
    if std::env::var_os("OSIS_NODE_TRACE").is_some()
        && let Some(v) = osis::internals::base::testenv::str_var("OSIS_NODE_TRACE")
    {
        let only = osis::internals::sync_trace::Only::parse(if v == "all" { "" } else { &v });
        c.knobs.trace = Some((only, std::sync::Arc::new(move |l: &str| eprintln!("s{seed} {l}"))));
    }
    c
}

/// A fresh node at `T0`.
pub fn db(seed: u64) -> Osis {
    osis::internals::create(cfg(seed, MemStore::new(), &clock())).unwrap()
}

pub fn ak(s: &str) -> Ak {
    Ak::new(s).unwrap()
}

/// The scope of one aspect.
pub fn one<K: osis::Key>(t: Tid, k: &K) -> osis::Scope {
    osis::Scope::Aspects(vec![(t, ak(k.ak()))])
}

/// The untyped key of value aspect `k`.
pub fn untyped(k: &str) -> osis::Aspect<Value> {
    of(&ak(k))
}

/// The same of an `Ak`.
pub fn of(k: &Ak) -> osis::Aspect<Value> {
    match osis::AnyKey::untyped(k) {
        osis::AnyKey::Aspect(k) => k,
        osis::AnyKey::Signal(k) => panic!("{k:?}"),
    }
}

/// The untyped key of signal `k`.
pub fn signal(k: &str) -> osis::Signal<Value> {
    osis::internals::untyped_signal(k)
}

/// The key of value aspect `k` by schema `src`, its revision left out.
pub fn typed(src: &str, k: &str) -> osis::Aspect<Value> {
    let s = osis::Schema::parse("t.osis", &format!("revision 1;\n{src}")).unwrap();
    match s.key(&ak(k)) {
        Some(osis::AnyKey::Aspect(k)) => k,
        k => panic!("{k:?}"),
    }
}

/// The key of signal `k` by schema `src`, its revision left out.
pub fn typed_signal(src: &str, k: &str) -> osis::Signal<Value> {
    let s = osis::Schema::parse("t.osis", &format!("revision 1;\n{src}")).unwrap();
    match s.key(&ak(k)) {
        Some(osis::AnyKey::Signal(k)) => k,
        k => panic!("{k:?}"),
    }
}

pub fn s(x: &str) -> osis::Value {
    osis::Value::Str(x.into())
}

/// A directory of this test's own under the system's temp directory, removed when dropped.
pub struct Dir(pub std::path::PathBuf);

impl Dir {
    pub fn new(name: &str) -> Dir {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u8(0);
        let d = std::env::temp_dir().join(format!("osis-{name}-{}-{:x}", std::process::id(), h.finish()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Kept a day after replaced: what an undo writing back a replaced value needs (spec/history.md
/// §14 Undo).
pub const DAY: osis::core::History = osis::core::History::AfterReplaced(std::time::Duration::from_secs(86_400));

/// A thing's setting keeping each of `entries`' history (spec/history.md §3 The setting).
pub fn setting(entries: &[(&str, osis::core::History)]) -> osis::core::RetentionSetting {
    let rules = entries.iter().map(|(a, h)| (ak(a), osis::core::RetentionEntry { history: Some(*h), ..Default::default() })).collect();
    osis::core::RetentionSetting { rules, ..Default::default() }
}

/// `db`, an admin of `t`, writes `t`'s setting keeping `aks` a day after replaced.
pub fn keep_day(db: &Osis, t: Tid, aks: &[&str]) {
    let x = setting(&aks.iter().map(|a| (*a, DAY)).collect::<Vec<_>>());
    db.commit_with(|w| w.at(t, osis::core::RETENTION).set(&x)).unwrap();
}

/// A thing minted and held (`create_held`) with a setting keeping each of `entries`' history.
pub fn thing_keeping(db: &Osis, entries: &[(&str, osis::core::History)]) -> Tid {
    let x = setting(entries);
    db.commit_with(|w| {
        let t = w.create_held()?;
        w.at(t, osis::core::RETENTION).set(&x)?;
        Ok(t)
    })
    .unwrap()
}

/// A setting keeping every aspect a day after replaced (its `default`).
pub fn day_default() -> osis::core::RetentionSetting {
    osis::core::RetentionSetting { default: Some(osis::core::RetentionEntry { history: Some(DAY), ..Default::default() }), ..Default::default() }
}

/// In `w`, by an admin of `t`, `t`'s setting keeping every aspect a day: an app creating a thing
/// whose edits it undoes.
pub fn keep_all(w: &mut Write, t: Tid) {
    w.at(t, osis::core::RETENTION).set(&day_default()).unwrap();
}

/// Commit `c` as it was written, where `db` shows it.
pub fn commit(db: &osis::Reads, c: osis::CommitId) -> Option<osis::Commit> {
    db.history(&osis::Scope::Commit(c), osis::Start::Oldest, 1).unwrap().items.pop()
}

/// Reverts `c`, in a write of its own.
pub fn revert(db: &Osis, c: osis::CommitId) -> Result<osis::CommitId> {
    let mut w = db.write();
    w.revert(c)?;
    Ok(w.commit()?.unwrap())
}

/// `c`'s part on `k` of `t`, untyped; panics when it has none listed.
pub fn part(c: &osis::Commit, t: Tid, k: &Ak) -> osis::Part<osis::Value> {
    let p = match osis::AnyKey::untyped(k) {
        osis::AnyKey::Aspect(k) => c.at(t, k),
        osis::AnyKey::Signal(k) => c.at(t, k),
    };
    p.unwrap_or_else(|| panic!("no part on {} in {c:?}", k.as_str()))
}

/// Shorthands for tests whose point is what a write does, not how it is spelled.
pub trait TestWrites {
    /// `write()`, `f`, `commit()`: for a commit whose outcome the test inspects as one `Result`.
    fn commit_with<R>(&self, f: impl FnOnce(&mut Write<'_>) -> Result<R>) -> Result<R>;
    /// A commit of one `at(t, key).set(v)`.
    fn commit_set<T: Codec>(&self, t: Tid, key: Aspect<T>, v: &T) -> Result<()>;
    /// A commit of one `at(t, key).fire(v)`.
    fn commit_fire<T: Codec>(&self, t: Tid, key: Signal<T>, v: &T) -> Result<()>;
    /// `retention^.0`'s `retain`, its other rules as they are.
    fn set_retain_copies_default(&self, t: Tid, retain: bool) -> Result<()>;
    /// The links to `t`.
    fn links_of(&self, t: Tid) -> Result<Vec<osis::Link>>;
}

impl TestWrites for Osis {
    fn commit_with<R>(&self, f: impl FnOnce(&mut Write<'_>) -> Result<R>) -> Result<R> {
        let mut w = self.write();
        let r = f(&mut w)?;
        w.commit()?;
        Ok(r)
    }
    fn commit_set<T: Codec>(&self, t: Tid, key: Aspect<T>, v: &T) -> Result<()> {
        self.commit_with(|w| w.at(t, key).set(v))
    }
    fn commit_fire<T: Codec>(&self, t: Tid, key: Signal<T>, v: &T) -> Result<()> {
        self.commit_with(|w| w.at(t, key).fire(v))
    }
    fn set_retain_copies_default(&self, t: Tid, retain: bool) -> Result<()> {
        let rules = self.at(t, ct::RETENTION).get()?.unwrap_or_default();
        self.commit_set(t, ct::RETENTION, &ct::RetentionSetting { retain, ..rules })
    }
    fn links_of(&self, t: Tid) -> Result<Vec<osis::Link>> {
        Ok(self.links()?.into_iter().filter(|l| l.target() == t).collect())
    }
}

/// A watch of `db` giving what `read` reads, each time it is called.
pub fn follow<T: Send + 'static>(db: &Osis, read: impl Fn(&Reads) -> T + Send + 'static) -> (Watch, Receiver<T>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let w = db.watch(move |w| {
        let _ = tx.send(w.read(&read));
    });
    (w, rx)
}

/// Ready once `done` of `db`, asked at each poll: on a test network, whose `drive` polls after each step.
pub fn when(db: &Osis, done: impl Fn(&Reads) -> bool) -> impl std::future::Future<Output = ()> {
    std::future::poll_fn(move |_| if done(db) { std::task::Poll::Ready(()) } else { std::task::Poll::Pending })
}

/// `when` thing `t` is synced, or with the node root everything.
pub fn synced(db: &Osis, t: Tid) -> impl std::future::Future<Output = ()> {
    when(db, move |r| r.status(t).is_ok_and(|s| s.state == osis::SyncState::Synced))
}

/// Waits for the next message; a missing callback fails the test instead of hanging.
pub fn recv<T>(rx: &Receiver<T>) -> T {
    rx.recv_timeout(Duration::from_secs(20)).expect("callback did not run")
}

/// The account `shared` made `db` act for.
fn account_of(db: &Osis) -> Option<Tid> {
    db.at(db.node_root(), osis::core::SETTINGS).get().unwrap().map(|w| w.0)
}

/// Keeps where `db` is dialed on `things`.
pub fn dialed_on(db: &Osis, things: &[Tid]) {
    db.commit_set(db.node_root(), osis::core::DIAL_ON, &things.iter().copied().map(osis::Weak).collect()).unwrap();
}

/// The bytes of `s`.
pub fn bytes(s: &osis::Secret) -> [u8; 32] {
    osis::internals::base::hex::decode(&s.to_string()).unwrap().try_into().unwrap()
}

/// What `db`'s tests make is held from here (`Held::create_held`): the home `shared` gave it, else its node root.
pub fn home(db: &Osis) -> Tid {
    let of = |a: Tid| match db.at(a, untyped("t:home.0")).get().unwrap() {
        Some(osis::Value::Weak(h)) => h,
        x => panic!("no home on {a}: {x:?}"),
    };
    account_of(db).map_or(db.node_root(), of)
}

/// The actor `db`'s tests mint with and hold roles as: that of the account `shared` made, else its node's.
pub fn me(db: &Osis) -> ActorId {
    account_of(db).map_or(db.actor(), |a| *db.actors(a).unwrap().first().unwrap())
}

/// A thing of `db`'s, held, and its actor.
pub fn thing_and_actor(db: &Osis) -> (Tid, ActorId) {
    let t = db.commit_with(|w| w.create_held()).unwrap();
    (t, db.make_actor(t).unwrap())
}

/// A thing of `db`'s that expires `ms` after the clocks' start, and its actor, which acts no more then.
pub fn expiring_actor(db: &Osis, ms: u64) -> (Tid, ActorId) {
    let mut w = db.write();
    let t = w.create(me(db), Some(osis::Time(T0 + ms))).unwrap();
    w.at(home(db), osis::core::HOLDS).add(&osis::Strong(t)).unwrap();
    w.commit().unwrap();
    (t, db.make_actor(t).unwrap())
}

/// `from` hands `to` a locator of `t`, which `to` redeems (spec/permissions.md §2.4): a
/// grant tells nobody, and its commits handed over are no entry.
pub fn told(from: &Osis, to: &Osis, t: Tid) {
    let link = from.engine(|e| e.locator(&t, Vec::new())).expect("a unit");
    to.engine(|e| e.follow_locator(&link, to.node_root())).unwrap();
}

/// Delivers every commit `from` holds to `to` as one pass (`osis::internals::deliver`), `to` having met `from` (`osis::internals::meet`).
pub fn deliver(from: &Osis, to: &Osis) {
    osis::internals::meet(to, from, from.actor()).unwrap();
    for r in osis::internals::deliver(from, to).unwrap() {
        r.unwrap();
    }
}

/// Two nodes of one account on one clock, commits travelling by `deliver`: `a` makes the account with its actor and a home
/// minted with that, and grants `b` admin on the account; each keeps its settings on it. The arrangement an account library
/// makes, without one.
pub fn shared() -> (Osis, Osis, Arc<ManualClock>) {
    shared_in(MemStore::new(), MemStore::new())
}

/// `shared` in stores `sa` and `sb`.
pub fn shared_in(sa: MemStore, sb: MemStore) -> (Osis, Osis, Arc<ManualClock>) {
    let c = clock();
    let a = osis::internals::create(cfg(1, sa, &c)).unwrap();
    let b = osis::internals::create(cfg(2, sb, &c)).unwrap();
    deliver(&b, &a);
    let (g, f) = thing_and_actor(&a);
    let mut w = a.write();
    let h = w.create(f, None).unwrap();
    // held from the node root until the account holds it
    w.at(a.node_root(), osis::core::HOLDS).add(&osis::Strong(h)).unwrap();
    w.commit().unwrap();
    a.commit_with(|w| {
        w.at(g, osis::core::HOLDS).add(&osis::Strong(h))?;
        w.at(g, untyped("t:home.0")).set(&osis::Value::Weak(h))
    })
    .unwrap();
    a.commit_with(|w| w.at(a.node_root(), osis::core::HOLDS).path::<osis::Strong>(osis::Path::root().elem(&osis::Strong(h))).remove()).unwrap();
    a.set_role(g, b.actor(), crate::common::full(osis::Role::Admin), Default::default()).unwrap();
    let settle_on = |d: &Osis| d.commit_with(|w| w.at(d.node_root(), osis::core::SETTINGS).set(&osis::Weak(g))).unwrap();
    settle_on(&a);
    b.commit_with(|w| w.at(b.node_root(), osis::core::HOLDS).add(&osis::Strong(g))).unwrap();
    // A hands B G's locator (a grant handed over tells nobody)
    told(&a, &b, g);
    deliver(&a, &b);
    deliver(&a, &b);
    settle_on(&b);
    (a, b, c)
}

/// How long `block_on` waits before it calls a wait hung: a test never hangs.
const HUNG: Duration = Duration::from_secs(120);

/// Runs a future to completion on this thread (no runtime: the API's futures are resolved by
/// the node, notes/api-design.md). Panics if it hangs.
pub fn block_on<F: std::future::Future>(f: F) -> F::Output {
    within(HUNG, f).expect("a wait hung")
}

/// `block_on`, what a caller's timeout does: `None`, and `f` dropped, past `d`.
pub fn within<F: std::future::Future>(d: Duration, f: F) -> Option<F::Output> {
    struct Unpark(std::thread::Thread);
    impl std::task::Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = std::task::Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut cx = std::task::Context::from_waker(&waker);
    let mut f = std::pin::pin!(f);
    let end = std::time::Instant::now() + d;
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return Some(v);
        }
        if std::time::Instant::now() >= end {
            return None;
        }
        std::thread::park_timeout(Duration::from_millis(50));
    }
}

/// Commits the ops `f` makes in one commit; the commit.
pub fn commit_with(db: &Osis, f: impl FnOnce(&mut osis::Write<'_>) -> osis::Result<()>) -> osis::CommitId {
    let mut w = db.write();
    f(&mut w).unwrap();
    w.commit().unwrap().unwrap()
}



/// A grant of `role` and no more: it reads everything, and adds nobody.
pub fn full(role: osis::Role) -> Option<osis::Grant> {
    Some(osis::Grant { role, may_grant: false, history: true })
}

/// What several tests ask of a handle.
pub trait TestReads {
    /// Whether something is written on `t`: an aspect besides its creation and its roles.
    fn has_content(&self, t: Tid) -> Result<bool>;
    /// Whether `by`'s `holds.0` holds a strong to `t`.
    fn holds(&self, by: Tid, t: Tid) -> Result<bool>;
    /// Who has which role on `t`, as `core::GRANTS` reads it.
    fn grants(&self, t: Tid) -> Result<std::collections::BTreeMap<ActorId, osis::Grant>>;
}

impl TestReads for osis::Reads {
    fn grants(&self, t: Tid) -> Result<std::collections::BTreeMap<ActorId, osis::Grant>> {
        Ok(self.at(t, osis::core::GRANTS).get()?.unwrap_or_default())
    }
    fn has_content(&self, t: Tid) -> Result<bool> {
        Ok(self.aspects(t)?.iter().any(|a| !osis::internals::core_types::engine_written(a.as_str())))
    }
    fn holds(&self, by: Tid, t: Tid) -> Result<bool> {
        Ok(self.at(by, osis::core::HOLDS).get()?.unwrap_or_default().contains(&osis::Ref::Strong(osis::Strong(t))))
    }
}

/// A thing minted and held in one write (spec/sync-set.md §2 Minting a thing).
pub trait Held {
    /// A thing minted as whom the tests act (`me`), held by a strong in the home's `holds.0` (`home`).
    fn create_held(&mut self) -> Result<Tid>;
    /// A thing minted with admin `admin`, held as `create_held`'s.
    fn create_held_with_admin(&mut self, admin: ActorId) -> Result<Tid>;
}

impl Held for Write<'_> {
    fn create_held(&mut self) -> Result<Tid> {
        let me = me(self.db());
        self.create_held_with_admin(me)
    }

    fn create_held_with_admin(&mut self, admin: ActorId) -> Result<Tid> {
        let home = home(self.db());
        let t = self.create(admin, None)?;
        self.at(home, osis::core::HOLDS).add(&osis::Strong(t))?;
        Ok(t)
    }
}

/// The notifications on `db`'s node root (notes/notifications.md), each as its newest
/// edit reads, oldest first; what is due is written first.
pub fn notifications(db: &Osis) -> Vec<osis::core::Notification> {
    db.engine(|_| ());
    let node = db.node_root();
    let page = db.history(&osis::Scope::Aspects(vec![(node, osis::core::NOTIFICATION.name())]), osis::Start::Oldest, usize::MAX).unwrap();
    page.items.iter().filter_map(|c| match c.at(node, osis::core::NOTIFICATION)?.body {
        osis::Body::Value(n) => n,
        _ => None,
    }).collect()
}

/// `db`'s notifications as its engine notes them, with their counts.
pub fn notified(db: &Osis) -> Vec<(osis::internals::engine::Note, u64)> {
    let note = |n: osis::core::Notification| {
        let commit = n.commit.map(|c| osis::internals::CommitRaw::raw(&c));
        Some((osis::internals::engine::Note { kind: n.kind?, message: n.message, details: n.details, things: n.things, actors: n.actors, commit }, n.count))
    };
    notifications(db).into_iter().filter_map(note).collect()
}

pub use osis::internals::client;

/// The thing of client `actor` of `db`'s.
pub fn client_thing(db: &Osis, actor: ActorId) -> Tid {
    db.at(db.node_root(), osis::core::CLIENTS).get().unwrap().unwrap()[&actor].thing.0
}
