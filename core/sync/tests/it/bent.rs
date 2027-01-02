//! The hostile node (harness, `bent`): each way to bend what it does, in each part it plays, alone and two at a time.

use crate::harness::World;
use crate::harness::bent::{Bend, Cost, PARTS, Part, Sign};
use crate::harness::lies::{Lie, Of};
use osis_base::testenv::{Seeds, large_n};
use osis_proto::SourceClass;

const BENDS: &[Bend] = &[
    Bend::Says(Lie::Names(SourceClass::Reader)),
    Bend::Says(Lie::Names(SourceClass::Store)),
    Bend::Says(Lie::Names(SourceClass::Wanted)),
    Bend::Says(Lie::Names(SourceClass::Open)),
    Bend::Says(Lie::Asks),
    Bend::Says(Lie::Echoes),
    Bend::Says(Lie::Claims),
    Bend::Says(Lie::Repeats),
    Bend::Says(Lie::Elsewhere),
    Bend::Says(Lie::Crosses(Of::Wrap)),
    Bend::Says(Lie::Crosses(Of::Stamp)),
    Bend::Says(Lie::Crosses(Of::Bytes)),
    Bend::Says(Lie::Omits(Of::Roles)),
    Bend::Says(Lie::Omits(Of::Content)),
    Bend::Says(Lie::Omits(Of::Keys)),
    Bend::Says(Lie::Omits(Of::Ends)),
    Bend::Says(Lie::Omits(Of::Names)),
    Bend::Says(Lie::Vouches),
    Bend::Says(Lie::Bares),
    Bend::Says(Lie::Hold),
    Bend::Says(Lie::Forget),
    Bend::Says(Lie::RefuseRoles),
    Bend::Says(Lie::Stops(12)),
    Bend::Says(Lie::Shows),
    Bend::Says(Lie::Pushes),
    Bend::Says(Lie::Deletes),
    Bend::Signs(Sign::Writes),
    Bend::Signs(Sign::Revokes),
    Bend::Signs(Sign::Hands),
    Bend::Signs(Sign::Swaps),
    Bend::Signs(Sign::Grafts),
    Bend::Signs(Sign::Parts),
    Bend::OneSided,
];

/// Cases the gate plays of each: about 12 CPU-s apiece.
const GATE: u64 = 10;

/// Case `n` of `cases`, spread so that any few in a row differ in part and bend.
fn spread<T: Copy>(cases: &[T], n: u64) -> T {
    // a prime past any number of cases, so each comes once
    cases[(n as usize * 7919) % cases.len()]
}

fn plays(name: &str, cases: &[(Part, [Option<Bend>; 2])], whole: u64) {
    let n = large_n(whole);
    let seeds = Seeds::from_env("OSIS_SYNC_START", "OSIS_SYNC_SEEDS", 0..if n == whole { whole } else { n.min(GATE) });
    let of = |n| {
        let (part, bends) = spread(cases, n);
        (part, bends.into_iter().flatten().collect::<Vec<_>>())
    };
    seeds.run(name, |n| format!("OSIS_SYNC_START={n} OSIS_SYNC_SEEDS=1, {:?}", of(n)), |n| {
        let (part, bends) = of(n);
        let without = osis_base::copying::cached(&format!("bent by nothing {part:?}"), || World::bent(part, &[]), |c: &mut Cost| *c);
        let with = World::bent(part, &bends);
        // a hostile node makes the honest ones send and keep in proportion to what it sends itself
        let its = with.hostile.saturating_sub(without.hostile);
        let (more, kept) = (with.honest.saturating_sub(without.honest), with.held.saturating_sub(without.held));
        // what a writer has at a store it brings back once where the store says it deleted it
        // but a stranger that answers nothing is proved to again at each redial, 5.5 times (issues/dial-candidates.md, Proved to for nothing)
        let times = if part == Part::Stranger && bends.contains(&Bend::Says(Lie::Hold)) { 6 } else { 3 };
        assert!(more <= times * without.honest + 12 * its && kept <= 4 * without.held + its, "{more} bytes more sent and {kept} more kept, for {its} more of the hostile nodes'");
    });
}

/// All at once: after each honest act it writes, revokes, replaces keys and grants with all it has, shows it to everybody, gives
/// its content and has the store delete the others'.
const GOES_ON: [Bend; 6] = [Bend::Says(Lie::Shows), Bend::Says(Lie::Pushes), Bend::Says(Lie::Deletes), Bend::Signs(Sign::Writes), Bend::Signs(Sign::Revokes), Bend::Signs(Sign::Hands)];

// promise: own-proof-opens, hostile-writers
#[test]
fn a_revoked_writer_that_goes_on_gets_nowhere() {
    World::bent(Part::Node(osis_base::Role::Write), &GOES_ON);
}

// promise: own-proof-opens, hostile-writers
#[test]
#[ignore = "property"]
fn one_that_goes_on_plain() {
    let of = |n: &u64| PARTS[*n as usize];
    // (but the one that is a default test)
    let seeds: Vec<u64> = (0..PARTS.len() as u64).filter(|n| PARTS[*n as usize] != Part::Node(osis_base::Role::Write)).collect();
    osis_base::testenv::run_seeds("one_that_goes_on_plain", &seeds, false, |n| format!("{:?}", of(&n)), |n| World::bent(of(&n), &GOES_ON));
}

// promise: availability-only, hostile-writers, hostile-readers, peer-word-bounded
// Seeds: OSIS_SYNC_START, OSIS_SYNC_SEEDS (default `GATE` cases; all of them under OSIS_FULL=1).
#[test]
#[ignore = "property"]
fn one_bend_plain() {
    let cases: Vec<_> = PARTS.iter().flat_map(|p| BENDS.iter().map(move |b| (*p, [Some(*b), None]))).collect();
    plays("one_bend_plain", &cases, cases.len() as u64);
}

// The same, of any two at once: some 3,000 cases, of which a release check plays 100.
#[test]
#[ignore = "property"]
fn two_bends_plain() {
    let two = |i: usize| BENDS[i + 1..].iter().map(move |b| [Some(BENDS[i]), Some(*b)]);
    let cases: Vec<_> = PARTS.iter().flat_map(|p| (0..BENDS.len()).flat_map(two).map(move |b| (*p, b))).collect();
    plays("two_bends_plain", &cases, 100);
}
