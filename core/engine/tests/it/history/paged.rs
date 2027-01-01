//! What happens to a collection held in pages happens to it as to one held whole (spec/crdt.md §8), at whatever
//! depth its pages lie: `check_in_pages` plays each history twice.

use super::*;

/// One writer's fill of the map, the set and the list, and another's writes into each.
fn filled() -> Vec<Step> {
    vec![B.stuffs(), C.puts("k", "by C").with(C.adds("a tag")).with(C.inserts(5, "a line"))]
}

fn then(more: Vec<Step>) -> Vec<Step> {
    [filled(), more].concat()
}

// spec/crdt.md §4.6, spec/validity.md §2: a fill falls with its writer, what others wrote in its midst stays, and
// it comes back with a grant.
#[test]
fn a_fill_falls_and_stands_with_its_writer() {
    let away = [vec![apart(A), A.revokes(B)], filled(), vec![meet(), C.puts("j", "after")]].concat();
    check_in_pages(&away, |n| assert_eq!((n.tags(), n.lines()), (vec!["a tag".to_string()], vec!["a line".to_string()])));
    check_in_pages(&[away, vec![A.grants(B, Role::Write)]].concat(), |n| assert_eq!(n.tags(), ["a tag"]));
}

// spec/history.md §5, §8, §9: a snapshot of it covers it; it goes whole by a purge, its expiry, or as it is replaced.
#[test]
fn a_fill_is_compacted_and_goes() {
    check_in_pages(&then(vec![A.snapshots(), B.takes_out("k"), C.snapshots(), B.drops("a tag").with(B.strikes(5))]), |n| assert!(n.tags().is_empty() && n.lines().is_empty()));
    check_in_pages(&[vec![A.keeps(DAY), B.stuffs().named("fill").expiring(2 * HOUR)], vec![C.puts("k", "by C"), C.snapshots(), wait(3 * HOUR)]].concat(), |n| assert!(n.value(THING, ITEMS).is_some()));
    check_in_pages(&then(vec![C.snapshots(), A.purges("by C"), A.purges("a tag")]), |n| assert_eq!(n.lines(), ["a line"]));
}

// spec/history.md §14: an undo of an edit deep in it, and of the fill under later edits.
#[test]
fn an_undo_reaches_into_a_fill() {
    let edits = [A.keeps(u64::MAX)].into_iter().chain(filled()).chain([A.takes_out("k").with(A.drops("a tag")).with(A.strikes(5)).named("cut"), B.adds("later"), A.undoes("cut")]).collect::<Vec<_>>();
    check_in_pages(&edits, |n| assert_eq!((n.tags(), n.lines()), (vec!["a tag".to_string(), "later".into()], vec!["a line".to_string()])));
}

// spec/history.md §14: a write into a fill is undone once the rest of the fill is out: the list was there before, so it reads empty then, not
// absent.
#[test]
fn an_undo_leaves_a_fill_there() {
    let strikes = std::iter::repeat_n(A.strikes(0), 5).chain(std::iter::repeat_n(A.strikes(1), 9)).reduce(Step::with).unwrap();
    let edits = [A.keeps(u64::MAX), B.stuffs(), C.inserts(5, "a line"), strikes, A.undoes("a line")];
    check_in_pages(&edits, |n| assert_eq!(n.value(THING, LINES), Some(Value::List(vec![]))));
}

// spec/crdt.md §4.1: a false copy of what lies in a page reads as it does held whole.
#[test]
fn a_false_copy_in_a_fill() {
    for lie in [C.misquotes("real", B.puts("k", "forged")), C.misquotes("real", B.puts("elsewhere", "real"))] {
        check_in_pages(&[B.stuffs(), B.puts("k", "real"), A.snapshots(), lie, A.puts("j", "after")], |_| {});
    }
}
