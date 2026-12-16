//! What a removal keeps, and what everyone then reads (spec/validity.md §2).

use super::*;
use Role::*;

// spec/validity.md §2.1: what the remover had seen stays; what it had not, made before or after the
// removal, is undone, and what it replaced reads again.
#[test]
fn a_removal_undoes_what_its_author_had_not_seen() {
    let h = play(&[B.adds("seen"), A.sets("alice"), apart(B), B.sets("bob"), B.adds("before"), A.removes(B), B.adds("after"), meet()]);
    check(&h, |n| {
        assert_eq!(n.tags(), ["seen"]);
        assert_eq!(n.read().as_deref(), Some("alice"));
        assert_eq!(n.role(B), None);
    });
}

// spec/validity.md §2.5: granted again, the writer has all it wrote back, the gap included.
#[test]
fn a_grant_after_a_removal_gives_back_what_it_undid() {
    let h = play(&[apart(B), B.adds("before"), A.removes(B), B.adds("gap"), meet(), A.grants(B, Write), B.adds("after")]);
    check(&h, |n| assert_eq!(n.tags(), ["after", "before", "gap"]));
}

// spec/validity.md §2.3: a writer who had an edit before the removal vouches for it.
#[test]
fn an_edit_another_writer_had_in_time_stays() {
    let h = play(&[apart(A), B.adds("witnessed"), C.adds("carol"), A.removes(B), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["carol", "witnessed"]));
}

// spec/validity.md §2.3: a witness removed unheard takes its word with it.
#[test]
fn a_witness_removed_unheard_vouches_for_nothing() {
    let h = play(&[apart(A), B.adds("witnessed"), A.removes(B), A.removes(C), meet()]);
    check(&h, |n| assert_eq!(n.tags(), [] as [&str; 0]));
}

// spec/validity.md §2.6: a snapshot vouches for what it carries, its writer still a writer.
#[test]
fn a_snapshot_vouches_for_what_it_carries() {
    let h = play(&[apart(A), B.adds("carried"), C.snapshots(), B.adds("late"), A.removes(B), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["carried", "late"]));
}

// spec/validity.md §2.6: the same for a write no writer had in time: the snapshot alone keeps it.
// What another writer received after the removal, and did not carry, goes.
#[test]
fn a_snapshot_vouches_for_a_write_made_after_the_removal() {
    let h = play(&[apart(A), A.removes(B), B.adds("carried"), C.snapshots(), B.adds("late"), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["carried"]));
}

// spec/validity.md §2.6: a snapshot falls with its writer, and what it alone vouched for with it;
// a write that stands by its own commit stays.
#[test]
fn a_removed_writers_snapshot_vouches_for_nothing() {
    let h = play(&[A.adds("alice"), apart(A), A.removes(B), B.adds("late"), C.snapshots(), A.removes(C), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["alice"]));
}

// spec/validity.md §2.6 A snapshot that turns invalid: what a node dropped as covered by it comes
// back, from what the snapshot before it carried.
#[test]
fn what_a_fallen_snapshot_covered_comes_back() {
    let h = play(&[A.keeps(0), B.adds("early"), A.snapshots(), apart(A), C.adds("carol"), C.snapshots(), A.removes(C), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["carol", "early"]));
}

// spec/validity.md §1.4: a removal falls with its author, and what it undid stands again, the
// snapshot covering the rest included.
#[test]
fn a_removal_by_a_removed_admin_undoes_nothing() {
    let h = play(&[A.grants(B, Admin), A.adds("alice"), A.snapshots(), apart(B), C.adds("carol"), C.snapshots(), B.removes(C), A.removes(B), meet()]);
    check(&h, |n| {
        assert_eq!(n.tags(), ["alice", "carol"]);
        assert_eq!((n.role(B), n.role(C)), (None, Some(Write)));
    });
}

// spec/validity.md §1.4: a grant falls with its author too.
#[test]
fn a_grant_by_a_removed_admin_gives_nothing() {
    let h = play(&[A.grants(C, Admin), apart(C), C.grants(B, Admin), A.removes(C), meet()]);
    check(&h, |n| assert_eq!((n.role(B), n.role(C)), (Some(Write), None)));
}

// spec/crdt.md §4.6: a removal of an element that turns invalid gives the element back, its own
// delta dropped under a snapshot or that under another.
#[test]
fn an_undone_removal_of_an_element_gives_it_back() {
    let h = play(&[A.adds("x"), A.snapshots(), A.adds("y"), A.snapshots(), apart(B), B.drops("x"), A.removes(B), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["x", "y"]));
}

// spec/crdt.md §4.6: an undone insert leaves no trace in the order of a text, an undone delete
// gives its characters back.
#[test]
fn undone_edits_leave_no_trace_in_a_text() {
    let h = play(&[A.types(0, "abc"), apart(A), A.removes(B), B.types(3, "X"), C.types(4, "yz"), C.types(5, "-"), B.deletes(1, 1), meet()]);
    check(&h, |n| assert_eq!(n.text(), "abcy-z"));
}

// spec/crdt.md §5.6: a write inside an entry whose creation is undone shows nothing, unless a
// snapshot carries the creation.
#[test]
fn a_write_in_an_undone_entry_shows_only_where_a_snapshot_carries_it() {
    for carried in [false, true] {
        let mut steps = vec![apart(A), A.removes(B), B.puts("k", "late"), C.counts("k", 7)];
        steps.extend(carried.then(|| C.snapshots()));
        steps.push(meet());
        check(&play(&steps), |n| {
            let want = carried.then(|| Value::Map([(s("k"), item("late", 7))].into()));
            assert_eq!(n.value(THING, ITEMS).filter(|x| *x != Value::Map(Default::default())), want);
        });
    }
}

// spec/history.md §11 Destruction: judged as any request: it falls with its author's right. The
// rest of the removal, which waited on the destroyed thing where it came late, joins then
// (spec/commits.md §4 Judged again).
#[test]
fn a_destruction_by_a_removed_admin_destroys_nothing() {
    let h = play(&[A.mints("note"), A.sets("text").on("note"), A.grants(B, Admin).on("note"), apart(B), B.destroys("note"), A.removes(B).on("note"), meet()]);
    check(&h, |n| assert_eq!(n.read_on("note").as_deref(), Some("text")));
}

// spec/permissions.md §1: who holds a role on a thing holds it on the things minted under it, and
// loses both at once.
#[test]
fn a_removal_reaches_the_things_below() {
    let h = play(&[A.mints("note"), B.sets("seen").on("note"), apart(B), B.sets("unseen").on("note"), A.removes(B), meet()]);
    check(&h, |n| assert_eq!(n.read_on("note").as_deref(), Some("seen")));
}

// spec/commits.md §4 Judged alone: a commit on two things, its author removed from one.
#[test]
fn a_commit_stands_on_the_thing_its_author_still_writes() {
    let h = play(&[A.mints("note"), A.grants(B, Write).on("note"), A.sets("old").with(A.sets("older").on("note")), apart(B), B.sets("here").with(B.sets("there").on("note")), A.removes(B), meet()]);
    check(&h, |n| {
        assert_eq!(n.read().as_deref(), Some("old"));
        assert_eq!(n.read_on("note").as_deref(), Some("there"));
    });
}

// spec/history.md §14: undoing a write takes the role writing it took.
#[test]
fn a_removed_writer_undoes_nothing() {
    let h = play_allowing(&[A.keeps(DAY), A.sets("one"), B.sets("two"), A.removes(B), B.undoes("two")]);
    assert_eq!(h.refused.len(), 1, "{:?}", h.refused);
    check(&h, |n| assert_eq!(n.read().as_deref(), Some("two")));
}
