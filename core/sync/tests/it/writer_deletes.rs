//! Deletes at a node keeping S in a blind store (spec/sync-store.md §6 Delete, spec/history.md §8 At
//! stores): such a store cannot judge validity, so it takes a Delete signed by a write key of its
//! head and nothing else. World: deletes.rs's `three` (node 0 admin, node 1 keeping thing 0
//! unread, node 2 a writer).
use crate::harness::Step::*;
use crate::harness::history::{Gives, Holder, three};
use crate::harness::{World, play};
use osis_base::{Ak, BlobId, CommitId, PurgeBy, Tid, Value};
use osis_blob::{DeleteItem, Unit};
use osis_engine::Mutation;
use osis_proto::Code;

/// The role keys node `by` holds for node 1's head of S (thing `t`'s).
fn head_keys(w: &mut World, by: usize, t: Tid, s: &Unit) -> osis_engine::per_unit::HeadKeys {
    let head = w.store(1).head(s).unwrap().expect("node 1 keeps S");
    w.engine(by).head_keys(&t, &head).unwrap()
}

/// Node 1's store takes `item` under `s` by a store credential, judged by its engine (`Store::take_delete`).
fn take(w: &mut World, s: &Unit, item: DeleteItem) -> Code {
    let mut st = w.store(1).clone();
    let e = w.engine(1);
    st.take_delete(s, &[item], crate::store::OPEN, &mut |k, a| Ok(e.store_deletes(&s.tid, k, a).unwrap())).unwrap()[0]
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
// purgeable by its author, answers 9 (an earlier head's key) and the blob stays; node 0's Delete by
// the new head write key takes it. Fails with a store taking a write key its head no longer
// holds.
#[test]
fn a_lowered_writers_delete_is_refused_where_its_lowering_is_held() {
    let (mut w, t, s) = three(Gives::Writes, 2);
    let s = Unit::kept(s);
    let c = write(&mut w, 2, t, "u:a.0", PurgeBy::AuthorOrAdmin);
    w.run();
    let b = entry(&mut w, 2, &s, &c);
    let old = head_keys(&mut w, 2, t, &s).write.expect("a writer holds the head write key");
    let head = w.store(1).head_id(&s).unwrap();
    let _ = play(&mut w, &[Lower(0, 0, Holder::Node(2), Gives::Reads), Run], String::new());
    assert_ne!(w.store(1).head_id(&s).unwrap(), head, "the head moved");
    assert!(head_keys(&mut w, 2, t, &s).write.is_none(), "node 2 holds no head write key");
    assert_eq!(take(&mut w, &s, DeleteItem::sign(&old, &s.name(), b, None)), Code::NOT_HEAD_KEY);
    assert!(held(&w, &s, &b), "the blob stays");
    let admin = head_keys(&mut w, 0, t, &s).write.expect("node 0 writes thing 0");
    assert_eq!(take(&mut w, &s, DeleteItem::sign(&admin, &s.name(), b, None)), Code::OK);
    assert!(!held(&w, &s, &b));
}

// Store::take_delete: a judgement failing (`Engine::store_deletes` erring, run under the store's
// lock) fails the take, and the entry it judged stays. Fails with a judge that reads a failure as
// an answer.
#[test]
fn a_failed_judgement_deletes_nothing() {
    let (mut w, t, s) = three(Gives::Writes, 2);
    let s = Unit::kept(s);
    let c = write(&mut w, 2, t, "u:a.0", PurgeBy::AuthorOrAdmin);
    w.run();
    let b = entry(&mut w, 2, &s, &c);
    let admin = head_keys(&mut w, 0, t, &s).write.expect("node 0 writes thing 0");
    let mut st = w.store(1).clone();
    let item = DeleteItem::sign(&admin, &s.name(), b, None);
    let failed = || Err(osis_sync::Error::Engine(osis_engine::Error::Store(osis_store::Error::Broken)));
    assert!(st.take_delete(&s, &[item], crate::store::OPEN, &mut |_, _| failed()).is_err());
    assert!(held(&w, &s, &b), "the entry stays");
}
