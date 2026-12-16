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

// What a removal undoes is told as a change by validity: an app names it so to its user.
#[test]
fn a_removal_tells_what_it_undid() {
    let h = play(&[apart(B), B.sets("unseen"), A.removes(B), meet()]);
    let mut told = Vec::new();
    check(&h, |n| told.push(n.told_undone()));
    assert!(told[0], "the first node had the write before the removal");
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

// spec/validity.md §1.7 List: what a lowered admin granted stays where the lowerer had it.
#[test]
fn a_grant_seen_before_its_author_is_lowered_stays() {
    for end in [A.lowers(C, Write), A.removes(C)] {
        let h = play(&[A.grants(C, Admin), C.grants(B, Admin), end]);
        check(&h, |n| assert_eq!(n.role(B), Some(Admin)));
    }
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

// spec/history.md §1 A drop stands while its reason does: what was purged stays so where a destruction that came beside
// the purge falls, whichever was made first; and what is written there after reads.
#[test]
fn a_purge_outlasts_a_fallen_destruction() {
    let made = [A.mints("note"), A.sets("old").on("note"), B.sets("text").on("note"), A.grants(B, Admin).on("note"), apart(B)];
    for mid in [[B.destroys("note"), A.purges("text").on("note")], [A.purges("text").on("note"), B.destroys("note")]] {
        let h = play(&[&made[..], &mid, &[A.removes(B).on("note"), meet(), C.adds("after").on("note")]].concat());
        check(&h, |n| assert_eq!((n.read_on("note").as_deref(), n.tags_on("note")), (Some("old"), vec!["after".to_string()])));
    }
}

// spec/permissions.md §1: who holds a role on a thing holds it on the things minted with it as admin,
// and loses both at once.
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

// spec/validity.md §2.1: a lowering to read undoes as a removal does, and the writer still reads.
#[test]
fn a_lowering_to_read_undoes_what_its_author_had_not_seen() {
    let h = play(&[B.adds("seen"), apart(B), B.adds("unseen"), A.lowers(B, Read), meet()]);
    check(&h, |n| {
        assert_eq!(n.tags(), ["seen"]);
        assert_eq!(n.role(B), Some(Read));
    });
}

// spec/validity.md §2.2: a lowering to write undoes only what needed admin: here a setting, without
// which the replaced write is no history.
#[test]
fn a_lowered_admin_keeps_its_content_and_loses_its_settings() {
    let h = play(&[A.grants(C, Admin), apart(C), C.keeps(DAY), C.sets("one"), C.sets("two"), A.lowers(C, Write), meet()]);
    check(&h, |n| {
        assert_eq!(n.read().as_deref(), Some("two"));
        assert!(!n.lists("one"));
        assert_eq!(n.role(C), Some(Write));
    });
}

// spec/validity.md §2.3: an admin vouches for what needed admin, a writer does not.
#[test]
fn only_an_admin_vouches_for_a_setting() {
    for role in [Write, Admin] {
        let mut steps = vec![A.grants(C, Admin)];
        steps.extend((role == Admin).then(|| A.grants(B, Admin)));
        steps.extend([apart(A), C.keeps(DAY), A.removes(C), meet(), A.sets("one"), A.sets("two")]);
        check(&play(&steps), |n| assert_eq!(n.lists("one"), role == Admin, "a witness of role {role:?}"));
    }
}

// spec/validity.md §2.4 Writing addenda: a reader who had an edit in time vouches for it once it may
// write.
#[test]
fn a_reader_made_a_writer_vouches_for_what_it_had_in_time() {
    for granted in [false, true] {
        let mut steps = vec![A.lowers(C, Read), apart(A), B.adds("witnessed"), A.removes(B), meet()];
        steps.extend(granted.then(|| A.grants(C, Write)));
        check(&play(&steps), |n| assert_eq!(n.tags(), if granted { vec!["witnessed"] } else { vec![] }));
    }
}

// spec/validity.md §2.4 Writing addenda: a thing whose strong was undone comes back with the word of
// a witness, and what was written on it.
#[test]
fn a_thing_minted_before_a_removal_stays_with_a_witness() {
    for witnessed in [false, true] {
        let away = if witnessed { A } else { B };
        let h = play(&[apart(away), B.mints("note"), B.sets("text").on("note"), A.removes(B), meet()]);
        check(&h, |n| assert_eq!(n.read_on("note").as_deref(), witnessed.then_some("text")));
    }
}

// spec/validity.md §1.7 List: a removal lists what its author had, replaced, compacted or not.
#[test]
fn a_removal_keeps_the_history_its_author_had() {
    let h = play(&[A.keeps(DAY), B.sets("one"), B.sets("two"), C.snapshots(), A.removes(B)]);
    check(&h, |n| {
        assert!(n.lists("one") && n.lists("two"));
        assert_eq!(n.read().as_deref(), Some("two"));
    });
}

// spec/validity.md §2.6 A snapshot that turns invalid: an older snapshot that lacks the write does
// not stand in for the one that carried it.
#[test]
fn a_fallen_snapshot_brings_back_the_one_it_covered() {
    let h = play(&[A.adds("old"), A.snapshots(), B.adds("new"), A.snapshots(), apart(C), C.snapshots(), A.removes(C), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["new", "old"]));
}

// spec/validity.md §1: two admins removing each other, neither having seen it: a fork. Every node
// on one side reads alike.
#[test]
fn a_write_by_either_side_of_a_fork_reads_alike() {
    let h = play(&[A.grants(B, Admin), apart(B), A.adds("a"), B.adds("b"), A.removes(B), B.removes(A), meet()]);
    check(&h, |_| {});
}

// spec/validity.md §1.4: removed, granted again and removed again, each unseen write judged by the
// removal that follows it.
#[test]
fn each_removal_judges_what_came_before_it() {
    let h = play(&[apart(B), B.adds("one"), A.removes(B), meet(), A.grants(B, Write), B.adds("two"), apart(B), B.adds("three"), A.removes(B), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["one", "two"]));
}

// spec/validity.md §1.7 Own cover: what a remover compacted so long ago that it forgot the commit
// stays too, and stays still where the removal then falls with its author.
#[test]
fn a_removal_keeps_what_its_author_had_forgotten() {
    let long = 60 * DAY;
    let h = play(&[B.adds("old"), A.snapshots(), wait(long), A.removes(B)]);
    check(&h, |n| assert_eq!(n.tags(), ["old"]));
    let h = play(&[A.grants(C, Admin), B.adds("old"), A.snapshots(), wait(long), apart(C), A.removes(B), C.removes(A), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["old"]));
}

// spec/history.md §14: an undo after a removal brings back what the removed writer had written.
#[test]
fn an_undo_across_a_removal_restores_the_removed_writers_value() {
    let h = play(&[A.keeps(DAY), B.sets("bob"), A.sets("alice"), A.removes(B), A.undoes("alice")]);
    check(&h, |n| assert_eq!(n.read().as_deref(), Some("bob")));
}

// spec/crdt.md §5.7: a removal that comes after a delete undoes it, the node opened again between:
// the character comes back.
#[test]
fn an_undone_delete_gives_its_text_back() {
    let h = play(&[A.types(0, "abc"), apart(B), B.deletes(1, 1), A.removes(B), meet()]);
    check(&h, |n| assert_eq!(n.text(), "abc"));
}

// spec/history.md §12 Forgetting: what every node judged invalid so long ago that it forgot it
// still comes back with a grant.
#[test]
fn a_grant_gives_back_what_was_forgotten_since() {
    let h = play(&[apart(B), B.adds("unseen"), A.removes(B), meet(), wait(60 * DAY), A.grants(B, Write)]);
    check(&h, |n| assert_eq!(n.tags(), ["unseen"]));
}

// spec/validity.md §2.4 Writing addenda: a writer that had the removal already vouches for nothing
// that comes after it, though stamped before: its clock behind the remover's.
#[test]
fn a_writer_that_had_the_removal_vouches_for_nothing_after_it() {
    let h = play(&[apart(B), B.adds("unseen"), A.ahead(30 * MINUTE), A.removes(B), wait(MINUTE), meet()]);
    check(&h, |n| assert_eq!(n.tags(), [] as [&str; 0]));
}

// spec/commits.md §4: a commit of several parts undone, a part of it late.
#[test]
fn a_commit_of_two_parts_is_undone_whole() {
    let h = play(&[A.sets("alice"), apart(B), B.sets("bob").with(B.adds("unseen")), A.removes(B), meet()]);
    check(&h, |n| {
        assert_eq!(n.read().as_deref(), Some("alice"));
        assert_eq!(n.tags(), [] as [&str; 0]);
    });
}
