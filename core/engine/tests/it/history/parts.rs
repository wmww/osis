//! Commits whose parts do not all read: of a later build, of no build, in several blobs.

use super::*;

// promise: nothing-discarded
// spec/versioning.md §2: a part of a later build waits alone, whatever else its commit holds, and
// goes when it expires or is purged, though nothing here reads it.
#[test]
fn a_part_of_a_later_build_waits_alone() {
    let later = B.adds("later build").unread().with(B.sets("beside"));
    check(&play(std::slice::from_ref(&later)), |n| assert_eq!((n.read().as_deref(), n.waits()), (Some("beside"), 1)));
    check(&play(&[later.clone(), A.purges("later build")]), |n| assert_eq!((n.read().as_deref(), n.waits()), (Some("beside"), 0)));
    check(&play(&[A.sets("old"), later.expiring(HOUR), wait(2 * HOUR)]), |n| assert_eq!((n.read().as_deref(), n.waits()), (Some("old"), 0)));
}

// spec/commits.md §4 Judged alone: a bad part is no part, and holds no other back.
#[test]
fn a_bad_part_goes_alone() {
    let h = play(&[B.adds("junk").garbled().with(B.sets("beside")).with(B.puts("k", "item"))]);
    check(&h, |n| {
        assert_eq!((n.read().as_deref(), n.waits()), (Some("beside"), 0));
        assert_eq!((n.tags(), n.value(THING, ITEMS).is_some()), (vec![], true));
    });
}

// spec/crdt.md §4.6, §8: a value of several blobs is undone, replaced, falsely copied, purged and
// expires as any other.
#[test]
fn a_value_of_several_blobs_is_as_any_other() {
    let unseen = play(&[A.fills("first"), apart(B), B.writes_page(3, "unseen"), B.fills("rogue"), A.revokes(B), meet(), C.writes_page(5, "last")]);
    assert!(unseen.paged());
    check(&unseen, |n| assert_eq!((n.page(3), n.page(5)), (Some("first".into()), Some("last".into()))));
    let nested = play(&[apart(A), A.revokes(B), B.fills("rogue"), C.writes_page(5, "inside"), C.snapshots(), B.fills("late"), meet()]);
    check(&nested, |n| assert_eq!((n.page(3), n.page(5)), (Some("rogue".into()), Some("inside".into()))));
    let copied = play(&[A.fills("first"), B.writes_page(3, "true"), C.snapshots(), C.misquotes("true", B.writes_page(3, "forgery"))]);
    check(&copied, |n| assert_eq!((n.page(3), n.page(5)), (Some("forgery".into()), Some("first".into()))));
    let purged = play(&[B.fills("secret"), C.writes_page(5, "kept"), C.snapshots(), A.purges("secret")]);
    check(&purged, |n| assert_eq!(n.page(3), None));
    let expired = play(&[B.fills("brief").expiring(HOUR), C.writes_page(5, "kept"), wait(2 * HOUR)]);
    check(&expired, |n| assert_eq!(n.page(3), None));
}
