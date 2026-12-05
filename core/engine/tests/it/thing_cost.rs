//! What one thing costs (notes/thing-cost.md; notes/test-scale.md Cost goals, spec/sync-set.md §2 Cost): a thing minted with the account as admin and an
//! actor minted with the account as admin, for the minting node and for the account's second
//! node: commits, store rows by family, bytes a peer downloads, KEM and signature operations.

use crate::common::{REG, s};
use crate::flows::{account_two_nodes, grant_of, people};
use osis_base::Role;
use osis_base::{Tid, costs};
use osis_engine::local_peer::LocalPeer;
use osis_base::Value;
use osis_crdt::{Op, PathOp};
use osis_engine::{Engine, MintAdmin, Mutation};
use osis_schema::core_types as ct;
use std::collections::BTreeMap;

type Census = BTreeMap<String, (usize, usize)>;

/// The families that changed from `a` to `b`: (family, rows, bytes) added.
fn grown(a: &Census, b: &Census) -> Vec<(String, i64, i64)> {
    let mut keys: Vec<&String> = a.keys().chain(b.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter_map(|k| {
            let (x, y) = (a.get(k).copied().unwrap_or_default(), b.get(k).copied().unwrap_or_default());
            (x != y).then(|| (k.clone(), y.0 as i64 - x.0 as i64, y.1 as i64 - x.1 as i64))
        })
        .collect()
}

fn ops() -> BTreeMap<&'static str, u64> {
    costs::take().into_iter().filter(|(k, _, _)| k.starts_with("kem") || k.starts_with("sign") || k.starts_with("verify")).map(|(k, _, n)| (k, n)).collect()
}

#[derive(Debug, Default)]
#[allow(dead_code)] // read by its Debug print
struct Cost {
    commits: usize,
    minting_rows: i64,
    minting_blobs: i64,
    download: usize,
    reader_rows: i64,
    reader_blobs: i64,
    minting_ops: BTreeMap<&'static str, u64>,
    reader_ops: BTreeMap<&'static str, u64>,
}

fn blob_bytes(lp: &LocalPeer, i: usize) -> i64 {
    let p = &lp.peers[i];
    (p.backend.held_split().1 + p.blob_disk.0.held_split().1) as i64
}

/// A thing minted with `admin`, with one small value: its record, the value and the strong in
/// `admin`'s `holds.0`, one commit.
fn a_thing(e: &mut Engine, admin: Tid) -> Tid {
    let mut m = Mutation::new();
    let t = e.new_thing(&mut m, admin);
    m.set(t, &REG, &s("new")).unwrap();
    e.commit(m).unwrap().unwrap();
    t
}

/// An actor minted with admin `admin` (`Engine::mint_actors`, as the account
/// library mints A's profile): its minting, a role commit carrying its record and its KEM keys,
/// then the value and the strong in `admin`'s `holds.0`.
fn an_actor(e: &mut Engine, admin: Tid) -> Tid {
    e.mint_actors(&[MintAdmin::Thing(admin)], |ts| {
        let mut m = Mutation::new();
        m.op(admin, &ct::HOLDS, PathOp { path: Vec::new(), op: Op::Add(Value::Strong(ts[0])) })?;
        m.set(ts[0], &REG, &s("new"))?;
        Ok(vec![m])
    })
    .unwrap()
    .0[0]
}

/// Peer 0 makes a thing with admin `admin` by `build`; peer 1, its account's second node,
/// receives the commits. Prints the breakdown when `show`.
fn make(lp: &mut LocalPeer, admin: Tid, build: fn(&mut Engine, Tid) -> Tid, label: &str, show: bool) -> (Cost, Tid) {
    let (c0, r0) = (lp.peers[0].engine.census().unwrap(), lp.peers[1].engine.census().unwrap());
    let (b0, rb0) = (blob_bytes(lp, 0), blob_bytes(lp, 1));
    let before: std::collections::BTreeSet<_> = lp.peers[0].engine.commit_ids().into_iter().collect();
    costs::take();
    let t = build(&mut lp.peers[0].engine, admin);
    let minting_ops = ops();
    let mut new: Vec<_> = lp.peers[0].engine.commit_ids().into_iter().filter(|c| !before.contains(c)).collect();
    new.sort_by_key(|c| lp.peers[0].engine.header(c).unwrap().ts);
    let mut cost = Cost { commits: new.len(), minting_ops, ..Cost::default() };
    if show {
        eprintln!("== {label}: {} commits", new.len());
    }
    let mut pks = Vec::new();
    for c in &new {
        let pk = lp.peers[0].engine.package(c).unwrap().unwrap();
        let blob = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
        let size = pk.bytes.len() + pk.blobs.iter().map(|b| b.1.len()).sum::<usize>();
        cost.download += size;
        // spec/wire.md §4 field 2: an ordinary commit states the empty path, unmarked: 2 bytes
        assert_eq!(blob.header.path, osis_commit::Paths::One(osis_commit::Path::default()), "{label}");
        assert_eq!(osis_commit::Path::default().encode().len(), 2);
        if show {
            let h = &blob.header;
            eprintln!("  commit {:?} by {}: {} B (header {} B, {} delete keys, {} blobs)", h.kind, if h.purge_author() == h.signer { "self" } else { "other" }, size, h.encode().len(), h.keys.len(), pk.blobs.len());
            for p in &blob.parts {
                let a = &h.aspects[p.ai];
                let whose = if a.tid == t { "t" } else if a.tid == admin { "admin" } else { "other" };
                eprintln!("    {whose}.{} {} B", a.ak.as_str(), p.delta.len());
            }
        }
        pks.push(pk);
    }
    costs::take();
    for pk in &pks {
        lp.peers[1].receive(&pk.bytes, pk.blobs.clone()).unwrap();
    }
    lp.peers[1].engine.settle_needs().unwrap();
    cost.reader_ops = ops();
    let (c1, r1) = (lp.peers[0].engine.census().unwrap(), lp.peers[1].engine.census().unwrap());
    let (mg, rg) = (grown(&c0, &c1), grown(&r0, &r1));
    cost.minting_rows = mg.iter().map(|x| x.2).sum();
    cost.reader_rows = rg.iter().map(|x| x.2).sum();
    cost.minting_blobs = blob_bytes(lp, 0) - b0;
    cost.reader_blobs = blob_bytes(lp, 1) - rb0;
    if show {
        eprintln!("  minting node rows by family (rows, bytes): {mg:?}");
        eprintln!("  reader rows by family: {rg:?}");
        eprintln!("  {cost:?}");
    }
    (cost, t)
}

// What a thing and an actor minted with an account cost (notes/thing-cost.md). Each kind is made once first, so
// neither pays a first write's rows; the second is measured. Bounds are the measured figures
// rounded up: a change that grows a thing's cost fails here and says by how much.
#[test]
fn what_a_thing_costs() {
    let (mut lp, a) = account_two_nodes();
    make(&mut lp, a, a_thing, "thing warm-up", false);
    make(&mut lp, a, an_actor, "actor warm-up", false);
    let show = std::env::var_os("THING_COST").is_some();
    let (thing, _) = make(&mut lp, a, a_thing, "thing (minted with the account)", show);
    let (actor, _) = make(&mut lp, a, an_actor, "actor (minted with the account)", show);
    eprintln!("thing: {thing:?}\nactor: {actor:?}");
    // a thing minted with A derives its epochs from A's (spec/crypto.md §3): nothing of its keys
    // is written; an actor publishes its own
    assert_eq!((thing.commits, actor.commits), (1, 2), "the thing's one commit; the actor's minting, then what it writes");
    assert!(thing.minting_rows < 1_500 && thing.reader_rows < 1_500 && thing.download < 600, "{thing:?}");
    assert_eq!(thing.minting_ops.get("sign"), Some(&1), "the commit's signature alone");
    assert!(actor.minting_rows < 15_000 && actor.reader_rows < 15_200 && actor.download < 9_400, "{actor:?}");
    // an actor publishes a KEM key per role (spec/crypto.md §3 Published KEM keys)
    assert_eq!(actor.minting_ops.get("kem: keygen"), Some(&4), "a KEM key per role");
    assert!(!actor.reader_ops.keys().any(|k| k.starts_with("kem")), "the account's node opens symmetric boxes");
}

// What a second account reading an actor costs (notes/thing-cost.md): peer 0 grants peer
// 1's account read on it; the grant's commits, what peer 1 stores and downloads, KEM operations.
#[test]
fn what_a_reader_costs() {
    let (mut lp, ps) = people(2);
    let show = std::env::var_os("THING_COST").is_some();
    let (mut each, mut rows) = (Vec::new(), String::new());
    for i in 0..2 {
        let e = &mut lp.peers[0].engine;
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, ps[0]);
        m.set(t, &REG, &s("new")).unwrap();
        e.commit(m).unwrap().unwrap();
        // measured from an actor: the grant alone
        e.set_actor(&t, true).unwrap();
        crate::flows::spread(&mut lp);
        let (c0, r0) = (lp.peers[0].engine.census().unwrap(), lp.peers[1].engine.census().unwrap());
        costs::take();
        let done = lp.peers[0].engine.grant(&t, &ps[1], &grant_of(Role::Read)).unwrap();
        let minting_ops = ops();
        let mut download = 0;
        for c in &done.commits {
            let pk = lp.peers[0].engine.package(c).unwrap().unwrap();
            let blob = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
            download += pk.bytes.len();
            if show && i == 1 {
                let h = &blob.header;
                eprintln!("  grant commit {:?}: {} B (header {} B)", h.kind, pk.bytes.len(), h.encode().len());
                for p in &blob.parts {
                    let a = &h.aspects[p.ai];
                    eprintln!("    {}.{} {} B", if a.tid == t { "t" } else { "other" }, a.ak.as_str(), p.delta.len());
                }
            }
        }
        costs::take();
        lp.hold_at(1, t);
        crate::flows::spread(&mut lp);
        let reader_ops = ops();
        let (mg, rg) = (grown(&c0, &lp.peers[0].engine.census().unwrap()), grown(&r0, &lp.peers[1].engine.census().unwrap()));
        assert!(lp.peers[1].engine.epochs(&t).is_some_and(|x| x.read.held().next().is_some()), "the reader holds t's secrets");
        rows = format!("  granter rows: {mg:?}\n  reader rows: {rg:?}");
        if show && i == 1 {
            eprintln!("{rows}");
        }
        let sum = |x: &[(String, i64, i64)]| x.iter().map(|x| x.2).sum::<i64>();
        each.push((done.commits.len(), download, sum(&mg), sum(&rg), minting_ops, reader_ops));
    }
    eprintln!("grant read to another account: (commits, grant bytes, granter rows, reader rows, granter ops, reader ops) {:?}", each[1]);
    let (commits, bytes, _, reader, _, _) = &each[1];
    // the grant replaces writes of the thing's `secrets.0`: its first death, so the reader (and
    // the granter) keeps its held writes from here on, 4,460 B for its 50 writes (89 B a write,
    // notes/thing-cost.md): what dating replaced role bodies costs (spec/commits.md §5 Fixed
    // retention: a replaced one is kept `ROLE_KEEP` after replaced)
    assert!(*commits == 1 && *bytes < 4_000 && *reader < 29_000, "{:?}, rows by table:\n{rows}", each[1]);
}

/// A one-value commit on `t` by peer `i` (signed as `as_` where given, by a key granted on it):
/// (opened bytes, header bytes, path bytes, signer form bytes over the first form, sealed blob
/// bytes).
fn small_commit(lp: &mut LocalPeer, i: usize, t: Tid, as_: Option<Tid>, v: &str) -> [usize; 5] {
    let mut m = Mutation::new();
    if let Some(x) = as_ {
        m.sign_as(x);
    }
    m.set(t, &REG, &s(v)).unwrap();
    let c = lp.peers[i].commit(m).unwrap().unwrap();
    let e = &mut lp.peers[i].engine;
    let pk = e.package(&c).unwrap().unwrap();
    let h = osis_commit::CommitBlob::decode(&pk.bytes).unwrap().header;
    let path = match &h.path {
        osis_commit::Paths::One(p) => p.encode().len(),
        osis_commit::Paths::Split(_) => panic!("one path serves a commit on one thing"),
    };
    let mut rng = osis_crypto::SeededRng::from_u64(7);
    let sealed = e.seal_package(&c, &mut rng).unwrap().unwrap().entries.iter().map(|x| x.blob.len()).sum();
    let mut first = h.clone();
    first.key = None;
    [pk.bytes.len(), h.encode().len(), path, h.encode().len() - first.encode().len(), sealed]
}

// What a small commit costs in the accounts shape (notes/thing-cost.md): no epoch, no inner
// signature; the account's first node writes the things minted with A along record grants (the empty
// path, `[0]`, 2 B), a paired node states A (`[0, A]`, 2 B + 16 B), and a key granted on a thing
// signs in the signer's second form, `[tid, signing_key]` (40 B more, spec/wire.md §4 field 1).
#[test]
fn what_a_small_commit_costs() {
    let (mut lp, a) = account_two_nodes();
    let t = a_thing(&mut lp.peers[0].engine, a);
    lp.sync_all().unwrap();
    small_commit(&mut lp, 0, t, None, "x");
    let by_minting = small_commit(&mut lp, 0, t, None, "y");
    let by_paired = small_commit(&mut lp, 1, t, None, "z");
    // a key granted write on a thing signs as it (as key_grants::granted): peer 1's node reads
    // T, its key holds write on T
    let (mut kp, ps) = people(2);
    let k = crate::flows::thing_of(&mut kp, 0, ps[0]);
    kp.peers[0].engine.grant(&k, &ps[1], &grant_of(Role::Read)).unwrap();
    let key = osis_base::SignKey(kp.peers[1].engine.identity().signing().verifying_key().to_bytes());
    kp.peers[0].engine.grant_key(&k, &key, Some(&grant_of(Role::Write))).unwrap();
    kp.advance(1000);
    crate::flows::spread(&mut kp);
    small_commit(&mut kp, 0, k, None, "x");
    let by_admin = small_commit(&mut kp, 0, k, None, "y");
    let by_key = small_commit(&mut kp, 1, k, Some(k), "z");
    eprintln!("small commit (opened, header, path, second signer form, sealed blob): minting node {by_minting:?}, paired node {by_paired:?}, T's admin {by_admin:?}, a key granted on T {by_key:?}");
    assert_eq!((by_minting[2], by_paired[2]), (2, 18), "the empty path; A's tid stated");
    assert_eq!(by_paired[0] - by_minting[0], 16, "only the path differs");
    // the second form's key is a `signing_key` agility value (1617([1, h'..32..']), 39 B) in a
    // two-item list; the key's commit takes the commit form (1 B), not the node's session
    // form (19 B: its nonce), as no session of the key's is open
    assert_eq!(by_key[3], 40, "{by_key:?}");
    assert_eq!(by_key[0] - by_admin[0], 40 - 18, "the signer's second form and the commit form: {by_admin:?} {by_key:?}");
    assert!(by_minting[0] < 420 && by_minting[4] < 520, "{by_minting:?}");
}


/// What a commit on a public thing costs with `n` referrers (spec/sync.md §1 Unit: every part on a
/// thing is a body under its thing unit): an account's profile P, made public, referenced by strongs
/// from `n` actors of the account. Then, at the minting node: the bodies (entries, one per unit
/// logging it) of a small value write on P, and its bytes.
fn public_referenced(n: usize) -> (usize, usize) {
    let (mut lp, acc) = LocalPeer::one_account(1, 0, crate::common::T0).unwrap();
    let (a, p) = (acc.thing, acc.profile);
    let e = &mut lp.peers[0].engine;
    let read = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
    e.grant(&p, &Tid::PUBLIC, &read).unwrap();
    for _ in 0..n {
        let t = an_actor(e, a);
        let mut m = Mutation::new();
        m.op(t, &ct::HOLDS, PathOp { path: Vec::new(), op: Op::Add(Value::Strong(p)) }).unwrap();
        e.commit(m).unwrap();
    }
    let mut m = Mutation::new();
    m.set(p, &REG, &s("hello")).unwrap();
    let v = e.commit(m).unwrap().unwrap();
    let entries = e.sync_bodies(&v).unwrap().keys().filter(|(_, on)| on.is_none()).count();
    let bytes = e.package(&v).unwrap().map_or(0, |pk| pk.bytes.len() + pk.blobs.iter().map(|b| b.1.len()).sum::<usize>());
    (entries, bytes)
}

// spec/sync.md §1 (Unit), §2 (Every reader of a thing syncs it with every other),
// notes/thing-cost.md: a commit on a public thing is one body, under its own thing unit, whatever
// refers to it: one entry at n and 10n referrers, the same bytes. Fails where a
// referrer's unit carries the commit too.
#[test]
fn a_commit_on_a_public_thing_costs_one_entry_whatever_refers_to_it() {
    let (small, big) = (public_referenced(2), public_referenced(20));
    if std::env::var_os("THING_COST").is_some() {
        eprintln!("a public profile referenced by n things: n {small:?}, 10n {big:?}");
    }
    assert_eq!((small.0, big.0), (1, 1), "its own unit alone: {small:?} {big:?}");
    assert_eq!(small.1, big.1, "a commit's bytes do not grow with referrers");
}
