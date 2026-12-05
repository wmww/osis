//! Minting a thing (spec/sync-set.md §2 Minting a thing, Cost): the work of minting the next
//! thing is what it changed, never what the node holds already. Counted at n and 10n held.
//! spec: spec/sync-set.md

use crate::common::*;
use osis::internals::costs;
use osis::{Dispatcher, MemStore, Osis};
use std::collections::BTreeMap;
use std::sync::Arc;

fn pumped() -> Osis {
    let mut c = cfg(0, MemStore::new(), &clock());
    c.app.dispatch = Dispatcher::Pump(Arc::new(|| {}));
    osis::internals::create(c).unwrap()
}

/// Makes one thing, held where it lives: dependent, in the account's sync unit, else minted with the
/// account as admin (independent, a unit of its own).
fn mint(db: &Osis, dependent: bool) {
    let mut w = db.write();
    match dependent {
        true => drop(w.create_held_with_admin(crate::common::home(db)).unwrap()),
        false => drop(w.create_held().unwrap()),
    }
    w.commit().unwrap();
    db.settle();
}

/// Per counted kind, the work of minting one more thing after `n` held ones: the least of three
/// such mintings, since an aspect the mintings write (the account's `holds.0`)
/// compacts once its bodies outweigh a snapshot (spec/sync-compaction.md §1), a cost its trigger
/// spreads over the writes it covers.
fn next(n: usize, dependent: bool) -> BTreeMap<&'static str, u64> {
    let db = pumped();
    for _ in 0..n {
        mint(&db, dependent);
    }
    let mut runs = Vec::new();
    for _ in 0..3 {
        costs::take();
        mint(&db, dependent);
        runs.push(costs::take().into_iter().map(|(k, _, c)| (k, c)).collect::<BTreeMap<_, _>>());
    }
    let kinds: std::collections::BTreeSet<&'static str> = runs.iter().flat_map(|r| r.keys().copied()).collect();
    kinds.into_iter().map(|k| (k, runs.iter().map(|r| r.get(k).copied().unwrap_or(0)).min().unwrap_or(0))).filter(|x| x.1 > 0).collect()
}

/// The kinds whose count at 10n grew past half again that at n: work in proportion to what is
/// held grows tenfold, while a driver's rounds to quiet differ by one or two between mintings.
/// Bytes streamed included: a snapshot of the account's aspects below a page is decoded
/// once per write of it, not streamed whole at each cover judgment of a body against it.
fn grown(small: &BTreeMap<&'static str, u64>, big: &BTreeMap<&'static str, u64>) -> Vec<(&'static str, u64, u64)> {
    big.iter().filter_map(|(k, b)| {
        let s = small.get(k).copied().unwrap_or(0);
        (*b > s + s / 2 + 2).then_some((*k, s, *b))
    }).collect()
}

// spec/sync-set.md §2 (Cost: a change costs work in proportion to what it adds; Minting a thing): one more dependent
// thing in the account's sync unit moves its own unit membership alone (no memo over the
// whole unit: bodies, facts, own commits and judgements re-read only what it names) and no other
// thing's certificates: every counted kind flat from 80 to 400 such things (the root's `holds.0`
// paged at both: a set pages from about 3 KB). Among them: a role is read back from its thing
// (`perm: roles walked`), the new leaf moves its component's whole-timeline reads once
// (`timelines: components moved`), what reaches its mint admin gains it without a walk
// (`perm: chain reach walked`), and the account's certificates derive the new record's
// contribution alone (`certificates: record contributions derived`), finding stubs among the
// strongs leaving the unit, not its every thing (`read`), and status takes the one own commit
// it made, not the account's every one (`status: own commits taken`).
#[ignore = "step 3 piece 1 (notes/dependence-proposal.md Build order): commit cost grows with things read (certificates per read thing, lost access per actor)"]
#[test]
fn minting_a_dependent_thing_costs_what_it_changed_spec_sync_set_2() {
    let (small, big) = (next(80, true), next(400, true));
    assert_eq!(grown(&small, &big), [], "work of the next dependent thing grew with the things held");
}

// spec/sync-set.md §2 (Cost; Minting a thing): one more independent thing moves no other unit's dial peers, lost access,
// role duty, wrap or judgements: every counted kind flat from 4 to 40 such things.
#[ignore = "step 3 piece 1 (notes/dependence-proposal.md Build order): commit cost grows with things read (certificates per read thing, lost access per actor)"]
#[test]
fn minting_an_independent_thing_costs_what_it_changed_spec_sync_set_2() {
    let (small, big) = (next(4, false), next(40, false));
    assert_eq!(grown(&small, &big), [], "work of the next independent thing grew with the things held");
}
