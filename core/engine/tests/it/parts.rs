//! Which parts of a commit apply and which wait (spec/commits.md §4). Invariant under test: what a
//! node applies is a function of the parts it holds and what else it holds, never of which part
//! came first, however the commit's parts are split over deliveries.

use osis_base::{Role, Tid, Value};
use osis_commit::CommitBlob;
use osis_engine::{Ingested, Mutation, Reason};
use osis_engine::local_peer::Peer;

const FRESH: u64 = 0x5eed_f00d;

fn reg() -> osis_base::Ak {
    osis_base::Ak::new("t:reg.0").unwrap()
}

/// Peer 0's commit `write` makes on two of its things peer 1 (a node of 0's account) knows,
/// split per thing.
fn two_things(write: impl Fn(&mut Mutation, Tid, Tid)) -> (osis_engine::local_peer::LocalPeer, Tid, Tid, osis_engine::local_peer::Package) {
    use crate::common::*;
    let mut lp = net_one(2); // 1 a node of 0's account
    let (g, h) = (new_thing(&mut lp, 0), new_thing(&mut lp, 0));
    for pk in packages_for(&mut lp, 0, 1) {
        lp.deliver(1, &pk).unwrap();
    }
    let mut m = Mutation::new();
    write(&mut m, g, h);
    let id = lp.peers[0].commit(m).unwrap().unwrap();
    let pk = package_for(&mut lp, 0, 1, id);
    (lp, g, h, pk)
}

/// Commit `b` with its parts on `t` alone.
fn on_blob(b: &CommitBlob, t: Tid) -> Vec<u8> {
    osis_commit::rewrite(b, |ai| b.header.aspects[ai].tid != t).encode()
}

// spec/commits.md §4, spec/keys.md §9 Established and current: a part waiting alone is pending like a whole commit: its
// boxes are read, in either order, since they may open what it waits for.
#[test]
fn waiting_parts_boxes_are_read_in_either_order() {
    use crate::common::*;
    use osis_commit::{AspectWrite, CommitBuilder, Form, Kind, writer_ctx};
    use osis_crdt::{Delta, Source, Writer, create, encode_delta};
    use osis_schema::{Codec, core_types as ct};
    let mut lp = net_one(2);
    let g = new_thing(&mut lp, 0);
    let known = packages_for(&mut lp, 0, 1);
    let h = new_thing(&mut lp, 0);
    let rcpt = read_recipient(&mut lp.peers[1].engine);
    let e = &lp.peers[0].engine;
    let mut held = osis_keys::ThingEpochs::default();
    held.read.set_established(osis_keys::Epoch::new(1, [0; 32]).unwrap(), osis_keys::Provenance::Fixed);
    let rot = osis_keys::rotate(&h, &[Role::Read].into(), &held, &ct::Secrets::default(), &[rcpt], &osis_keys::Names::default(), &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
    let boxed = ct::Secrets { boxes: rot.secrets.boxes, history: rot.secrets.history.into_iter().collect(), ..Default::default() }.to_value();
    let secrets = osis_base::Ak::new("secrets.0").unwrap();
    let author = e.tid();
    // after the steps whose keys it lists
    let ts = osis_base::Ts::make(osis_base::Time(e.wall().0 + 1), 0).unwrap();
    let view = osis_schema::core_schema().view(secrets.as_str()).unwrap();
    let mut w = Writer::new(ts, Source::commit(osis_base::CommitId([0; 32])), 1);
    let f = create(&mut w, &view, &boxed).unwrap();
    let r = w.range();
    let cx = writer_ctx(Form::Commit, Kind::Role, ts, author, r.lo, r.hi);
    let delta = encode_delta(&Delta { nonce: [7; 16], fragment: f }, &cx, None).unwrap();
    let mut cb = CommitBuilder::new(Kind::Role, ts, author, osis_commit::Path::default(), Form::Commit);
    for t in [g, h] {
        let mut aw = AspectWrite::new(t, secrets.clone(), r.lo, r.hi, delta.clone());
        aw.purge_by = osis_commit::retention::write_purge_by(secrets.as_str(), None, None).unwrap();
        cb.aspects.push(aw);
    }
    let blob = seal(&mut lp, 0, cb, &[g, h]);
    let part = |t: Tid| on_blob(&blob, t);
    let (one, two, whole) = (part(g), part(h), blob.encode());
    let plain = {
        // G's part is no `secrets.0` (an empty `roles.0`): only the waiting part's boxes can be read
        let mut cb = CommitBuilder::new(Kind::Role, ts, author, osis_commit::Path::default(), Form::Commit);
        let lab = osis_base::Ak::new("roles.0").unwrap();
        let empty = forged_write(&cb, g, &lab, r.hi, &Value::Map(Default::default()));
        for aw in [empty, AspectWrite::new(h, secrets.clone(), r.lo, r.hi, delta.clone())] {
            let mut aw = aw;
            aw.purge_by = osis_commit::retention::write_purge_by(aw.ak.as_str(), None, None).unwrap();
            cb.aspects.push(aw);
        }
        seal(&mut lp, 0, cb, &[g, h])
    };
    let plain_id = plain.id();
    let plain = plain.encode();
    // a relay's junk in H's slot first: the true copy's boxes are read though the junk keeps the slot
    let junk_two = with_delta(&two, 3, 40);
    for (name, id, order) in [("G first", blob.id(), vec![&one, &two]), ("H first", blob.id(), vec![&two, &one]), ("together", blob.id(), vec![&whole]), ("plain G part", plain_id, vec![&plain]), ("junk first", blob.id(), vec![&junk_two, &two, &one])] {
        let mut lp2 = net_one(2);
        // trimmed by `lp`'s peer 0, which `lp2` lacks
        for pk in &known {
            lp2.deliver_any(1, pk).unwrap();
        }
        let e = &mut lp2.peers[1].engine;
        for b in order {
            crate::common::unless_refused(e.ingest(b, Vec::new()));
        }
        e.reexamine().unwrap();
        assert_eq!(e.pending().iter().map(|x| x.0).collect::<Vec<_>>(), vec![id], "{name}: H's part cannot be judged: it waits in the applied commit's pending copy");
        assert!(e.commit_ids().contains(&id), "{name}: G's part applied");
        assert!(!e.lost_due(&h).unwrap(), "{name}: nothing forgotten for it");
        assert!(e.epochs(&h).is_some_and(|x| x.read.holds_any()), "{name}: the waiting part's box read");
    }
}

fn with_delta(blob: &[u8], fill: u8, len: usize) -> Vec<u8> {
    let mut b = CommitBlob::decode(blob).unwrap();
    for p in &mut b.parts {
        p.delta = osis_base::encode(&Value::List(vec![Value::Bytes(vec![fill; len])]));
    }
    b.encode()
}

// spec/commits.md §2 (class from the key), §4: a writer writes none, a receiver drops it alone: a
// delta on an aspect of the wrong storage class is never applied, by anyone:
// the rest applies whether the part came or not.
#[test]
fn wrong_class_delta_is_not_waited_for() {
    use crate::common::*;
    let (mut lp, g, _, _) = two_things(|m, g, _| { m.set(g, &REG, &s("first")).unwrap(); });
    let key = ak("t:tags+.0");
    let mut m = Mutation::new();
    m.set(g, &REG, &s("kept")).unwrap();
    m.op(g, &key, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(s("durable")) }).unwrap();
    let id = lp.peers[0].engine.commit_hostile(m).unwrap().unwrap();
    let pk = lp.peers[0].engine.package(&id).unwrap().unwrap();
    assert_eq!(CommitBlob::decode(&pk.bytes).unwrap().parts.len(), 1, "its author's copy holds no such part");
    let e = &mut lp.peers[1].engine;
    assert!(matches!(e.ingest(&pk.bytes, Vec::new()).unwrap(), Ingested::Applied(_)));
    assert_eq!(e.get(&g, &ak("t:reg.0")).unwrap(), Some(s("kept")));
    // a copy holding one, while the commit waits, names nothing: such a part has no true copy to look for
    let mut lp = net(2, 0);
    let known = packages_for(&mut lp, 0, 1);
    let h = new_thing(&mut lp, 0);
    let mut m = Mutation::new();
    m.set(h, &REG, &s("kept")).unwrap();
    m.op(h, &key, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(s("durable")) }).unwrap();
    let (id, bytes) = lp.peers[0].engine.commit_forged(m, [(Tid::from_bytes([0; 15]), key.clone())].into()).unwrap().unwrap();
    let p = &mut lp.peers[1];
    for pk0 in &known {
        p.engine.ingest(&pk0.bytes, pk0.blobs.clone()).unwrap();
    }
    for _ in 0..2 {
        crate::common::unless_refused(p.receive(&bytes, Vec::new()));
    }
    assert!(!p.engine.commit_ids().contains(&id));
    assert_eq!(p.redelivered, 0);
}

// Harness (`Engine::commit_forged`): the blob it returns is its own commit's, also when the writer
// covers what the commit replaced in the same transaction (purge on replace); else a history's
// forged pack carries the cover under the forged commit's ID.
#[test]
fn commit_forged_returns_its_own_commit_beside_its_cover() {
    use crate::common::*;
    let mut lp = net(2, 0);
    let (g, h) = (new_shared(&mut lp, 0), new_shared(&mut lp, 0));
    let mut m = Mutation::new();
    let gone = osis_schema::core_types::RetentionEntry::PURGE_ON_REPLACE;
    m.set(h, &osis_schema::core_types::RETENTION, &osis_schema::core_types::RetentionSetting::from_iter([(reg(), gone)])).unwrap();
    lp.peers[0].commit(m).unwrap().unwrap();
    let mut m = Mutation::new();
    m.set(h, &REG, &s("a")).unwrap();
    lp.peers[0].commit(m).unwrap().unwrap();
    let before = lp.peers[0].engine.commit_ids().len();
    let mut m = Mutation::new();
    m.set(h, &REG, &s("b")).unwrap();
    m.set(g, &REG, &s("bad")).unwrap();
    let (id, bytes) = lp.peers[0].engine.commit_forged(m, [(g, reg())].into()).unwrap().unwrap();
    assert!(lp.peers[0].engine.commit_ids().len() > before + 1, "the writer covers the replaced body");
    assert_eq!(CommitBlob::decode(&bytes).unwrap().id(), id);
}

// spec/commits.md §4 Unjudgeable: a commit pending for drift whose parts are one on a thing whose
// record is unknown and one bad, once judged, pends for the record (its bad part gone), and
// applies when the record comes.
#[test]
fn pending_commit_judged_unjudgeable_awaits_its_record() {
    use crate::common::*;
    use osis_base::format::MAX_DRIFT_MS;
    let mut lp = net(2, 0);
    let g = new_shared(&mut lp, 0);
    for pk in packages_for(&mut lp, 0, 1) {
        lp.deliver(1, &pk).unwrap();
    }
    let h = new_shared(&mut lp, 0);
    lp.peers[0].clock.advance(2 * MAX_DRIFT_MS);
    let mut m = Mutation::new();
    m.set(h, &REG, &s("h")).unwrap();
    m.set(g, &REG, &s("bad")).unwrap();
    let (id, bytes) = lp.peers[0].engine.commit_forged(m, [(g, ak("t:reg.0"))].into()).unwrap().unwrap();
    assert!(matches!(lp.peers[1].receive(&bytes, Vec::new()).unwrap(), Ingested::Pending(_, Reason::Drift)));
    lp.peers[1].clock.advance(2 * MAX_DRIFT_MS);
    lp.peers[1].tick().unwrap();
    assert!(lp.peers[1].engine.pending().iter().any(|(c, r)| *c == id && matches!(r, Reason::UnknownCreated(x) if *x == h)), "awaits h's record");
    assert!(!lp.peers[1].engine.commit_ids().contains(&id));
    for pk in packages_for(&mut lp, 0, 1).into_iter().filter(|pk| pk.id != id) {
        lp.deliver(1, &pk).unwrap();
    }
    assert!(lp.peers[1].engine.commit_ids().contains(&id), "applied with the record: {:?}", lp.peers[1].engine.pending());
    assert_eq!(lp.peers[1].engine.get(&h, &ak("t:reg.0")).unwrap(), Some(s("h")));
}

// spec/commits.md §4 Unjudgeable: a commit pending for its linked aspect list, on a thing whose
// record is unknown, pends for the record once the pages resolve its header, and applies when
// the record comes.
#[test]
fn pending_for_pages_then_unjudgeable_awaits_its_record() {
    use crate::common::*;
    let mut lp = net_one(2);
    for pk in packages_for(&mut lp, 0, 1) {
        lp.deliver(1, &pk).unwrap();
    }
    let h = new_thing(&mut lp, 0);
    lp.peers[0].clock.advance(10);
    let mut m = Mutation::new();
    let a = link_aspects(&mut m, h);
    let id = lp.peers[0].commit(m).unwrap().unwrap();
    let pk = lp.peers[0].engine.package(&id).unwrap().unwrap();
    assert!(matches!(lp.peers[1].receive(&pk.bytes, Vec::new()).unwrap(), Ingested::Pending(_, Reason::WaitBlobs)));
    assert!(matches!(lp.peers[1].receive(&pk.bytes, pk.blobs.clone()).unwrap(), Ingested::Pending(_, osis_engine::Reason::MissingChain(_) | osis_engine::Reason::UnknownCreated(_))));
    assert!(lp.peers[1].engine.pending().iter().any(|(c, r)| *c == id && matches!(r, Reason::UnknownCreated(x) if *x == h)), "awaits h's record once its header resolves");
    for pk in packages_for(&mut lp, 0, 1).into_iter().filter(|pk| pk.id != id) {
        lp.deliver(1, &pk).unwrap();
    }
    assert!(lp.peers[1].engine.commit_ids().contains(&id), "applied with the record");
    assert_eq!(lp.peers[1].engine.get(&h, &a).unwrap(), Some(s("v")));
}

// A false signature from a held author goes before the linked lists are fetched: with them away it is
// refused, it never waits for them (notes/decode-bounds.md).
#[test]
fn false_signature_refused_before_linked_lists() {
    use crate::common::*;
    let mut lp = net(2, 0);
    let h = new_shared(&mut lp, 0);
    for pk0 in &packages_to(&mut lp, 0, 1) {
        lp.deliver(1, pk0).unwrap();
    }
    lp.peers[0].clock.advance(10);
    let mut m = Mutation::new();
    link_aspects(&mut m, h);
    let id = lp.peers[0].commit(m).unwrap().unwrap();
    let pk = lp.peers[0].engine.package(&id).unwrap().unwrap();
    let mut forged = CommitBlob::decode(&pk.bytes).unwrap();
    assert!(forged.header.links.aspects.is_some(), "the aspect list goes by link");
    forged.sigs.signature = osis_crypto::Signature::from_slice(&[9; 64]).unwrap();
    assert!(lp.peers[1].receive(&forged.encode(), Vec::new()).is_err());
    assert!(lp.peers[1].engine.pending().is_empty());
    // the true copy waits for them
    assert!(lp.peers[1].receive(&pk.bytes, Vec::new()).is_ok());
    assert!(!lp.peers[1].engine.pending().is_empty());
}

// spec/commits.md §4 (copies): a true `created.0` proves itself under a header whose aspect list goes by
// link too: the stored copy's header reads empty until its list is resolved.
#[test]
fn true_record_replaces_junk_under_a_linked_header() {
    use crate::common::*;
    let mut lp = net_one(2);
    let known = packages_for(&mut lp, 0, 1);
    let e = &mut lp.peers[0].engine;
    let mut m = Mutation::new();
    let t = e.new_thing(&mut m, e.tid());
    link_aspects(&mut m, t);
    let id = e.commit(m).unwrap().unwrap();
    assert!(e.header(&id).unwrap().links.aspects.is_some(), "the aspect list goes by link");
    let pk = e.package(&id).unwrap().unwrap();
    let whole = CommitBlob::decode(&pk.bytes).unwrap();
    let mut resolved = whole.clone();
    resolved.header = (*e.header(&id).unwrap()).clone();
    let created = resolved.parts.iter().position(|p| resolved.header.aspects[p.ai].ak.as_str() == "created.0").unwrap();
    let mut junk = whole.clone();
    junk.parts = vec![junk.parts[created].clone()];
    junk.parts[0].delta = osis_base::encode(&Value::List(vec![Value::Bytes(vec![9; 40])]));
    let p = &mut lp.peers[1];
    for k in &known {
        p.engine.ingest(&k.bytes, k.blobs.clone()).unwrap();
    }
    p.engine.ingest(&junk.encode(), pk.blobs.clone()).unwrap();
    assert!(!p.engine.commit_ids().contains(&id));
    p.engine.ingest(&pk.bytes, pk.blobs.clone()).unwrap();
    p.reexamine().unwrap();
    assert!(p.engine.commit_ids().contains(&id), "{:?}", p.engine.pending());
}

/// Three things of peer 0's and the commits making them; a node of 0's account given none of
/// them (`fresh`).
struct Forge {
    lp: osis_engine::local_peer::LocalPeer,
    setup: Vec<osis_engine::local_peer::Package>,
    x: Tid,
    y: Tid,
    z: Tid,
    node: Peer,
}

impl Forge {
    /// A fresh node at `now`: a node of 0's account, so it holds what it is given of 0's things.
    fn fresh(&mut self, now: osis_base::Time) -> Peer {
        let p = self.node.copy().unwrap();
        p.clock.set(now);
        p
    }
}

fn forge_setup() -> Forge {
    use crate::common::*;
    let mut lp = net_one(3);
    let mut node = lp.peers.pop().unwrap();
    let (x, y, z) = (new_thing(&mut lp, 0), new_thing(&mut lp, 0), new_thing(&mut lp, 0));
    // what 0 sends the node: what it syncs and x's, y's and z's units, which it syncs once it
    // holds their records
    let mut synced = osis_engine::local_peer::synced_by(&mut node.engine).unwrap();
    for t in [x, y, z] {
        synced.extend(lp.peers[0].engine.unit_head(&t).unwrap().map(|_| (osis_engine::sync::Unit::thing(t), osis_engine::sync::Holding::Read)));
    }
    let setup = lp.packages_under(0, &synced).unwrap();
    Forge { lp, setup, x, y, z, node }
}

#[derive(Clone, Copy, PartialEq)]
enum Made {
    Good,
    /// A later build's: parks here.
    Parked,
}

/// Peer 0's signed commit of `parts` (thing, key, what, expiry in ms from now: one per commit,
/// spec/history.md §9), as no writer here makes it.
fn forge(f: &mut Forge, parts: &[(Tid, &str, Made, Option<u64>)]) -> CommitBlob {
    forge_with(f, parts, Vec::new())
}

/// `forge` carrying purge request `purge`.
fn forge_with(f: &mut Forge, parts: &[(Tid, &str, Made, Option<u64>)], purge: Vec<osis_commit::PurgeItem>) -> CommitBlob {
    use crate::common::*;
    f.lp.peers[0].clock.advance(10);
    let e = &f.lp.peers[0].engine;
    let author = e.tid();
    let ts = osis_base::Ts::make(e.wall(), 0).unwrap();
    let now = e.wall().0;
    let mut cb = osis_commit::CommitBuilder::new(osis_commit::Kind::Content, ts, author, osis_commit::Path::default(), forged_session(author));
    cb.purge = purge;
    for (n, (t, k, how, exp)) in parts.iter().enumerate() {
        let mut w = forged_write(&cb, *t, &ak(k), 1000 + n as u64 * 100, &s("ok"));
        match how {
            Made::Good => {}
            // an encoding this build does not know (99), carrying `PARKED_MARK`
            Made::Parked => w.delta = osis_base::encode(&Value::List(vec![Value::Bytes(vec![0; 16]), Value::List(vec![]), Value::List(vec![]), Value::List(vec![Value::Int(99), Value::Bytes(PARKED_MARK.to_vec())])])),
        }
        cb.expires = cb.expires.or(exp.map(|x| now + x));
        cb.aspects.push(w);
    }
    seal(&mut f.lp, 0, cb, &[f.x, f.y, f.z])
}

/// What a parked part of `forge` carries.
const PARKED_MARK: &[u8] = b"parked-value-c0ffee-parked-value";

/// The parts of `b` on `things`.
fn cut(b: &CommitBlob, things: &[Tid]) -> Vec<u8> {
    let mut x = b.clone();
    let h = x.header.clone();
    x.parts.retain(|p| things.contains(&h.aspects[p.ai].tid));
    x.encode()
}

// spec/history.md §9: a part not received when its expiry passes counts as never received, as
// one whose commit came past T: no node asks for it, however the clock passed T (a tick, an open).
#[test]
fn a_missing_part_goes_at_its_expiry() {
    let mut f = forge_setup();
    let (x, y) = (f.x, f.y);
    let b = forge(&mut f, &[(x, "t:reg.0", Made::Good, Some(1000)), (y, "t:reg.0", Made::Good, Some(1000))]);
    let live = f.lp.peers[0].engine.wall();
    let mut new = |now| {
        let mut p = f.fresh(now);
        for pk in &f.setup {
            crate::common::unless_refused(p.engine.ingest(&pk.bytes, Vec::new()));
        }
        p
    };
    let missing = |p: &Peer| p.engine.commit_parts_missing().get(&b.id()).cloned().unwrap_or_default();
    for restart in [false, true] {
        let mut p = new(live);
        crate::common::unless_refused(p.engine.ingest(&cut(&b, &[x]), Vec::new()));
        assert_eq!(missing(&p).len(), 1, "y's part missing");
        p.clock.advance(5000);
        match restart {
            false => p.tick().unwrap(),
            true => p.restart(1).unwrap(),
        }
        assert!(missing(&p).is_empty(), "past T: not missing (restart: {restart})");
    }
}

// spec/commits.md §4 (pending; order independence): nothing waits for a part, the header included.
// A purge request whose only part is parked applies, from the whole blob or from a header-only copy
// first (as a node holds it after a destruction dropped the part and fell): the write it names reads
// alike, and the part waits under the applied commit.
#[test]
fn purge_whose_only_part_is_parked_applies() {
    use crate::common::*;
    for header_first in [false, true] {
        let mut f = forge_setup();
        let x = f.x;
        let mut m = Mutation::new();
        m.set(x, &REG, &s("ok")).unwrap();
        let w = f.lp.peers[0].commit(m).unwrap().unwrap();
        let w = f.lp.peers[0].engine.package(&w).unwrap().unwrap();
        let b = forge_with(&mut f, &[(x, "t:future.0", Made::Parked, None)], vec![osis_commit::PurgeItem::Aspect { tid: x, ak: ak("t:reg.0") }]);
        // a node holding x, granted read on it: it keeps what it is given of x
        let mut p = f.lp.fresh_reader(0, x, FRESH);
        // what peer 0 sends it: what the units it comes to sync carry
        let setup = f.lp.packages_to_peer(0, &mut p).unwrap();
        for pk in setup.iter().chain([&w]) {
            p.engine.ingest(&pk.bytes, pk.blobs.clone()).unwrap();
        }
        assert_eq!(p.engine.get(&x, &ak("t:reg.0")).unwrap(), Some(s("ok")));
        let copies = if header_first { [cut(&b, &[]), b.encode()] } else { [b.encode(), cut(&b, &[])] };
        for c in copies {
            p.engine.ingest(&c, Vec::new()).unwrap();
        }
        p.reexamine().unwrap();
        assert_eq!(p.engine.get(&x, &ak("t:reg.0")).unwrap(), None, "header first: {header_first}");
        assert!(p.engine.header(&b.id()).is_some(), "header first: {header_first}");
        assert_eq!(p.engine.pending(), vec![(b.id(), Reason::Parked)], "header first: {header_first}");
    }
}

// spec/history.md §8 (Lasting: a commit is lasting on a thing t when a permanent delta of it on t is
// dropped; every unit holding t holds a blob of it for good): one commit writes D, whose `t:reg.0`
// is kept for good, and E; both parts purged, the commit keeps a header-only blob under D's unit
// and none under E's, which holds no permanent part of it (`retention::lasting`'s `on`).
#[test]
fn a_lasting_header_stays_only_where_its_permanent_part_was() {
    use crate::common::*;
    use osis_engine::sync::Unit;
    let (mut lp, d, _) = hand::world();
    let e = new_thing(&mut lp, 0);
    set_setting(&mut lp, 0, d, &setting(&[("t:reg.0", osis_schema::History::Forever)]));
    lp.advance(1_000);
    let mut m = Mutation::new();
    for t in [d, e] {
        m.set(t, &REG, &s("x")).unwrap();
    }
    let c = hand::write(&mut lp, 0, m);
    let mut m = Mutation::new();
    let now = lp.peers[0].engine.wall();
    for t in [d, e] {
        m.set(t, &osis_schema::core_types::PURGE, &now).unwrap();
        m.purge_commit(c, t, ak("t:reg.0"));
    }
    hand::write(&mut lp, 0, m);
    let eng = &mut lp.peers[0].engine;
    let mut under = |t: Tid| {
        let ctx = eng.body_ctx(&Unit::thing(t)).unwrap();
        eng.commit_bodies_under(&ctx, &c).unwrap().into_iter().map(|b| b.parts).collect::<Vec<_>>()
    };
    assert_eq!(under(d), vec![Vec::<usize>::new()], "D: its header alone");
    assert_eq!(under(e), Vec::<Vec<usize>>::new(), "E: nothing");
}
