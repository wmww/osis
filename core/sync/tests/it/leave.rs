//! Leaving (spec/sync-set.md §3, spec/keys.md §12) on a fake ground: how each unit is to be held, the
//! store's units, its sources and passes, what left the node closure and what read was lost, each a
//! stamped value, so `Leave` follows them as in a node. What it syncs, drops, shreds and releases is
//! recorded.

use osis_base::memo::{Stamped, StampedSet};
use osis_base::{Tid, Time};
use osis_engine::sync::{Holding, Lost, Unit};
use osis_sync::Result;
use osis_sync::leave::{Ground, Leave};
use std::collections::{BTreeMap, BTreeSet};

fn tid(i: u8) -> Tid {
    let mut b = [0u8; 15];
    b[0] = i;
    b[14] = 0x55;
    Tid::from_bytes(b)
}

fn read(i: u8) -> Unit {
    Unit::thing(tid(i))
}

fn kept(i: u8) -> Unit {
    Unit::kept(tid(i))
}

#[derive(Default)]
struct Fake {
    /// How each unit is to be held: a thing that left the node closure stays here until released.
    held: Stamped<Unit, Holding>,
    stored: BTreeSet<Unit>,
    /// Units with no source now.
    unsourced: StampedSet<Unit>,
    /// Units an own self-removal waiting for sync has a body under.
    removals: StampedSet<Unit>,
    /// What left the node closure, with the units that held it.
    left: Stamped<Tid, BTreeSet<Unit>>,
    /// The passes begun so far, and per unit the place of its last pass over its sources.
    clock: u64,
    passes: Stamped<Unit, u64>,
    /// Things whose peers were not all told what ended this node's role there.
    untold: StampedSet<Tid>,
    lost: Stamped<Tid, Lost>,
    now: Stamped<(), u64>,
    /// Units holding a write of this node's held nowhere else.
    only_here: StampedSet<Unit>,
    synced: BTreeMap<Unit, Holding>,
    shredded: Vec<Unit>,
    dropped: Vec<Tid>,
    released: Vec<Tid>,
}

impl Ground for Fake {
    fn held_added(&mut self) -> Result<Vec<Unit>> {
        Ok(self.held.keys().copied().collect())
    }
    fn held(&mut self, s: &Unit) -> Result<Option<Holding>> {
        Ok(self.held.get(s).copied())
    }
    fn synced(&mut self, s: &Unit) -> Option<Holding> {
        self.synced.get(s).copied()
    }
    fn set_synced(&mut self, s: &Unit, now: Option<Holding>) -> Result<()> {
        match now {
            Some(h) => self.synced.insert(*s, h),
            None => self.synced.remove(s),
        };
        Ok(())
    }
    fn stored(&mut self) -> Result<BTreeSet<Unit>> {
        Ok(self.stored.clone())
    }
    fn sourced(&mut self, s: &Unit) -> bool {
        !self.unsourced.contains(s)
    }
    fn passed(&mut self, s: &Unit, since: u64) -> bool {
        self.passes.get(s).is_some_and(|b| *b > since)
    }
    fn place(&mut self) -> u64 {
        self.clock
    }
    fn removal_waits(&mut self, s: &Unit) -> bool {
        self.removals.contains(s)
    }
    fn passed_on(&mut self, t: &Tid) -> bool {
        !self.untold.contains(t)
    }
    fn keyed(&mut self) -> BTreeSet<Tid> {
        self.lost.keys().copied().collect()
    }
    fn lost(&mut self, t: &Tid) -> Result<Option<Lost>> {
        Ok(self.lost.get(t).copied())
    }
    fn reached(&mut self, t: Time) -> bool {
        self.now.get(&()).is_some_and(|n| *n >= t.0)
    }
    fn own_safe(&mut self, s: &Unit) -> Result<bool> {
        Ok(!self.only_here.contains(s))
    }
    fn lose(&mut self, ts: &[Tid]) -> Result<()> {
        for t in ts {
            self.dropped.push(*t);
            self.lost.remove(t);
        }
        Ok(())
    }
    fn copies_due(&mut self) -> bool {
        false
    }
    fn left_added(&mut self) -> Vec<Tid> {
        self.left.keys().copied().collect()
    }
    fn left(&mut self, t: &Tid) -> bool {
        self.left.contains_key(t)
    }
    fn carrying(&mut self, t: &Tid) -> Result<BTreeSet<Unit>> {
        Ok(self.left.get(t).cloned().unwrap_or_default())
    }
    fn release(&mut self, ts: &BTreeSet<Tid>) -> Result<()> {
        for t in ts {
            self.released.push(*t);
            self.left.remove(t);
            for s in [Unit::thing(*t), Unit::kept(*t)] {
                self.held.remove(&s);
            }
        }
        Ok(())
    }
    fn entries(&mut self, _: &Unit) -> Result<u64> {
        Ok(1)
    }
    fn shred(&mut self, s: &Unit) -> Result<()> {
        self.shredded.push(*s);
        Ok(())
    }
}

/// A node reading things 1 and 2 and keeping 3 in a blind store, each with a source and rows in the store,
/// ten passes begun.
fn settled() -> (Fake, Leave) {
    let mut g = Fake { clock: 10, ..Fake::default() };
    for (s, h) in [(read(1), Holding::Read), (read(2), Holding::Read), (kept(3), Holding::Kept)] {
        g.held.insert(s, h);
        g.stored.insert(s);
    }
    let mut l = Leave::default();
    settle(&mut l, &mut g);
    assert!(g.shredded.is_empty(), "nothing left");
    assert_eq!((g.synced.get(&read(1)), g.synced.get(&kept(3))), (Some(&Holding::Read), Some(&Holding::Kept)), "the sync set is synced");
    (g, l)
}

fn settle(l: &mut Leave, g: &mut Fake) {
    for _ in 0..8 {
        if !l.settle(g).unwrap() {
            return;
        }
    }
    panic!("leave's settle does not end");
}

// spec/sync-set.md §3 (Release; Stopping): a thing that left the node closure is released once a pass
// begun after it left ended for each unit that carried it, at once for one with no source, its unit
// synced until then and its store shredded with it; one that left the local part (no unit) at once.
#[test]
fn a_left_thing_goes_after_a_pass_begun_since() {
    let (mut g, mut l) = settled();
    g.passes.insert(read(1), 10);
    for (t, units) in [(tid(1), [read(1), read(2)].into()), (tid(3), [kept(3)].into()), (tid(8), BTreeSet::new())] {
        g.left.insert(t, units);
    }
    g.unsourced.insert(kept(3));
    settle(&mut l, &mut g);
    assert_eq!(g.released, vec![tid(3), tid(8)], "a pass in flight as 1 left does not count");
    assert_eq!(g.shredded, vec![kept(3)]);
    assert_eq!(g.synced.get(&read(1)), Some(&Holding::Read), "still synced while it waits");
    assert_eq!(l.passes_wanted(), BTreeMap::from([(read(1), 10), (read(2), 10)]));
    g.passes.insert(read(1), 11);
    settle(&mut l, &mut g);
    assert!(!g.released.contains(&tid(1)), "2 carried it too");
    g.unsourced.insert(read(2));
    settle(&mut l, &mut g);
    assert_eq!((g.released.last(), g.shredded.clone()), (Some(&tid(1)), vec![kept(3), read(1)]));
    assert_eq!(g.synced.keys().copied().collect::<Vec<_>>(), [read(2)]);
    assert!(l.passes_wanted().is_empty());
}

// spec/sync-set.md §3 (Release), spec/keys.md §12: a thing that left is not released while an own
// self-removal waits under a unit that carried it, nor while a peer sharing it was not told what ended
// this node's role, with no source there either.
#[test]
fn a_left_thing_waits_until_its_end_is_out() {
    let (mut g, mut l) = settled();
    g.unsourced.insert(read(1));
    g.removals.insert(read(1));
    g.untold.insert(tid(1));
    g.left.insert(tid(1), [read(1)].into());
    settle(&mut l, &mut g);
    g.removals.remove(&read(1));
    settle(&mut l, &mut g);
    assert!(g.released.is_empty() && g.shredded.is_empty(), "a peer was not told");
    g.untold.remove(&tid(1));
    settle(&mut l, &mut g);
    assert_eq!((g.released, g.shredded), (vec![tid(1)], vec![read(1)]));
}

// spec/sync-set.md §3 (Release: R back in the node closure before then is kept as it was): a
// thing back before its release waits for nothing more; leaving again, it waits for a pass begun after
// it left again, not the first time.
#[test]
fn a_thing_leaving_again_waits_for_a_pass_after_it_left_again() {
    let (mut g, mut l) = settled();
    g.left.insert(tid(1), [read(1)].into());
    settle(&mut l, &mut g);
    g.left.remove(&tid(1));
    settle(&mut l, &mut g);
    assert!(l.passes_wanted().is_empty(), "back: no pass wanted");
    g.passes.insert(read(1), 15);
    g.clock = 20;
    g.left.insert(tid(1), [read(1)].into());
    settle(&mut l, &mut g);
    assert!(g.released.is_empty(), "a pass begun before it left again");
    g.passes.insert(read(1), 21);
    settle(&mut l, &mut g);
    assert_eq!(g.released, vec![tid(1)]);
}

// spec/sync-set.md §3 (Stopping): a unit no longer to be held, its thing released by nothing (its role
// there ended), stays synced for the pass in flight, then stops; with no source, at once. To be held
// again before then keeps it. Held another way instead (read, then kept in a blind store) is no
// stopping.
#[test]
fn a_unit_held_no_more_stops_after_the_pass_in_flight() {
    for case in ["pass", "no source", "back", "lowered"] {
        let (mut g, mut l) = settled();
        if case == "lowered" {
            g.held.insert(read(1), Holding::Kept);
            settle(&mut l, &mut g);
            assert!(g.shredded.is_empty() && g.synced.get(&read(1)) == Some(&Holding::Kept));
            continue;
        }
        g.held.remove(&read(1));
        settle(&mut l, &mut g);
        assert!(g.shredded.is_empty() && g.synced.get(&read(1)) == Some(&Holding::Read), "{case}: the pass in flight first");
        match case {
            "pass" => _ = g.passes.insert(read(1), 11),
            "no source" => _ = g.unsourced.insert(read(1)),
            _ => _ = g.held.insert(read(1), Holding::Read),
        }
        settle(&mut l, &mut g);
        if case == "back" {
            assert!(g.shredded.is_empty() && !l.waits(&read(1)), "{case}: kept as it was");
            g.passes.insert(read(1), 11);
            settle(&mut l, &mut g);
            assert!(g.shredded.is_empty());
            assert_eq!(l.judged(), 1, "judged once while it left, not after");
            continue;
        }
        assert_eq!(g.shredded, vec![read(1)], "{case}");
        assert!(g.released.is_empty() && !g.synced.contains_key(&read(1)), "{case}");
    }
}

// spec/sync-set.md §2 (Wanted): the unit of a thing wanted no more goes at once: no pass of it could
// bring anything this node is to keep.
#[test]
fn a_wanted_unit_goes_at_once() {
    let (mut g, mut l) = settled();
    g.held.insert(read(4), Holding::Wanted);
    settle(&mut l, &mut g);
    g.held.remove(&read(4));
    settle(&mut l, &mut g);
    assert_eq!(g.shredded, vec![read(4)]);
}

// spec/keys.md §12: what read lost leaves goes only after a pass begun since, and once every peer
// sharing the thing was told the end of this node's role; one ended by an own self-removal not out is
// not acted on at all.
#[test]
fn a_loss_is_acted_on_after_a_pass_and_once_passed_on() {
    let (mut g, mut l) = settled();
    g.lost.insert(tid(1), Lost::Ended);
    g.lost.insert(tid(2), Lost::Leaving);
    g.untold.insert(tid(1));
    g.unsourced.insert(read(2));
    settle(&mut l, &mut g);
    assert_eq!(l.passes_wanted(), BTreeMap::from([(read(1), 10)]));
    g.passes.insert(read(1), 11);
    settle(&mut l, &mut g);
    assert!(g.dropped.is_empty(), "a peer was not told");
    g.untold.remove(&tid(1));
    settle(&mut l, &mut g);
    assert_eq!(g.dropped, vec![tid(1)]);
    g.lost.insert(tid(2), Lost::Ended);
    settle(&mut l, &mut g);
    assert_eq!(g.dropped, vec![tid(1), tid(2)], "the self-removal out, none to hear it from");
}

// spec/keys.md §12: a loss an `until` alone made waits besides until this node's writes there are held
// elsewhere, or its time.
#[test]
fn a_timed_loss_waits_for_own_writes_or_its_time() {
    for timed_out in [false, true] {
        let (mut g, mut l) = settled();
        g.unsourced.insert(read(1));
        g.only_here.insert(read(1));
        g.lost.insert(tid(1), Lost::Timed(Time(100)));
        settle(&mut l, &mut g);
        assert!(g.dropped.is_empty(), "a write of its own is held here alone");
        match timed_out {
            true => _ = g.now.insert((), 100),
            false => _ = g.only_here.remove(&read(1)),
        }
        settle(&mut l, &mut g);
        assert_eq!(g.dropped, vec![tid(1)], "timed out {timed_out}");
    }
}

// spec/sync-set.md §3 (Stopping): at a start, a unit whose rows the store holds outside the sync set
// left while the node was down: it stops as any leaving one, and a loss found then is acted on.
#[test]
fn a_start_finds_what_left_while_down() {
    let mut g = Fake { clock: 10, ..Fake::default() };
    g.held.insert(read(2), Holding::Read);
    g.stored = [read(1), read(2), kept(8)].into();
    g.synced = [(read(1), Holding::Read), (read(2), Holding::Read), (kept(8), Holding::Kept)].into();
    g.unsourced.insert(read(1));
    g.lost.insert(tid(1), Lost::Ended);
    let mut l = Leave::default();
    settle(&mut l, &mut g);
    assert_eq!((g.dropped.clone(), g.shredded.clone()), (vec![tid(1)], vec![read(1)]));
    assert_eq!(g.synced.get(&kept(8)), Some(&Holding::Kept), "8 waits, synced");
    g.passes.insert(kept(8), 11);
    settle(&mut l, &mut g);
    assert_eq!(g.shredded, vec![read(1), kept(8)]);
}

// notes/sync-leave.md, So much a step: a step lets go of so many entries, things and units, and at least one, and says
// that more is over; what waits for its pass counts for nothing, and begins its wait at once. Each thing's unit is
// shredded in the step that released it.
#[test]
fn a_step_lets_go_of_so_much_and_says_there_is_more() {
    for (most, a_step) in [(0, 1), (3, 2), (100, 6)] {
        let mut g = Fake { clock: 10, ..Fake::default() };
        for i in 1..=8 {
            g.held.insert(read(i), Holding::Read);
            g.stored.insert(read(i));
        }
        let mut l = Leave::default();
        settle(&mut l, &mut g);
        for i in 1..=8 {
            g.left.insert(tid(i), [read(i)].into());
        }
        // 1 and 2 wait for their pass, the rest have no source
        for i in 3..=8 {
            g.unsourced.insert(read(i));
        }
        let mut steps = 0;
        loop {
            let was = g.released.len();
            l.begin(most);
            settle(&mut l, &mut g);
            steps += 1;
            assert_eq!(g.released.iter().map(|t| Unit::thing(*t)).collect::<Vec<_>>(), g.shredded, "most {most}: a thing without its unit");
            assert!(g.released.len() - was <= a_step, "most {most}: {:?}", g.released);
            assert!([1, 2].iter().all(|i| l.passes_wanted().contains_key(&read(*i))), "both wait from the first step");
            if !l.more() {
                break;
            }
            assert!(g.released.len() > was, "most {most}: a step that lets go of nothing asks for another");
        }
        assert_eq!(g.released.len(), 6, "most {most}");
        assert!(steps >= 6 / a_step, "most {most}: {steps} steps");
    }
}
