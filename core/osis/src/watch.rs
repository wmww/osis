//! Watching (notes/committed-views.md, What listens): a `Watch` follows what its last reading read, with what each
//! answer was made from (`memo::Effects`). The writer, at the end of a step, names the answers that something they read
//! moved (`Dispatch::moved`); the dispatcher makes each again on the view published since (`reread`), and calls the watch
//! once where one differs. So a watch follows exactly what it read, takes no lock the writer holds, and no write falls
//! between the reading and the following: one made since the view it was read at leaves the answer due at once
//! (`Effects::put`).
//!
//! One dispatcher per node makes every call, one at a time, off every lock: a thread of osis's, or in tests whichever
//! calls `settle` (`Knobs::pump`). A panicking call becomes a `callback` notification, and the dispatcher lives on.

use crate::error::{Error, Result};
use crate::handle::{Inner, Osis, Reads, Seen};
use crate::read::{ReadAs, Reader};
use osis_base::memo::{Effects, Recorded};
use osis_base::{ActorId, Ak, Mono, Tid, Time, Value};
use osis_engine::CommitChange;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::thread::ThreadId;

/// How long one reading of a watch may last. Resource bound: while it does, what was deleted since it began stays readable to it and in
/// memory. Below what the longest honest reading takes, that one never ends well; at infinity a program that never comes
/// back keeps all that is deleted after.
pub(crate) const READING_MS: u64 = 10_000;

/// How long after a followed read that failed in storage it is made again. Resource bound: each time may open the store's file
/// again. At 0 a file that stays bad keeps the node busy; at infinity a watch told of a passing failure hears no more.
const RETRY_MS: u64 = 1_000;

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// What tells an answer from another: not the answer itself, whose bytes nobody need hold.
pub(crate) type Digest = [u8; 32];

/// The digest of an answer no value is, from its `Debug` text, which shows everything a set of actors, a commit, a role or
/// an error holds.
pub(crate) fn digest<A: std::fmt::Debug>(a: &A) -> Digest {
    struct Hash(blake3::Hasher);
    impl std::fmt::Write for Hash {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0.update(s.as_bytes());
            Ok(())
        }
    }
    let mut h = Hash(blake3::Hasher::new());
    // (writing to a hasher fails at nothing)
    let _ = std::fmt::Write::write_fmt(&mut h, format_args!("{a:?}"));
    *h.0.finalize().as_bytes()
}

/// The digest of a value read.
pub(crate) fn value_digest(v: &Result<Option<Value>>) -> Digest {
    match v {
        Err(_) => digest(v),
        Ok(None) => [0; 32],
        Ok(Some(v)) => *blake3::hash(&osis_base::cbor::encode(v)).as_bytes(),
    }
}

// ---- a watch

/// What is read through it is listened to (`Osis::watch`). Dropping it ends it: no call starts or runs after, but the one
/// it is dropped in. It is a handle like any other, and keeps the node open.
#[must_use = "dropping a Watch ends it at once"]
pub struct Watch {
    db: Osis,
    w: Arc<Watched>,
    /// Of the one `Osis::watch` gave, not of one a call is passed.
    _end: Option<Ending>,
}

type Call = Box<dyn FnMut(&Watch) + Send>;

pub(crate) struct Watched {
    pub(crate) id: u64,
    of: Weak<Inner>,
    /// As whom it reads (`Reads::acting`).
    acting: Option<ActorId>,
    f: Mutex<Option<Call>>,
    ended: AtomicBool,
    /// A call was made or is queued since the last reading began: none more until the next.
    called: AtomicBool,
    /// The reading now, and by which thread; the others wait for it.
    now: Mutex<Option<(ThreadId, Arc<Reading>)>>,
    done: Condvar,
    /// What the last reading read.
    kept: Mutex<Kept>,
    /// Of a client: what its node told of what this reads.
    pub(crate) far: Mutex<crate::port::client::Far>,
}

/// What a reading read, followed while this lives.
#[derive(Default)]
struct Kept {
    reads: HashMap<String, Followed>,
    statuses: Vec<StatusOf>,
}

/// A followed read, and how often the reading made it (`internals::read_counts`).
struct Followed {
    id: u64,
    of: Weak<Inner>,
    times: u32,
}

impl Drop for Followed {
    fn drop(&mut self) {
        if let Some(i) = self.of.upgrade() {
            i.dispatch.forget(self.id);
        }
    }
}

/// How a thing syncs is kept up to date while one of these names it (`Inner::statuses`).
struct StatusOf {
    key: StatusKey,
    of: Weak<Inner>,
}

/// As whom, and of which thing.
pub(crate) type StatusKey = (Option<ActorId>, Tid);

impl StatusOf {
    fn new(inner: &Arc<Inner>, key: StatusKey) -> StatusOf {
        *lock(&inner.statuses).entry(key).or_default() += 1;
        StatusOf { key, of: Arc::downgrade(inner) }
    }
}

impl Drop for StatusOf {
    fn drop(&mut self) {
        let Some(i) = self.of.upgrade() else { return };
        let mut all = lock(&i.statuses);
        if let Some(n) = all.get_mut(&self.key) {
            *n -= 1;
            if *n == 0 {
                all.remove(&self.key);
            }
        }
    }
}

/// One run of a reading's closure: the node as it reads it, for `READING_MS` at most.
pub(crate) struct Reading {
    pub(crate) w: Arc<Watched>,
    /// Why not, where it reads nothing (any more).
    seen: Mutex<Result<Seen>>,
    until: Mono,
    /// It outlasted `until`: its later reads failed.
    late: AtomicBool,
    /// What it read is not of one moment: the closure runs again.
    pub(crate) again: AtomicBool,
    new: Mutex<Kept>,
    /// Of a client: what its node had told as it began (`Far`).
    pub(crate) far: crate::port::client::Told,
}

impl Reading {
    /// The node as this reads it.
    pub(crate) fn seen(&self, now: Mono) -> Result<Seen> {
        self.expire(now);
        lock(&self.seen).clone()
    }

    /// Lets go of the node where its time is up.
    fn expire(&self, now: Mono) {
        if now >= self.until && self.end("a watch's `read` took too long") {
            self.late.store(true, Ordering::Release);
        }
    }

    /// Reads nothing from here on, for `why`; whether it did until now.
    fn end(&self, why: &str) -> bool {
        let mut seen = lock(&self.seen);
        let was = seen.is_ok();
        if was {
            // (what it kept goes past the lock)
            let old = std::mem::replace(&mut *seen, Err(Error::Invalid(why.into())));
            drop(seen);
            drop(old);
        }
        was
    }
}

/// The readings running on a node.
#[derive(Default)]
pub(crate) struct Readings(Mutex<Vec<Weak<Reading>>>);

impl Readings {
    /// Those that hold a view.
    pub fn held(&self) -> usize {
        lock(&self.0).iter().filter_map(Weak::upgrade).filter(|r| lock(&r.seen).is_ok()).count()
    }

    /// Ends those whose time is up, at the end of a hold; when the next one's is.
    pub fn expire(&self, now: Mono) -> Option<Mono> {
        let mut all = lock(&self.0);
        let mut next = None;
        all.retain(|r| {
            let Some(r) = r.upgrade() else { return false };
            r.expire(now);
            let runs = lock(&r.seen).is_ok();
            if runs {
                next = Some(next.map_or(r.until, |n: Mono| n.min(r.until)));
            }
            runs
        });
        next
    }
}

impl Osis {
    /// Calls `f` soon, and then each time something it read through the watch it is given would read otherwise. `f` runs on
    /// a thread of osis's own, one call at a time, never inside `watch`. It may write; it is called again for that only if
    /// what it read reads otherwise then. A slow `f` delays other calls, never writes or sync.
    /// ```
    /// # let (db, t) = osis::internals::checks::node()?;
    /// # use osis::internals::checks::N;
    /// let (tx, rx) = std::sync::mpsc::channel();
    /// let _watch = db.watch(move |w| {
    ///     let _ = tx.send(w.read(|r| r.at(t, N).get()));
    /// });
    /// let first = rx.recv();
    /// # assert!(first.is_ok());
    /// # Ok::<(), osis::Error>(())
    /// ```
    pub fn watch(&self, f: impl FnMut(&Watch) + Send + 'static) -> Watch {
        let (w, end) = self.watched(Box::new(f));
        Watch { db: Osis::clone(self), w, _end: Some(end) }
    }

    /// A watch that does not keep the node open, and what ends it.
    pub(crate) fn watched(&self, f: Call) -> (Arc<Watched>, Ending) {
        let d = &self.inner.dispatch;
        let id = d.name();
        let w = Arc::new(Watched {
            id,
            of: Arc::downgrade(&self.inner),
            acting: self.acting,
            f: Mutex::new(Some(f)),
            ended: AtomicBool::new(false),
            called: AtomicBool::new(true),
            now: Mutex::new(None),
            done: Condvar::new(),
            kept: Mutex::default(),
            far: Mutex::default(),
        });
        lock(&d.shared.registry).watches.insert(id, Arc::downgrade(&w));
        d.send(0, Msg::Call(id));
        (w.clone(), Ending(w))
    }
}

impl Watch {
    /// Runs `f` with the node as it is now, and listens to what `f` reads in place of what the last `read` read. All of it
    /// is of one moment, whatever is written meanwhile. `f` may run more than once. It may read for ten seconds: a later
    /// read fails, and the watch is called again. What it is given is of no use after it.
    pub fn read<R>(&self, f: impl Fn(&Reads) -> R) -> R {
        let w = &self.w;
        let me = std::thread::current().id();
        {
            let mut now = lock(&w.now);
            while let Some((by, r)) = &*now {
                // a `read` inside a `read` is part of it
                if *by == me {
                    let r = r.clone();
                    drop(now);
                    return f(&self.db.reading(r));
                }
                now = w.done.wait(now).unwrap_or_else(|p| p.into_inner());
            }
            *now = Some((me, w.begin(&self.db)));
        }
        let mut run = Run { w, db: &self.db, _last: Kept::default(), ended: false };
        loop {
            let r = run.reading();
            let out = f(&self.db.reading(r.clone()));
            if r.again.load(Ordering::Acquire) && !r.late.load(Ordering::Acquire) {
                run.again(&r);
                continue;
            }
            run.ended = true;
            return out;
        }
    }

    /// Each read of the last reading and how often it made it (`internals::read_counts`).
    pub(crate) fn counts(&self) -> Vec<(String, u32)> {
        lock(&self.w.kept).reads.iter().map(|(k, l)| (k.clone(), l.times)).collect()
    }

    /// `w` as a call of it is passed it, or whoever serves it uses it.
    pub(crate) fn of(db: Osis, w: Arc<Watched>) -> Watch {
        Watch { db, w, _end: None }
    }
}

const OVER: &str = "read after the watch's `read` ended";

/// A reading in progress: ends it, whichever way the closure ended.
struct Run<'a> {
    w: &'a Arc<Watched>,
    db: &'a Osis,
    /// What the run before read: it holds what this one asks for until this one has.
    _last: Kept,
    ended: bool,
}

impl Run<'_> {
    fn reading(&self) -> Arc<Reading> {
        let now = lock(&self.w.now);
        match &*now {
            Some((_, r)) => r.clone(),
            None => self.w.begin(self.db),
        }
    }

    fn again(&mut self, r: &Arc<Reading>) {
        self._last = std::mem::take(&mut *lock(&r.new));
        r.end(OVER);
        let next = self.w.begin(self.db);
        *lock(&self.w.now) = Some((std::thread::current().id(), next));
    }
}

impl Drop for Run<'_> {
    fn drop(&mut self) {
        let Some((_, r)) = lock(&self.w.now).take() else { return };
        self.w.done.notify_one();
        r.end(OVER);
        let new = std::mem::take(&mut *lock(&r.new));
        if self.ended {
            r.far.forget_rest(self.db, self.w);
        }
        // told already: nothing more to tell until the next reading
        {
            let mut kept = lock(&self.w.kept);
            if !self.w.called.load(Ordering::Acquire) && !self.w.ended.load(Ordering::Acquire) {
                *kept = new;
            }
        }
        // past its time
        if self.ended && r.late.load(Ordering::Acquire) {
            self.w.call_soon();
        }
    }
}

impl Watched {
    /// A new run of a reading, of the node as it is now.
    fn begin(self: &Arc<Watched>, db: &Osis) -> Arc<Reading> {
        self.called.store(false, Ordering::Release);
        drop(std::mem::take(&mut *lock(&self.kept)));
        let inner = &db.inner;
        let until = Mono(inner.clock.mono().0.saturating_add(READING_MS));
        let far = lock(&self.far).told();
        let r = Arc::new(Reading { w: self.clone(), seen: Mutex::new(db.shown()), until, late: AtomicBool::new(false), again: AtomicBool::new(false), new: Mutex::default(), far });
        lock(&inner.readings.0).push(Arc::downgrade(&r));
        r
    }

    /// Has the dispatcher call this, unless it has a call to come.
    pub(crate) fn call_soon(&self) {
        if !self.called.swap(true, Ordering::AcqRel) {
            drop(std::mem::take(&mut *lock(&self.kept)));
            if let Some(i) = self.of.upgrade() {
                i.dispatch.send(0, Msg::Call(self.id));
            }
        }
    }

    /// On the dispatcher: calls `f`.
    fn call(self: &Arc<Watched>, inner: &Arc<Inner>) {
        if self.ended.load(Ordering::Acquire) {
            return;
        }
        let mut f = lock(&self.f);
        if self.ended.load(Ordering::Acquire) {
            return;
        }
        drop(osis_base::costs::span("watch: dispatched"));
        if let Some(f) = f.as_mut() {
            let db = Osis::internal(inner.clone(), self.acting);
            guarded(&db, "a watch", || f(&Watch::of(db.clone(), self.clone())));
        }
    }

    /// On the dispatcher: something this read reads otherwise.
    fn tell(self: &Arc<Watched>, inner: &Arc<Inner>) {
        if !self.called.swap(true, Ordering::AcqRel) {
            drop(std::mem::take(&mut *lock(&self.kept)));
            self.call(inner);
        }
    }
}

/// Ends a watch as it drops.
pub(crate) struct Ending(Arc<Watched>);

impl Drop for Ending {
    fn drop(&mut self) {
        let w = &self.0;
        w.ended.store(true, Ordering::Release);
        let inner = w.of.upgrade();
        let on = inner.as_ref().is_some_and(|i| {
            lock(&i.dispatch.shared.registry).watches.remove(&w.id);
            i.dispatch.shared.on_dispatcher()
        });
        drop(std::mem::take(&mut *lock(&w.kept)));
        if let Some(i) = &inner {
            crate::port::client::end_watch(i, w.id);
        }
        // a call running ends first, but the one this is dropped in
        let f = if on { w.f.try_lock().ok().and_then(|mut f| f.take()) } else { lock(&w.f).take() };
        drop(f);
    }
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Watch({})", self.w.id)
    }
}

/// Runs app code `f`, called for `what`: a panic is reported, and the thread lives on.
pub(crate) fn guarded(db: &Reads, what: &str, f: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err() {
        db.engine(|e| e.notify(osis_engine::Note::callback(format!("callback panicked ({what})"))));
    }
}

// ---- its reads

/// A followed read.
pub(crate) struct Read {
    id: u64,
    w: Weak<Watched>,
    ra: ReadAs,
    again: Box<dyn Fn(&mut Reader<'_>) -> Digest + Send + Sync>,
    /// The answer the reading had.
    last: Digest,
}

impl Reads {
    /// The answer of `read` on what this handle reads, listened to inside a watch's reading as `key`, which names it in
    /// full; `digest` tells its answers apart.
    pub(crate) fn read_answer<A: std::fmt::Debug + 'static>(&self, key: impl FnOnce() -> String, digest: fn(&Result<A>) -> Digest, read: impl Fn(&mut Reader<'_>) -> Result<A> + Send + Sync + 'static) -> Result<A> {
        let Some(r) = self.reading.as_ref() else { return self.read_local(|r| read(r)) };
        drop(osis_base::costs::span("read: engine"));
        let ra = self.read_as();
        let (a, what, stamp) = self.recorded(ra, &read)?;
        let (key, last) = (key(), digest(&a));
        let id = {
            let mut new = lock(&r.new);
            // the same view: the same answer, followed already
            if let Some(f) = new.reads.get_mut(&key) {
                f.times += 1;
                return a;
            }
            let again = Box::new(move |r: &mut Reader<'_>| digest(&read(r)));
            let id = self.inner.dispatch.follow(|id| Read { id, w: Arc::downgrade(&r.w), ra, again, last });
            new.reads.insert(key, Followed { id, of: Arc::downgrade(&self.inner), times: 1 });
            id
        };
        self.took(id, last, what, stamp);
        a
    }

    /// The answer of `read`, what it was made from, and the stamp of its view. One of a node whose storage fails is an
    /// answer too, over a failed read; `Err` where there is no node to read.
    fn recorded<A>(&self, ra: ReadAs, read: impl FnOnce(&mut Reader<'_>) -> Result<A>) -> Result<(Result<A>, Recorded, u64)> {
        let seen = match self.shown() {
            Ok(s) => s,
            Err(e @ Error::Storage(_)) => {
                let (a, what) = osis_base::memo::recorded(|| {
                    osis_base::memo::read_failed();
                    Err(e)
                });
                return Ok((a, what, osis_base::memo::latest()));
            }
            Err(e) => return Err(e),
        };
        let stamp = seen.v.stamp();
        let (a, what) = seen.v.clone().recorded(|| read(&mut ra.at(&self.inner, seen)));
        self.tell_found();
        Ok((a, what, stamp))
    }

    /// Hands over the answer of followed read `id`, made on a view of stamp `at` from what `read` holds. The writer steps
    /// where that moved since the view, and where it ends sooner than the writer next wakes. One over a failed read is made
    /// again in `RETRY_MS`.
    fn took(&self, id: u64, now: Digest, read: Recorded, at: u64) {
        let retry = Mono(self.inner.clock.mono().0.saturating_add(RETRY_MS));
        let (stands, ends) = self.inner.dispatch.put(id, now, read, at, retry);
        if !stands || ends.is_some_and(|t| self.due().is_none_or(|d| t < d)) {
            self.step_again();
        }
    }

    /// How a thing syncs is followed as `key` from this reading on. Where it was not, this reading's view does not show
    /// it: true, and the closure runs again.
    pub(crate) fn follow_status(&self, r: &Reading, key: StatusKey, shown: bool) -> bool {
        lock(&r.new).statuses.push(StatusOf::new(&self.inner, key));
        if !shown {
            r.again.store(true, Ordering::Release);
        }
        !shown
    }
}

/// On the dispatcher: followed read `r` may answer otherwise.
fn reread(inner: &Arc<Inner>, r: &Read) {
    drop(osis_base::costs::span("watch: value read"));
    let Some(w) = r.w.upgrade() else { return };
    let db = Osis::internal(inner.clone(), r.ra.acting);
    let Ok((now, what, stamp)) = db.recorded(r.ra, |x| Ok((r.again)(x))) else { return w.tell(inner) };
    let now = now.unwrap_or_else(|e| digest(&Err::<(), _>(e)));
    db.took(r.id, now, what, stamp);
    if r.last != now {
        w.tell(inner);
    }
}

// ---- fires

/// Listens to the fires of a signal (`Osis::on_fire`). Dropping it ends it, as a `Watch`.
#[must_use = "dropping a Hearing ends it at once"]
pub struct Hearing {
    h: Arc<Hear>,
    of: Weak<Shared>,
}

/// What a hearing is called for.
#[derive(Clone, Debug)]
pub(crate) enum Heard {
    /// This commit reads otherwise there; `fired`: an ephemeral signal's, which nobody holds, as it arrived.
    Commit { id: osis_base::CommitId, fired: Option<osis_engine::engine::listing::CommitRow> },
    /// What its subscription at another node pushed.
    Far(crate::port::client::Pushed),
}

pub(crate) type HearFn = Box<dyn FnMut(&Osis, Heard) + Send>;

struct Hear {
    id: u64,
    /// The first sequence number it hears.
    since: u64,
    /// The signal, where it is this node's own.
    at: Option<(Tid, Ak)>,
    acting: Option<ActorId>,
    ended: AtomicBool,
    f: Mutex<Option<HearFn>>,
}

impl Hearing {
    pub(crate) fn id(&self) -> u64 {
        self.h.id
    }
}

impl Hear {
    fn call(&self, inner: &Arc<Inner>, x: Heard) {
        let mut f = lock(&self.f);
        if self.ended.load(Ordering::Acquire) {
            return;
        }
        drop(osis_base::costs::span("watch: dispatched"));
        if let Some(f) = f.as_mut() {
            let db = Osis::internal(inner.clone(), self.acting);
            guarded(&db, "on_fire", || f(&db, x));
        }
    }
}

impl Drop for Hearing {
    fn drop(&mut self) {
        self.h.ended.store(true, Ordering::Release);
        let Some(sh) = self.of.upgrade() else { return };
        {
            let mut r = lock(&sh.registry);
            r.hears.remove(&self.h.id);
            if let Some((t, ak)) = &self.h.at
                && let Some(on) = r.fires.get_mut(t)
                && let Some(ids) = on.get_mut(ak)
            {
                ids.remove(&self.h.id);
                if ids.is_empty() {
                    on.remove(ak);
                }
                if on.is_empty() {
                    r.fires.remove(t);
                }
            }
        }
        let f = if sh.on_dispatcher() { self.h.f.try_lock().ok().and_then(|mut f| f.take()) } else { lock(&self.h.f).take() };
        drop(f);
    }
}

impl std::fmt::Debug for Hearing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Hearing({})", self.h.id)
    }
}

// ---- the dispatcher

pub(crate) enum Msg {
    /// These commits' parts read otherwise, or are fires as they arrived.
    Commits(Arc<Vec<CommitChange>>),
    /// This followed read may answer otherwise.
    Reread(u64),
    /// This watch is to be called.
    Call(u64),
    /// A push for one hearing at another node.
    Far(u64, crate::port::client::Pushed),
    /// The node's wake changed (`Inner::tick_in`).
    Tick,
    Barrier(Sender<()>),
}

#[derive(Default)]
struct Registry {
    watches: BTreeMap<u64, Weak<Watched>>,
    hears: BTreeMap<u64, Weak<Hear>>,
    /// Who hears which signal.
    fires: BTreeMap<Tid, BTreeMap<Ak, BTreeSet<u64>>>,
}

/// The followed reads.
struct Follows {
    fx: Effects<u64, Digest>,
    reads: HashMap<u64, Arc<Read>>,
    /// Those named to the dispatcher and not made again yet.
    asked: BTreeSet<u64>,
    /// Those whose answer is over a failed read, and when they are made again: no sooner, whatever steps.
    failed: BTreeSet<u64>,
    retry: Option<Mono>,
}

impl Default for Follows {
    fn default() -> Follows {
        Follows { fx: Effects::new("watch: follows"), reads: HashMap::new(), asked: BTreeSet::new(), failed: BTreeSet::new(), retry: None }
    }
}

/// State shared by the node, the dispatcher and what listens. Locks are taken in the order engine, `follows`, `registry`.
#[derive(Default)]
pub(crate) struct Shared {
    follows: Mutex<Follows>,
    registry: Mutex<Registry>,
    /// The thread making calls.
    thread: Mutex<Option<ThreadId>>,
}

impl Shared {
    pub(crate) fn on_dispatcher(&self) -> bool {
        *lock(&self.thread) == Some(std::thread::current().id())
    }
}

/// The dispatcher's sending side, kept by the node, with the queue until its thread takes it, or for `settle` to run
/// (`pump`).
pub(crate) struct Dispatch {
    tx: Sender<(u64, Msg)>,
    pub shared: Arc<Shared>,
    queue: Mutex<Option<Receiver<(u64, Msg)>>>,
    pump: bool,
    names: AtomicU64,
}

impl Dispatch {
    pub fn new(pump: bool) -> Dispatch {
        let (tx, rx) = channel();
        Dispatch { tx, shared: Arc::default(), queue: Mutex::new(Some(rx)), pump, names: AtomicU64::new(0) }
    }

    /// A new dispatch of this one's kind, nothing listening (a world copy's node: `internals::test_copy_node`).
    pub fn fresh(&self) -> Dispatch {
        Dispatch::new(self.pump)
    }

    /// Starts the dispatcher's thread, which runs until the node closes.
    pub fn start(&self, db: Weak<Inner>) -> Result<()> {
        if self.pump {
            return Ok(());
        }
        let Some(rx) = lock(&self.queue).take() else { return Ok(()) };
        let sh = self.shared.clone();
        // the thread records itself before its first message, so no call runs unrecognized
        let (ready, started) = channel();
        std::thread::Builder::new()
            .name("osis-dispatch".into())
            .spawn(move || {
                *lock(&sh.thread) = Some(std::thread::current().id());
                let _ = ready.send(());
                loop {
                    // the node's own wake, where no network's loop keeps it, or a failed read's
                    let wait = db.upgrade().and_then(|i| i.tick_in());
                    let got = match wait {
                        None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                        Some(d) => rx.recv_timeout(d),
                    };
                    match got {
                        Ok((seq, m)) => step(&sh, &db, seq, m),
                        Err(RecvTimeoutError::Timeout) => {
                            if let Some(i) = db.upgrade() {
                                Osis::internal(i, None).locked(|_| ());
                            }
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .map_err(|e| Error::Storage(e.to_string()))?;
        let _ = started.recv();
        Ok(())
    }

    /// Queues a message; `seq`: its place among the fires, taken under the engine lock.
    pub fn send(&self, seq: u64, m: Msg) {
        let _ = self.tx.send((seq, m));
    }

    /// A new name for what listens.
    fn name(&self) -> u64 {
        self.names.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Live registrations (`Internals::watches`).
    pub fn registrations(&self) -> usize {
        lock(&self.shared.follows).reads.len() + lock(&self.shared.registry).hears.len()
    }

    /// Registers `f` for the fires of `at` from sequence `since` on, or for what another node pushes.
    pub fn hear(&self, since: u64, at: Option<(Tid, Ak)>, acting: Option<ActorId>, f: HearFn) -> Hearing {
        let id = self.name();
        let h = Arc::new(Hear { id, since, at: at.clone(), acting, ended: AtomicBool::new(false), f: Mutex::new(Some(f)) });
        let mut r = lock(&self.shared.registry);
        if let Some((t, ak)) = at {
            r.fires.entry(t).or_default().entry(ak).or_default().insert(id);
        }
        r.hears.insert(id, Arc::downgrade(&h));
        Hearing { h, of: Arc::downgrade(&self.shared) }
    }

    /// Whether hearing `id` goes on.
    pub fn hears(&self, id: u64) -> bool {
        lock(&self.shared.registry).hears.contains_key(&id)
    }

    /// Watch `id`, while it lasts.
    pub fn watch(&self, id: u64) -> Option<Arc<Watched>> {
        lock(&self.shared.registry).watches.get(&id).and_then(Weak::upgrade)
    }

    /// Whether a signal of a thing is heard, asked by the engine (`Engine::listen_commits`).
    pub fn heard_on(&self) -> Arc<dyn Fn(&Tid) -> bool + Send + Sync> {
        let sh = Arc::downgrade(&self.shared);
        Arc::new(move |t| sh.upgrade().is_some_and(|sh| lock(&sh.registry).fires.contains_key(t)))
    }

    /// Follows the read `make` gives its name (`put` takes its first answer).
    fn follow(&self, make: impl FnOnce(u64) -> Read) -> u64 {
        let id = self.name();
        let mut f = lock(&self.shared.follows);
        f.fx.want(id);
        f.reads.insert(id, Arc::new(make(id)));
        id
    }

    /// Takes the answer of followed read `id`, made on a view of stamp `at` (`Effects::put`), and when the earliest end
    /// any followed answer turns on comes.
    /// Over a failed read it is made again at `retry`, or with the others that failed.
    fn put(&self, id: u64, now: Digest, read: Recorded, at: u64, retry: Mono) -> (bool, Option<Time>) {
        let f = &mut *lock(&self.shared.follows);
        if !read.failed() {
            f.failed.remove(&id);
        } else if f.reads.contains_key(&id) {
            f.failed.insert(id);
            if f.retry.is_none() {
                f.retry = Some(retry);
                // the dispatcher, asleep, learns when to wake
                self.send(0, Msg::Tick);
            }
        }
        (f.fx.put(&id, now, read, at), f.fx.next().map(Time))
    }

    /// When the dispatcher is to have the writer step for what failed (`put`).
    pub fn retry(&self) -> Option<Mono> {
        lock(&self.shared.follows).retry
    }

    /// Follows read `id` no more.
    fn forget(&self, id: u64) {
        let mut f = lock(&self.shared.follows);
        f.fx.unwant(&id);
        f.asked.remove(&id);
        f.failed.remove(&id);
        let gone = f.reads.remove(&id);
        drop(f);
        drop(gone);
    }

    /// At the end of a hold of the engine lock: has the dispatcher make again each followed read that something it read
    /// moved, and those that failed once it is time; every one once the node `closed`. Work in proportion to what moved what
    /// they read.
    pub fn moved(&self, closed: bool, now: Mono) {
        let mut guard = lock(&self.shared.follows);
        let f = &mut *guard;
        let due = if closed { f.reads.keys().copied().collect() } else { f.fx.due() };
        if closed || f.retry.is_some_and(|t| t <= now) {
            f.retry = None;
            f.failed.clear();
        }
        for id in due {
            if !f.failed.contains(&id) && f.asked.insert(id) {
                self.send(0, Msg::Reread(id));
            }
        }
    }

    /// Returns once every message queued so far has been dispatched. At once on the dispatcher.
    pub fn settle(&self, db: &Weak<Inner>) {
        if self.shared.on_dispatcher() {
            return;
        }
        if !self.pump {
            let (tx, rx) = channel();
            if self.tx.send((0, Msg::Barrier(tx))).is_ok() {
                let _ = rx.recv();
            }
            return;
        }
        let q = lock(&self.queue);
        let Some(rx) = q.as_ref() else { return };
        *lock(&self.shared.thread) = Some(std::thread::current().id());
        while let Ok((seq, m)) = rx.try_recv() {
            step(&self.shared, db, seq, m);
        }
        *lock(&self.shared.thread) = None;
    }
}

/// Dispatches one message.
fn step(sh: &Shared, db: &Weak<Inner>, seq: u64, m: Msg) {
    if let Msg::Barrier(done) = m {
        let _ = done.send(());
        return;
    }
    let Some(inner) = db.upgrade() else { return };
    let hear = |id: &u64| lock(&sh.registry).hears.get(id).and_then(Weak::upgrade);
    match m {
        Msg::Reread(id) => {
            let r = {
                let mut f = lock(&sh.follows);
                f.asked.remove(&id);
                f.reads.get(&id).cloned()
            };
            if let Some(r) = r {
                reread(&inner, &r);
            }
        }
        Msg::Call(id) => {
            if let Some(w) = inner.dispatch.watch(id) {
                w.call(&inner);
            }
        }
        Msg::Far(id, got) => {
            if let Some(h) = hear(&id) {
                h.call(&inner, Heard::Far(got));
            }
        }
        Msg::Commits(changes) => {
            // one call per commit, however many changes name it
            let mut told = BTreeSet::new();
            for c in changes.iter() {
                let ids: Vec<u64> = lock(&sh.registry).fires.get(&c.tid).and_then(|on| on.get(&c.ak)).into_iter().flatten().copied().collect();
                for id in ids {
                    drop(osis_base::costs::span("watch: considered"));
                    if told.insert((id, c.id))
                        && let Some(h) = hear(&id).filter(|h| h.since <= seq)
                    {
                        h.call(&inner, Heard::Commit { id: c.id, fired: c.fired.clone() });
                    }
                }
            }
        }
        Msg::Tick | Msg::Barrier(_) => {}
    }
}
