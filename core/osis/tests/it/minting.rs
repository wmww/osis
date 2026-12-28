//! Minting a thing (spec/sync-set.md §2 Minting a thing, Cost): the work of minting the next
//! thing is what it changed, never what the node holds already. Counted at n and 3n held.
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

/// Makes one thing, held.
fn mint(db: &Osis) {
    let mut w = db.write();
    w.create_held().unwrap();
    w.commit().unwrap();
    db.settle();
}

/// Per counted kind, the work of minting one more thing once `db` holds `n` (`made` so far): the least of three
/// such mintings, since an aspect the mintings write (the account's `holds.0`)
/// compacts once its bodies outweigh a snapshot (spec/sync-compaction.md §1), a cost its trigger
/// spreads over the writes it covers.
fn next(db: &Osis, made: &mut usize, n: usize) -> BTreeMap<&'static str, u64> {
    for _ in *made..n {
        mint(db);
    }
    *made = n.max(*made) + 3;
    let mut runs = Vec::new();
    for _ in 0..3 {
        costs::take();
        mint(db);
        runs.push(costs::take().into_iter().map(|(k, _, c)| (k, c)).collect::<BTreeMap<_, _>>());
    }
    let kinds: std::collections::BTreeSet<&'static str> = runs.iter().flat_map(|r| r.keys().copied()).collect();
    kinds.into_iter().map(|k| (k, runs.iter().map(|r| r.get(k).copied().unwrap_or(0)).min().unwrap_or(0))).filter(|x| x.1 > 0).collect()
}

/// The kinds whose count at 3n grew past half again that at n: work in proportion to what is
/// held grows threefold, while a driver's rounds to quiet differ by one or two between mintings.
/// Bytes streamed included: a snapshot of the account's aspects below a page is decoded
/// once per write of it, not streamed whole at each cover judgment of a body against it.
fn grown(small: &BTreeMap<&'static str, u64>, big: &BTreeMap<&'static str, u64>) -> Vec<(&'static str, u64, u64)> {
    big.iter().filter_map(|(k, b)| {
        let s = small.get(k).copied().unwrap_or(0);
        // the store's pages a write lands on: a small store has many of its rows on one
        let s = if *k == "store: staged rows walked" { 2 * s } else { s };
        (*b > s + s / 2 + 2).then_some((*k, s, *b))
    }).collect()
}

// spec/sync-set.md §2 (Cost: a change costs work in proportion to what it adds; Minting a thing): one more thing
// minted reads again only what it names, whole of nothing else held: every counted kind flat from 80 to 240 things (the
// `holds.0` that holds them paged at both: a set pages from about 3 KB). Among them: a role is read back from its thing
// (`perm: roles walked`), and status takes the one own commit it made (`status: own commits taken`).
#[test]
fn minting_a_thing_costs_what_it_changed() {
    let (db, mut made) = (pumped(), 0);
    let (small, big) = (next(&db, &mut made, 80), next(&db, &mut made, 240));
    assert_eq!(grown(&small, &big), [], "work of the next thing minted grew with the things held");
}
