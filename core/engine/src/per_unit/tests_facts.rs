//! The judgement facts per blob (spec/sync-judgement.md §3-§4), each against a
//! party that would make an honest node drop data: what a blob carries is what this node opened
//! or sealed of it (`note_blob`, here standing in for an entry opened), never a peer's word.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::bodies::note_blob;
use crate::sync::PartSet;
use crate::local_peer::LocalPeer;
use crate::Mutation;
use osis_base::{Ak, BlobId, CommitId, Tid, Value};
use osis_schema::core_types as ct;

const T0: osis_base::Time = osis_base::Time(1_700_000_000_000);

fn ak(s: &str) -> Ak {
    Ak::new(s).unwrap()
}

/// Peer `i` notes blob `b` of `c` holding `parts` as opened (a shared blob unless `copy`).
fn opened(lp: &mut LocalPeer, i: usize, b: u8, c: &CommitId, parts: &[usize], copy: bool) -> BlobId {
    let (id, c, ps) = (BlobId([b; 32]), *c, parts.iter().copied().collect::<PartSet>());
    lp.peers[i].engine.run(|tx| note_blob(tx, &id, crate::sync::BlobOf { commit: c, memory: false, parts: ps, sealed: Default::default(), copy, ends: None, unchecked: false, salt: [0; 16], ais: Default::default(), things: Default::default(), seal: None })).unwrap();
    id
}

/// A thing D peer 0 makes and shares with peer 1, both syncing it; D.
fn two_nodes() -> (LocalPeer, Tid) {
    LocalPeer::cached("sync::tests_facts::two_nodes", || {
        let mut lp = LocalPeer::new(2, 0, T0).unwrap();
        let me = lp.peers[0].engine.tid();
        let mut m = Mutation::new();
        let d = lp.peers[0].engine.new_actor_in(&mut m, me);
        lp.peers[0].commit(m).unwrap();
        // each node learns the other's node thing by syncing it
        lp.sync_all().unwrap();
        lp.share(0, d);
        lp.sync_all().unwrap();
        (lp, d)
    })
}

// spec/sync-store.md §1 (Prefix of a commit encryption: a node opening a blob refuses one whose
// prefix expiry is not its deltas'): a blob of an expiring commit framed again under a later
// expiry, or none, is refused; framed again under the commit's own it opens.
#[test]
fn a_blob_under_another_expiry_is_refused() {
    let mut lp = LocalPeer::new(1, 0, T0).unwrap();
    let d = lp.peers[0].engine.tid();
    let e = &mut lp.peers[0].engine;
    let mut m = Mutation::new();
    let t = e.new_thing(&mut m, d);
    e.commit(m).unwrap().unwrap();
    let expires = osis_base::Time(e.wall().0 + 60_000);
    let mut m = Mutation::new();
    m.set(t, &ak("x:a.0"), &Value::Int(1)).unwrap();
    m.expires(t, &ak("x:a.0"), expires).unwrap();
    let c = e.commit(m).unwrap().unwrap();
    let body = e.bodies(&c).unwrap().remove(0);
    let rng = &mut osis_crypto::SeededRng::from_u64(7);
    let sealed = e.seal(&body, osis_blob::Class::Durable, &[], rng).unwrap().expect("sealed");
    let (prefix, pt) = osis_blob::open(&sealed.blob, &sealed.key).unwrap();
    assert_eq!(prefix.expiry(), Some(expires));
    let mut framed = |at: Option<osis_base::Time>| {
        let p = osis_blob::Prefix::new(osis_blob::Prefix::random_salt(rng), at).unwrap();
        let (key, blob) = osis_blob::frame(&p, &pt, rng).unwrap();
        e.open_commit(&blob, &key)
    };
    assert!(framed(Some(osis_base::Time(expires.0 + 1))).is_err(), "a later expiry");
    assert!(framed(None).is_err(), "no expiry");
    assert!(framed(Some(expires)).is_ok(), "the commit's own");
}

// spec/sync-store.md §1, spec/wire.md §5: a blob holds deltas of one expiry. One commit's deltas ending
// apart, put in one blob by a hostile peer, are refused under either's end, opened or not; each in the
// blob of its end opens.
#[test]
fn a_blob_of_deltas_ending_apart_is_refused() {
    let mut lp = LocalPeer::new(1, 0, T0).unwrap();
    let e = &mut lp.peers[0].engine;
    let d = e.tid();
    let mut m = Mutation::new();
    let things = [e.new_thing(&mut m, d), e.new_thing(&mut m, d)];
    e.commit(m).unwrap().unwrap();
    let ends = osis_base::Time(e.wall().0 + 60_000);
    let mut m = Mutation::new();
    for t in things {
        m.set(t, &ak("x:a.0"), &Value::Int(1)).unwrap();
    }
    m.expires(things[0], &ak("x:a.0"), ends).unwrap();
    let c = e.commit(m).unwrap().unwrap();
    let rng = &mut osis_crypto::SeededRng::from_u64(7);
    let opened = e.bodies(&c).unwrap().into_iter().map(|b| {
        let s = e.seal(&b, osis_blob::Class::Durable, &[], rng).unwrap().expect("sealed");
        osis_commit::Envelope::decode(&osis_blob::open(&s.blob, &s.key).unwrap().1).unwrap()
    });
    let Ok([never, soon]) = <[_; 2]>::try_from(opened.collect::<Vec<_>>()) else { panic!("a blob per end") };
    let mut both = never.clone();
    both.sections.extend(soon.sections.clone());
    both.sections.sort_by(|a, b| a.ais.cmp(&b.ais));
    let mut open = |env: &osis_commit::Envelope, at| {
        let p = osis_blob::Prefix::new(osis_blob::Prefix::random_salt(rng), at).unwrap();
        let (key, blob) = osis_blob::frame(&p, &env.encode(), rng).unwrap();
        e.open_commit(&blob, &key).map(drop).map_err(|x| format!("{x:?}"))
    };
    assert_eq!((open(&never, None), open(&soon, Some(ends))), (Ok(()), Ok(())), "control");
    for at in [None, Some(ends)] {
        assert!(open(&both, at).is_err_and(|x| x.contains("ending at different times")), "both under {at:?}");
    }
    assert!(open(&never, Some(ends)).is_err() && open(&soon, None).is_err(), "each under the other's end");
}

// spec/sync-judgement.md §2 (Certificate blobs; spec/wire.md §4: a header-only copy has no
// section): a blob of no section, a header alone, holds a header-only body whichever kind it was
// noted as. Opening it again (a peer relaying it under another unit, where nothing in its
// bytes says copy) leaves it the body, so the node logs no fresh encryption of it each time.
// The header-only body: the minting of D's mint admin X, a local thing of peer 0, which travels
// with X's record under D's unit (spec/history.md §11, A thing's mintings travel with its
// record).
#[test]
fn a_header_alone_holds_a_header_only_body_of_either_kind() {
    let mut lp = LocalPeer::new(2, 0, T0).unwrap();
    let me = lp.peers[0].engine.tid();
    let mut m = Mutation::new();
    let x = lp.peers[0].engine.new_thing(&mut m, me);
    let made = lp.peers[0].commit(m).unwrap().unwrap();
    // made an actor after its minting, so things may be minted with it
    lp.peers[0].engine.set_actor(&x, true).unwrap();
    let mut m = Mutation::new();
    let d = lp.peers[0].engine.new_thing(&mut m, x);
    lp.peers[0].commit(m).unwrap();
    lp.sync_all().unwrap();
    lp.share(0, d);
    lp.sync_all().unwrap();
    let e = &mut lp.peers[0].engine;
    let s = crate::sync::Unit::thing(d);
    let body = e.sync_body(&s, &crate::sync::BodyId::unit(made, None)).unwrap().expect("X's minting under D's unit");
    assert!(body.header_only && body.copy, "a header-only copy");
    for (b, copy) in [(7, true), (8, false)] {
        let id = opened(&mut lp, 0, b, &made, &[], copy);
        assert!(lp.peers[0].engine.holds_body(&s, &id).unwrap(), "a header alone noted as {}", if copy { "a copy" } else { "shared" });
    }
}

/// Peer 0 writes `n` aspects on a new thing D holds, minted with admin `d`, in one commit (synced to
/// peer 1 but for the commit itself): enough that its aspect list goes by link (spec/wire.md §4).
fn wide_commit(lp: &mut LocalPeer, d: Tid, n: usize) -> (Tid, CommitId) {
    let e = &mut lp.peers[0].engine;
    let mut m = Mutation::new();
    let t = e.new_thing(&mut m, d);
    m.op(d, &ct::HOLDS, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(Value::Strong(t)) }).unwrap();
    e.commit(m).unwrap().unwrap();
    lp.sync(0, 1).unwrap();
    let mut m = Mutation::new();
    for i in 0..n {
        m.set(t, &ak(&format!("x:a{i}.0")), &Value::Int(1)).unwrap();
    }
    (t, lp.peers[0].engine.commit(m).unwrap().unwrap())
}

/// Commit `c`'s blob as peer 0 seals it, framed again under a prefix of another class where `junk`
/// (else as sealed), with its wrap for D (peer 1 reads D): (blob ID, wrap, bytes).
fn framed_entry(lp: &mut LocalPeer, d: Tid, c: &CommitId, junk: bool) -> (BlobId, crate::sync::Wrap, Vec<u8>) {
    let e = &mut lp.peers[0].engine;
    let body = e.bodies(c).unwrap().remove(0);
    let rng = &mut osis_crypto::SeededRng::from_u64(9);
    let sealed = e.seal(&body, osis_blob::Class::Durable, &[], rng).unwrap().expect("sealed");
    let (key, bytes) = if junk {
        let (prefix, pt) = osis_blob::open(&sealed.blob, &sealed.key).unwrap();
        // another class than the header's marker gives: a prefix disagreeing with its header
        let p = osis_blob::Prefix::new(*prefix.salt(), prefix.expiry()).unwrap().with_class(osis_blob::Class::Ephemeral);
        osis_blob::frame(&p, &pt, rng).unwrap()
    } else {
        (sealed.key.clone(), sealed.blob.clone())
    };
    let id = osis_blob::blob_id(&bytes);
    let w = e.wrap_secret(&d, Some((c, &body.parts))).unwrap().expect("a wrap secret");
    (id, osis_crypto::wrap(&w, &id, &key, body.order).unwrap(), bytes)
}

// spec/commits.md §4 Copies (the node judges again the copies of the commit it holds as blobs):
// a commit wanted redelivered stays wanted until its entries opened again at the naming read, so
// a follower failing before that finds it again (failed: a drained queue lost it), and one named
// again meanwhile stays wanted and comes to the follower's feed again (failed: let go with the
// earlier naming, its carriers never opened again).
#[test]
fn a_commit_stays_wanted_redelivered_until_redelivered() {
    let mut lp = LocalPeer::new(1, 0, T0).unwrap();
    let e = &mut lp.peers[0].engine;
    let c = CommitId([7; 32]);
    let mut feed = e.redeliver_feed();
    e.core.name_redeliver(c);
    assert_eq!(feed.added(), vec![c]);
    let n = e.redeliver_naming(&c).unwrap();
    assert_eq!(e.redeliver_wanted(), vec![(c, n)], "read again, still wanted");
    e.core.name_redeliver(c);
    e.redelivered(&c, n).unwrap();
    assert!(e.redeliver_naming(&c).is_some(), "named again since: still wanted");
    assert_eq!(feed.added(), vec![c], "and given to the feed again");
    let m = e.redeliver_naming(&c).unwrap();
    e.redelivered(&c, m).unwrap();
    assert!(e.redeliver_wanted().is_empty(), "redelivered at its naming: wanted no more");
}

// spec/commits.md §4 (a node holding a blob it opened before the header's lists resolved opens it again once they do),
// spec/sync-store.md §1: a blob opened before its header lists resolve is checked once they do.
// A framer's blob of a genuine commit under a prefix disagreeing with its header (another class)
// is opened again as the lists arrive and refused; the genuine blob opened alike is opened again and gives its parts.
// Fails if the blob is never opened again (it stays the commit's blob, kept and served as its
// body).
#[test]
fn a_blob_opened_before_its_lists_resolve_is_checked_once_they_do() {
    for junk in [true, false] {
        let (mut lp, d) = two_nodes();
        let (t, c) = wide_commit(&mut lp, d, 3000);
        assert!(!lp.peers[0].engine.header_list_blobs(&c).unwrap().is_empty(), "the aspect list goes by link");
        let s = crate::sync::Unit::thing(d);
        let (b, wrap, bytes) = framed_entry(&mut lp, d, &c, junk);
        let lists: Vec<(BlobId, Vec<u8>)> = {
            let e = &mut lp.peers[0].engine;
            e.header_list_blobs(&c).unwrap().into_iter().map(|x| (x, e.blob(&x).unwrap().unwrap())).collect()
        };
        let e = &mut lp.peers[1].engine;
        assert!(matches!(e.open_entry(&s, &b, &wrap, &bytes, &[]).unwrap(), crate::sync::Opened::Commit(..)), "opened as a carrier");
        assert!(e.pends(&c), "waits for its lists");
        e.put_blobs(lists).unwrap();
        let n = e.redeliver_naming(&c).expect("its carriers open again once the lists resolve");
        let again = e.open_entry(&s, &b, &wrap, &bytes, &[]).unwrap();
        e.redelivered(&c, n).unwrap();
        match junk {
            true => {
                assert!(matches!(again, crate::sync::Opened::Bad), "a framer's prefix: bad");
                assert_eq!(e.blob_commit(&b), None, "no blob of the commit");
            }
            false => {
                assert!(matches!(again, crate::sync::Opened::Commit(..)), "the genuine blob opens");
                assert_eq!(e.get(&t, &ak("x:a0.0")).unwrap(), Some(Value::Int(1)), "its parts taken");
            }
        }
    }
}

// spec/sync-judgement.md §3 (Per blob), spec/sync-compaction.md §1 (Duplicates): how one held
// blob of a commit loses to another, by what each carries as this node opened it. The same
// sections: the higher blob ID loses, or either where it may not stand. Unopened sections the
// other lacks: spare, unless the other lacks a part this one holds. A part only a blob carries
// that the other adds: needed, and not once that part is overwritten.
#[test]
fn a_blob_loses_to_another_by_what_each_carries() {
    use crate::sync::Loss::{Needed, Spare};
    let (mut lp, d) = two_nodes();
    let (t, c) = wide_commit(&mut lp, d, 2);
    let e = &mut lp.peers[0].engine;
    let s = crate::sync::Unit::thing(t);
    let copy = e.sync_body(&s, &crate::sync::BodyId::unit(c, None)).unwrap().expect("a body under S").copy;
    let h = e.header(&c).unwrap();
    let on = |k: &str| h.aspects.iter().position(|a| a.tid == t && a.ak.as_str() == k).unwrap();
    let (p0, p1) = (on("x:a0.0"), on("x:a1.0"));
    let mut noted = |b: u8, parts: &[usize], sealed: &[u8]| {
        let (id, ps) = (BlobId([b; 32]), parts.iter().copied().collect::<PartSet>());
        let sealed = sealed.iter().map(|k| [*k; 32]).collect();
        e.run(|tx| note_blob(tx, &id, crate::sync::BlobOf { commit: c, memory: false, parts: ps.clone(), sealed, copy, ends: None, unchecked: false, salt: [0; 16], ais: ps, things: Default::default(), seal: None })).unwrap();
        id
    };
    let (b1, b2, b3, b4, b5, b6, b7, b8) = (noted(1, &[p0], &[]), noted(2, &[p0], &[]), noted(3, &[p0], &[9]), noted(4, &[p0], &[]), noted(5, &[p0, p1], &[9]), noted(6, &[p0], &[]), noted(7, &[p0], &[]), noted(8, &[p0, p1], &[]));
    let mut loses = |b: &BlobId, o: &BlobId, stands| lp.peers[0].engine.blob_loses(&s, b, o, stands).unwrap();
    assert_eq!(loses(&b2, &b1, (true, true)), Some(Spare), "the same sections: the higher ID loses");
    assert_eq!(loses(&b1, &b2, (true, true)), None);
    assert_eq!(loses(&b1, &b2, (false, true)), Some(Spare), "the lower ID loses where it may not stand");
    assert_eq!(loses(&b3, &b4, (true, true)), Some(Spare), "an unopened section the other lacks");
    assert_eq!(loses(&b5, &b6, (true, true)), None, "the other lacks a part held here");
    assert_eq!(loses(&b7, &b8, (true, true)), Some(Needed), "the other adds a part only a blob carries");
    let mut m = Mutation::new();
    m.set(t, &ak("x:a1.0"), &Value::Int(2)).unwrap();
    lp.peers[0].engine.commit(m).unwrap();
    assert_eq!(lp.peers[0].engine.blob_loses(&s, &b7, &b8, (true, true)).unwrap(), None, "the part it adds overwritten: no blob alone carries it");
}

// spec/sync-compaction.md §1 (Duplicates), spec/sync-judgement.md §1 (Per-unit copies): where
// S's body of a commit is a per-unit copy (a grant: a role part on a thing of a kept unit's scope
// other than its thing; peer 0 holds D's kept unit, D strongs T), a shared blob of the same parts beside the copy is its duplicate whatever
// its ID, and leaves the own log as spare; the copy never loses to it.
#[test]
fn a_shared_blob_beside_a_copy_is_its_duplicate() {
    use crate::sync::Loss::Spare;
    let (mut lp, d) = two_nodes();
    let (t, _) = wide_commit(&mut lp, d, 1);
    let other = lp.peers[1].engine.tid();
    let e = &mut lp.peers[0].engine;
    e.set_kept_at_readers(d, true).unwrap();
    let done = e.grant(&t, &other, &ct::Grant { role: osis_base::Role::Read, until: None, may_grant: false, retain: false, floor: None }).unwrap();
    let c = *done.commits.iter().find(|c| e.header(c).unwrap().aspects.iter().any(|a| a.tid == t && a.ak.as_str() == "roles.0")).expect("the grant");
    let s = crate::sync::Unit::kept(d);
    assert!(e.scope(&s).unwrap().contains(&t), "T in D's kept unit's scope");
    let body = e.sync_body(&s, &crate::sync::BodyId::unit(c, None)).unwrap().expect("a body under S");
    assert!(body.copy, "a grant's body is a per-unit copy");
    let mut noted = |b: u8, copy: bool| {
        let id = BlobId([b; 32]);
        e.run(|tx| note_blob(tx, &id, crate::sync::BlobOf { commit: c, memory: false, parts: body.parts.clone(), sealed: Default::default(), copy, ends: None, unchecked: false, salt: [0; 16], ais: body.parts.clone(), things: Default::default(), seal: None })).unwrap();
        id
    };
    let (shared, copy) = (noted(1, false), noted(2, true));
    let e = &mut lp.peers[0].engine;
    assert_eq!(e.blob_loses(&s, &shared, &copy, (true, true)).unwrap(), Some(Spare), "the shared blob, lower ID, goes beside the copy");
    assert_eq!(e.blob_loses(&s, &copy, &shared, (true, true)).unwrap(), None, "the copy stays");
}

// spec/sync-compaction.md §1 (Duplicates: a blob of no section, a header alone, is of either
// kind): two header-only blobs of a commit are duplicates whatever their copy flags, the higher ID
// going, whether the body is a copy or not; blobs with sections of different kinds are not, but
// for a shared blob beside a copy where the body is a copy.
#[test]
fn a_header_alone_is_a_duplicate_of_either_kind() {
    use crate::sync::{Dup, SealedSet};
    let (none, some): (PartSet, PartSet) = (PartSet::new(), [0].into());
    let sealed = SealedSet::new();
    let (lo, hi) = (BlobId([1; 32]), BlobId([2; 32]));
    let d = |id, parts, copy| Dup { id, parts, sealed: &sealed, copy };
    for body_copy in [false, true] {
        assert!(d(&hi, &none, true).duplicate_of(&d(&lo, &none, false), body_copy), "a header copy beside a lower shared header");
        assert!(d(&hi, &none, false).duplicate_of(&d(&lo, &none, true), body_copy), "a shared header beside a lower header copy");
        assert!(!d(&lo, &none, true).duplicate_of(&d(&hi, &none, false), body_copy), "the lowest stays");
        assert!(!d(&hi, &some, true).duplicate_of(&d(&lo, &some, false), body_copy), "a copy with sections never goes beside a shared blob");
    }
    assert!(!d(&lo, &some, false).duplicate_of(&d(&hi, &some, true), false), "the body shared: kinds apart");
    assert!(d(&lo, &some, false).duplicate_of(&d(&hi, &some, true), true), "the body a copy: the shared blob goes whatever its ID");
}

// spec/sync-judgement.md §3 (Per blob: a strip), spec/sync-compaction.md §1 (Carriers): a blob
// stripping here is deleted at a peer only once each part of it held here (`live`) has another
// carrier there, and each part it strips as covered has a snapshot reaching it there (`covers`).
// A purged part strips with no cover; a part replaced under purge on replace strips covered.
#[test]
fn a_strip_names_its_live_parts_and_covers() {
    let (mut lp, d) = two_nodes();
    let (t, c) = wide_commit(&mut lp, d, 2);
    let e = &mut lp.peers[0].engine;
    let noted = |e: &mut crate::Engine, b: u8, c: CommitId, t: Tid| {
        let ps: PartSet = e.header(&c).unwrap().aspects.iter().enumerate().filter(|(_, a)| a.tid == t).map(|(i, _)| i).collect();
        let id = BlobId([b; 32]);
        e.run(|tx| note_blob(tx, &id, crate::sync::BlobOf { commit: c, memory: false, parts: ps.clone(), sealed: Default::default(), copy: false, ends: None, unchecked: false, salt: [0; 16], ais: ps, things: Default::default(), seal: None })).unwrap();
        id
    };
    let part = |e: &crate::Engine, c: &CommitId, t: Tid, k: &str| e.header(c).unwrap().aspects.iter().position(|a| a.tid == t && a.ak.as_str() == k).unwrap();
    let b = noted(e, 1, c, t);
    let mut m = Mutation::new();
    m.purge_commit(c, t, ak("x:a1.0"));
    m.set(t, &ak("x:a1.0"), &Value::Int(3)).unwrap();
    e.commit(m).unwrap();
    let st = e.strip_of(&b).expect("a purged part strips");
    assert_eq!((st.live, st.covers.len()), ([part(e, &c, t, "x:a0.0")].into(), 0), "purged: the rest live, no cover");
    let mut m = Mutation::new();
    let u = e.new_thing(&mut m, d);
    let x: ct::RetentionSetting = [(ak("x:v.0"), ct::RetentionEntry::PURGE_ON_REPLACE)].into_iter().collect();
    m.set(u, &ct::RETENTION, &x).unwrap();
    e.commit(m).unwrap();
    let mut m = Mutation::new();
    m.set(u, &ak("x:v.0"), &Value::Int(1)).unwrap();
    m.set(u, &ak("x:w.0"), &Value::Int(1)).unwrap();
    let c1 = e.commit(m).unwrap().unwrap();
    let b1 = noted(e, 2, c1, u);
    let mut m = Mutation::new();
    m.set(u, &ak("x:v.0"), &Value::Int(2)).unwrap();
    e.commit(m).unwrap();
    let st = e.strip_of(&b1).expect("a part replaced under purge on replace strips");
    assert_eq!(st.live, [part(e, &c1, u, "x:w.0")].into(), "replaced: the rest live");
    assert!(st.covers.len() == 1 && !st.covers[0].is_empty(), "replaced: covered by what reaches it: {:?}", st.covers);
}


// spec/sync-judgement.md §3 (Per blob: a strip), spec/history.md §5 (Covered): a part dropped as
// covered strips only under purge on replace; kept history keeps its blob, from which a reader
// keeping history fetches the replaced version. V's first write, replaced and covered by a
// snapshot, dropped (node-sync's compaction): its blob keeps it. Failed when a covered part
// stripped under any history.
#[test]
fn a_covered_part_kept_in_history_does_not_strip() {
    let (mut lp, d) = two_nodes();
    let e = &mut lp.peers[0].engine;
    let mut m = Mutation::new();
    let u = e.new_thing(&mut m, d);
    m.set(u, &ak("x:v.0"), &Value::Int(1)).unwrap();
    let c = e.commit(m).unwrap().unwrap();
    let ps: PartSet = e.header(&c).unwrap().aspects.iter().enumerate().filter(|(_, a)| a.tid == u && a.ak.as_str() == "x:v.0").map(|(i, _)| i).collect();
    let id = BlobId([1; 32]);
    e.run(|tx| note_blob(tx, &id, crate::sync::BlobOf { commit: c, memory: false, parts: ps.clone(), sealed: Default::default(), copy: false, ends: None, unchecked: false, salt: [0; 16], ais: ps, things: Default::default(), seal: None })).unwrap();
    let mut m = Mutation::new();
    m.set(u, &ak("x:v.0"), &Value::Int(2)).unwrap();
    e.commit(m).unwrap();
    e.snapshot(&u, &ak("x:v.0")).unwrap().unwrap();
    e.drop_body(&c, &u, &ak("x:v.0")).unwrap();
    let ai = e.header(&c).unwrap().aspect_index(&u, "x:v.0").unwrap();
    assert!(e.core.ix.commits.get(&c).unwrap().dropped(ai).is_some_and(|d| d.as_cover()), "dropped as covered");
    assert!(!e.blob_gone(&id), "its blob keeps it");
}

// spec/sync-judgement.md §4 (Dropped bodies: an entry that would leave again at once is not
// fetched while its body counts missing, but one carrying a part that counts missing gives it): a
// blob of a commit whose purged part strips here still gives its other part once that part counts
// missing; a blob of the purged part alone gives nothing. Fails if a stripping blob counts as
// giving nothing whatever it carries (its body's only copies stripping here, missing for good).
#[test]
fn a_stripping_blob_carrying_a_missing_part_gives_it() {
    let (mut lp, d) = two_nodes();
    let (t, c) = wide_commit(&mut lp, d, 2);
    let e = &mut lp.peers[0].engine;
    let h = e.header(&c).unwrap();
    let on = |k: &str| h.aspects.iter().position(|a| a.tid == t && a.ak.as_str() == k).unwrap();
    let (p0, p1) = (on("x:a0.0"), on("x:a1.0"));
    let noted = |e: &mut crate::Engine, b: u8, parts: &[usize]| {
        let (id, ps) = (BlobId([b; 32]), parts.iter().copied().collect::<PartSet>());
        e.run(|tx| note_blob(tx, &id, crate::sync::BlobOf { commit: c, memory: false, parts: ps.clone(), sealed: Default::default(), copy: false, ends: None, unchecked: false, salt: [0; 16], ais: ps, things: Default::default(), seal: None })).unwrap();
        id
    };
    let (both, purged) = (noted(e, 1, &[p0, p1]), noted(e, 2, &[p1]));
    let mut m = Mutation::new();
    m.purge_commit(c, t, ak("x:a1.0"));
    m.set(t, &ak("x:a1.0"), &Value::Int(3)).unwrap();
    e.commit(m).unwrap();
    assert!(e.strip_of(&both).is_some(), "the purged part strips");
    assert!(!e.blob_gives_missing(&both).unwrap(), "nothing counts missing yet");
    // part 0 counts never received, as once its cover fell
    e.run(|tx| {
        crate::retention::drop_part(tx, &c, p0)?;
        let mut m = tx.core.ix.commits.get(&c).cloned().unwrap();
        crate::retention::reopen_in(tx, &c, &mut m, p0);
        tx.put_meta_record(&c, m.clone())
    })
    .unwrap();
    assert!(e.blob_gives_missing(&both).unwrap(), "it carries the missing part");
    assert!(!e.blob_gives_missing(&purged).unwrap(), "the purged part alone gives nothing");
}

// notes/engine-store.md, Blob seals: a seal is kept only where it makes its
// blob again from the commit as held. Peer 0 seals a blob of its commit; the
// same opening noted for another blob of the commit (framed otherwise: other signatures, another
// prefix) keeps no seal, so its bytes stay; the seal of the true blob makes it byte for byte.
// Fails if a seal is noted for bytes it does not make (they would be dropped, and lost).
#[test]
fn a_seal_is_kept_only_for_the_blob_it_makes() {
    let (mut lp, d) = two_nodes();
    let mut m = Mutation::new();
    m.set(d, &ak("u:v.0"), &Value::Str("v".into())).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    let e = &mut lp.peers[0].engine;
    let s = crate::sync::Unit::thing(d);
    let mut rng = osis_crypto::SeededRng::from_u64(1);
    let (sealed, _) = e.seal_body(&s, &crate::sync::BodyId::unit(c, None), &[], &mut rng).unwrap().expect("sealed");
    let b = sealed.id;
    let row = (*e.blob_of(&b).expect("noted")).clone();
    assert!(row.seal.is_some(), "a fresh encryption keeps its seal");
    let made = e.regenerate(&b).unwrap().expect("made again");
    assert_eq!(osis_blob::blob_id(&made), b);
    let other = BlobId([0xA5; 32]);
    e.run(|tx| note_blob(tx, &other, row.clone())).unwrap();
    assert!(e.blob_of(&other).is_some_and(|r| r.seal.is_none()), "no seal for a blob it does not make");
    assert!(e.regenerate(&other).unwrap().is_none());
    assert_eq!(e.check_seals().1, Vec::<String>::new());
}

// spec/sync-judgement.md §4 (Rows: a known blob is wanted as its body is): a held commit's copy
// no entry names keeps its row while some source shows it, so the want judges a showing of it
// by its body (dropped as outside S, it is not fetched again); once no source shows it, it goes.
// Fails if the copy's row goes while shown (world seed 371393660113: three nodes passed a
// copy round for good, each fetching it as unknown and dropping it again).
#[test]
fn a_copy_no_entry_names_is_known_while_a_source_shows_it() {
    let (mut lp, d) = two_nodes();
    let mut m = Mutation::new();
    m.set(d, &ak("x:a.0"), &Value::Int(1)).unwrap();
    let c = lp.peers[0].engine.commit(m).unwrap().unwrap();
    let b = opened(&mut lp, 0, 9, &c, &[0], true);
    let e = &mut lp.peers[0].engine;
    e.unnamed_blob(&b, false, true).unwrap();
    assert_eq!(e.blob_commit(&b), Some(c), "shown: known");
    e.unnamed_blob(&b, false, false).unwrap();
    assert_eq!(e.blob_commit(&b), None, "shown nowhere: gone");
}
