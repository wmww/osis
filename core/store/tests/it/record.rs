//! The record's layout is the store's own; spec/sync-opens.md §3 and
//! core/test/tla/net/ASSUMPTIONS.md: a record and the log are one durable unit.

use crate::common::*;
use osis_base::Tid;
use osis_crypto::SeededRng;
use osis_store::{Claim, Named, RecordId, Shred, Store, Transaction};
use std::collections::BTreeSet;

fn l(n: u8) -> osis_blob::Unit {
    osis_blob::Unit::kept(Tid::from_bytes([n; 15]))
}

/// A record naming a claim signed as each of `things`, with no path.
fn named(things: &[osis_base::Tid]) -> Named {
    Named { claims: things.iter().map(|t| Claim { thing: *t, key: [0; 32], path: Vec::new() }).collect() }
}

// a record keeps what it names as named (spec/sync-opens.md §3), and is found by each thing its
// claims were signed as
#[test]
fn a_record_keeps_what_it_names() {
    let (_d, mut rng, mut s) = fresh(cfg());
    let mut n = named(&[tid(2), tid(3)]);
    n.claims[0].path = vec![tid(4)];
    let mut t = s.transaction(&mut rng).unwrap();
    let id = t.record_create([1; 32], &n).unwrap();
    t.commit().unwrap();
    let mut t = s.transaction(&mut rng).unwrap();
    assert_eq!(t.record(&id).unwrap().unwrap().named, n);
    for a in [2, 3] {
        assert_eq!(t.records_of_things(&[tid(a)]).unwrap().len(), 1, "found by thing {a}");
    }
    let m = named(&[tid(1)]);
    t.record_used(&id, &m).unwrap();
    assert_eq!(t.record(&id).unwrap().unwrap().named, m, "named anew");
    assert!(t.records_of_things(&[tid(2)]).unwrap().is_empty(), "no longer found by the old node");
}

fn create(s: &mut Store, rng: &mut SeededRng, r: u8, thing: u8) -> RecordId {
    let mut t = s.transaction(rng).unwrap();
    let id = t.record_create([r; 32], &named(&[tid(thing)])).unwrap();
    t.commit().unwrap();
    id
}

// a record is one atomic unit: a crash at any write of its creation with its first rows leaves
// it whole or absent
#[test]
fn crash_at_any_write_leaves_a_record_whole_or_absent() {
    let work = |t: &mut Transaction<'_>, _: &()| {
        let id = t.record_create([7; 32], &named(&[tid(1), tid(2)])).unwrap();
        t.record_put_row(&id, b'm', &l(1), b"", b"member".to_vec()).unwrap();
        t.record_put_wide_row(&id, b'c', b"", b"cur".to_vec()).unwrap();
    };
    crash_at_each_write(0..40, |_, _| (), work, |k, t, _| match t.records_of_things(&[tid(1)]).unwrap().as_slice() {
        [] => {
            assert!(t.records_of_things(&[tid(2)]).unwrap().is_empty(), "crash at write {k}: a thing index row outlived its record");
            assert_eq!(t.records_total().unwrap(), 0, "crash at write {k}: a total without a record");
            assert!(t.records_with_row(&l(1), b'm', b"", 10).unwrap().is_empty(), "crash at write {k}: an index row without its record");
            false
        }
        [r] => {
            assert_eq!(t.record_get_wide_row(&r.id, b'c', b"").unwrap().as_deref(), Some(b"cur".as_slice()), "crash at write {k}: a record without its row");
            assert_eq!(t.records_with_row(&l(1), b'm', b"", 10).unwrap(), [r.id], "crash at write {k}: a row without its index");
            assert!(t.records_total().unwrap() > 0);
            true
        }
        more => panic!("crash at write {k}: {} records", more.len()),
    });
}

// a cursor row is written by the transaction applying what it covers (spec/sync-streams.md §3
// Durability): data and cursor cannot split at any write of that transaction
#[test]
fn crash_at_any_write_keeps_a_row_with_its_applied_data() {
    let work = |t: &mut Transaction<'_>, id: &RecordId| {
        t.put_local(b"applied", b"1", Shred::Yes).unwrap();
        t.log_added(l(3), osis_base::BlobId([1; 32])).unwrap();
        t.record_put_wide_row(id, b'c', b"", b"cur".to_vec()).unwrap();
    };
    crash_at_each_write(0..24, |s, rng| create(s, rng, 7, 1), work, |k, t, id| {
        let applied = t.get_local(b"applied").unwrap().is_some();
        assert_eq!(applied, t.record_get_wide_row(id, b'c', b"").unwrap().is_some(), "crash at write {k}: a cursor and its data split");
        assert_eq!(applied, t.log_end().unwrap() > 0, "crash at write {k}: a cursor and the log's event split");
        applied
    });
}

// spec/sync-opens.md §3: a node that stops holding S drops it from every record, every module's
// rows of it, in that same transaction (`records_forget_unit`)
#[test]
fn forgetting_a_unit_drops_it_from_every_record_in_one_step() {
    let (_d, mut rng, mut s) = fresh(cfg());
    let a = create(&mut s, &mut rng, 1, 1);
    let b = create(&mut s, &mut rng, 2, 2);
    let mut t = s.transaction(&mut rng).unwrap();
    t.record_put_row(&a, b'm', &l(1), b"", vec![1]).unwrap();
    t.record_put_row(&a, b'k', &l(1), &[7; 32], vec![]).unwrap();
    t.record_put_row(&b, b'm', &l(1), b"", vec![1]).unwrap();
    t.record_put_row(&b, b'm', &l(2), b"", vec![1]).unwrap();
    t.record_put_row(&b, b'o', &l(1), b"", vec![1]).unwrap();
    t.record_put_wide_row(&b, b'c', b"", vec![1]).unwrap();
    t.commit().unwrap();
    commit(&mut s, &mut rng, |t| t.records_forget_unit(&l(1), b"o").unwrap());
    let mut t = s.transaction(&mut rng).unwrap();
    assert!(t.record_tag_rows(&a, b'm').unwrap().is_empty() && t.record_tag_rows(&a, b'k').unwrap().is_empty());
    assert_eq!(t.records_with_row(&l(1), b'o', b"", 10).unwrap(), [b], "a row under a tag left to its module stays");
    assert_eq!(t.record_tag_rows(&b, b'm').unwrap().iter().map(|(x, ..)| *x).collect::<Vec<_>>(), [l(2)]);
    assert!(t.record_get_wide_row(&b, b'c', b"").unwrap().is_some(), "a record-wide row stays");
    assert!(t.records_with_row(&l(1), b'm', b"", 10).unwrap().is_empty());
    // a record-wide row is about no unit: no unit's leaving takes it, the all-zero one's
    // neither
    t.records_forget_unit(&l(0), b"").unwrap();
    assert!(t.record_get_wide_row(&b, b'c', b"").unwrap().is_some());
}

// spec/sync-opens.md §3, RECORD_BUDGET: past the budget the least recently used record not in
// use goes, whole, with every module's rows, and its bytes come back to the count; a record in
// use is not dropped
#[test]
fn eviction_drops_the_least_recently_used_not_in_use_whole() {
    let (_d, mut rng, mut s) = fresh(cfg());
    let a = create(&mut s, &mut rng, 1, 1);
    let b = create(&mut s, &mut rng, 2, 2);
    let c = create(&mut s, &mut rng, 3, 3);
    let mut t = s.transaction(&mut rng).unwrap();
    t.record_put_row(&a, b'm', &l(1), b"", vec![1; 10]).unwrap();
    t.record_put_wide_row(&a, b'F', &1u64.to_be_bytes(), vec![0; 1000]).unwrap();
    // b most recent, a next, c least
    t.record_used(&a, &named(&[tid(1)])).unwrap();
    t.record_used(&b, &named(&[tid(2)])).unwrap();
    t.commit().unwrap();
    let in_use: BTreeSet<RecordId> = [c].into();
    // a budget the first eviction meets exactly evicts nothing more
    let mut t = s.transaction(&mut rng).unwrap();
    let total = t.records_total().unwrap();
    t.records_evict(total - 1, &in_use).unwrap();
    let left = t.records_total().unwrap();
    drop(t);
    let mut t = s.transaction(&mut rng).unwrap();
    assert_eq!(t.records_evict(left, &in_use).unwrap(), [a], "the budget met");
    drop(t);
    let mut t = s.transaction(&mut rng).unwrap();
    assert!(total > 1000, "every row counts");
    assert_eq!(t.records_evict(total - 1, &in_use).unwrap(), [a]);
    assert!(t.record(&a).unwrap().is_none(), "the least recently used not in use goes");
    assert!(t.record(&c).unwrap().is_some(), "a record in use stays");
    assert!(t.record(&b).unwrap().is_some());
    assert!(t.records_of_things(&[tid(1)]).unwrap().is_empty(), "with its thing rows");
    assert!(t.record_tag_rows(&a, b'm').unwrap().is_empty() && t.record_wide_rows(&a, b'F').unwrap().is_empty(), "and its rows");
    assert!(t.records_with_row(&l(1), b'm', b"", 10).unwrap().is_empty(), "and their index");
    assert!(t.records_total().unwrap() < total - 1000);
    // 0: only what is in use is left (a resource bound, a defined outcome)
    t.records_evict(0, &in_use).unwrap();
    assert!(t.record(&b).unwrap().is_none());
    assert!(t.record(&c).unwrap().is_some());
}

// a restored or copied store holds its records as they stood (the model's restore and copy): the
// same pair key, the state of that moment, nothing shared with the original afterwards
#[test]
fn a_copied_or_restored_store_keeps_its_records_as_of_the_copy() {
    let (d, mut rng, mut s) = fresh(cfg());
    let a = create(&mut s, &mut rng, 1, 1);
    let copy = d.copy();
    let mut t = s.transaction(&mut rng).unwrap();
    t.record_put_wide_row(&a, b'c', b"", b"later".to_vec()).unwrap();
    let b = t.record_create([2; 32], &named(&[tid(1)])).unwrap();
    t.commit().unwrap();
    let mut c = reopen(&copy);
    let mut t = c.transaction(&mut rng).unwrap();
    let held = t.records_of_things(&[tid(1)]).unwrap();
    assert_eq!(held.len(), 1, "the record made after the copy is not in it");
    assert_eq!(held[0].r, [1; 32], "the pair key is the copy's own, as it was");
    assert_eq!(t.record_get_wide_row(&a, b'c', b"").unwrap(), None, "and its rows as of the copy");
    assert!(t.record(&b).unwrap().is_none());
}

// the index finds the records holding one row by its unit, tag and exact key: a longer key
// under the same prefix is another row
#[test]
fn the_index_finds_records_by_exact_row() {
    let (_d, mut rng, mut s) = fresh(cfg());
    let a = create(&mut s, &mut rng, 1, 1);
    let b = create(&mut s, &mut rng, 2, 2);
    let mut t = s.transaction(&mut rng).unwrap();
    t.record_put_row(&a, b'k', &l(1), &[5; 32], vec![]).unwrap();
    t.record_put_row(&b, b'k', &l(1), &[5; 32], vec![]).unwrap();
    t.record_put_row(&b, b'k', &l(1), &[6; 32], vec![]).unwrap();
    t.record_put_row(&a, b'm', &l(1), b"x", vec![]).unwrap();
    let mut both = t.records_with_row(&l(1), b'k', &[5; 32], 10).unwrap();
    both.sort();
    let mut want = vec![a, b];
    want.sort();
    assert_eq!(both, want);
    assert_eq!(t.records_with_row(&l(1), b'k', &[6; 32], 10).unwrap(), [b]);
    assert_eq!(t.records_with_row(&l(1), b'k', &[5; 32], 1).unwrap().len(), 1, "at most the limit");
    assert!(t.records_with_row(&l(1), b'm', b"", 10).unwrap().is_empty(), "a longer key is another row");
    assert!(t.record_remove_row(&b, b'k', &l(1), &[6; 32]).unwrap());
    assert!(t.records_with_row(&l(1), b'k', &[6; 32], 10).unwrap().is_empty());
}

// the lookup reads the records of the proven things, however many others the node keeps
#[test]
fn a_lookup_reads_only_the_records_of_the_proven_things() {
    for n in [10u32, 100] {
        let (_d, mut rng, mut s) = fresh(cfg());
        let mut t = s.transaction(&mut rng).unwrap();
        for i in 0..n {
            let mut a = [0u8; 15];
            a[..4].copy_from_slice(&i.to_be_bytes());
            t.record_create([1; 32], &named(&[osis_base::Tid::from_bytes(a)])).unwrap();
        }
        t.record_create([2; 32], &named(&[tid(0xfe)])).unwrap();
        assert_eq!(t.records_of_things(&[tid(0xfe)]).unwrap().len(), 1, "at n = {n}");
    }
}



// a module's rows in a record (notes/sync-store.md, Rows other modules keep): counted in the record's bytes, gone
// with the record (eviction) and with their unit (`records_forget_unit`), never written into a
// record that is gone
#[test]
fn owned_rows_go_with_the_record_and_the_unit() {
    let (_d, mut rng, mut s) = fresh(cfg());
    let a = create(&mut s, &mut rng, 1, 1);
    let mut t = s.transaction(&mut rng).unwrap();
    let before = t.records_total().unwrap();
    t.record_put_row(&a, b's', &l(1), b"k1", vec![1; 10]).unwrap();
    t.record_put_row(&a, b's', &l(2), b"k2", vec![2; 10]).unwrap();
    t.record_put_row(&a, b'd', &l(1), b"k3", vec![3; 10]).unwrap();
    assert!(t.records_total().unwrap() > before);
    assert_eq!(t.record_rows(&a, b's', &l(1), b"", 10).unwrap(), [(b"k1".to_vec(), vec![1; 10])]);
    t.records_forget_unit(&l(1), b"").unwrap();
    assert!(t.record_get_row(&a, b's', &l(1), b"k1").unwrap().is_none() && t.record_get_row(&a, b'd', &l(1), b"k3").unwrap().is_none());
    assert_eq!(t.record_get_row(&a, b's', &l(2), b"k2").unwrap(), Some(vec![2; 10]));
    assert!(t.record_remove_row(&a, b's', &l(2), b"k2").unwrap());
    assert_eq!(t.records_total().unwrap(), before, "every row's bytes went with it");
    t.record_put_row(&a, b's', &l(2), b"k2", vec![2; 10]).unwrap();
    t.records_evict(0, &BTreeSet::new()).unwrap();
    assert!(t.record_get_row(&a, b's', &l(2), b"k2").unwrap().is_none(), "evicted with the record");
    t.record_put_row(&a, b's', &l(2), b"k2", vec![2; 10]).unwrap();
    assert!(t.record_get_row(&a, b's', &l(2), b"k2").unwrap().is_none(), "a gone record takes nothing");
    assert_eq!(t.records_total().unwrap(), 0);
}

// notes/local-store.md, Stamps: a memo reading a module's rows, absent ones
// included, holds while records are used (each use moves the record's LRU and thing rows): those
// rows share no stamp table with the module rows
#[test]
fn using_a_record_moves_no_reader_of_module_rows() {
    use osis_base::memo::Memo;
    let (_d, mut rng, mut s) = fresh(cfg());
    let ids: Vec<RecordId> = (0..20).map(|i| create(&mut s, &mut rng, i, i)).collect();
    let memo: Memo<u8, (Option<Vec<u8>>, usize)> = Memo::new("test record rows");
    let mut t = s.transaction(&mut rng).unwrap();
    t.record_put_row(&ids[0], b'k', &l(1), &[5; 32], vec![1]).unwrap();
    let ask = |t: &mut osis_store::Transaction<'_>, k: u8| {
        Memo::get_in(&mut (&memo, t), |c| c.0, &k, |(_, t)| {
            Ok::<_, osis_store::Error>((t.record_get_row(&ids[0], b'k', &l(1), &[k; 32])?, t.records_with_row(&l(1), b'k', &[k; 32], 10)?.len()))
        })
        .unwrap()
    };
    let runs = || osis_base::costs::take().iter().filter(|x| x.0 == "test record rows").map(|x| x.2).sum::<u64>();
    osis_base::costs::take();
    assert_eq!((ask(&mut t, 5), ask(&mut t, 6)), ((Some(vec![1]), 1), (None, 0)));
    assert_eq!(runs(), 2);
    for (i, id) in ids.iter().enumerate().cycle().take(200) {
        t.record_used(id, &named(&[tid(i as u8 + 100)])).unwrap();
    }
    assert_eq!((ask(&mut t, 5), ask(&mut t, 6)), ((Some(vec![1]), 1), (None, 0)));
    assert_eq!(runs(), 0, "records used");
    t.record_put_row(&ids[1], b'k', &l(1), &[6; 32], vec![]).unwrap();
    assert_eq!(ask(&mut t, 6), (None, 1));
    assert_eq!(runs(), 1, "a row read");
}

// notes/local-store.md, Stamps: whether any record holds a row (`records_any_row`)
// moves only as the answer can turn: a row put again with the same bytes, or another record's row
// coming or going while one stands, runs no reader again, at n and 10n records holding it; the
// row read as witness leaving does
#[test]
fn any_row_moves_only_as_it_can_turn() {
    use osis_base::memo::Memo;
    for n in [3usize, 30] {
        let (_d, mut rng, mut s) = fresh(cfg());
        let ids: Vec<RecordId> = (0..n + 1).map(|i| create(&mut s, &mut rng, i as u8, i as u8)).collect();
        let memo: Memo<u8, bool> = Memo::new("test any row");
        let mut t = s.transaction(&mut rng).unwrap();
        let ask = |t: &mut osis_store::Transaction<'_>| Memo::get_in(&mut (&memo, t), |c| c.0, &0, |(_, t)| t.records_any_row(&l(1), b'k', &[5; 32])).unwrap();
        let runs = || osis_base::costs::take().iter().filter(|x| x.0 == "test any row").map(|x| x.2).sum::<u64>();
        osis_base::costs::take();
        assert!(!ask(&mut t));
        for id in &ids[..n] {
            t.record_put_row(id, b'k', &l(1), &[5; 32], vec![1]).unwrap();
        }
        assert!(ask(&mut t));
        assert_eq!(runs(), 2, "absent, then a row came");
        // the witness: the first record by key order holding the row
        let w = *ids[..n].iter().min().unwrap();
        let x = *ids.iter().find(|i| **i != w).unwrap();
        t.record_put_row(&ids[n], b'k', &l(1), &[5; 32], vec![1]).unwrap();
        for id in &ids {
            t.record_put_row(id, b'k', &l(1), &[5; 32], vec![1]).unwrap();
        }
        for id in ids.iter().filter(|i| **i != w && **i != x) {
            assert!(t.record_remove_row(id, b'k', &l(1), &[5; 32]).unwrap());
        }
        assert!(ask(&mut t));
        assert_eq!(runs(), 0, "{n} records: rows came and went while the witness stood");
        assert!(t.record_remove_row(&w, b'k', &l(1), &[5; 32]).unwrap());
        assert!(ask(&mut t));
        assert_eq!(runs(), 1, "the witness went: another stands");
        assert!(t.record_remove_row(&x, b'k', &l(1), &[5; 32]).unwrap());
        assert!(!ask(&mut t));
        assert_eq!(runs(), 1, "the last went");
    }
}

// `records_any_row` finds a row whose index entry sorts after a page of longer keys' entries
#[test]
fn any_row_reads_past_a_page_of_longer_keys() {
    let (_d, mut rng, mut s) = fresh(cfg());
    let a = create(&mut s, &mut rng, 1, 1);
    assert!(a[0] > 0, "the seeded id sorts after the longer keys");
    let mut t = s.transaction(&mut rng).unwrap();
    for i in 0..300u16 {
        t.record_put_row(&a, b'k', &l(1), &[&[0u8][..], &i.to_be_bytes()].concat(), vec![]).unwrap();
    }
    assert!(!t.records_any_row(&l(1), b'k', b"").unwrap());
    t.record_put_row(&a, b'k', &l(1), b"", vec![]).unwrap();
    assert!(t.records_any_row(&l(1), b'k', b"").unwrap());
}
