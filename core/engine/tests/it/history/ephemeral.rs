//! Ephemeral aspects: values held in memory by the nodes that are up.

use super::*;
use Role::*;

fn status(n: &mut Node) -> Option<String> {
    match n.value(THING, STATUS) {
        Some(Value::Str(v)) => Some(v.to_string()),
        None => None,
        x => panic!("{x:?}"),
    }
}

// spec/sync-compaction.md §2 Superseded parts: a node drops what its writer superseded, and takes
// it back from any other once the write that superseded it falls with its writer, or is purged.
#[test]
fn what_a_fallen_write_superseded_reads_again() {
    let (one, two) = (B.shows("one").expiring(DAY).with(B.logs("entry")), B.shows("two").expiring(2 * DAY));
    for fall in [vec![apart(B), two.clone(), A.revokes(B), meet()], vec![two, A.purges("two")]] {
        let h = play(&[vec![one.clone()], fall].concat());
        check(&h, |n| assert_eq!(status(n).as_deref(), Some("one")));
    }
}

// spec/sync-compaction.md §2 A snapshot turning invalid: a writer still holding what it carried
// writes a snapshot of its own.
#[test]
fn what_a_fallen_snapshot_carried_reads_again() {
    let h = play(&[B.shows("bob"), apart(C), C.snapshots(), A.revokes(C), meet()]);
    check(&h, |n| assert_eq!(status(n).as_deref(), Some("bob")));
}

// spec/validity.md §2.5: an ephemeral write is judged as a durable one.
#[test]
fn an_ephemeral_write_needs_the_role() {
    let h = play(&[B.shows("bob"), A.lowers(C, Read), C.shows("evil").anyway()]);
    check(&h, |n| assert_eq!(status(n).as_deref(), Some("bob")));
    let h = play(&[A.shows("alice"), apart(B), B.shows("unseen"), A.revokes(B), meet()]);
    check(&h, |n| assert_eq!(status(n).as_deref(), Some("alice")));
}

// spec/keys.md §10: one sealed under the key a revoke made is judged by its path alone, whichever of the two
// comes first.
#[test]
fn an_ephemeral_write_ahead_of_a_revoke() {
    let h = play(&[B.shows("bob"), A.revokes(B), C.shows("carol")]);
    check(&h, |n| assert_eq!(status(n).as_deref(), Some("carol")));
}

// spec/sync-compaction.md §2: what an ephemeral write came under is no more durable than it is, though it waited here for the right
// to read it. (Debug builds hold a node that stops to what an open gives: `B`'s does.)
#[test]
fn one_that_waited_for_a_grant_leaves_nothing_durable() {
    let h = play(&[A.revokes(B), B.restarts(), C.shows("early"), A.grants(B, Role::Write), B.restarts()]);
    check(&h, |n| assert_eq!(n.value(THING, STATUS), Some(s("early"))));
}
