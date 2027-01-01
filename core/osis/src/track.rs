//! Tracked reads (notes/api.md Watching): a handle made by `Osis::tracking` keeps, in its
//! `ReadSet`, each read made through it, with what the read read (`memo::Effects`). The writer, at the
//! end of a step, names the reads something they read moved (`Dispatch::moved`); the dispatcher makes
//! each again on the view published since (`reread`), and calls the set's `on_change` once where the
//! answer differs from the last one read, then waits for the next read. So a read listens to exactly
//! what it read, takes no lock the writer holds, and no write falls between the two: one made since
//! the view it was read at leaves it due at once (`Effects::put`).

use crate::error::Result;
use crate::handle::{Inner, Osis, ReadOnly};
use crate::read::{ReadAs, Reader};
use crate::watch::{Digest, lock};
use osis_base::Tid;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

/// What a tracking handle has read (`Osis::tracking`): one listener per address read since the
/// last `sweep`, each calling `on_change` when its address reads otherwise than it did when read.
/// `on_change` runs on the dispatcher, with a handle reading as the tracking one, like every callback.
pub struct ReadSet(pub(crate) Arc<SetInner>);

pub(crate) struct SetInner {
    on_change: Box<dyn Fn(&Osis) + Send + Sync>,
    reads: Mutex<HashMap<String, Kept>>,
    pass: AtomicU64,
}

/// A read of a set's, followed while this lives.
struct Kept {
    read: Arc<Read>,
    of: Weak<Inner>,
    /// The pass it was last read in.
    pass: u64,
    /// Reads of it in that pass (a read of one address twice: `internals::read_counts`).
    reads: u32,
}

impl Drop for Kept {
    fn drop(&mut self) {
        if let Some(i) = self.of.upgrade() {
            i.dispatch.forget(self.read.id);
        }
    }
}

/// A followed read.
pub(crate) struct Read {
    /// Its name among the node's (`Dispatch::follow`).
    pub id: u64,
    set: Weak<SetInner>,
    ra: ReadAs,
    again: Box<dyn Fn(&mut Reader<'_>) -> Digest + Send + Sync>,
    /// The answer last given to the set's reader; none once the set was told that it differs.
    last: Mutex<Option<Digest>>,
}

impl ReadSet {
    /// A new set; `on_change` is called when something read through it reads otherwise.
    pub fn new(on_change: impl Fn(&Osis) + Send + Sync + 'static) -> ReadSet {
        ReadSet(Arc::new(SetInner { on_change: Box::new(on_change), reads: Mutex::default(), pass: AtomicU64::new(0) }))
    }

    /// Drops the listeners not read since the last `sweep` and starts anew: what the set reads
    /// from now on is what it listens to.
    pub fn sweep(&self) {
        let pass = self.0.pass.fetch_add(1, Ordering::AcqRel);
        let gone: Vec<Kept> = lock(&self.0.reads).extract_if(|_, k| k.pass != pass).map(|x| x.1).collect();
        drop(gone);
    }

    /// Every address listened to and how often the last pass read it: test harnesses' view
    /// (`internals::read_counts`).
    pub(crate) fn counts(&self) -> Vec<(String, u32)> {
        lock(&self.0.reads).iter().map(|(k, l)| (k.clone(), l.reads)).collect()
    }
}

impl std::fmt::Debug for ReadSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ReadSet({})", lock(&self.0.reads).len())
    }
}

impl Osis {
    /// A read-only handle every read through which also keeps a listener in `set`, taken with the
    /// read: nothing written between reading and listening is missed, on any dispatcher. A
    /// listener already in the set is reused. Reads whose answer the node cannot be told of
    /// changing (at another node) fail `Unsupported`; reads with nothing to listen to are not on
    /// a `ReadOnly` at all.
    pub fn tracking(&self, set: &ReadSet) -> ReadOnly {
        let mut o = ReadOnly::clone(self);
        o.tracking = Some(set.0.clone());
        o
    }
}

impl ReadOnly {
    /// The answer of `read` on what the node last published, listened to on a tracking handle as `key`, which names it in
    /// full; `digest` tells its answers apart.
    pub(crate) fn read_answer<A: std::fmt::Debug + 'static>(&self, key: impl FnOnce() -> String, digest: fn(&Result<A>) -> Digest, read: impl Fn(&mut Reader<'_>) -> Result<A> + Send + Sync + 'static) -> Result<A> {
        let Some(set) = self.tracking.as_ref() else { return self.read_local(|r| read(r)) };
        drop(osis_base::costs::span("read: engine"));
        let (v, ra) = (self.shown()?, self.read_as());
        let (a, what) = v.recorded(|| read(&mut ra.at(&self.inner, v.clone())));
        self.tell_found();
        let now = digest(&a);
        let d = &self.inner.dispatch;
        let (key, pass) = (key(), set.pass.load(Ordering::Acquire));
        let id = {
            let mut reads = lock(&set.reads);
            let k = reads.entry(key).or_insert_with(|| {
                let again = Box::new(move |r: &mut Reader<'_>| digest(&read(r)));
                let read = d.follow(|id| Read { id, set: Arc::downgrade(set), ra, again, last: Mutex::new(None) });
                Kept { read, of: Arc::downgrade(&self.inner), pass, reads: 0 }
            });
            *lock(&k.read.last) = Some(now);
            k.reads = if k.pass == pass { k.reads + 1 } else { 1 };
            k.pass = pass;
            k.read.id
        };
        self.took(id, now, what, v.stamp());
        a
    }
}

impl ReadOnly {
    /// Hands over the answer of followed read `id`, made on a view of stamp `at` from what `read` holds. The writer steps
    /// where that moved since the view, and where it ends sooner than the writer next wakes.
    fn took(&self, id: u64, now: Digest, read: osis_base::memo::Recorded, at: u64) {
        let (stands, ends) = self.inner.dispatch.put(id, now, read, at);
        if !stands || ends.is_some_and(|t| self.due().is_none_or(|d| t < d)) {
            self.step_again();
        }
    }
}

/// On the dispatcher: followed read `r` may answer otherwise.
pub(crate) fn reread(inner: &Arc<Inner>, r: &Read) {
    drop(osis_base::costs::span("watch: value read"));
    let db = Osis::internal(inner.clone(), r.ra.acting);
    let Ok(v) = db.shown() else { return tell(&db, r) };
    let (now, what) = v.recorded(|| (r.again)(&mut r.ra.at(inner, v.clone())));
    db.tell_found();
    db.took(r.id, now, what, v.stamp());
    if lock(&r.last).is_some_and(|last| last != now) {
        tell(&db, r);
    }
}

fn tell(db: &Osis, r: &Read) {
    if lock(&r.last).take().is_some()
        && let Some(s) = r.set.upgrade()
    {
        drop(osis_base::costs::span("watch: dispatched"));
        crate::watch::guarded(db, "a tracked read", || (s.on_change)(db));
    }
}

/// The digest of an answer no value is, from its `Debug` text, which shows everything a value, a set of actors, a commit or a role
/// holds.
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

/// The digest of a value read: an error tells itself.
pub(crate) fn value_digest(v: &Result<Option<osis_base::Value>>) -> Digest {
    crate::watch::digest(v).unwrap_or_else(|| digest(v))
}

/// A read of thing `t` named `what`, as a tracking key.
pub(crate) fn thing_key(what: &str, t: Tid) -> String {
    format!("{what} {t}")
}
