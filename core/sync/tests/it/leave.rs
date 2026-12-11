//! Leaving (spec/sync-set.md §3) on a fake ground: the node closure, what this node's
//! keys hold of each unit, the store's units, its sources and passes, and what left the
//! node closure, each a stamped value, so `Leave` follows them as in a node. What it syncs,
//! shreds and releases is recorded.

use osis_base::memo::{Stamped, StampedSet};
use osis_base::Tid;
use osis_base::memo::Feed;
use osis_engine::sync::{Holding, Unit};
use osis_sync::Result;
use osis_sync::leave::{Ground, Leave};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

fn tid(i: u8) -> Tid {
    let mut b = [0u8; 15];
    b[0] = i;
    b[14] = 0x55;
    Tid::from_bytes(b)
}

/// Thing `tid(i)`'s unit: kept for 3 and 8 (the tests keep them in a blind store), else its thing unit.
fn sid(i: u8) -> Unit {
    let t = tid(i);
    if matches!(i, 3 | 8) { Unit::kept(t) } else { Unit::thing(t) }
}

/// Thing `i` owns unit `i`.
#[derive(Default)]
struct Fake {
    closure: Stamped<(), Arc<BTreeSet<Tid>>>,
    /// How this node's keys hold each unit (read: a read secret of its thing held).
    holders: Stamped<Unit, Holding>,
    stored: Stamped<(), BTreeSet<Unit>>,
    /// Units with no source now.
    unsourced: StampedSet<Unit>,
    /// Units an own self-removal waiting for sync has a body under.
    removals: StampedSet<Unit>,
    /// What left the node closure, with the sync units that held it.
    left: BTreeMap<Tid, BTreeSet<Unit>>,
    /// The passes begun so far, and per unit the place of its last complete pass.
    clock: u64,
    passes: Stamped<Unit, u64>,
    /// Units whose complete passes are not run here: each passes at once unless listed.
    passing: StampedSet<Unit>,
    /// This node has joined no account yet (pairing).
    synced: BTreeMap<Unit, Holding>,
    shredded: Vec<Unit>,
    forgot: Vec<Tid>,
    /// Calls of `release`.
    forgettings: u64,
}

impl Ground for Fake {
    /// Every unit of the closure's things and every one this node's keys hold, at each read:
    /// a superset of what entered (one out of the sync set too, as a feed lists one that entered
    /// and left between two reads).
    fn held_added(&mut self, _: &mut Option<Feed<Unit>>) -> Result<Vec<Unit>> {
        let mut ids: BTreeSet<Unit> = self.closure.get(&()).map(|c| c.iter().map(|t| sid(t.as_bytes()[0])).collect()).unwrap_or_default();
        ids.extend(self.holders.keys().copied());
        Ok(ids.into_iter().collect())
    }
    fn sync_held(&mut self, s: &Unit) -> Result<Option<Holding>> {
        let t = s.tid;
        Ok(self.holders.get(s).filter(|_| self.closure.get(&()).is_some_and(|c| c.contains(&t))).copied())
    }
    fn synced(&mut self, s: &Unit) -> Option<Holding> {
        self.synced.get(s).cloned()
    }
    fn set_synced(&mut self, s: &Unit, now: Option<Holding>) -> Result<()> {
        match now {
            Some(h) => self.synced.insert(*s, h),
            None => self.synced.remove(s),
        };
        Ok(())
    }
    fn stored(&mut self) -> Result<BTreeSet<Unit>> {
        Ok(self.stored.get(&()).cloned().unwrap_or_default())
    }
    fn holder(&mut self, s: &Unit) -> Result<Option<Holding>> {
        Ok(self.holders.get(s).copied())
    }
    fn removal_waits(&mut self, s: &Unit) -> Result<bool> {
        Ok(self.removals.contains(s))
    }
    fn sourced(&mut self, s: &Unit) -> bool {
        !self.unsourced.contains(s)
    }
    fn shred(&mut self, s: &Unit) -> Result<()> {
        self.shredded.push(*s);
        Ok(())
    }
    fn left(&mut self) -> Result<BTreeMap<Tid, BTreeSet<Unit>>> {
        Ok(self.left.clone())
    }
    fn release(&mut self, ts: &BTreeSet<Tid>) -> Result<()> {
        self.forgot.extend(ts.iter().copied());
        for t in ts {
            self.left.remove(t);
        }
        self.forgettings += 1;
        Ok(())
    }
    fn pass_seq(&mut self) -> u64 {
        self.clock
    }
    fn passed(&mut self, s: &Unit, since: u64) -> bool {
        !self.passing.contains(s) || self.passes.get(s).is_some_and(|b| *b > since)
    }
}

impl Fake {
    fn closure(&mut self, things: &[u8]) {
        self.closure.insert((), Arc::new(things.iter().map(|i| tid(*i)).collect()));
    }

    fn syncs(&self, s: u8) -> Option<Holding> {
        self.synced.get(&sid(s)).copied()
    }
}

/// A node with things 1..=3 in its closure, 1 and 2 read, 3 kept in a blind store, each with rows in the
/// store.
fn settled() -> (Fake, Leave) {
    let mut g = Fake::default();
    g.closure(&[1, 2, 3]);
    g.holders.insert(sid(1), Holding::Read);
    g.holders.insert(sid(2), Holding::Read);
    g.holders.insert(sid(3), Holding::Unread);
    g.stored.insert((), [sid(1), sid(2), sid(3)].into());
    let mut l = Leave::default();
    l.settle(&mut g).unwrap();
    assert!(g.shredded.is_empty(), "nothing left");
    assert_eq!((g.syncs(1), g.syncs(3)), (Some(Holding::Read), Some(Holding::Unread)), "the sync set is synced");
    (g, l)
}

// spec/sync-set.md §3 (Release; Stopping): a unit whose thing left the node closure stays
// synced until a complete pass begun after it left ends; then its thing is released and its store
// shredded, read or kept in a blind store (nothing to release). With no source it stops at once.
#[test]
fn a_left_unit_stops_after_the_pass_in_flight() {
    let (mut g, mut l) = settled();
    g.passing.insert(sid(1));
    g.passing.insert(sid(3));
    g.clock = 10;
    g.closure(&[2]);
    l.settle(&mut g).unwrap();
    assert!(g.shredded.is_empty() && g.forgot.is_empty(), "the pass in flight first");
    assert_eq!((g.syncs(1), g.syncs(3)), (Some(Holding::Read), Some(Holding::Unread)), "still synced while it waits");
    g.passes.insert(sid(1), 11);
    g.unsourced.insert(sid(3));
    l.settle(&mut g).unwrap();
    assert_eq!((g.forgot.clone(), g.shredded.clone()), (vec![tid(1)], vec![sid(1), sid(3)]));
    assert_eq!((g.syncs(1), g.syncs(3)), (None, None));
    l.settle(&mut g).unwrap();
    assert_eq!(g.shredded.len(), 2, "once");
}

// spec/sync-set.md §3 (Release), spec/keys.md §15 (Own self-removal: it waits until
// out): a unit that left with an own self-removal waiting under it stays
// synced, with no source or after its pass, until the wait ends; then it stops.
#[test]
fn a_left_unit_stops_once_no_own_self_removal_waits_under_it() {
    let (mut g, mut l) = settled();
    g.unsourced.insert(sid(1));
    g.removals.insert(sid(1));
    g.closure(&[2, 3]);
    l.settle(&mut g).unwrap();
    assert!(g.shredded.is_empty(), "the removal waits");
    assert_eq!(g.syncs(1), Some(Holding::Read), "still synced while it waits");
    g.removals.remove(&sid(1));
    l.settle(&mut g).unwrap();
    assert_eq!(g.shredded, vec![sid(1)]);
    assert_eq!(g.syncs(1), None);
}

// spec/sync-set.md §3 (Release): a thing that left the node closure is released once a complete
// pass begun after it left ended for each unit that carried it, at once for one with no
// source; one that left the local part (no sync unit) at once.
#[test]
fn a_thing_is_released_after_the_pass_in_flight() {
    let (mut g, mut l) = settled();
    g.passing.insert(sid(1));
    g.passing.insert(sid(2));
    g.clock = 10;
    g.left.insert(tid(9), [sid(1), sid(2)].into());
    g.left.insert(tid(8), BTreeSet::new());
    l.settle(&mut g).unwrap();
    assert_eq!(g.forgot, vec![tid(8)], "the local part's at once");
    assert_eq!(l.passes_wanted(), BTreeMap::from([(sid(1), 10), (sid(2), 10)]));
    g.passes.insert(sid(1), 11);
    l.settle(&mut g).unwrap();
    assert_eq!(g.forgot, vec![tid(8)], "2's pass in flight still");
    g.unsourced.insert(sid(2));
    l.settle(&mut g).unwrap();
    assert_eq!(g.forgot, vec![tid(8), tid(9)], "no source of 2: no wait");
    assert!(l.passes_wanted().is_empty());
}

// spec/sync-set.md §3 (Release: R back in the node closure before then is kept as it was): a
// thing back before its release waits for nothing more; leaving again, it waits for a complete
// pass begun after it left again, not the first time.
#[test]
fn a_thing_leaving_again_waits_for_a_pass_after_it_left_again() {
    let (mut g, mut l) = settled();
    g.passing.insert(sid(1));
    g.clock = 10;
    g.left.insert(tid(9), [sid(1)].into());
    l.settle(&mut g).unwrap();
    g.left.remove(&tid(9));
    l.settle(&mut g).unwrap();
    assert!(l.passes_wanted().is_empty(), "back: no pass wanted");
    g.passes.insert(sid(1), 15);
    g.clock = 20;
    g.left.insert(tid(9), [sid(1)].into());
    l.settle(&mut g).unwrap();
    assert!(g.forgot.is_empty(), "a pass begun before it left again");
    g.passes.insert(sid(1), 21);
    l.settle(&mut g).unwrap();
    assert_eq!(g.forgot, vec![tid(9)]);
}

// spec/sync-set.md §3 (Release; Stopping), spec/keys.md §15 (Own self-removal): a thing that
// left is not released while an own self-removal waits under a unit that carried it, even with
// no source there.
#[test]
fn a_thing_is_released_only_once_no_own_self_removal_waits() {
    let (mut g, mut l) = settled();
    g.unsourced.insert(sid(1));
    g.removals.insert(sid(1));
    g.left.insert(tid(9), [sid(1)].into());
    l.settle(&mut g).unwrap();
    assert!(g.forgot.is_empty(), "the removal waits");
    g.removals.remove(&sid(1));
    l.settle(&mut g).unwrap();
    assert_eq!(g.forgot, vec![tid(9)]);
}

// spec/sync-set.md §3 (Release: R back in the node closure before then is kept as it was): a leaving unit listed
// again is neither forgotten nor shredded.
#[test]
fn synced_again_before_it_stops_keeps_it() {
    let (mut g, mut l) = settled();
    g.passing.insert(sid(1));
    g.closure(&[2, 3]);
    l.settle(&mut g).unwrap();
    g.closure(&[1, 2, 3]);
    l.settle(&mut g).unwrap();
    assert!(!l.waits(&sid(1)));
    g.passes.insert(sid(1), 1);
    l.settle(&mut g).unwrap();
    assert!(g.shredded.is_empty() && g.forgot.is_empty());
    assert_eq!(g.syncs(1), Some(Holding::Read));
    assert_eq!(l.judged(), 1, "judged once while it left, not after");
}

// spec/sync-set.md §3 (Stopping; lowering from read to sync is no release): a node removed
// by another holds no secret of the thing: a read unit that left with no secret of its thing
// held is shredded at once, nothing forgotten; lowered to kept in a blind store it is not shredded.
#[test]
fn removed_stops_at_once_lowered_is_no_leaving() {
    let (mut g, mut l) = settled();
    g.holders.remove(&sid(1));
    g.holders.insert(sid(2), Holding::Unread);
    l.settle(&mut g).unwrap();
    assert_eq!(g.shredded, vec![sid(1)]);
    assert!(g.forgot.is_empty());
    assert_eq!((g.syncs(1), g.syncs(2)), (None, Some(Holding::Unread)));
}

// spec/sync-set.md §3 (on stopping): at a start, a unit whose rows the store holds outside the
// sync set, still held by this node's keys, left while the node was down: it is synced and waits
// as any leaving one, read or kept in a blind store; another's rows (a unit this node only deposits to: no key
// of it held) are left alone.
#[test]
fn a_start_finds_what_left_while_down() {
    let mut g = Fake::default();
    g.closure(&[2]);
    for (i, h) in [(1, Holding::Read), (2, Holding::Read), (8, Holding::Unread)] {
        g.holders.insert(sid(i), h);
    }
    g.stored.insert((), [sid(1), sid(2), sid(7), sid(8)].into());
    g.passing.insert(sid(8));
    let mut l = Leave::default();
    l.settle(&mut g).unwrap();
    assert_eq!((g.forgot.clone(), g.shredded.clone()), (vec![tid(1)], vec![sid(1)]));
    assert_eq!((g.syncs(7), g.syncs(8)), (None, Some(Holding::Unread)), "8 waits, synced");
    g.passes.insert(sid(8), 1);
    l.settle(&mut g).unwrap();
    assert_eq!(g.shredded, vec![sid(1), sid(8)]);
}

// spec/sync-set.md §3 (Stopping): a read unit whose holder went (its secrets lost, or a role
// commit on its thing uncounted for want of its lists) waits only for the pass in flight, then
// stops, nothing released; with no source, at once. A holder back before then keeps it.
#[test]
fn a_lost_holder_waits_only_for_the_pass_in_flight() {
    for case in ["pass", "no source", "back"] {
        let (mut g, mut l) = settled();
        g.passing.insert(sid(1));
        g.clock = 10;
        g.holders.remove(&sid(1));
        l.settle(&mut g).unwrap();
        assert!(g.shredded.is_empty() && g.syncs(1) == Some(Holding::Read), "{case}: the pass in flight first");
        match case {
            "pass" => _ = g.passes.insert(sid(1), 11),
            "no source" => _ = g.unsourced.insert(sid(1)),
            _ => _ = g.holders.insert(sid(1), Holding::Read),
        }
        l.settle(&mut g).unwrap();
        if case == "back" {
            assert!(g.shredded.is_empty() && !l.waits(&sid(1)), "{case}: kept as it was");
            continue;
        }
        assert_eq!(g.shredded, vec![sid(1)], "{case}: lost, no further wait");
        assert!(g.forgot.is_empty() && g.syncs(1).is_none(), "{case}");
    }
}
