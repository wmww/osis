#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, dead_code)]
//! Shared test helpers: a test schema with one aspect per encoding, grants, delivery.

pub mod hand;

use osis_commit::Kind;
use osis_base::{Ak, CommitId, Role, Tid, Value, Time};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_engine::local_peer::{LocalPeer, Package};
use osis_engine::{Engine, Mutation};
use osis_schema::core_types as ct;
use osis_schema::{Aspect, Codec, StaticSchema};

pub const T0: Time = Time(1_700_000_000_000);

pub static TEST: StaticSchema = StaticSchema::new(
    "test.osis",
    r#"
revision 1;
type item = struct { name 0: string, n 1: int };
type shape = enum { dot 0, circle 1 (int) };
type book = struct { entries 0: map<string, string>, note 1: string };
aspect t:reg.0: string;
aspect t:count.0: counter<int>;
aspect t:hi.0: max<int>;
aspect t:lo.0: min<int>;
aspect t:rec.0: item;
aspect t:shape.0: shape;
aspect t:tags.0: set<string>;
aspect t:refs.0: set<ref>;
aspect t:map.0: map<string, item>;
aspect t:big.0: map<string, string>;
purge_by(writer) aspect t:gone.0: string;
purge_by(writer) aspect t:gone2.0: string;
purge_by(writer) aspect t:gonemap.0: map<string, string>;
expires(1h) aspect t:brief.0: string;
purge_by(writer) aspect t:kept.0: string;
purge_by(writer) aspect t:keptset.0: set<string>;
purge_by(writer) aspect t:keptmap.0: map<string, string>;
aspect t:list.0: list<string>;
ephemeral aspect t:log+.0: list<string>;
ephemeral aspect t:emap+.0: map<string, string>;
aspect t:listtext.0: list<text>;
aspect t:text.0: text;
aspect t:blob.0: blob;
aspect t:book.0: book;
aspect t:docs.0: map<string, text>;
"#,
);

pub const REG: Aspect<Value> = Aspect::new("t:reg.0", &TEST);
pub const COUNT: Aspect<Value> = Aspect::new("t:count.0", &TEST);
pub const HI: Aspect<Value> = Aspect::new("t:hi.0", &TEST);
pub const LO: Aspect<Value> = Aspect::new("t:lo.0", &TEST);
pub const REC: Aspect<Value> = Aspect::new("t:rec.0", &TEST);
pub const SHAPE: Aspect<Value> = Aspect::new("t:shape.0", &TEST);
pub const TAGS: Aspect<Value> = Aspect::new("t:tags.0", &TEST);
pub const REFS: Aspect<Value> = Aspect::new("t:refs.0", &TEST);
pub const MAP: Aspect<Value> = Aspect::new("t:map.0", &TEST);
pub const BIG: Aspect<Value> = Aspect::new("t:big.0", &TEST);
pub const GONE: Aspect<Value> = Aspect::new("t:gone.0", &TEST);
pub const GONE2: Aspect<Value> = Aspect::new("t:gone2.0", &TEST);
pub const GONEMAP: Aspect<Value> = Aspect::new("t:gonemap.0", &TEST);
pub const BRIEF: Aspect<Value> = Aspect::new("t:brief.0", &TEST);
pub const KEPT: Aspect<Value> = Aspect::new("t:kept.0", &TEST);
pub const KEPTSET: Aspect<Value> = Aspect::new("t:keptset.0", &TEST);
pub const KEPTMAP: Aspect<Value> = Aspect::new("t:keptmap.0", &TEST);
pub const LIST: Aspect<Value> = Aspect::new("t:list.0", &TEST);
pub const LOG: Aspect<Value> = Aspect::new("t:log+.0", &TEST);
pub const EMAP: Aspect<Value> = Aspect::new("t:emap+.0", &TEST);
pub const TEXT: Aspect<Value> = Aspect::new("t:text.0", &TEST);
pub const BLOB: Aspect<Value> = Aspect::new("t:blob.0", &TEST);
pub const BOOK: Aspect<Value> = Aspect::new("t:book.0", &TEST);
pub const DOCS: Aspect<Value> = Aspect::new("t:docs.0", &TEST);
pub const BIGMAP: Aspect<Value> = Aspect::new("t:big.0", &TEST);
pub const LISTTEXT: Aspect<Value> = Aspect::new("t:listtext.0", &TEST);

/// Kept a day after replaced: what an undo writing back replaced content needs (spec/history.md §14).
pub const DAY: osis_schema::History = osis_schema::History::AfterReplaced(86_400_000);

/// What `TEST`'s things keep (spec/history.md §3 The setting): `t:gone*` purged on replace, `t:kept*`
/// a day after replaced, nothing elsewhere. Written where the helpers create a thing.
pub fn test_setting() -> ct::RetentionSetting {
    let gone = osis_schema::core_types::RetentionEntry::PURGE_ON_REPLACE;
    setting(&[("t:gone.0", gone), ("t:gone2.0", gone), ("t:gonemap.0", gone), ("t:kept.0", DAY.into()), ("t:keptset.0", DAY.into()), ("t:keptmap.0", DAY.into())])
}

/// A `retention^.0` setting of an entry for each AK named.
pub fn setting<E: Into<ct::RetentionEntry> + Copy>(entries: &[(&str, E)]) -> ct::RetentionSetting {
    entries.iter().map(|(a, e)| (ak(a), (*e).into())).collect()
}

/// A setting keeping a day of history after replaced on every aspect (its default): what an undo
/// writing back replaced content needs (spec/history.md §14 Undo).
pub fn day_setting() -> ct::RetentionSetting {
    ct::RetentionSetting { default: Some(ct::RetentionEntry { history: Some(DAY), ..Default::default() }), ..Default::default() }
}

/// `m` also writes setting `x` on `t` (its writer must be an admin of `t`).
pub fn keep_in(m: &mut osis_engine::Mutation, t: Tid, x: &ct::RetentionSetting) {
    m.set(t, &ct::RETENTION, x).unwrap();
}

/// Peer `i`, an admin of `t`, writes setting `x` on it: its commit.
pub fn set_setting(lp: &mut LocalPeer, i: usize, t: Tid, x: &ct::RetentionSetting) -> CommitId {
    let mut m = osis_engine::Mutation::new();
    m.set(t, &ct::RETENTION, x).unwrap();
    lp.peers[i].commit(m).unwrap().unwrap()
}

pub fn ak(s: &str) -> Ak {
    Ak::new(s).unwrap()
}

/// Sets enough long-keyed aspects of `t` that the commit's aspect list passes `CHUNK_THRESHOLD`
/// and goes by link (spec/wire.md §4); few of them, as a commit's cost grows with its parts.
/// Returns the first key.
pub fn link_aspects(m: &mut osis_engine::Mutation, t: Tid) -> Ak {
    let n = osis_base::format::CHUNK_THRESHOLD / 1000 + 4;
    let name = |i: usize| ak(&format!("u:{}{i:05}.0", "a".repeat(1000)));
    for i in 0..n {
        m.set(t, &name(i), &s("v")).unwrap();
    }
    name(0)
}

pub fn s(x: &str) -> Value {
    Value::Str(x.into())
}

pub fn item(name: &str, n: i64) -> Value {
    Value::Map([(Value::Int(0), s(name)), (Value::Int(1), Value::Int(n))].into_iter().collect())
}

/// `n` peers (`LocalPeer::new` at `T0`), each holding the others'
/// records (synced once), so any may grant any: built once per `(n, seed)` (`LocalPeer::cached`; a
/// copy costs less than a build).
pub fn net(n: usize, seed: u64) -> LocalPeer {
    LocalPeer::cached(&format!("common::net/{n}/{seed}"), || {
        let mut lp = LocalPeer::new(n, seed, T0).unwrap();
        lp.sync_all().unwrap();
        (lp, ())
    })
    .0
}

/// Every order of `0..n` (n small).
pub fn perms(n: usize) -> Vec<Vec<usize>> {
    let mut out = vec![Vec::new()];
    for i in 0..n {
        out = out.into_iter().flat_map(|p: Vec<usize>| (0..=p.len()).map(move |at| {
            let mut q = p.clone();
            q.insert(at, i);
            q
        })).collect();
    }
    out
}

/// `n` peers that have met no other (`LocalPeer::new` at `T0`).
pub fn net_apart(n: usize, seed: u64) -> LocalPeer {
    LocalPeer::cached(&format!("common::net_apart/{n}/{seed}"), || (LocalPeer::new_apart(n, seed, T0).unwrap(), ())).0
}

/// `n` peers, the nodes of one account (`LocalPeer::one_account`: peer 0 makes it, the others
/// paired in at admin): built once per `n`.
pub fn net_one(n: usize) -> LocalPeer {
    LocalPeer::cached(&format!("common::net_one/{n}"), || (LocalPeer::one_account(n, 0, T0).unwrap().0, ())).0
}

/// The account of `net_one`'s peers.
pub fn account_of(lp: &mut LocalPeer) -> Tid {
    lp.peers[0].engine.settings_thing().unwrap().unwrap()
}

/// Pairs `p` into peer `by`'s account (`LocalPeer::pair_into`).
pub fn pair_into(lp: &mut LocalPeer, by: usize, p: &mut osis_engine::local_peer::Peer) {
    lp.pair_into(by, p).unwrap();
}

/// `net` with every peer answering removals with no addenda (`Engine::write_addenda`): for an
/// oracle checking that what a node reads is a function of the commits it received alone.
pub fn net_off(n: usize, seed: u64) -> LocalPeer {
    let mut lp = net(n, seed);
    for p in &mut lp.peers {
        p.engine.write_addenda(false);
    }
    lp
}

/// A thing minted at `e` with admin `admin`, `from`'s strong to it and `writes` on it, in one
/// commit: (the thing, the commit).
pub fn mint_from(e: &mut Engine, admin: Tid, from: Tid, writes: &[(&Aspect<Value>, &str)]) -> (Tid, CommitId) {
    mint_as(e, admin, from, writes, false)
}

/// `mint_from`, the thing minted an actor (its minting a commit of its own ahead): things may be
/// minted with it as admin.
pub fn mint_actor_from(e: &mut Engine, admin: Tid, from: Tid, writes: &[(&Aspect<Value>, &str)]) -> (Tid, CommitId) {
    mint_as(e, admin, from, writes, true)
}

fn mint_as(e: &mut Engine, admin: Tid, from: Tid, writes: &[(&Aspect<Value>, &str)], actor: bool) -> (Tid, CommitId) {
    let rec = e.thing_record(admin, None);
    let mut m = Mutation::new();
    let t = if actor { m.create_actor(rec) } else { m.create(rec) };
    for (a, v) in writes {
        m.set(t, *a, &s(v)).unwrap();
    }
    m.op(from, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
    (t, e.commit(m).unwrap().unwrap())
}

/// A new thing of peer `i`, its epochs derived: its mint admin the account the peer acts for
/// (`settings_thing`: made for the account, so its other nodes read it, notes/accounts.md),
/// else `Engine::me`; held where it lives and by every other peer (`LocalPeer::hold`), which
/// keeps it once granted a role (`set_grant`).
pub fn new_thing(lp: &mut LocalPeer, i: usize) -> Tid {
    new_thing_keeping(lp, i, &[])
}

/// `new_thing` whose setting also keeps `extra` (each AK's history beside `test_setting`'s).
pub fn new_thing_keeping(lp: &mut LocalPeer, i: usize, extra: &[(&str, osis_schema::History)]) -> Tid {
    new_as(lp, i, extra, false)
}

/// `new_thing`, minted an actor: things may be minted with it as admin.
pub fn new_actor_thing(lp: &mut LocalPeer, i: usize) -> Tid {
    new_as(lp, i, &[], true)
}

fn new_as(lp: &mut LocalPeer, i: usize, extra: &[(&str, osis_schema::History)], actor: bool) -> Tid {
    let p = lp.peer(i).unwrap();
    let admin = p.engine.settings_thing().unwrap().unwrap_or_else(|| p.engine.tid());
    let mut m = Mutation::new();
    let t = if actor { p.engine.new_actor_in(&mut m, admin) } else { p.engine.new_thing(&mut m, admin) };
    m.set(t, &REG, &s("new")).unwrap();
    let mut x = test_setting();
    x.rules.extend(setting(extra).rules);
    m.set(t, &ct::RETENTION, &x).unwrap();
    p.commit(m).unwrap();
    lp.hold(t);
    t
}

/// Peer `i` commits `v` to `k` on `t` alone.
pub fn put<K: osis_schema::RawKey>(lp: &mut LocalPeer, i: usize, t: Tid, k: &K, v: &K::T) -> CommitId {
    let mut m = Mutation::new();
    m.set(t, k, v).unwrap();
    lp.peers[i].commit(m).unwrap().unwrap()
}

/// Peer `i` commits `op` on `k` of `t` alone.
pub fn put_op<K: osis_schema::RawKey>(lp: &mut LocalPeer, i: usize, t: Tid, k: &K, op: PathOp) -> CommitId {
    let mut m = Mutation::new();
    m.op(t, k, op).unwrap();
    lp.peers[i].commit(m).unwrap().unwrap()
}

/// The tags `TAGS` holds on `t` at peer `i`.
pub fn tags(lp: &mut LocalPeer, i: usize, t: Tid) -> std::collections::BTreeSet<String> {
    match lp.peers[i].engine.get(&t, &ak("t:tags.0")).unwrap() {
        Some(Value::Set(s)) => s.into_iter().map(|v| if let Value::Str(x) = v { x } else { String::new() }).collect(),
        _ => std::collections::BTreeSet::new(),
    }
}

/// Peer `i` adds `tag` to `TAGS` on `t`.
pub fn add_tag(lp: &mut LocalPeer, i: usize, t: Tid, tag: &str) -> CommitId {
    put_op(lp, i, t, &TAGS, PathOp { path: Vec::new(), op: Op::Add(s(tag)) })
}

/// `new_thing` shared with the net (`share`).
pub fn new_shared(lp: &mut LocalPeer, i: usize) -> Tid {
    let t = new_thing(lp, i);
    share(lp, i, t);
    t
}

/// Every other peer holding no role on `t` is granted read on it through the flow by peer
/// `admin`, an admin of it: each keeps what it receives of `t`.
pub fn share(lp: &mut LocalPeer, admin: usize, t: Tid) {
    for j in (0..lp.peers.len()).filter(|j| *j != admin) {
        let who = lp.peers[j].engine.tid();
        if lp.peers[admin].engine.key_role(&t, &who).is_none() {
            lp.peers[admin].engine.grant(&t, &who, &grant(Role::Read)).unwrap();
        }
    }
}

pub fn grant(role: Role) -> ct::Grant {
    ct::Grant { role, until: None, may_grant: false, retain: false, floor: None }
}

/// Writes `holder`'s grant on `thing`: a grant by the flow (`Engine::grant`: the holder's secrets
/// with it, so a holder holding the thing keeps it) when the write needs no frontier and is given
/// none, else `grant_write`. Its grant commit.
pub fn set_grant(e: &mut Engine, thing: Tid, holder: Tid, grant: Option<ct::Grant>, frontier: Option<ct::Frontier>) -> CommitId {
    // only an actor is granted a role (spec/permissions.md §2.5): made one here where this peer may
    // (a node thing is one already; a holder this peer does not administer is the test's to make)
    if grant.is_some() && holder != Tid::PUBLIC {
        let _ = e.set_actor(&holder, true);
    }
    match &grant {
        Some(x) if frontier.is_none() && !e.needs_frontier(&thing, &holder, grant.as_ref()) => *e.grant(&thing, &holder, x).unwrap().commits.last().unwrap(),
        _ => grant_write(e, thing, holder, grant, frontier),
    }
}

/// Writes `holder`'s grant on `thing` as a bare remove + put (`None` removes it; no secrets: for a
/// holder no peer is, or a grant between things), with an optional frontier: a write that needs
/// one given none carries an empty one (an explicit removal, one with no frontier being a
/// finalize, or a write that audits, spec/permissions.md §2, spec/validity.md §1). A hand-built frontier says
/// exactly what this node lists: it answers the write with no addendum of its own
/// (`Engine::write_addenda`), which would list the rest.
pub fn grant_write(e: &mut Engine, thing: Tid, holder: Tid, grant: Option<ct::Grant>, frontier: Option<ct::Frontier>) -> CommitId {
    if frontier.is_some() || e.needs_frontier(&thing, &holder, grant.as_ref()) {
        e.write_addenda(false);
    }
    // a grant change is remove + put (spec/permissions.md §2.1)
    let mut m = Mutation::new();
    m.op(thing, &ct::ROLES, PathOp { path: Vec::new(), op: Op::Remove(Value::Weak(holder)) }).unwrap();
    let needs = e.needs_frontier(&thing, &holder, grant.as_ref());
    if let Some(x) = grant {
        m.op(thing, &ct::ROLES, PathOp { path: vec![PathSeg::Key(Value::Weak(holder))], op: Op::Set(x.to_value()) }).unwrap();
    }
    if let Some(f) = frontier.or_else(|| needs.then(ct::Frontier::default)) {
        m.frontier(osis_perm::Frontier::new(f.commits));
    }
    e.commit(m).unwrap().unwrap()
}

/// Peer `to` is told of `t` by peer `from`: it follows `from`'s locator of `t`, as a grantee
/// handed one does (spec/links.md §5 Redeeming a locator).
pub fn told(lp: &mut LocalPeer, from: usize, to: usize, t: Tid) {
    let link = lp.peers[from].engine.locator(&t, Vec::new()).unwrap().expect("a locator");
    lp.peers[to].engine.follow_locator(&link).unwrap();
}

/// A fresh observer of `t`: a node of its own account (`Peer::new` at peer `admin`'s time) holding
/// `t`, granted read on it by peer `admin` through the flow, holding what peer `admin` holds then
/// (made before the history a test judges: what it holds of `t` is its base), so it opens and keeps
/// what it is given of `t`. Kept outside `lp`, a template: each copy (`fresh_copy`) is one fresh
/// node, given what the test gives it.
pub fn reader(lp: &mut LocalPeer, admin: usize, t: Tid, seed: u64) -> osis_engine::local_peer::Peer {
    let mut p = osis_engine::local_peer::Peer::new(seed, lp.peers[admin].engine.wall()).unwrap();
    lp.peers[admin].know(&[p.engine.tid()]).unwrap();
    lp.take_from(&mut p, admin).unwrap();
    p.engine.hold(osis_base::Strong(t)).unwrap();
    let me = p.engine.tid();
    lp.peers[admin].engine.grant(&t, &me, &grant(Role::Read)).unwrap();
    // told of the grant (`admin`'s locator), then what `admin` sends it, twice: what the units
    // it then syncs carry (`t`'s once it holds its record)
    lp.tell(admin, &mut p, t);
    for _ in 0..2 {
        lp.serve_apart(admin, &mut p).unwrap();
        let synced = p.engine.sync_set().unwrap().ids.clone();
        for pk in lp.packages_under(admin, &synced).unwrap() {
            p.receive(&pk.bytes, pk.blobs.clone()).unwrap();
        }
    }
    p.reexamine().unwrap();
    assert!(p.engine.closure_holds(&t), "the observer holds {t:?}");
    p
}

/// A fresh node apart from `lp` (seeded `seed`) holding `t`, granted read on it by peer `admin`
/// through the flow and given nothing else (`LocalPeer::fresh_reader`), as a one-peer net: it
/// keeps what it is then handed of `t`, in any order.
pub fn fresh_net(lp: &mut LocalPeer, admin: usize, t: Tid, seed: u64) -> LocalPeer {
    LocalPeer::apart(vec![lp.fresh_reader(admin, t, seed)], seed)
}

/// A copy of observer `p` (`reader`) at wall time `at`: one fresh node.
pub fn fresh_copy(p: &mut osis_engine::local_peer::Peer, at: Time) -> osis_engine::local_peer::Peer {
    let q = p.copy().unwrap();
    q.clock.set(at);
    q
}

/// Delivers every commit of `from` to `to`.
pub fn sync(lp: &mut LocalPeer, from: usize, to: usize) {
    lp.sync(from, to).unwrap();
}

/// What `from` sends peer `to` in a sync, `to`'s sync set as it stands (`LocalPeer::packages_for`;
/// record blobs: `LocalPeer::send_records`).
pub fn packages_for(lp: &mut LocalPeer, from: usize, to: usize) -> Vec<Package> {
    lp.packages_for(from, to).unwrap()
}

/// Commit `id` as `from` sends it to peer `to` (`LocalPeer::package_carried`); panics when it
/// sends none.
pub fn package_for(lp: &mut LocalPeer, from: usize, to: usize, id: CommitId) -> Package {
    lp.package_carried(from, to, &id).unwrap().unwrap_or_else(|| panic!("{from} sends {to} no {id:?}"))
}

/// What `from` sends `p`, a node apart, in a sync: `packages_under` the units `p` syncs as it
/// stands (an observer from `reader`, whose sync set its grant already moved), served first
/// (`LocalPeer::serve_apart`).
pub fn packages_for_peer(lp: &mut LocalPeer, from: usize, p: &mut osis_engine::local_peer::Peer) -> Vec<Package> {
    lp.serve_apart(from, p).unwrap();
    let synced = osis_engine::local_peer::synced_by(&mut p.engine).unwrap();
    lp.packages_under(from, &synced).unwrap()
}

/// What `from` sends peer `to`, a reader of `t` given its grant alone (`LocalPeer::fresh_reader`):
/// `packages_under` the units `to` syncs and `t`'s (as `from` holds them), which `to` syncs
/// once it holds `t`'s record, `to` taking the record blobs under those first
/// (`records_reading`). `packages_to` without its copy of the world.
pub fn packages_reading(lp: &mut LocalPeer, from: usize, to: usize, t: Tid) -> Vec<Package> {
    let synced = records_reading(lp, from, to, t);
    lp.packages_under(from, &synced).unwrap()
}

/// Peer `to`, a reader of `t` given its grant alone, takes the record blobs `from` sends it under
/// the units it syncs and `t`'s (`LocalPeer::send_records`): those units.
pub fn records_reading(lp: &mut LocalPeer, from: usize, to: usize, t: Tid) -> osis_engine::local_peer::Synced {
    let mut synced = lp.synced(to).unwrap();
    synced.extend(lp.peers[from].engine.unit_head(&t).unwrap().map(|_| (osis_engine::sync::Unit::thing(t), osis_engine::sync::Holding::Read)));
    lp.send_records(from, to, &synced).unwrap();
    synced
}

/// Commit `id` as `from` sends `p`, a node apart (`packages_for_peer`).
pub fn package_for_peer(lp: &mut LocalPeer, from: usize, p: &mut osis_engine::local_peer::Peer, id: CommitId) -> Package {
    packages_for_peer(lp, from, p).into_iter().find(|x| x.id == id).unwrap_or_else(|| panic!("{from} sends no {id:?}"))
}

/// `r`, what a node under test made of hostile, partial or forged input: a refusal of the input
/// (bad input, parked) is `None`; a local error (an engine invariant broken, a store failing)
/// fails the test, as it would fail the node.
pub fn unless_refused(r: osis_engine::Result<osis_engine::Ingested>) -> Option<osis_engine::Ingested> {
    use osis_base::Classified;
    match r {
        Ok(x) => Some(x),
        Err(e) if e.class() == osis_base::ErrorClass::Local => panic!("receiving fails the node: {e}"),
        Err(_) => None,
    }
}


/// What `from` sends peer `to` once `to` syncs what a sync from `from` brings it to sync (its
/// sync set after `LocalPeer::sync`, on a copy of the world): what those units carry and every
/// certificate (`LocalPeer::packages_under`), for a test handing them over in its own order.
pub fn packages_to(lp: &mut LocalPeer, from: usize, to: usize) -> Vec<Package> {
    lp.packages_to(from, to).unwrap()
}

/// Delivers to peer `to` of `other` (a net apart) what `lp`'s peer `from` sends it in a sync
/// (`LocalPeer::packages_under` the units it syncs, served first: `LocalPeer::serve_apart`), but the packages
/// `skip` names: again while what it syncs grows (a grant or a rotation it takes moves its units).
pub fn give_carried(lp: &mut LocalPeer, from: usize, other: &mut LocalPeer, to: usize, skip: impl Fn(&Package) -> bool) {
    let mut seen = osis_engine::local_peer::Synced::new();
    loop {
        lp.serve_apart(from, &mut other.peers[to]).unwrap();
        let synced = other.synced(to).unwrap();
        if !osis_engine::local_peer::join(&mut seen, &synced) && !seen.is_empty() {
            return;
        }
        for p in lp.packages_under(from, &synced).unwrap().iter().filter(|p| !skip(p)) {
            other.deliver_any(to, p).unwrap();
        }
    }
}

pub fn is_role(e: &Engine, id: &CommitId) -> bool {
    e.header(id).is_some_and(|h| h.kind == Kind::Role)
}

/// Canonical bytes of every aspect state of `tids` (convergence check).
pub fn states(e: &mut Engine, tids: &[Tid]) -> Vec<(Tid, Ak, Option<Value>)> {
    let mut out = Vec::new();
    for (t, a) in e.all_aspects().unwrap() {
        if tids.contains(&t) {
            out.push((t, a.clone(), e.get(&t, &a).unwrap()));
        }
    }
    out.sort_by(|x, y| (x.0, x.1.as_str()).cmp(&(y.0, y.1.as_str())));
    out
}

// Forensic attack (spec/history.md §8 Dropping a body, spec/crypto.md Deleted stays deleted): peers
// whose backend records every row written.

pub fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Whether an attacker holding the device recovers `marker` (`Engine::forensic`: rows, blobs,
/// wraps, every row and blob ever written).
pub fn recoverable(p: &mut osis_engine::local_peer::Peer, marker: &[u8]) -> bool {
    plaintexts(p).iter().any(|x| contains(x, marker))
}

/// `recoverable` of each marker, from one attack (an attack costs seconds).
pub fn recovered<const N: usize>(p: &mut osis_engine::local_peer::Peer, markers: [&[u8]; N]) -> [bool; N] {
    let found = plaintexts(p);
    markers.map(|m| found.iter().any(|x| contains(x, m)))
}

/// Every plaintext an attacker recovers.
pub fn plaintexts(p: &mut osis_engine::local_peer::Peer) -> Vec<Vec<u8>> {
    p.engine.forensic(&p.backend, &p.blob_disk.0).unwrap().into_iter().map(|r| r.plain).collect()
}

/// Where the attack on peer `p`'s device recovers `marker` (empty: nowhere).
pub fn found_in(p: &mut osis_engine::local_peer::Peer, marker: &[u8]) -> Vec<osis_store::Source> {
    p.engine.forensic(&p.backend, &p.blob_disk.0).unwrap().into_iter().filter(|r| contains(&r.plain, marker)).map(|r| r.from).collect()
}

/// A content snapshot of `(t, a)` by peer `by` at `ts` carrying `f` (hand-built, unchecked).
pub fn forge_snapshot(lp: &mut LocalPeer, by: usize, t: Tid, a: &osis_base::Ak, ts: osis_base::Ts, f: osis_crdt::Fragment) -> Vec<u8> {
    forge_snapshot_with(lp, by, t, a, ts, f, Default::default())
}

pub fn forge_snapshot_with(lp: &mut LocalPeer, by: usize, t: Tid, a: &osis_base::Ak, ts: osis_base::Ts, f: osis_crdt::Fragment, frontiers: osis_crdt::Frontiers) -> Vec<u8> {
    forge_snapshot_absorbing(lp, by, t, a, ts, f, frontiers, Default::default())
}

/// `forge_snapshot_with` listing `absorbed` (commit ID -> author).
#[allow(clippy::too_many_arguments)]
pub fn forge_snapshot_absorbing(lp: &mut LocalPeer, by: usize, t: Tid, a: &osis_base::Ak, ts: osis_base::Ts, f: osis_crdt::Fragment, frontiers: osis_crdt::Frontiers, absorbed: std::collections::BTreeMap<osis_base::CommitId, Tid>) -> Vec<u8> {
    use osis_commit::{Form, Kind, writer_ctx};
    let author = lp.peers[by].engine.tid();
    let snap = osis_crdt::Snapshot { absorbed, facts: Default::default(), nonce: [7; 16], fragment: f, frontiers };
    let bytes = osis_crdt::encode_snapshot(&snap, &writer_ctx(Form::Commit, Kind::ContentSnapshot, ts, author, 0, 0), None).unwrap();
    forge_snapshot_bytes(lp, by, t, a, ts, bytes)
}

/// A content snapshot commit of `(t, a)` by peer `by` at `ts` over snapshot delta `bytes` as
/// given (hand-built, unchecked: bad input reaches the receiver's decoder).
pub fn forge_snapshot_bytes(lp: &mut LocalPeer, by: usize, t: Tid, a: &osis_base::Ak, ts: osis_base::Ts, bytes: Vec<u8>) -> Vec<u8> {
    let author = lp.peers[by].engine.tid();
    let mut aw = osis_commit::AspectWrite::new(t, a.clone(), 0, 0, bytes);
    aw.purge_by = osis_commit::retention::snapshot_purge_by(a.as_str());
    let mut cb = osis_commit::CommitBuilder::new(Kind::ContentSnapshot, ts, author, osis_commit::Path::default(), osis_commit::Form::Commit);
    cb.aspects.push(aw);
    seal(lp, by, cb, &[t]).encode()
}

/// One write of `v` on `(t, a)` (typed by the core view of `a`, else untyped) by `cb`'s author
/// under its form, kind and time, its counters from `lo`; purge-by left to the caller.
pub fn forged_write(cb: &osis_commit::CommitBuilder, t: Tid, a: &Ak, lo: u64, v: &Value) -> osis_commit::AspectWrite {
    use osis_crdt::{Delta, Writer, create, encode_delta};
    let mut w = Writer::new(cb.ts, cb.form.own_source(cb.author, CommitId([0; 32])), lo);
    let f = match osis_schema::core_schema().view(a.as_str()) {
        Some(view) => create(&mut w, &view, v).unwrap(),
        None => create(&mut w, &osis_crdt::AnyView, v).unwrap(),
    };
    let r = w.range();
    let cx = osis_commit::writer_ctx(cb.form, cb.kind, cb.ts, cb.author, r.lo, r.hi);
    let bytes = encode_delta(&Delta { nonce: [7; 16], fragment: f }, &cx, None).unwrap();
    let purge_by = osis_commit::retention::fixed_purge_by(a.as_str()).unwrap_or_default();
    osis_commit::AspectWrite { purge_by, ..osis_commit::AspectWrite::new(t, a.clone(), r.lo, r.hi, bytes) }
}

/// The secrets peer 0 holds for `things` (their records' dedup secrets and keys) to build with.
pub fn held_secrets(lp: &mut LocalPeer, things: &[Tid]) -> osis_engine::engine::HandSecrets {
    let e = &mut lp.peers[0].engine;
    let recs: Vec<_> = things.iter().map(|t| e.get_typed(t, &ct::CREATED).unwrap().unwrap()).collect();
    e.hand_secrets(&recs)
}

/// `cb` signed by `key` with `secrets`, past every writer rule (a hand-built commit).
pub fn seal_with(key: &osis_crypto::SigningSecret, cb: osis_commit::CommitBuilder, secrets: &osis_engine::engine::HandSecrets) -> Result<osis_commit::CommitBlob, osis_commit::Error> {
    Ok(cb.build(key, secrets, &mut osis_commit::MemoryBlobs::default(), &mut osis_crypto::SeededRng::from_u64(0))?.commit)
}

/// `cb` signed by peer `by`'s key with the secrets peer 0 holds for `things`.
pub fn seal(lp: &mut LocalPeer, by: usize, cb: osis_commit::CommitBuilder, things: &[Tid]) -> osis_commit::CommitBlob {
    let secrets = held_secrets(lp, things);
    seal_with(lp.peers[by].engine.identity().signing(), cb, &secrets).unwrap()
}

/// A session of `node` for hand-built commits (spec/crdt.md §2.1): one of its own, apart from
/// its engine's.
pub fn forged_session(node: Tid) -> osis_commit::Form {
    let _ = node;
    osis_commit::Form::Session([0x5e; 16])
}

/// The session form of peer `i`'s engine: what its own commits write under.
pub fn session_of(lp: &LocalPeer, i: usize) -> osis_commit::Form {
    lp.peers[i].engine.own_session_form()
}

/// Node `e` as a reader to box a secret to.
pub fn read_recipient(e: &mut Engine) -> osis_keys::Recipient {
    let me = e.tid();
    e.recipient_for(&me, Role::Read).unwrap()
}

/// The keep-at-least bound of part `(t, a)` of `c` (`Engine::part_keeps`).
pub fn part_keep(e: &mut Engine, c: &CommitId, t: &Tid, a: &Ak) -> u64 {
    let ai = e.header(c).unwrap().aspects.iter().position(|x| x.tid == *t && x.ak == *a).unwrap();
    e.part_keeps(c).unwrap()[ai]
}

/// The purge item naming commit `c`'s delta on `(tid, ak)` by its stamp, from its header `h`.
pub fn stamp_item(h: &osis_commit::Header, c: CommitId, tid: Tid, ak: osis_base::Ak) -> osis_commit::PurgeItem {
    osis_commit::PurgeItem::Commit { tid, ak, ts: h.ts, src: h.form.own_source(h.author, c) }
}

/// The blobs a held commit's deltas link (their pages and their values' trees, through the node
/// and page blobs `e` holds; spec/sync-judgement.md §1), durable or in memory; none when not held.
pub fn linked_blobs(e: &mut Engine, c: &CommitId) -> Vec<osis_base::BlobId> {
    held_bytes(e, c).and_then(|bytes| e.body_links(&bytes).ok()).map(|t| t.blobs.into_iter().collect()).unwrap_or_default()
}

/// Commit `c`'s bytes as `e` holds it, stored or in memory.
pub fn held_bytes(e: &mut Engine, c: &CommitId) -> Option<Vec<u8>> {
    match e.commit_bytes(c) {
        Ok(Some(b)) => Some(b),
        _ => e.memory_blob(c).ok().flatten().map(|b| b.encode()),
    }
}

/// A pass ends with no source in flight (spec/sync-set.md §3 Release: at once): what left the
/// node closure is released, then what the pass brought is judged.
pub fn upkeep(e: &mut Engine) {
    let left: std::collections::BTreeSet<Tid> = e.left_closure();
    e.released(&left).unwrap();
    e.settle_needs().unwrap();
    e.check_index();
}

/// What a node holding `ids` shows of them, as a user could see it: each held part's validity (or
/// its grant write applied in the walk), each touched thing's roster and each touched aspect's read.
pub fn observe(e: &mut osis_engine::Engine, ids: &std::collections::BTreeSet<CommitId>) -> Vec<(String, String)> {
    let hex = |c: &CommitId| osis_base::hex::encode(&c.0);
    let mut held: Vec<(osis_base::Ts, CommitId)> = ids.iter().filter_map(|c| e.header(c).map(|h| (h.ts, *c))).collect();
    held.sort();
    let mut out = Vec::new();
    let mut things = std::collections::BTreeSet::new();
    let mut aspects = std::collections::BTreeSet::new();
    for (_, c) in &held {
        let h = e.header(c).unwrap();
        for (ai, a) in h.aspects.iter().enumerate() {
            things.insert(a.tid);
            aspects.insert((a.tid, a.ak.clone()));
            // a grant write has no content verdict: it applies in the walk or not (spec/validity.md §1)
            let valid = match a.ak.as_str() {
                "roles.0" if e.grant_write_applied(&a.tid, c) => "applied",
                "roles.0" => "unapplied",
                _ if e.part_valid(c, ai).unwrap() => "valid",
                _ => "invalid",
            };
            out.push((format!("body {} {} {}", hex(c), a.tid, a.ak.as_str()), valid.to_string()));
        }
    }
    for t in &things {
        let roster: Vec<String> = e.roster(t).iter().map(|(h, ed)| {
            let mut s = format!("{h}:{}", role(ed.role));
            if let Some(u) = ed.until {
                s += &format!(":until={}", u.0);
            }
            if ed.may_grant {
                s += ":may-grant";
            }
            s
        }).collect();
        out.push((format!("thing {t}"), format!("roster={}", roster.join(","))));
    }
    for (t, a) in &aspects {
        let read = e.get(t, a).unwrap().map_or("absent".to_string(), |v| hash_hex(&osis_base::encode(&v)));
        out.push((format!("aspect {t} {}", a.as_str()), format!("read={read}")));
    }
    out
}

fn role(r: Role) -> &'static str {
    match r {
        Role::Sync => "sync",
        Role::Read => "read",
        Role::Write => "write",
        Role::Admin => "admin",
    }
}

fn hash_hex(b: &[u8]) -> String {
    osis_base::hex::encode(&osis_base::hash::hash(b))
}
