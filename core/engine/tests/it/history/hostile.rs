//! What a hostile party can sign, and what everyone then reads: a write past its role
//! (`anyway`), a snapshot saying what no one wrote (`misquotes`, `invents`), a second commit on
//! used counters (`repeats`).

use super::*;
use Role::*;

// spec/validity.md §2.1: what its author's role does not allow changes nothing.
#[test]
fn a_write_past_its_writers_role_changes_nothing() {
    let h = play(&[B.sets("real").with(B.adds("tag")).with(B.puts("k", "item")), A.lowers(C, Read), C.sets("evil").anyway(), C.drops("tag").anyway(), C.counts("k", 7).anyway()]);
    check(&h, |n| {
        assert_eq!((n.read().as_deref(), n.tags()), (Some("real"), vec!["tag".to_string()]));
        assert_eq!(n.value(THING, ITEMS), Some(Value::Map([(s("k"), item("item", 1))].into())));
    });
}

// spec/validity.md §2.2: an admin's aspect is written by an admin alone: a writer is refused, and
// what it signs all the same changes nothing, nor does its snapshot of one.
#[test]
fn an_admins_aspect_is_an_admins_to_write() {
    let h = play_allowing(&[A.posts("real"), B.posts("refused"), B.posts("evil").anyway(), B.invents(A.posts("worse")), B.misquotes("real", A.posts("forged"))]);
    assert_eq!(h.refused.len(), 1, "{:?}", h.refused);
    check(&h, |n| assert_eq!(n.value(THING, NOTICE), Some(s("real"))));
    let h = play(&[A.grants(B, Admin), B.posts("notice"), A.lowers(B, Write)]);
    check(&h, |n| assert_eq!(n.value(THING, NOTICE), Some(s("notice"))));
}

// spec/validity.md §2.4: a reader's snapshot gives nothing, covers nothing and voids no copy in
// another's.
#[test]
fn a_readers_snapshot_changes_nothing() {
    for real in [B.adds("real"), B.adds("real").unlinked()] {
        for lie in [C.invents(B.adds("evil")), C.invents(C.adds("evil")), C.misquotes("real", B.adds("evil"))] {
            let h = play(&[real.clone(), A.lowers(C, Read), A.snapshots(), lie, B.adds("more"), A.snapshots()]);
            check(&h, |n| assert_eq!(n.tags(), ["more", "real"]));
        }
    }
}

// spec/validity.md §2.4: a writer's snapshot vouches for what it carries, true or not, as the
// writer could have written it itself. Of two copies of one write the greater reads
// (spec/crdt.md §4.1), the longer text here. It falls with its writer, and the true write reads
// again.
#[test]
fn a_writers_false_copy_counts_until_its_writer_falls() {
    for real in [B.sets("real"), B.sets("real").unlinked()] {
        for (lie, read) in [(C.misquotes("real", B.sets("forged")), "forged"), (C.misquotes("real", B.sets("lie")), "real"), (C.invents(B.sets("evil")), "evil")] {
            let h = play(&[real.clone(), lie.clone()]);
            check(&h, |n| assert_eq!(n.read().as_deref(), Some(read)));
            let h = play(&[real.clone(), apart(C), lie, A.revokes(C), meet()]);
            check(&h, |n| assert_eq!(n.read().as_deref(), Some("real")));
        }
    }
}

// spec/history.md §4, §5: a snapshot with a false copy of a lasting write, or a lasting one of a write that expires, is
// covered by no honest snapshot. Holding a replaced write purged on replace, it asks each writer for a cover that
// covers nothing: each leaves it, with the replaced write it holds (issues/false-copies-loop-covers.md), and goes on.
#[test]
fn a_false_copy_beside_a_write_purged_on_replace_stops_nobody() {
    for (real, lie) in [(B.puts("d", "real"), B.puts("d", "a longer forgery")), (B.puts("d", "real").expiring(DAY), B.puts("d", "real").lasting())] {
        let h = play(&[real, C.puts("k", "marked").purged_on_replace(), C.misquotes_among("real", lie), B.puts("k", "new"), A.sets("goes on"), B.adds("tag")]);
        check_leaving(&h, &["marked"], |n| assert_eq!((n.read().as_deref(), n.tags()), (Some("goes on"), vec!["tag".to_string()])));
    }
}

// spec/crdt.md §5.6: one write creates one entry: copied under another key, the write whose commit
// is held keeps its own.
#[test]
fn an_entry_copied_under_another_key() {
    let h = play(&[B.puts("k", "item"), C.misquotes("item", B.puts("evil", "item"))]);
    check(&h, |_| {});
}

// spec/commits.md §4 Verification: two commits on one range of counters are both void; a snapshot
// made before the second keeps what it carried (spec/validity.md §4).
#[test]
fn a_commit_on_used_counters_voids_both() {
    let h = play(&[A.sets("old"), B.sets("one"), B.repeats("one", B.sets("two"))]);
    check(&h, |n| assert_eq!(n.read().as_deref(), Some("old")));
    let h = play(&[A.sets("old"), B.sets("one"), A.snapshots(), B.repeats("one", B.sets("two"))]);
    check(&h, |n| assert_eq!(n.read().as_deref(), Some("one")));
    // revoked, on counters a revoke and a snapshot cover (spec/validity.md §1.7 Words: IDs, never counters)
    let h = play(&[B.sets("one"), A.sets("two"), A.snapshots(), apart(B), A.revokes(B), B.repeats("one", B.sets("evil")), meet()]);
    check(&h, |n| assert_eq!(n.read().as_deref(), Some("two")));
}

// spec/validity.md §2.1 Position: a write in the very millisecond of its writer's revoke, or of
// its grant, comes before it.
#[test]
fn a_write_at_the_moment_of_a_revoke_or_a_grant_comes_before_it() {
    let h = play(&[A.sets("old"), apart(B), A.revokes(B), B.sets("evil").at_once(), meet()]);
    check(&h, |n| assert_eq!(n.read().as_deref(), Some("old")));
    // nor does a snapshot made beside it keep it
    let h = play(&[apart(B), apart(C), A.revokes(B), B.adds("late").at_once(), C.adds("carol"), meet(), C.snapshots()]);
    check(&h, |n| assert_eq!(n.tags(), ["carol"]));
    let h = play(&[A.posts("old"), apart(B), A.grants(B, Admin), B.posts("evil").anyway().at_once(), meet()]);
    check(&h, |n| assert_eq!(n.value(THING, NOTICE), Some(s("old"))));
}

// spec/history.md §5 Never received: a snapshot claiming what it never had hides nothing.
#[test]
fn a_snapshot_claiming_all_to_come_hides_nothing() {
    let h = play(&[C.invents(B.adds("evil")), B.sets("later").with(B.adds("more")), A.sets("last").with(A.adds("tag"))]);
    check(&h, |n| assert_eq!(n.tags(), ["evil", "more", "tag"]));
}

// spec/crdt.md §4.7, §4.8: a write ends with its own delta, also where a snapshot without an expiry carries a copy of it. So it
// replaces nothing that lasts, whichever of the two a node has first (the last write, which ends, has what died kept from the
// first commit on, where the newest comes first).
#[test]
fn a_lasting_copy_of_an_expiring_write_replaces_nothing_that_lasts() {
    let set = |who: Who, n| who.write(LINKS, None, vec![], Op::Set(Value::Int(n)));
    let brief = C.write(LINKS, Some("brief"), vec![], Op::Set(Value::Int(1))).expiring(HOUR);
    let copy = A.misquotes("brief", set(A, 1));
    for last in [None, Some(set(B, 2).expiring(HOUR))] {
        let steps: Vec<Step> = [A.keeps(u64::MAX), set(A, 0), brief.clone(), copy.clone()].into_iter().chain(last).collect();
        // (debug builds date each body by the state too)
        check(&play(&steps), |_| {});
    }
}
