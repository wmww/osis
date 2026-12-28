//! What a revoke keeps, and what everyone then reads (spec/validity.md §2).

use super::*;
use Role::*;

// spec/validity.md §2.1: what the revoker had seen stays; what it had not, made before or after the
// revoke, is undone, and what it replaced reads again.
#[test]
fn a_revoke_undoes_what_its_author_had_not_seen() {
    let h = play(&[B.adds("seen"), A.sets("alice"), apart(B), B.sets("bob"), B.adds("before"), A.revokes(B), B.adds("after"), meet()]);
    check(&h, |n| {
        assert_eq!(n.tags(), ["seen"]);
        assert_eq!(n.read().as_deref(), Some("alice"));
        assert_eq!(n.role(B), None);
    });
}

// What a revoke undoes is told as a change by validity: an app names it so to its user.
#[test]
fn a_revoke_tells_what_it_undid() {
    let h = play(&[apart(B), B.sets("unseen"), A.revokes(B), meet()]);
    let mut told = Vec::new();
    check(&h, |n| told.push(n.told_undone()));
    assert!(told[0], "the first node had the write before the revoke");
}

// spec/validity.md §2.1, §1.8: granted again, the writer writes from then on. What fell stays fallen, what it wrote while out
// too, and its own node does not vouch for it.
#[test]
fn a_grant_after_a_revoke_gives_nothing_back() {
    let h = play(&[apart(B), B.adds("before"), A.revokes(B), B.adds("gap"), meet(), A.grants(B, Write), B.adds("after")]);
    check(&h, |n| assert_eq!(n.tags(), ["after"]));
}

// spec/validity.md §1.7: a writer who had an edit before the revoke vouches for it.
#[test]
fn an_edit_another_writer_had_in_time_stays() {
    let h = play(&[apart(A), B.adds("witnessed"), C.adds("carol"), A.revokes(B), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["carol", "witnessed"]));
}

// spec/validity.md §1.7: a witness revoked unheard takes its word with it.
#[test]
fn a_witness_revoked_unheard_vouches_for_nothing() {
    let h = play(&[apart(A), B.adds("witnessed"), A.revokes(B), A.revokes(C), meet()]);
    check(&h, |n| assert_eq!(n.tags(), [] as [&str; 0]));
}

// spec/validity.md §2.4: a snapshot vouches for what it carries, its writer still a writer.
#[test]
fn a_snapshot_vouches_for_what_it_carries() {
    let h = play(&[apart(A), B.adds("carried"), C.snapshots(), B.adds("late"), A.revokes(B), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["carried", "late"]));
}

// spec/validity.md §2.4: the same for a write no writer had in time: the snapshot alone keeps it.
// What another writer received after the revoke, and did not carry, goes.
#[test]
fn a_snapshot_vouches_for_a_write_made_after_the_revoke() {
    let h = play(&[apart(A), A.revokes(B), B.adds("carried"), C.snapshots(), B.adds("late"), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["carried"]));
}

// spec/validity.md §2.4: a snapshot falls with its writer, and what it alone vouched for with it;
// a write that stands by its own commit stays.
#[test]
fn a_revoked_writers_snapshot_vouches_for_nothing() {
    let h = play(&[A.adds("alice"), apart(A), A.revokes(B), B.adds("late"), C.snapshots(), A.revokes(C), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["alice"]));
}

// spec/validity.md §2.4 A snapshot that turns invalid: what a node dropped as covered by it comes
// back, from what the snapshot before it carried.
#[test]
fn what_a_fallen_snapshot_covered_comes_back() {
    let h = play(&[A.keeps(0), B.adds("early"), A.snapshots(), apart(A), C.adds("carol"), C.snapshots(), A.revokes(C), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["carol", "early"]));
}

// spec/validity.md §1.4: a revoke falls with its author, and what it undid stands again, the
// snapshot covering the rest included.
#[test]
fn a_revoke_by_a_revoked_admin_undoes_nothing() {
    let h = play(&[A.grants(B, Admin), A.adds("alice"), A.snapshots(), apart(B), C.adds("carol"), C.snapshots(), B.revokes(C), A.revokes(B), meet()]);
    check(&h, |n| {
        assert_eq!(n.tags(), ["alice", "carol"]);
        assert_eq!((n.role(B), n.role(C)), (None, Some(Write)));
    });
}

// spec/validity.md §1.7 Words: what a lowered admin granted stays where the lowerer had it.
#[test]
fn a_grant_seen_before_its_author_is_lowered_stays() {
    for end in [A.lowers(C, Write), A.revokes(C)] {
        let h = play(&[A.grants(C, Admin), C.grants(B, Admin), end]);
        check(&h, |n| assert_eq!(n.role(B), Some(Admin)));
    }
}

// spec/validity.md §1.4: a grant falls with its author too.
#[test]
fn a_grant_by_a_revoked_admin_gives_nothing() {
    let h = play(&[A.grants(C, Admin), apart(C), C.grants(B, Admin), A.revokes(C), meet()]);
    check(&h, |n| assert_eq!((n.role(B), n.role(C)), (Some(Write), None)));
}

// spec/crdt.md §4.6: a removal of an element that turns invalid gives the element back, its own
// delta dropped under a snapshot or that under another.
#[test]
fn an_undone_removal_of_an_element_gives_it_back() {
    let h = play(&[A.adds("x"), A.snapshots(), A.adds("y"), A.snapshots(), apart(B), B.drops("x"), A.revokes(B), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["x", "y"]));
}

// spec/crdt.md §4.6: an undone insert leaves no trace in the order of a text, an undone delete
// gives its characters back.
#[test]
fn undone_edits_leave_no_trace_in_a_text() {
    let h = play(&[A.types(0, "abc"), apart(A), A.revokes(B), B.types(3, "X"), C.types(4, "yz"), C.types(5, "-"), B.deletes(1, 1), meet()]);
    check(&h, |n| assert_eq!(n.text(), "abcy-z"));
}

// spec/crdt.md §5.6: a write inside an entry whose creation is undone shows nothing, unless a
// snapshot carries the creation.
#[test]
fn a_write_in_an_undone_entry_shows_only_where_a_snapshot_carries_it() {
    for carried in [false, true] {
        let mut steps = vec![apart(A), A.revokes(B), B.puts("k", "late"), C.counts("k", 7)];
        steps.extend(carried.then(|| C.snapshots()));
        steps.push(meet());
        check(&play(&steps), |n| {
            let want = carried.then(|| Value::Map([(s("k"), item("late", 7))].into()));
            assert_eq!(n.value(THING, ITEMS).filter(|x| *x != Value::Map(Default::default())), want);
        });
    }
}

// spec/history.md §11 Destruction: judged as any request: it falls with its author's role. The
// rest of the revoke, which waited on the destroyed thing where it came late, joins then
// (spec/commits.md §4 Judged again).
#[test]
fn a_destruction_by_a_revoked_admin_destroys_nothing() {
    let h = play(&[A.mints("note"), A.sets("text").on("note"), A.grants(B, Admin).on("note"), apart(B), B.destroys("note"), A.revokes(B).on("note"), meet()]);
    check(&h, |n| assert_eq!(n.read_on("note").as_deref(), Some("text")));
}

// spec/history.md §1 A drop stands while its reason does: what was purged stays so where a destruction that came beside
// the purge falls, whichever was made first; and what is written there after reads.
#[test]
fn a_purge_outlasts_a_fallen_destruction() {
    let made = [A.mints("note"), A.sets("old").on("note"), B.sets("text").on("note"), A.grants(B, Admin).on("note"), apart(B)];
    for mid in [[B.destroys("note"), A.purges("text").on("note")], [A.purges("text").on("note"), B.destroys("note")]] {
        let h = play(&[&made[..], &mid, &[A.revokes(B).on("note"), meet(), C.adds("after").on("note")]].concat());
        check(&h, |n| assert_eq!((n.read_on("note").as_deref(), n.tags_on("note")), (Some("old"), vec!["after".to_string()])));
    }
}

// spec/permissions.md §1: who holds a role on a thing holds it on the things minted with it as admin,
// and loses both at once.
#[test]
fn a_revoke_reaches_the_things_below() {
    let h = play(&[A.mints("note"), B.sets("seen").on("note"), A.revokes(B)]);
    check(&h, |n| assert_eq!(n.read_on("note").as_deref(), Some("seen")));
}

// spec/commits.md §4 Judged alone: a commit on two things, its author revoked from one.
#[test]
fn a_commit_stands_on_the_thing_its_author_still_writes() {
    let h = play(&[A.mints_shared("note"), vec![A.sets("old").with(A.sets("older").on("note")), apart(B), B.sets("here").with(B.sets("there").on("note")), A.revokes(B), meet()]].concat());
    check(&h, |n| {
        assert_eq!(n.read().as_deref(), Some("old"));
        assert_eq!(n.read_on("note").as_deref(), Some("there"));
    });
}

// spec/history.md §14: undoing a write takes the role writing it took.
#[test]
fn a_revoked_writer_undoes_nothing() {
    let h = play_allowing(&[A.keeps(DAY), A.sets("one"), B.sets("two"), A.revokes(B), B.undoes("two")]);
    assert_eq!(h.refused.len(), 1, "{:?}", h.refused);
    check(&h, |n| assert_eq!(n.read().as_deref(), Some("two")));
}

// spec/validity.md §2.1: a lowering to read undoes as a revoke does, and the writer still reads.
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

// spec/validity.md §1.7: an admin vouches for what needed admin, a writer does not.
#[test]
fn only_an_admin_vouches_for_a_setting() {
    for role in [Write, Admin] {
        let mut steps = vec![A.grants(C, Admin)];
        steps.extend((role == Admin).then(|| A.grants(B, Admin)));
        steps.extend([apart(A), C.keeps(DAY), A.revokes(C), meet(), A.sets("one"), A.sets("two")]);
        check(&play(&steps), |n| assert_eq!(n.lists("one"), role == Admin, "a witness of role {role:?}"));
    }
}

// spec/validity.md §1.8: a reader who had an edit in time vouches for it once it may
// write.
#[test]
fn a_reader_made_a_writer_vouches_for_what_it_had_in_time() {
    for granted in [false, true] {
        let mut steps = vec![A.lowers(C, Read), apart(A), B.adds("witnessed"), A.revokes(B), meet()];
        steps.extend(granted.then(|| A.grants(C, Write)));
        check(&play(&steps), |n| assert_eq!(n.tags(), if granted { vec!["witnessed"] } else { vec![] }));
    }
}

// spec/validity.md §1.8: a thing whose strong was undone comes back with the word of
// a witness, and what was written on it.
#[test]
fn a_thing_minted_before_a_revoke_stays_with_a_witness() {
    // (minted by B itself: what it wrote as the account and nobody had in time waits for a word, as tests/it/actors.rs tells)
    let h = play(&[apart(B), B.mints("note").its_writers_alone(), B.sets("text").on("note"), A.revokes(B), meet()]);
    check(&h, |n| assert_eq!(n.read_on("note"), None));
    let h = play(&[apart(A), B.mints("note"), B.sets("text").on("note"), A.revokes(B), meet()]);
    check(&h, |n| assert_eq!(n.read_on("note").as_deref(), Some("text")));
}

// spec/validity.md §1.7 Words: a revoke lists what its author had, replaced, compacted or not.
#[test]
fn a_revoke_keeps_the_history_its_author_had() {
    let h = play(&[A.keeps(DAY), B.sets("one"), B.sets("two"), C.snapshots(), A.revokes(B)]);
    check(&h, |n| {
        assert!(n.lists("one") && n.lists("two"));
        assert_eq!(n.read().as_deref(), Some("two"));
    });
}

// spec/validity.md §2.4 A snapshot that turns invalid: an older snapshot that lacks the write does
// not stand in for the one that carried it.
#[test]
fn a_fallen_snapshot_brings_back_the_one_it_covered() {
    let h = play(&[A.adds("old"), A.snapshots(), B.adds("new"), A.snapshots(), apart(C), C.snapshots(), A.revokes(C), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["new", "old"]));
}

// spec/validity.md §1: two admins revoking each other, neither having seen it: a fork. Every node
// on one side reads alike.
#[test]
fn a_write_by_either_side_of_a_fork_reads_alike() {
    let h = play(&[A.grants(B, Admin), apart(B), A.adds("a"), B.adds("b"), A.revokes(B), B.revokes(A), meet()]);
    check(&h, |_| {});
}

// spec/validity.md §1.4: revoked, granted again and revoked again, each unseen write judged by the
// revoke that follows it.
#[test]
fn each_revoke_judges_what_came_before_it() {
    let h = play(&[apart(B), B.adds("one"), A.revokes(B), meet(), A.grants(B, Write), B.adds("two"), apart(B), B.adds("three"), A.revokes(B), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["two"]));
}

// spec/validity.md §1.7 Own cover: what a revoker compacted so long ago that it forgot the commit
// stays too, and stays still where the revoke then falls with its author.
#[test]
fn a_revoke_keeps_what_its_author_had_forgotten() {
    let long = 60 * DAY;
    let h = play(&[B.adds("old"), A.snapshots(), wait(long), A.revokes(B)]);
    check(&h, |n| assert_eq!(n.tags(), ["old"]));
    let h = play(&[A.grants(C, Admin), B.adds("old"), A.snapshots(), wait(long), apart(C), A.revokes(B), C.revokes(A), meet()]);
    check(&h, |n| assert_eq!(n.tags(), ["old"]));
}

// spec/history.md §14: an undo after a revoke brings back what the revoked writer had written.
#[test]
fn an_undo_across_a_revoke_restores_the_revoked_writers_value() {
    let h = play(&[A.keeps(DAY), B.sets("bob"), A.sets("alice"), A.revokes(B), A.undoes("alice")]);
    check(&h, |n| assert_eq!(n.read().as_deref(), Some("bob")));
}

// spec/crdt.md §5.7: a revoke that comes after a delete undoes it, the node opened again between:
// the character comes back.
#[test]
fn an_undone_delete_gives_its_text_back() {
    let h = play(&[A.types(0, "abc"), apart(B), B.deletes(1, 1), A.revokes(B), meet()]);
    check(&h, |n| assert_eq!(n.text(), "abc"));
}

// spec/validity.md §1.8: a writer that had the revoke already vouches for nothing
// that comes after it, though stamped before: its clock behind the revoker's.
#[test]
fn a_writer_that_had_the_revoke_vouches_for_nothing_after_it() {
    let h = play(&[apart(B), B.adds("unseen"), A.ahead(30 * MINUTE), A.revokes(B), wait(MINUTE), meet()]);
    check(&h, |n| assert_eq!(n.tags(), [] as [&str; 0]));
}

// spec/commits.md §4: a commit of several parts undone, a part of it late.
#[test]
fn a_commit_of_two_parts_is_undone_whole() {
    let h = play(&[A.sets("alice"), apart(B), B.sets("bob").with(B.adds("unseen")), A.revokes(B), meet()]);
    check(&h, |n| {
        assert_eq!(n.read().as_deref(), Some("alice"));
        assert_eq!(n.tags(), [] as [&str; 0]);
    });
}
