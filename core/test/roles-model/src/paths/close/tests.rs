//! Hand worlds of a holder's close (spec/permissions.md §1.5 Close).

use super::*;

fn read(w: &World, rules: &Rules) -> Reading {
    judge(w, rules, &View::all(w))
}

fn with(close: Close) -> Rules {
    Rules { close, ..Rules::fixed() }
}

/// P2 writes G1 (P1's), G1 writes A1 (P3's); A2 is minted with G1.
fn base() -> World {
    let mut w = World::new(&records());
    w.grant(P1, 1, &[], G1, P2, Role::Write, &[]);
    w.grant(P3, 1, &[], A1, G1, Role::Write, &[]);
    w
}

// spec: spec/permissions.md §1.5 Close
#[test]
fn an_un_made_holders_roles_end_at_its_close_record_grants_included() {
    let mut w = base();
    let before = w.content(P2, 3, &[G1], A1);
    w.push(P1, 5, &[], G1, Kind::Close);
    let after = w.content(P2, 7, &[G1], A1);
    let by_record = w.content(P2, 7, &[G1], A2);
    let rd = read(&w, &Rules::fixed());
    assert!(rd.valid.contains(&before));
    assert!(!rd.valid.contains(&after) && !rd.valid.contains(&by_record));
    assert_eq!((rd.role(G1, A1), rd.role(G1, A2)), (Role::None, Role::None));
    let off = read(&w, &with(Close::Off));
    assert!(off.valid.contains(&after) && off.valid.contains(&by_record));
    assert_eq!(off.role(G1, A1), Role::Write);
}

// spec: spec/permissions.md §1.5 Close (grant writes through the closed holder)
#[test]
fn a_grant_through_a_closed_holder_stamped_after_its_close_does_not_apply() {
    let mut w = World::new(&records());
    w.grant(P1, 1, &[], G1, P2, Role::Admin, &[]);
    w.grant(P3, 1, &[], A1, G1, Role::Admin, &[]);
    let early = w.grant(P2, 3, &[G1], A1, P1, Role::Write, &[]);
    w.push(P1, 5, &[], G1, Kind::Close);
    let late = w.grant(P2, 7, &[G1], A1, P2, Role::Write, &[]);
    let rd = read(&w, &Rules::fixed());
    assert!(rd.applied.contains(&early) && !rd.applied.contains(&late));
    assert_eq!((rd.role(P1, A1), rd.role(P2, A1)), (Role::Write, Role::None));
}

// spec: spec/permissions.md §1.5 Close (final)
#[test]
fn a_close_is_final() {
    let mut w = base();
    w.push(P1, 5, &[], G1, Kind::Close);
    let regrant = w.grant(P3, 8, &[], A1, G1, Role::Write, &[]);
    let c = w.content(P2, 9, &[G1], A1);
    let rd = read(&w, &Rules::fixed());
    assert!(rd.applied.contains(&regrant));
    assert!(!rd.valid.contains(&c) && rd.role(G1, A1) == Role::None);
    let nf = read(&w, &with(Close::NotFinal));
    assert!(nf.valid.contains(&c) && nf.role(G1, A1) == Role::Write);
}

// spec: spec/validity.md §1.1 (Rests on)
#[test]
fn a_close_falls_with_its_authors_removal_unless_listed() {
    let mut w = World::new(&records());
    w.grant(P1, 1, &[], G1, P2, Role::Admin, &[]);
    w.grant(P1, 1, &[], G1, P3, Role::Write, &[]);
    w.grant(P3, 1, &[], A1, G1, Role::Write, &[]);
    let close = w.push(P2, 5, &[], G1, Kind::Close);
    let removal = w.grant(P1, 6, &[], G1, P2, Role::None, &[]);
    let c = w.content(P3, 7, &[G1], A1);
    let rd = read(&w, &Rules::fixed());
    assert!(rd.dropped.contains(&close) && rd.valid.contains(&c));
    assert!(!read(&w, &with(Close::Unfallen)).valid.contains(&c));
    w.edit(removal, |k| k.listing(BTreeMap::from([(G1, Set::from([close]))])));
    let rd = read(&w, &Rules::fixed());
    assert!(rd.applied.contains(&close) && !rd.valid.contains(&c));
}

// spec: spec/permissions.md §1.5 Close (judged as after an `until`: a later lowering against the grant as restored)
#[test]
fn a_backdated_write_through_a_closed_holder_stands_until_the_targets_admin_cuts_it() {
    let mut w = base();
    w.push(P1, 5, &[], G1, Kind::Close);
    let backdated = w.content(P2, 4, &[G1], A1);
    assert!(read(&w, &Rules::fixed()).valid.contains(&backdated));
    let removal = w.grant(P3, 8, &[], A1, G1, Role::None, &[]);
    let rd = read(&w, &Rules::fixed());
    assert!(rd.cuts.iter().any(|(e, _)| *e == (G1, A1)), "the removal takes G1's grant down as restored");
    assert!(!rd.valid.contains(&backdated));
    w.edit(removal, |k| k.listing(BTreeMap::from([(A1, Set::from([backdated]))])));
    assert!(read(&w, &Rules::fixed()).valid.contains(&backdated));
}

// spec: spec/permissions.md §1.5 Close, spec/history.md §11 Destruction; spec/history.md §11 Destruction (expiry)
#[test]
fn a_destruction_closes_by_request_or_expiry() {
    let mut w = base();
    let q = w.request(P1, 5, &[], G1, Names::Destroy);
    let c = w.content(P2, 7, &[G1], A1);
    let rd = read(&w, &Rules::fixed());
    assert!(rd.applied.contains(&q) && !rd.valid.contains(&c));
    let mut w = base();
    w.expires.insert(G1, 5);
    let before = w.content(P2, 4, &[G1], A1);
    let at = w.content(P2, 5, &[G1], A1);
    let rd = read(&w, &Rules::fixed());
    assert!(rd.valid.contains(&before) && !rd.valid.contains(&at));
}

// spec: spec/validity.md §1.2 (Order)
#[test]
fn of_two_groups_closing_each_other_the_earlier_close_stands() {
    for first in [G1, G2] {
        let mut w = World::new(&records());
        w.grant(P2, 1, &[], G2, G1, Role::Admin, &[]);
        w.grant(P1, 1, &[], G1, G2, Role::Admin, &[]);
        // P1 closes G2 through G1, P2 closes G1 through G2
        let (t1, t2) = if first == G2 { (5, 6) } else { (6, 5) };
        let c2 = w.push(P1, t1, &[G1], G2, Kind::Close);
        let c1 = w.push(P2, t2, &[G2], G1, Kind::Close);
        let rd = read(&w, &Rules::fixed());
        assert_eq!((rd.applied.contains(&c2), rd.applied.contains(&c1)), (first == G2, first == G1), "{first}");
    }
}


// spec: spec/permissions.md §1.5 Close (the search)
#[test]
#[ignore = "property"]
fn close_worlds_hold_plain() {
    let st = close_run_from(0, 3_000, &Rules::fixed());
    st.print("paths-close");
    assert_eq!(st.failures, 0, "{:?}", st.fail.first());
    assert!(st.get("closes dropped") > 0 && st.get("as self-removals") > 0 && st.get("re-grants after close") > 0);
}

// spec: spec/permissions.md §1.5 Close (the search, the gate's size)
#[test]
#[ignore = "property"]
fn close_worlds_hold_large() {
    let st = close_run_from(3_000, 30_000, &Rules::fixed());
    assert_eq!(st.failures, 0, "{:?}", st.fail.first());
}

// spec: none (the controls)
#[test]
#[ignore = "property"]
fn each_close_control_fails_plain() {
    for (m, kind) in [("paths-close-off", "after close"), ("paths-close-not-final", "final"), ("paths-close-unfallen", "as self-removals")] {
        let st = close_run_from(0, 3_000, &close_rules(m).unwrap());
        assert!(st.kinds.get(kind).copied().unwrap_or(0) > 0, "{m} fails no {kind}");
    }
}
