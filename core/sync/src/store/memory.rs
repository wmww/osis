//! The store's memory part beside its rows (spec/sync-store.md §5, spec/sync-streams.md §3): the
//! memory part of the node log (ordered by a counter of its own, no position), what a held
//! ephemeral blob costs, the charges ephemeral entries make, and the store's feeds. Ephemeral
//! entries themselves, their tombstones, bytes and index rows, and the rows a connection keeps
//! while it lasts, are the memory store's rows (`Inner::ram`). All of it is lost at a restart. Its reads and
//! writes stamp `stamps`, so a memo may read it.

use super::rows::Source;
use osis_engine::sync::Unit;
use osis_base::format::MAX_DRIFT_MS;
use osis_base::memo::Stamps;
use osis_base::{BlobId, Tid, Time};
use std::collections::{BTreeMap, BTreeSet};

/// What a `BTreeMap<K, V>` element holds: twice its key and value (B-tree nodes at worst half
/// full).
const fn slot<K, V>() -> u64 {
    2 * (size_of::<K>() + size_of::<V>()) as u64
}

/// What a memory log event holds (`Memory::held`): its log, slot and counter elements, and once
/// it is a removal its aging element.
pub(crate) const EVENT: u64 = slot::<(Unit, u64), (BlobId, Option<Time>)>() + slot::<(Unit, BlobId), u64>() + slot::<u64, Unit>();
pub(crate) const REMOVAL: u64 = EVENT + slot::<(Time, Unit, BlobId), ()>();

/// The stamp key of S's memory log.
#[derive(Hash)]
struct Listing<'a>(&'a Unit);

#[derive(Clone, Default)]
pub(crate) struct Memory {
    /// The memory log: per S, by counter, an entry added (`None`) or removed at a time.
    log: BTreeMap<(Unit, u64), (BlobId, Option<Time>)>,
    /// Each entry's latest memory log event.
    slot: BTreeMap<(Unit, BlobId), u64>,
    /// The memory log by counter alone: which units moved past a mark (`since`).
    by_n: BTreeMap<u64, Unit>,
    pub next: u64,
    /// Removal events by when they were made, for the sweep.
    aging: BTreeSet<(Time, Unit, BlobId)>,
    /// What a blob of a held ephemeral commit from another node costs held here, past its bytes
    /// (`Engine::memory_charge`; spec/sync-compaction.md §2 Caps): every entry naming it, under
    /// any unit, counts the larger. Kept while an entry names the blob.
    pub estimate: BTreeMap<BlobId, u64>,
    /// Bytes charged to each source by ephemeral entries.
    pub charges: BTreeMap<Source, u64>,
    pub stamps: Stamps,
    /// Every entry added, removed, or whose wrap, stamp or deposited flag changed, durable or in
    /// memory: a `Feed<(Unit, BlobId)>` over it is a reader's cursor of entries to judge
    /// (deposits, the store's parked entries).
    pub fed: Stamps,
    /// Every unit shredded (`Store::shred`): a `Feed<Unit>` over it tells the modules that
    /// keep S in memory per record (opens, streams) to drop it.
    pub shreds: Stamps,
    /// Every unit kept unread whose head came back within its keys (`Store::set_unheld`
    /// false after true): a `Feed<Unit>` over it tells streams to fetch S anew.
    pub anew: Stamps,
    /// The units this node syncs (`Store::set_holdings`), each moved one fed: a
    /// `Feed<Unit>` over it is a module's cursor of what to follow anew (`set::SyncsFollow`).
    pub syncs: Stamps,
    /// Every blob no entry names any more, durable or in memory: a `Feed<BlobId>` over it tells
    /// the store's follow that a commit's last carrier may have gone (spec/commits.md §4 Pending
    /// storage).
    pub unnamed: Stamps,
}

impl Memory {
    /// Logs entry `b` of S added (`gone` none) or removed at `gone`, over its earlier event.
    pub(crate) fn event(&mut self, s: &Unit, b: &BlobId, gone: Option<Time>) {
        self.unlog(s, b);
        self.next += 1;
        self.log.insert((*s, self.next), (*b, gone));
        self.by_n.insert(self.next, *s);
        self.slot.insert((*s, *b), self.next);
        if let Some(at) = gone {
            self.aging.insert((at, *s, *b));
        }
    }

    /// Bytes these maps hold (`slot` each element): with the memory store's
    /// (`osis_store::Store::memory_held`), what the memory part holds. O(1).
    pub(crate) fn held(&self) -> u64 {
        fn of<K, V>(m: &BTreeMap<K, V>) -> u64 {
            m.len() as u64 * slot::<K, V>()
        }
        let aging = self.aging.len() as u64 * slot::<(Time, Unit, BlobId), ()>();
        of(&self.log) + of(&self.slot) + of(&self.by_n) + aging + of(&self.estimate) + of(&self.charges)
    }

    /// Drops entry `b` of S's event (an expiry serves none).
    pub(crate) fn unlog(&mut self, s: &Unit, b: &BlobId) {
        if let Some(old) = self.slot.remove(&(*s, *b)) {
            self.log.remove(&(*s, old));
            self.by_n.remove(&old);
        }
        self.stamps.wrote(&Listing(s), true);
    }

    /// The blobs of S's entries present, oldest event first.
    pub(crate) fn present(&self, s: &Unit) -> impl Iterator<Item = BlobId> + '_ {
        self.log.range((*s, 0)..=(*s, u64::MAX)).filter(|(_, (_, gone))| gone.is_none()).map(|(_, (b, _))| *b)
    }

    /// Drops S's log (leaving S).
    pub(crate) fn forget(&mut self, s: &Unit) {
        self.log.retain(|(x, _), _| x != s);
        self.by_n.retain(|_, x| x != s);
        self.slot.retain(|(x, _), _| x != s);
        self.stamps.wrote(&Listing(s), true);
    }

    /// The memory log of S after counter `after`: each entry's latest event, `true` while present.
    pub(crate) fn events(&self, s: &Unit, after: u64, max: usize) -> (Vec<(u64, BlobId, bool)>, u64) {
        self.stamps.read(&Listing(s));
        let v: Vec<_> = self.log.range((*s, after.saturating_add(1))..=(*s, u64::MAX)).take(max).map(|((_, n), (b, gone))| (*n, *b, gone.is_none())).collect();
        let last = v.last().map_or(after.max(self.next), |e| e.0);
        (v, last)
    }

    /// The memory log's events after counter `after`, each with its unit: O(those).
    pub(crate) fn since(&self, after: u64) -> Vec<(u64, Unit)> {
        self.by_n.range(after.saturating_add(1)..).map(|(n, s)| (*n, *s)).collect()
    }

    /// Sweeps removal events past `MAX_DRIFT`; whether any.
    pub(crate) fn sweep(&mut self, now: Time) -> bool {
        let mut acted = false;
        while let Some(&(t, s, b)) = self.aging.first() {
            if t.0.saturating_add(MAX_DRIFT_MS) > now.0 {
                break;
            }
            self.aging.pop_first();
            if let Some(n) = self.slot.get(&(s, b)).copied()
                && self.log.get(&(s, n)).is_some_and(|(_, g)| *g == Some(t))
            {
                self.unlog(&s, &b);
            }
            acted = true;
        }
        acted
    }

    pub(crate) fn next_due(&self) -> Option<Time> {
        self.aging.first().map(|x| Time(x.0.0.saturating_add(MAX_DRIFT_MS)))
    }
}
