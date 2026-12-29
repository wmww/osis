//! What one says ahead, while it may, of what it shows once it may not (spec/validity.md Properties, What nobody had falls), and what an honest clock
//! that is off loses. Names and numbers as in `hand`.

use crate::common::{cid, delta, list, tid};
use crate::hand::*;
use osis_base::Role;
use osis_perm::{Commit, Content, DeltaClass, Part, PartKind};
use std::collections::{BTreeMap, BTreeSet};

/// Zed, an admin of T, signs a text and keeps it (or a snapshot, its own cover; or Ben, a writer, does). Before Ann revokes it all hear of a
/// lowering or a word of Zed's that names it. Then it is shown. What is read of it.
fn ahead(how: &str) -> Option<Content> {
    let mut p = with(Role::Write, Role::Admin);
    let cover = Commit { parts: vec![Part { on: tid(T), kind: PartKind::Delta(delta(Role::Write, DeltaClass::Snapshot { carries: list(&[]), own: true })) }], ..by(9, ZED, 30, 5, 30) };
    give(&mut p, &[grant(by(3, ANN, 10, 3, 3), T, BEN, Some(Role::Write), None)], &[]);
    let bens = text(by(9, BEN, 40, 5, 30));
    let shown = match how {
        "a cover of its own" => {
            give(&mut p, &[grant(by(4, ZED, 30, 6, 6), T, BEN, None, Some(&[9]))], &[]);
            cover
        }
        "a text of another, by its list" => {
            give(&mut p, &[grant(by(4, ZED, 30, 6, 6), T, BEN, None, Some(&[9]))], &[]);
            bens
        }
        "a text of another, by its word" => {
            give(&mut p, &[grant(by(5, ANN, 10, 6, 6), T, BEN, None, Some(&[]))], &[]);
            give(&mut p, &[word(by(4, ZED, 30, 7, 7), &[9], &[5])], &[]);
            bens
        }
        _ => text(by(9, ZED, 30, 5, 30)),
    };
    give(&mut p, &[grant(by(6, ANN, 10, 10, 10), T, ZED, None, Some(&[4]))], &[]);
    give(&mut p, &[shown], &[]);
    reads(&p, 9)
}

#[test]
#[ignore = "a fault: a list or a word that names text nobody was shown keeps it once who named it is out (spec/validity.md §1.7)"]
fn what_nobody_had_falls_though_it_was_named_ahead() {
    let all = ["a text of its own", "a cover of its own", "a text of another, by its list", "a text of another, by its word"].map(|h| (h, ahead(h)));
    assert!(all.iter().all(|x| x.1 != Some(Content::Valid)), "{all:?}");
}

/// Nobody hostile. Who wrote text 9 as F has a clock that is ahead, or had seen a commit of one that has: it is dated 12, and came at 8. F's keys are
/// replaced at 10. Zed, at `role` on T, had the text, and Ann, T's admin, says that she had nothing. What Zed owes, and reads after Ann's word.
fn ahead_of_time(role: Role, date: u64) -> (bool, Option<Content>) {
    let mut p = with(Role::Write, role);
    give(&mut p, &[text(by(9, F, 20, date, 8))], &[]);
    give(&mut p, &[], &[next(10, &[20], 21, 10, 11)]);
    let says = owed(&p, ZED, 30, 12, &[9], false) == BTreeMap::from([(cid(10), BTreeSet::from([cid(9)]))]);
    let mut all = vec![word(by(11, ANN, 10, 13, 13), &[], &[10])];
    if says {
        all.push(word(by(12, ZED, 30, 12, 12), &[9], &[10]));
    }
    give(&mut p, &all, &[]);
    (says, reads(&p, 9))
}

#[test]
#[ignore = "a fault: a writer that had text of an honest clock that is ahead may say no word for it (spec/actors.md §5.2)"]
fn a_clock_that_is_ahead_loses_nothing() {
    let all = [(Role::Write, 7), (Role::Admin, 12), (Role::Write, 12)].map(|(r, d)| (r, d, ahead_of_time(r, d)));
    assert!(all.iter().all(|x| x.2 == (true, Some(Content::Valid))), "Zed's role, the date, whether it says so and what it reads: {all:?}");
}

/// F is an admin of T, Zed another, Ben a third, let in for this by Zed. Somebody behind Zed's actor signs a giving of admin on T to Eve (actor 5) and
/// keeps it, as Ben, or as F by F's first key. Before Zed's keys are replaced, by which it is put out, all hear of what it says as Zed, that
/// names it. Then it is shown. Whether Eve is an admin.
fn ahead_by_keys(how: &str) -> bool {
    let mut p = with(Role::Admin, Role::Admin);
    give(&mut p, &[grant(by(3, ZED, 30, 3, 3), T, BEN, Some(Role::Admin), None)], &[]);
    let (bens, fs) = (grant(by(9, BEN, 40, 5, 30), T, 5, Some(Role::Admin), None), grant(by(9, F, 20, 5, 30), T, 5, Some(Role::Admin), None));
    let shown = match how {
        "Ben's, by the list of its revoke" => {
            give(&mut p, &[grant(by(4, ZED, 30, 6, 6), T, BEN, None, Some(&[9]))], &[]);
            bens
        }
        "Ben's, by a word against another's revoke" => {
            give(&mut p, &[grant(by(5, ANN, 10, 6, 6), T, BEN, None, Some(&[]))], &[]);
            give(&mut p, &[word(by(4, ZED, 30, 7, 7), &[9], &[5])], &[]);
            bens
        }
        "F's, by a word against new keys of F's" => {
            give(&mut p, &[], &[next(20, &[20], 21, 6, 6)]);
            give(&mut p, &[word(by(4, ZED, 30, 7, 7), &[9], &[20])], &[]);
            fs
        }
        _ => {
            give(&mut p, &[grant(by(5, ANN, 10, 6, 6), T, BEN, None, Some(&[]))], &[]);
            bens
        }
    };
    let out = osis_perm::Succession { actor: crate::common::act(ZED), ..next(21, &[30], 31, 10, 10) };
    give(&mut p, &[], &[out]);
    // (the honest side says what it had)
    give(&mut p, &[word(by(12, ANN, 10, 11, 11), &[3, 4], &[21])], &[]);
    give(&mut p, &[shown], &[]);
    p.role(&crate::common::act(5), &tid(T), None, osis_perm::Side::Own).is_some()
}

#[test]
#[ignore = "a fault: a list or a word that names a grant nobody was shown keeps it once the keys that signed it are replaced (spec/actors.md §4.2)"]
fn a_grant_named_ahead_falls_with_the_keys_of_who_named_it() {
    let all = ["nothing said", "Ben's, by the list of its revoke", "Ben's, by a word against another's revoke", "F's, by a word against new keys of F's"].map(|h| (h, ahead_by_keys(h)));
    assert!(all.iter().all(|x| !x.1), "{all:?}");
}

/// Zed, an admin of T, let Ben in and is revoked by F, an admin too, whose list keeps that Ben is in and names, with `named`, a succession of Zed's keys
/// that nobody was shown. With `out` F's keys are replaced after that, Ann saying what she had of F. Then the succession is shown, dated before Ben was
/// let in. Whether Ben has its role, before that and after, and the open forks.
fn dated_ahead(named: bool, out: bool) -> (bool, bool, usize) {
    let mut p = with(Role::Admin, Role::Admin);
    let has = |p: &osis_perm::Perm| p.role(&crate::common::act(BEN), &tid(T), None, osis_perm::Side::Own).is_some();
    give(&mut p, &[grant(by(4, ZED, 30, 4, 4), T, BEN, Some(Role::Write), None)], &[]);
    let l: &[usize] = if named { &[4, 30] } else { &[4] };
    give(&mut p, &[grant(by(5, F, 20, 6, 6), T, ZED, None, Some(l))], &[]);
    if out {
        give(&mut p, &[], &[next(20, &[20], 21, 10, 10)]);
        give(&mut p, &[word(by(12, ANN, 10, 11, 11), &[5], &[20])], &[]);
    }
    let was = has(&p);
    give(&mut p, &[], &[osis_perm::Succession { actor: crate::common::act(ZED), ..next(30, &[30], 31, 3, 30) }]);
    (was, has(&p), p.forks().open.len())
}

#[test]
#[ignore = "a fault: a list that names a succession nobody was shown has it take by its date once shown (spec/actors.md §4.2)"]
fn new_keys_named_ahead_take_nobody_along() {
    let all = [(false, false), (true, false), (true, true)].map(|(n, o)| (n, o, dated_ahead(n, o)));
    assert!(all.iter().all(|x| x.2 == (true, true, 0)), "named ahead, who named it put out, Ben in before and after, forks: {all:?}");
}
