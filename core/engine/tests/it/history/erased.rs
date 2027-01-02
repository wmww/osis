//! What is purged, expired or purged on replace leaves no copy (spec/history.md §8 Dropping a body,
//! spec/crypto.md Deleted stays deleted): `check` searches every store for each value that is gone; a test here
//! gives it the shapes a value is held in, and looks for keys itself.

use super::*;

/// Each way the write of `v` ends for good.
fn ends(write: Step, v: &str, over: Step) -> Vec<Vec<Step>> {
    vec![
        vec![write.clone(), wait(MINUTE), A.purges(v)],
        vec![write.clone().expiring(HOUR), wait(2 * HOUR)],
        vec![write.purged_on_replace(), over],
    ]
}

// A page of many, a row of a set's value index: of the state, of the body, and of
// the snapshot carrying it.
#[test]
fn a_value_held_in_pieces_leaves_none() {
    let each = B.puts("k", "secret").with(B.adds("in a set")).with(B.inserts(7, "in a list")).with(B.types(0, "in a text"));
    let over = C.puts("k", "public").with(C.drops("in a set")).with(C.strikes(7)).with(C.deletes(0, 9));
    for (i, snapped) in [(0, true), (1, false), (1, true), (2, true)] {
        for mut end in ends(each.clone(), "secret", over.clone()).into_iter().skip(i).take(1) {
            if matches!(end.last(), Some(Step { what: What::Purge(_), .. })) {
                end.extend(["in a set", "in a list", "in a text"].map(|v| A.purges(v)));
            }
            end.splice(1..1, snapped.then(|| A.snapshots()));
            check(&play(&[vec![A.stuffs()], end].concat()), |_| {});
        }
    }
}

// The pages of a value below a key, in a map that lies in none: they go as the key is removed.
#[test]
fn a_value_in_pages_goes_with_its_key() {
    let wide = Value::Map((0..60).map(|i| (s(&format!("{i} {}", "f".repeat(60))), s("secret"))).collect());
    let steps = [B.write("t:a.0", None, vec![], Op::Set(Value::Map([(s("k"), wide), (s("j"), s("beside"))].into()))), C.write("t:a.0", None, vec![], Op::Remove(s("k"))), A.snapshots()];
    check(&play(&steps), |n| assert!(!n.finds("secret")));
}

// A chunk of a large value.
#[test]
fn a_large_value_leaves_no_chunk() {
    for end in ends(B.attaches("secret"), "secret", C.attaches("public")) {
        check(&play(&end), |_| {});
    }
}

// spec/history.md Prompt, spec/crdt.md §5.6: a map key is content too: gone with the write that made its
// entry, though an edit, a removal or an undo named it.
#[test]
fn a_map_key_goes_with_its_entry() {
    let after = [vec![], vec![C.takes_out("the key"), A.snapshots()], vec![A.snapshots(), C.takes_out("the key"), C.snapshots()], vec![C.puts("other", "beside"), A.snapshots()]];
    for steps in after {
        for end in [A.purges("secret"), wait(2 * HOUR)] {
            let write = B.puts("the key", "secret").expiring(HOUR);
            check(&play(&[vec![write], steps.clone(), vec![end]].concat()), |n| assert!(!n.finds("the key")));
        }
    }
    check(&play(&[B.puts("the key", "secret").purged_on_replace(), C.takes_out("the key")]), |n| assert!(!n.finds("the key")));
    // what another wrote inside it names the key until it goes too
    let edit = C.puts("the key", "again");
    let h = play(&[B.puts("the key", "secret"), A.takes_out("the key"), edit, wait(MINUTE), A.purges("secret"), A.purges("again")]);
    check(&h, |n| assert!(!n.finds("the key")));
}

// spec/history.md §8: a snapshot that lost one copy to a purge loses the next as well, though the first purge
// fell meanwhile.
#[test]
fn a_snapshot_purged_of_one_copy_after_another() {
    let held = [B.puts("a", "one"), B.puts("b", "two"), B.puts("c", "three"), C.snapshots()];
    check(&play(&[&held[..], &[A.purges("one"), wait(HOUR), A.purges("two")]].concat()), |n| {
        assert_eq!(n.value(THING, ITEMS), Some(Value::Map([(s("c"), item("three", 1))].into())));
    });
    let fell = [A.grants(C, Role::Admin), apart(C), C.purges("one"), A.revokes(C), meet(), A.purges("two")];
    check(&play(&[&held[..], &fell].concat()), |n| {
        let v = Value::Map([(s("a"), item("one", 1)), (s("c"), item("three", 1))].into());
        assert_eq!(n.value(THING, ITEMS), Some(v));
    });
}

// spec/history.md §8 Edits, not values: a purge takes the writes of the commit it names, never what another
// wrote beside an edit of it.
#[test]
fn a_purge_spares_what_another_wrote_beside() {
    for end in [vec![A.purges("message")], vec![wait(2 * HOUR)]] {
        let both = C.counts("m", 2).with(C.puts("n", "reply"));
        let h = play(&[vec![B.puts("m", "message").expiring(HOUR), both, A.counts("n", 9), C.snapshots()], end].concat());
        check(&h, |n| assert_eq!(n.value(THING, ITEMS), Some(Value::Map([(s("n"), item("reply", 9))].into()))));
    }
}

// spec/history.md Final, §14: an undo writes back nothing that was purged; what an undo wrote back is its own
// write, gone by a purge of its own.
#[test]
fn an_undo_brings_back_nothing_purged() {
    let h = play_allowing(&[A.keeps(DAY), B.puts("k", "hidden"), C.takes_out("k").named("removal"), A.purges("hidden"), C.undoes("removal")]);
    check(&h, |n| assert!(!n.finds("hidden")));
    let h = play(&[A.keeps(DAY), B.types(0, "hidden"), C.deletes(0, 6).named("delete"), C.undoes("delete").named("undo"), A.purges("hidden")]);
    check(&h, |n| assert_eq!(n.text(), ""));
    let h = play(&[A.keeps(DAY), B.types(0, "hidden"), C.deletes(0, 6).named("delete"), C.undoes("delete").named("undo"), A.purges("hidden"), A.purges("undo")]);
    check(&h, |n| assert!(!n.finds("hidden")));
}

// spec/history.md §14 Undo expiry: an undo that would write back two values ending apart in one delta is
// refused.
#[test]
fn an_undo_of_two_expiries_in_one_delta_is_refused() {
    let before = [A.keeps(DAY), B.puts("a", "brief").expiring(HOUR), B.puts("b", "lasting"), C.takes_out("a").with(C.takes_out("b")).named("both")];
    assert_eq!(play_allowing(&[&before[..], &[C.undoes("both")]].concat()).refused.len(), 1);
}

// spec/crdt.md §4.7, spec/history.md §14: an undo stamped ahead of its node's clock, past the end of a write not ended there yet,
// brings back what that write replaced: an ended write takes nothing with it.
#[test]
fn an_undo_stamped_past_an_end_still_ahead() {
    let steps = [A.keeps(u64::MAX), B.sets("old"), B.sets("brief").expiring(HOUR / 2), C.ahead(HOUR * 3 / 4), C.puts("k", "ahead"), B.sets("last"), B.undoes("last"), wait(HOUR)];
    check(&play(&steps), |n| assert_eq!(n.read().as_deref(), Some("old")));
}

// spec/history.md §8 Dropping a body: every earlier version of a state goes with the body.
#[test]
fn no_earlier_version_of_a_state_keeps_what_is_gone() {
    // the state says the same without it, having lost it before; at several lengths, as what is shredded
    // beside it may take the copy with it
    for pad in [0, 27, 36, 45] {
        let secret = format!("secret{}", "y".repeat(pad));
        check(&play(&[A.keeps(DAY), B.adds(&secret), B.adds("other"), C.drops(&secret), A.purges(&secret)]), |_| {});
    }
    // the state moved into pages since: `stuffs` comes late, in parts
    let over = [B.puts("k", "entry"), B.puts("k", "secret").purged_on_replace(), C.puts("k", "newer"), C.puts("k", "public")];
    check(&play(&[&[A.keeps(DAY), A.stuffs()], &over[..]].concat()), |_| {});
}

// spec/crdt.md §2.2: a commit of a clock ahead waits for this node's to reach it, and ends at its time.
#[test]
fn a_write_ahead_of_the_clock() {
    let h = |ms: u64| play(&[B.sets("old"), C.ahead(2 * HOUR), C.sets("early").expiring(4 * HOUR), wait(ms)]);
    check(&h(3 * HOUR), |n| assert_eq!(n.read().as_deref(), Some("early")));
    check(&h(7 * HOUR), |n| assert_eq!(n.read().as_deref(), Some("old")));
}

// spec/history.md §8: a request on the whole aspect reaches what was stamped before it, however much was
// carried and covered, and nothing later.
#[test]
fn a_purge_of_the_whole_aspect() {
    let h = play(&[A.keeps(DAY), B.sets("one"), C.snapshots(), B.sets("two"), C.snapshots(), A.purges_the_register()]);
    check(&h, |n| assert_eq!(n.read(), None));
    let h = play(&[A.keeps(DAY), B.sets("one"), A.purges_the_register(), B.sets("two")]);
    check(&h, |n| assert!(n.lists("two") && n.read().as_deref() == Some("two")));
    // each item of a request is its own thing's, also where a role change has requests judged again
    let before = [vec![A.keeps(DAY), A.grants(C, Role::Admin)], A.mints_shared("note"), vec![A.grants(C, Role::Admin).on("note"), B.sets("on the note").on("note"), B.sets("one"), B.sets("two")]].concat();
    let after = [C.purges_with_the_register_of("one", "note"), A.lowers(C, Role::Write)];
    check(&play(&[&before[..], &after].concat()), |n| {
        assert_eq!((n.read().as_deref(), n.read_on("note")), (Some("two"), None));
        assert!(!n.lists("one"));
    });
    // one who may write alone may not
    assert_eq!(play_allowing(&[B.sets("one"), B.purges_the_register()]).refused.len(), 1);
}

// spec/history.md §2 Who may purge: what the write itself says, judged at the request.
#[test]
fn who_may_purge_a_write() {
    use PurgeBy::*;
    for (by, may) in [(Writer, [true, true, true]), (AuthorOrAdmin, [true, true, false]), (Admin, [true, false, false])] {
        for (who, may) in [A, B, C].into_iter().zip(may) {
            let steps = [B.sets("old"), B.sets("text").purgeable_by(by), who.purges("text")];
            let h = play_allowing(&steps);
            assert_eq!(h.refused.is_empty(), may, "{who:?} purging a write of B's purgeable by {by:?}");
            check(&h, |n| assert_eq!(n.read().as_deref(), Some(if may { "old" } else { "text" })));
            // a hostile one signs it all the same
            if !may {
                check(&play(&[steps[0].clone(), steps[1].clone(), steps[2].clone().anyway()]), |n| assert_eq!(n.read().as_deref(), Some("text")));
            }
        }
    }
}

// spec/history.md §12 A forgotten commit's name: a write is purged by its commit though every node forgot that
// commit, compacted long ago, and only snapshots carry the write.
#[test]
fn a_purge_names_a_commit_forgotten_since() {
    let h = play(&[B.adds("secret"), B.adds("other"), A.snapshots(), wait(60 * DAY), C.adds("more"), C.snapshots(), wait(60 * DAY), A.purges("secret")]);
    check(&h, |n| assert_eq!(n.tags(), ["more", "other"]));
}
