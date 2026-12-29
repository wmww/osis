//! Deletes at a node keeping S in a blind store (spec/sync-store.md §6 Delete, spec/history.md §8 At
//! stores): such a store cannot judge validity, so it takes a Delete signed by a writer by the grants
//! it holds and nothing else. World: deletes.rs's `three` (node 0 admin, node 1 keeping thing 0
//! unread, node 2 a writer).
use crate::harness::Step::*;
use crate::harness::lies::Lie;
use crate::harness::history::{Gives, Grantee, three};
use crate::harness::{World, play};
use osis_base::{Ak, BlobId, CommitId, PurgeBy, Tid, Value};
use osis_blob::{DeleteItem, Unit};
use osis_engine::Mutation;
use osis_proto::Code;

/// A Delete of `b` under `s` as node `by` signs it now, if it writes the thing.
fn item(w: &mut World, by: usize, s: &Unit, b: BlobId) -> Option<DeleteItem> {
    let k = w.engine(by).signs_on(&s.tid()?, None)?;
    Some(DeleteItem::sign(&k, &s.name(), &[0; 32], b, None, &mut osis_crypto::SeededRng::from_u64(0)).unwrap())
}

/// Node 1's store answers `item` under `s`, judged by its engine (`Store::take_delete`).
fn take(w: &mut World, s: &Unit, item: DeleteItem) -> Code {
    let mut st = w.store(1).clone();
    let e = w.engine(1);
    st.take_delete(s, &[item], &mut |d, stamp| e.keys_named(&d.by).is_some_and(|k| d.verify(&k, &s.name(), &[0; 32]).is_ok()) && e.may_delete(&s.tid().unwrap(), &d.by, stamp.map(|x| &*x.by))).unwrap()[0]
}

/// Node `i` writes `ak` of thing `t`, purgeable by `by`.
fn write(w: &mut World, i: usize, t: Tid, ak: &str, by: PurgeBy) -> CommitId {
    w.write(i, |e| {
        let mut m = Mutation::new();
        let ak = Ak::new(ak).unwrap();
        m.set(t, &ak, &Value::Str(format!("by {i}"))).unwrap().purge_by(t, &ak, by).unwrap();
        e.commit(m).unwrap().unwrap()
    })
}

/// Node 1's one entry under `s` of commit `c` (blobs node `by` opens to `c`).
fn entry(w: &mut World, by: usize, s: &Unit, c: &CommitId) -> BlobId {
    let es = w.store(1).entries(s).unwrap();
    let bs: Vec<BlobId> = es.into_iter().filter(|e| w.engine(by).blob_commit(&e.blob) == Some(*c)).map(|e| e.blob).collect();
    assert_eq!(bs.len(), 1, "node 1 holds one blob of the commit");
    bs[0]
}

fn held(w: &World, s: &Unit, b: &BlobId) -> bool {
    w.store(1).entry(s, b).unwrap().is_some()
}

// spec/sync-store.md §6 Delete, spec/history.md §8 At stores: node 2, a writer, holds the head
// write key node 1's store takes Deletes by. Node 0 lowers node 2 to read: the lowering rotates
// write and moves node 1's head, so node 2's Delete by its old write key, even of its own write
// purgeable by its author, answers 1 (no head write key signs it) and the blob stays; node 0's Delete by
// the new head write key takes it. Fails with a store taking a write key its head no longer
// holds.
#[test]
fn a_lowered_writers_delete_is_refused_where_its_lowering_is_held() {
    let (mut w, t, s) = three(Gives::Writes, 2);
    let s = Unit::Kept(s);
    let c = write(&mut w, 2, t, "u:a.0", PurgeBy::AuthorOrAdmin);
    w.run();
    let b = entry(&mut w, 2, &s, &c);
    let old = item(&mut w, 2, &s, b).expect("node 2 writes thing 0");
    play(&mut w, &[Lower(0, 0, Grantee::Node(2), Gives::Reads), Run]);
    assert!(item(&mut w, 2, &s, b).is_none(), "node 2 signs no delete");
    assert_eq!(take(&mut w, &s, old), Code::REFUSED);
    assert!(held(&w, &s, &b), "the blob stays");
    let admin = item(&mut w, 0, &s, b).expect("node 0 writes thing 0");
    assert_eq!(take(&mut w, &s, admin), Code::OK);
    assert!(!held(&w, &s, &b));
}


// spec/sync-store.md §4: a delete is said to one store, for what that store holds beside the entry. One that
// sends on each delete it takes has no other store take it.
#[test]
fn a_delete_is_taken_by_whom_it_is_said_to_alone() {
    let mut w = crate::harness::history::world_of(0, 3, 3);
    play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Syncs), Grant(0, 0, 2, Gives::Syncs), Run]);
    let t = w.history.things[0].0;
    let s = Unit::Kept(t);
    let c = write(&mut w, 0, t, "u:a.0", PurgeBy::AuthorOrAdmin);
    w.run();
    let b = entry(&mut w, 0, &s, &c);
    assert!(w.store(2).entry(&s, &b).unwrap().is_some(), "both stores hold it");
    w.partition(0, 2);
    w.lie(1, Some(Lie::Replay));
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.purge(osis_commit::PurgeItem::Aspect { tid: t, ak: Ak::new("u:a.0").unwrap() });
        e.commit(m).unwrap().unwrap();
    });
    w.run();
    assert!(!held(&w, &s, &b) && w.replayed(1) > 0, "the one it was said to took it, and sent it on");
    assert!(w.store(2).entry(&s, &b).unwrap().is_some(), "the other did not");
    w.lie(1, None);
    w.rejoin(0, 2);
    play(&mut w, &[Advance(3_600_000), Run]);
    assert!(w.store(2).entry(&s, &b).unwrap().is_none(), "the writer deletes there itself");
}
