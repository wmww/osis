//! How the engine's work runs: reads, transactions with their end (`Engine::run_tx`), writer steps with theirs
//! (`Engine::step_end`), what lands together, and a batch of units of which one may fault (`Engine::take_units`).
//! notes/engine.md, Transactions and rollback.

use super::maps::Indexed;
use super::{Engine, State, Tx, blobs, edits, index, listing};
use crate::error::{Error, Result};
use osis_base::memo;

/// `r`, then `f` while `r` is `Ok` (`f`'s error in its place): a transaction's end work, a step at a time.
fn then<T, U>(r: Result<T>, f: impl FnOnce() -> Result<U>) -> Result<T> {
    r.and_then(|v| f().map(|_| v))
}

/// `r`, the outcome of work that rests on the store and blob reads since `reads`: a read that
/// failed in it is the outcome, whatever the work made of the failure (an answer, a fault).
pub(crate) fn sound<T>(reads: &osis_store::Reads, r: Result<T>) -> Result<T> {
    reads.sound().map_err(Error::from).and(r)
}

/// The transaction's end, steps 1 and 2 (notes/engine.md): the flows while their writes bring
/// things into the node closure.
fn end_flows<T>(tx: &mut Tx<'_>, mut r: Result<T>) -> Result<T> {
    // what fell to a lowering and this node had in time gets its vouch (spec/validity.md §1.8),
    // on what the node closure holds as this transaction leaves it (a node writes only
    // what it holds, spec/sync-set.md §2 Writing). The flows' own writes may bring
    // things into the node closure (a vouch makes the content it names
    // valid, strongs included): what waits for them joins and the flows run again,
    // until nothing enters.
    let mut flows = osis_base::loop_guard::LoopGuard::new("Engine::run (the flows' writes bringing things into the node closure)");
    while r.is_ok() && !tx.txn.is_memory() {
        r = then(r, || crate::closure::settle(tx));
        // the keys the seals held give, which paths open by and what is drawn from them is judged by
        r = then(r, || crate::keys::open::settle(tx).map(drop));
        // the pend table's acts: what waits to see a thing enter the node closure joins as it
        // enters (spec/commits.md §4 Outside the node closure), and whatever else moved a stored
        // copy's verdict in this transaction, the closure settled again
        let mut guard = osis_base::loop_guard::LoopGuard::new("Engine::run (what waits for things entering the node closure)");
        // each round wakes what things newly entered hold back, a thing entering as a commit
        // pending at the start applies: rounds by those, not by what is left pending
        let pending = tx.core.ix.pending.len() as u64;
        while r.is_ok() {
            match crate::apply::take_due(tx) {
                Ok(0) => break,
                Ok(n) => {
                    r = then(r, || Ok(guard.round(n, || (pending + 2, format!("{pending} pending at the start")))?));
                    r = then(r, || crate::closure::settle(tx));
                    r = then(r, || crate::keys::open::settle(tx).map(drop));
                }
                Err(e) => r = Err(e),
            }
        }
        // a commit pends only while carried (spec/commits.md §4 Pending storage)
        r = then(r, || crate::apply::carriers::settle(tx));
        r = then(r, || crate::flows::vouches::write_owed(tx));
        r = then(r, || crate::closure::settle(tx));
        if r.is_err() || !crate::closure::entering(tx) {
            break;
        }
        // each round brings a thing in
        r = then(r, || Ok(flows.round((), || {
            let held = tx.core.ix.closure.things().count() as u64;
            (held + 2, format!("{held} things in the node closure"))
        })?));
    }
    r
}

/// The transaction's end, steps 3 and 4 (notes/engine.md): invalid bodies, settings, re-judging,
/// asks and covers; then destructions and what nothing held needs any more.
fn end_drops<T>(tx: &mut Tx<'_>, mut r: Result<T>) -> Result<T> {
    // the drop table's acts (`retention::drops`): a body judged invalid goes at the end of the
    // transaction that judged it (spec/history.md §10 Invalid), after this node vouched
    // for what it had in time, and a drop no reason holds any more is fetched again; a memory
    // transaction acts on memory parts only
    r = then(r, || crate::retention::drops::settle(tx));
    // each history cursor where its verdict stands, made or gone as its aspect turns dated or not
    // (`retention::leaving`; again in step 5, after the rows are dated)
    r = then(r, || crate::retention::leaving::settle(tx));
    // what the steps above marked stale is judged, and the drops it moved acted on, in this
    // transaction
    r = then(r, || crate::retention::drops::settle(tx));
    r = then(r, || crate::waits::missing::settle(tx));
    // the entries owed opening again, named for sync (`waits::redeliver`)
    r = then(r, || crate::waits::redeliver::settle(tx));
    if !tx.txn.is_memory() {
        // the tables below read the held writes from the rows
        r = then(r, || crate::retention::bounds::settle_changed(tx));
        r = then(r, || crate::retention::replace::wake_covers(tx));
    }
    r = then(r, || crate::retention::settle_none(tx));
    // what turns an aspect due for the compaction trigger without a write (`retention::compact`)
    r = then(r, || crate::retention::compact::settle(tx));
    // the re-snapshots owed and due, each written in a step (`retention::resnapshots`)
    r = then(r, || crate::retention::resnapshots::settle(tx));
    // destructions and what nothing held needs any more, each letting more go
    // (`retention::needed`), judged on the node closure as it stands
    let mut guard = osis_base::loop_guard::LoopGuard::new("retention::needed (what nothing held needs)");
    while r.is_ok() && !tx.txn.is_memory() {
        if !crate::retention::needed::may_be_due(tx.core) {
            break;
        }
        r = then(r, || crate::closure::settle(tx));
        let mut acted = Vec::new();
        r = r.and_then(|v| crate::retention::needed::settle(tx).map(|w| {
            acted = w;
            v
        }));
        if acted.is_empty() {
            break;
        }
        // each thing acts at most four times (destroyed or back, a wait noted, gone or stripped, its wait dropped)
        let n = tx.core.tables.needed.as_ref().map_or(0, |t| t.len() as u64);
        r = then(r, || Ok(guard.round(acted, || (4 * n + 4, format!("{n} things")))?));
    }
    if !tx.txn.is_memory() {
        r = then(r, || crate::actors::settle(tx));
    }
    then(r, || crate::retention::drops::settle(tx))
}

/// The transaction's end, step 5 (notes/engine.md): what follows every change above, settled
/// and stored.
fn end_settle<T>(tx: &mut Tx<'_>, mut r: Result<T>) -> Result<T> {
    r = then(r, || crate::retention::persist_gone(tx));
    // the listing bounds the clock passed, told (`listing::Ends`), a fire's versions refolded
    r = then(r, || listing::settle_ends(tx));
    r = then(r, || edits::settle(tx));
    // freed links judged once every rebuild ran: a walked one keeps no key here
    r = then(r, || crate::retention::freed::settle(tx));
    r = then(r, || crate::retention::names::settle(tx));
    r = then(r, || crate::apply::settle_forgotten(tx));
    r = then(r, || crate::retention::handed::settle(tx));
    // the node closure follows every change above (spec/sync-set.md §2), and holds
    // what this transaction made
    r = then(r, || crate::closure::settle(tx).and_then(|()| crate::closure::check_written(tx)));
    // what stopped pending above loses its carriers
    if !tx.txn.is_memory() {
        r = then(r, || crate::apply::carriers::settle(tx));
    }
    // the blob waits of what pends no more go (`apply::walks::settle`)
    crate::apply::walks::settle(tx);
    // the held writes follow every change of what is held above, so a verdict reads them from
    // the rows (`bounds::settle_changed`); then the history rows
    r = then(r, || crate::retention::bounds::settle_changed(tx));
    r = then(r, || crate::retention::leaving::date_due(tx));
    // the cursors follow the rows dated last
    r = then(r, || crate::retention::leaving::settle(tx));
    tx.core.work.dating = Default::default();
    r
}

/// The transaction's end, step 6 (notes/engine.md): what the steps above settled, stored.
fn end_store<T>(tx: &mut Tx<'_>, mut r: Result<T>) -> Result<T> {
    // each aspect a changed commit has a part on moves its ground mark (`per_unit::ground`)
    if !tx.txn.is_memory() {
        r = then(r, || {
            crate::per_unit::ground::settle(tx);
            Ok(())
        });
    }
    // every state written above stored in its form (`Tx::settle_states`)
    r = then(r, || tx.settle_placements().and_then(|()| tx.settle_states()));
    let flipped = std::mem::take(&mut tx.core.work.flipped);
    if !flipped.is_empty() {
        tx.core.events.queue(crate::events::Event::Changed { cause: crate::events::Cause::Validity, changed: flipped.into_iter().collect() });
    }
    r = then(r, || listing::tell_changed(tx));
    r
}

impl Engine {
    /// Takes `units` (the pieces of work a transaction does: a commit arriving or woken, a tick's
    /// timer, a record learned) in one transaction, `take` doing a list of them. A fault there
    /// (`Error::is_fault`: this build's, never a store failure) is a unit's: each is taken again
    /// alone, in a transaction of its own (`Core::alone`), and one that faults so is set aside (`aside`,
    /// given the fault): its work is left undone until the next open, and the app told. A fault
    /// no unit brings alone is told as well. The outputs of the transactions that committed.
    /// `taken`: the units were taken out of memory outside the transaction (what woke pending
    /// commits, `apply::waits::wake`; loose records come to be awaited): an error left from here
    /// (a store failure, an `aside` failing) closes the node (`shut`), so what was taken is
    /// derived again at the next open, never lost while the node stays up (spec/commits.md §4:
    /// every arrival that applies examines again what waits for it).
    pub(crate) fn take_units<U: Clone, T>(&mut self, units: Vec<U>, taken: bool, mut take: impl FnMut(&mut Tx<'_>, Vec<U>) -> Result<T>, aside: impl FnMut(&mut Engine, U, Error) -> Result<()>) -> Result<Vec<T>> {
        self.in_step(|e| {
            let r = match e.run(|tx| take(tx, units.clone())) {
                Err(err) if err.is_fault() => e.split_units(units, err, Error::is_fault, take, aside),
                r => r.map(|v| vec![v]),
            };
            e.shut |= taken && r.is_err();
            r
        })
    }

    /// `f` taking one unit alone (`Core::alone`).
    pub(crate) fn alone<T>(&mut self, f: impl FnOnce(&mut Engine) -> T) -> T {
        let was = std::mem::replace(&mut self.core.alone, true);
        let r = f(self);
        self.core.alone = was;
        r
    }

    /// `take_units` past a transaction taking `units` together that failed for `fault`: each
    /// taken alone (`alone`), set aside where that fails as `aside_if` says.
    pub(crate) fn split_units<U: Clone, T>(&mut self, units: Vec<U>, fault: Error, aside_if: fn(&Error) -> bool, mut take: impl FnMut(&mut Tx<'_>, Vec<U>) -> Result<T>, mut aside: impl FnMut(&mut Engine, U, Error) -> Result<()>) -> Result<Vec<T>> {
        // one unit too: taken together it did the work of the commits it woke
        let mut out = Vec::new();
        let mut told = false;
        for u in units {
            match self.alone(|e| e.run(|tx| take(tx, vec![u.clone()]))) {
                Ok(v) => out.push(v),
                Err(e) if aside_if(&e) => {
                    aside(self, u, e)?;
                    told = true;
                }
                Err(e) => return Err(e),
            }
        }
        if !told {
            crate::apply::tell_fault(&mut self.core, None, Vec::new(), &fault);
        }
        Ok(out)
    }

    /// A writer step begins (a transaction, a follow, a timer): the writer's time set to the
    /// wall clock, at which everything the step judges and stamps is (`Core::now`). The time.
    pub(crate) fn step_to_now(&mut self) -> u64 {
        let now = self.wall().0;
        self.core.time.set(now);
        self.core.mono = self.clock.mono();
        now
    }

    /// While the guard lives, this thread judges at the later of the wall clock and the writer's
    /// time (`memo::Clock::judging`), as a read on a view does (`View`): the writer's time and
    /// wakes stay as they are. None inside a computation, which judges at its own time.
    pub(crate) fn judging(&self) -> Option<memo::Judging> {
        (!memo::computing()).then(|| self.core.time.judging(self.wall().0.max(self.core.time.writer())))
    }

    /// `f` over the stamped state, judged as a read is (`judging`): `View`'s reads of the state
    /// alone, on the live state.
    pub(crate) fn judged<T>(&self, f: impl FnOnce(&State) -> T) -> T {
        let _j = self.judging();
        f(&self.core.st)
    }

    /// `f` judged as a read is (`judging`).
    pub(crate) fn judging_now<T>(&mut self, f: impl FnOnce(&mut Engine) -> T) -> T {
        let _j = self.judging();
        f(self)
    }

    /// What `f` returns, run as a read: in a store transaction dropped after, and whatever `f`
    /// changed in memory undone (`Core::rollback_to`), so it changes nothing. A read does none
    /// of a transaction's end work (`run`): that work follows changes, and a read keeps none.
    /// Caches it filled stay (they hold what is stored). Only for an `f` that changes nothing it
    /// should keep: a change (a lazy take-up) would be undone, dropping every cache, at each call,
    /// so a debug build panics at one that changed anything it undoes, the store or blobs.
    pub(crate) fn read<T>(&mut self, f: impl FnOnce(&mut Tx<'_>) -> Result<T>) -> Result<T> {
        self.judging_now(|e| e.read_now(f))
    }

    /// `read` at the time this thread judges at.
    fn read_now<T>(&mut self, f: impl FnOnce(&mut Tx<'_>) -> Result<T>) -> Result<T> {
        let _s = osis_base::costs::span("read");
        self.open_check()?;
        let reads = osis_store::Reads::start();
        let stretch = memo::Undoable::start();
        let start = self.core.mark();
        let txn = self.store.transaction(&mut self.store_rng)?;
        let mut tx = Tx { txn, blobs: blobs::Cipher::new(&*self.blobs, &self.blob_stamps), core: &mut self.core, rng: &mut *self.rng, bound: None, held_pages: Default::default() };
        let r = sound(&reads, f(&mut tx));
        // a read that changed something would have its change undone, and every cache dropped, at
        // every call
        #[cfg(debug_assertions)]
        {
            let mut moved = tx.core.moved_since(&start);
            moved.extend(tx.txn.wrote().then_some("store"));
            moved.extend(tx.blobs.changed().then_some("blobs"));
            assert!(moved.is_empty(), "Engine::read changed {moved:?}");
        }
        drop(tx);
        self.core.rollback_to(start);
        stretch.end(true);
        r
    }

    /// Runs `f` in one store transaction; events go out once it is durable. The outermost
    /// transaction of a writer step ends the step (`end_step`), committed or not, and lands with
    /// it. `Err` only where the transaction did not land, or its outcome is unknown
    /// (`Store(Unknown)`).
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn run<T>(&mut self, f: impl FnOnce(&mut Tx<'_>) -> Result<T>) -> Result<T> {
        #[cfg(debug_assertions)]
        let caller = std::panic::Location::caller();
        self.in_step(|e| e.run_tx(f, #[cfg(debug_assertions)] caller))
    }

    /// What this node commits from now on is seen by what follows, but nothing is durable, and no
    /// event sent, until `land`: a sync step's (notes/sync-driver.md, The step), or an engine
    /// call's of its own (`landing`).
    pub fn stage(&mut self) {
        self.store.stage();
        self.core.events.stage();
    }

    /// Makes what was committed since `stage` durable, in this store and the ciphertext store at
    /// once, all or none. A failure closes the node, and a node closed since lands nothing: a
    /// commit that failed may be in one store alone, and what followed it in memory is lost.
    pub fn land(&mut self) -> Result<()> {
        let r = match self.shut {
            true => Err(osis_store::Error::Broken),
            false => self.blobs.land(&mut self.store, &mut self.store_rng),
        };
        self.shut |= r.is_err();
        self.core.events.landed(r.is_ok());
        Ok(r?)
    }

    /// `f`, what it commits landing at its end, or with the call it runs inside. What `f`
    /// committed lands though `f` fails, unless that closed the node: each transaction stands
    /// alone.
    pub(super) fn landing<T>(&mut self, f: impl FnOnce(&mut Engine) -> Result<T>) -> Result<T> {
        if self.store.staging() || self.closed() {
            return f(self);
        }
        self.stage();
        let r = f(self);
        let landed = self.land();
        r.and_then(|v| landed.map(|()| v))
    }

    /// Begins a delivery's batch, one input: this node trusts nothing of what the writer steps take until `end_batch`
    /// (spec/validity.md §5.1), and writes nothing of its own until then (`own`).
    pub fn begin_batch(&mut self) {
        self.core.batch = true;
    }

    /// Ends a delivery's batch (`begin_batch`): what stands is trusted, and what this node owes of its own is written
    /// (`write_own`). Whether anything ran.
    pub fn end_batch(&mut self) -> Result<bool> {
        self.core.batch = false;
        self.landing(Engine::batch_ends)
    }

    /// The end of a batch (`Core::batch_ends`), then this node's own writes.
    fn batch_ends(&mut self) -> Result<bool> {
        let moved = !self.partway() && self.core.batch_ends();
        self.core.own_owed.ends |= moved;
        self.write_own()
    }

    /// `f` as one writer step: its transactions end no step of their own, the step ends once
    /// `f` returns, whatever it returns (`step_end`). A caller that takes a transaction's fault
    /// as its own (`take_units`, `tick`, an ingest) runs so: a fault of the step's end is none of
    /// its transactions'.
    pub(crate) fn in_step<T>(&mut self, f: impl FnOnce(&mut Engine) -> Result<T>) -> Result<T> {
        self.landing(|e| {
            e.depth += 1;
            let r = f(e);
            e.depth -= 1;
            e.end_step();
            r
        })
    }

    /// `step_end`, its failure the node's (`after_commit`). A step whose work failed ends too:
    /// what its rollback left due (a walk taken on in it, put back) is taken there, so no work
    /// waits for a later step. None on a closed node.
    fn end_step(&mut self) {
        if self.closed() {
            return;
        }
        let r = self.step_end();
        self.after_commit(r);
    }

    /// The outcome of work after a call's commit landed: a failure is the node's, never the
    /// call's (a store failure closes the node: what the work took out of memory is derived again
    /// at the next open; a fault is told).
    pub(crate) fn after_commit(&mut self, r: Result<()>) {
        let Err(e) = r else { return };
        self.shut |= e.is_store();
        if e.is_fault() {
            crate::apply::tell_fault(&mut self.core, None, Vec::new(), &e);
            self.core.events.flush();
        }
    }

    /// The end of a writer step (the outermost `run`, or a move between transactions,
    /// `moved_between`): the tables whose acts run outside a transaction act while any is due
    /// (`settle_outside`), whichever entry point began the step; then, outside a delivery's
    /// batch, the step's own writes (`write_own`). In a transaction taking one unit alone
    /// (`Core::alone`), the step's end is no part of that unit.
    fn step_end(&mut self) -> Result<()> {
        if self.depth > 0 {
            return Ok(());
        }
        self.depth += 1;
        let was = std::mem::replace(&mut self.core.alone, false);
        let r = self.settle_outside();
        self.core.alone = was;
        self.depth -= 1;
        // the step is a batch of its own outside a delivery's
        r.and_then(|()| self.batch_ends().map(drop))
    }

    /// What sync states between transactions moved (`Engine::passes_in_flight`,
    /// ...): a transaction runs where a table acting at a transaction's end may be due, and the
    /// step ends (`step_end`).
    pub(crate) fn moved_between(&mut self) -> Result<()> {
        match self.core.tables.may_be_due() {
            true => self.run(|_| Ok(())),
            false => self.landing(|e| {
                e.end_step();
                Ok(())
            }),
        }
    }

    /// `run`'s transaction.
    fn run_tx<T>(&mut self, f: impl FnOnce(&mut Tx<'_>) -> Result<T>, #[cfg(debug_assertions)] caller: &std::panic::Location<'_>) -> Result<T> {
        let _s = osis_base::costs::span("tx");
        // debug builds: what the transaction notes (`osis_base::trace`) is tagged if it rolls back
        #[cfg(debug_assertions)]
        let trace_mark = osis_base::trace::len();
        self.open_check()?;
        let now = self.step_to_now();
        let _after;
        debug_assert!(!self.core.ix.unstored(), "a stored fact changed outside a transaction: its row is never written");
        // changes made outside a transaction are not this one's to undo
        self.core.committed();
        // partway through an input past a writer step's outermost transaction (`own`)
        self.core.work.own_wait = self.core.batch || self.depth > 1;
        // a rolled-back transaction leaves what a computation running it read as it was
        // (`memo::Undoable`: the indexes and the store are put back whole)
        let reads = osis_store::Reads::start();
        let undoable = memo::Undoable::start();
        let start = self.core.mark();
        // debug builds: whether the transaction changed a state or a part
        #[cfg(debug_assertions)]
        let mut changed = false;
        // debug builds: how many commits it changed
        #[cfg(debug_assertions)]
        let mut commits_changed = 0u64;
        // debug builds: whether the transaction was durable (the index check after it)
        #[cfg(debug_assertions)]
        let mut durable = false;
        // its commit failed: one store may hold it and the other not (`land`)
        let mut torn = false;
        let r = match self.store.transaction(&mut self.store_rng) {
            Ok(txn) => {
                let mut tx = Tx { txn, blobs: blobs::Cipher::new(&*self.blobs, &self.blob_stamps), core: &mut self.core, rng: &mut *self.rng, bound: None, held_pages: Default::default() };
                // the persisted index follows the in-memory indexes in the same transaction
                let mut r = sound(&reads, f(&mut tx));
                // a memo running `f` reads what `f` reads: the transaction's own work around it
                // (its end's follow-ups, persisting, checks) is no part of `f`'s answer
                _after = memo::Unrecorded::start();
                // the end's steps run in a fixed order, and a later step's acts may move what an
                // earlier table read: a durable transaction runs them again until no verdict's
                // input moved and nothing entered the node closure, so it leaves no table a key
                // due
                let mut ends = osis_base::loop_guard::LoopGuard::new("Engine::run (the transaction's end, to a fixpoint over the verdict tables)");
                loop {
                    r = sound(&reads, end_flows(&mut tx, r));
                    r = sound(&reads, end_drops(&mut tx, r));
                    r = sound(&reads, end_settle(&mut tx, r));
                    let moved = tx.core.tables.moved();
                    // a memory transaction acts on memory parts alone, leaving the rest to the
                    // next durable one
                    if r.is_err() || tx.txn.is_memory() || (moved.is_empty() && !crate::closure::entering(&tx)) {
                        break;
                    }
                    // it ends (notes/engine.md, The transaction's end): each round past the
                    // first follows an act of a later step, and with no bytes arriving each act
                    // loses held data, takes a pending copy in, or writes an owed own commit:
                    // rounds by the commits held and pending, which the own writes grow
                    r = then(r, || Ok(ends.round(moved, || {
                        let n = (tx.core.ix.commits.len() + tx.core.ix.pending.len()) as u64;
                        (n + 2, format!("{n} commits held and pending"))
                    })?));
                }
                #[cfg(debug_assertions)]
                {
                    durable = !tx.txn.is_memory();
                }
                r = end_store(&mut tx, r);
                #[cfg(debug_assertions)]
                if r.is_ok() {
                    commits_changed = tx.core.ix.commits.before().len() as u64;
                    match crate::apply::check_rebuilt(&mut tx) {
                        Ok(c) => changed = c && !tx.txn.is_memory(),
                        Err(e) => r = Err(e),
                    }
                }
                let persisted = {
                    let _s = osis_base::costs::span("tx: persist index");
                    then(then(r, || crate::sides::persist(&mut tx)), || index::persist(&mut tx))
                };
                match sound(&reads, persisted) {
                    Ok(v) => {
                        let Tx { txn, mut blobs, .. } = tx;
                        let _s = osis_base::costs::span("tx: store commit");
                        let r = blobs.commit().and_then(|()| txn.commit().map_err(Error::from));
                        drop(blobs);
                        torn = r.is_err();
                        r.map(|()| v)
                    }
                    Err(e) => {
                        self.shut |= tx.blobs.closed();
                        Err(e)
                    }
                }
            }
            Err(e) => Err(e.into()),
        };
        self.shut |= torn;
        match r {
            Ok(v) => {
                undoable.end(false);
                self.core.committed();
                let work = std::mem::take(&mut self.core.work);
                for t in work.fell {
                    self.core.fell.insert(t);
                    self.core.fell.remove(&t);
                }
                if work.own_wait {
                    self.core.own_partway += work.own_made;
                }
                // the node closure is settled as of a committed transaction (a rolled-back one
                // undid its settle)
                self.core.events.flush();
                #[cfg(debug_assertions)]
                {
                    self.checks.committed(now, changed, commits_changed);
                    if durable && self.checks.each_tx() {
                        self.check_index();
                    }
                }
                Ok(v)
            }
            Err(e) => {
                self.core.forget_reach_since(&start);
                self.core.rollback_to(start);
                undoable.end(true);
                #[cfg(debug_assertions)]
                {
                    osis_base::trace::mark_since(trace_mark, " (rolled back)");
                    osis_base::trace::note(|| format!("tx rolled back at {}:{}: {e:?} ({e})", caller.file().rsplit("src/").next().unwrap_or(caller.file()), caller.line()));
                    self.checks.rolled_back();
                }
                Err(e)
            }
        }
    }
}
