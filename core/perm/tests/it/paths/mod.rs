//! `Paths` against its oracle, core/test/roles-model `paths` under `Judging::Spec` (spec/validity.md §1, §2, §5). For
//! a node's view of a world (what it holds, its trust set) both read: which acts stand and which are undecided, the
//! role of every grant at every time, which content is valid, and what of both may hold or surely does on every side,
//! the copies valid snapshots show, each purge request's right, and the forks, open and settled.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod content;
mod counts;
mod hand;
mod hand_content;
mod hand_purge;
mod hand_vouch;
mod live;
mod made;
mod making;
mod shapes;

use crate::common::{seeded, sharded};
use osis_base::{Ak, CommitId, Actor, Role, KeyActorId, Tid, Ts, Time};
use osis_perm::paths::{Commit, Content, Delta, DeltaClass, GrantWrite, Key, Part, PartKind, Paths, Right, Side, Verdict};
use osis_perm::{Grant, Frontier, WriteId};
use roles_model::paths::loops;
use roles_model::paths::{self as m, Id, Kind, Rules, Thing, TinyKind, View, World};
use std::collections::{BTreeMap, BTreeSet};

/// The model's rules: the spec's.
pub fn rules() -> Rules {
    Rules::spec()
}

pub fn tid(t: Thing) -> Tid {
    let mut b = [0u8; 15];
    b[0] = t;
    Tid::from_bytes(b)
}

/// The key a record of `t` holds where it names no mint admin (hand inputs and model worlds alike).
pub fn own(t: Tid) -> KeyActorId {
    let mut b = [0xff; 32];
    b[..15].copy_from_slice(t.as_bytes());
    KeyActorId(b)
}

/// Model key `k` (`m::KEYS | t`): the key thing `t`'s record holds.
pub fn key(k: Thing) -> KeyActorId {
    own(tid(k & !m::KEYS))
}

/// A model actor: a thing, or a key.
pub fn actor(h: Thing) -> Actor {
    if m::is_key(h) { Actor::Key(key(h)) } else { Actor::Thing(tid(h)) }
}

/// Hand records: each of `mint` (thing, mint admin), and each of things 1 to 9 (`t`) naming no mint
/// admin there holding its own key (`own`): a hand world's top things.
pub fn hand_records(mint: impl IntoIterator<Item = (Tid, Tid)>) -> BTreeMap<Tid, Actor> {
    let mut r: BTreeMap<Tid, Actor> = mint.into_iter().map(|(t, a)| (t, Actor::Thing(a))).collect();
    for n in 1..=9 {
        r.entry(t(n)).or_insert(Actor::Key(own(t(n))));
    }
    r
}

/// Thing `n` of a hand-built input (one the walk reads directly, not a model world's).
pub fn t(n: u32) -> Tid {
    let mut b = [0u8; 15];
    b[..4].copy_from_slice(&n.to_be_bytes());
    Tid::from_bytes(b)
}

pub fn cid(n: u64) -> CommitId {
    let mut b = [0u8; 32];
    b[..8].copy_from_slice(&n.to_be_bytes());
    CommitId(b)
}

/// The commit ID of model commit `i` of `w`.
pub fn model_cid(w: &World, i: Id) -> CommitId {
    cid(w.cid(i) as u64)
}

/// A list naming `l`.
pub fn ids(l: &[u64]) -> Frontier {
    Frontier::new(l.iter().map(|&c| cid(c)))
}

/// A part on `on` along `path`.
pub fn part(on: u32, path: &[u32], kind: PartKind) -> Part {
    Part { on: t(on), path: path.iter().map(|&x| t(x)).collect(), direct: 0, kind }
}

/// A write of `actor`'s grant, with a list or none.
pub fn grant(on: u32, path: &[u32], actor: impl Into<Actor>, value: Option<Grant>, list: Option<&[u64]>) -> Part {
    part(on, path, PartKind::Grant(GrantWrite { actor: actor.into(), value, frontier: list.map(ids) }))
}

/// A delta of `aspect`, its purge author the author.
pub fn delta_on(on: u32, path: &[u32], aspect: &str, needs: Role, class: DeltaClass) -> Part {
    part(on, path, PartKind::Delta(Delta { aspect: Ak::new(aspect).unwrap(), needs, purge_author: 0, class }))
}

/// After the makings (made.rs), at 0 too.
pub fn ms(n: u64) -> Ts {
    Ts::make(Time(n), 1).unwrap()
}

/// A commit signed as `author` by its own key (`own`).
pub fn commit(id: u64, ts: Ts, author: u32, parts: Vec<Part>) -> Commit {
    Commit { id: cid(id), ts, author: t(author), key: own(t(author)), parts }
}

fn role(r: roles_model::Role) -> Option<Role> {
    match r {
        roles_model::Role::None => None,
        roles_model::Role::Read => Some(Role::Read),
        roles_model::Role::Write => Some(Role::Write),
        roles_model::Role::Admin => Some(Role::Admin),
    }
}

/// A delta of the model's content-class kinds: content and purge requests on `doc.0` (a
/// destruction on `created.0`), covers its snapshots, vouches on `vouches.0`.
fn delta(w: &World, i: Id) -> Delta {
    let k = &w.commits[i];
    let ids = |s: &m::Set| Frontier::new(s.iter().map(|&j| model_cid(w, j)));
    let (aspect, class) = match &k.kind {
        Kind::Content => ("doc.0", DeltaClass::Plain),
        Kind::Purge { names } => {
            let destroy = *names == m::Names::Destroy;
            (if destroy { "created.0" } else { "doc.0" }, DeltaClass::Purge { destroy })
        }
        Kind::Cover { carries } => ("doc.0", DeltaClass::Snapshot { carries: ids(carries), own: k.own }),
        Kind::Vouch { removal, list } => ("vouches.0", DeltaClass::Vouch { of: model_cid(w, *removal), list: ids(list) }),
        _ => unreachable!("content-class kinds only"),
    };
    Delta { aspect: Ak::new(aspect).unwrap(), needs: Role::Write, purge_author: w.chain(i).iter().position(|&t| t == w.purge_author(i)).unwrap() as u32, class }
}

/// A world as one node's input: its held parts, commits grouped by the model's commit ID, each
/// part's frontier cut to the leaves the node sees; and the model part each `WriteId` is.
pub struct Input {
    pub records: BTreeMap<Tid, Actor>,
    pub commits: Vec<Commit>,
    pub trust: BTreeSet<WriteId>,
    pub ids: BTreeMap<Id, WriteId>,
}

pub fn input(w: &World, v: &View) -> Input {
    // each mint admin's record, and the record of each thing naming none whose key the world
    // uses (signs by, or writes): it holds its own key (`m::own_key`)
    let mut records: BTreeMap<Tid, Actor> = w.records.iter().map(|&(a, t)| (tid(t), Actor::Thing(tid(a)))).collect();
    for e in (0..w.commits.len()).flat_map(|i| w.rests(i).iter().copied().chain(w.sets(i))) {
        if m::is_key(e.0) && w.is_record(e) {
            records.insert(tid(e.1), Actor::Key(key(e.0)));
        }
    }
    for (h, _) in (0..w.commits.len()).flat_map(|i| w.rests(i).iter().copied().chain(w.sets(i))).chain(w.records.iter().copied()).filter(|e| !m::is_key(e.0)) {
        if let std::collections::btree_map::Entry::Vacant(e) = records.entry(tid(h)) {
            e.insert(Actor::Key(own(tid(h))));
        }
    }
    let mut by: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    for &i in &v.held {
        by.entry(w.cid(i)).or_default().push(i);
    }
    let mut ids = BTreeMap::new();
    let mut commits = vec![];
    for (c, parts) in by {
        let first = &w.commits[parts[0]];
        let mut out = vec![];
        for (n, &i) in parts.iter().enumerate() {
            ids.insert(i, WriteId(cid(c as u64), n as u32));
            let k = &w.commits[i];
            let kind = match &k.kind {
                Kind::Grant { holder: actor, role: r, frontier, may_grant } => {
                    let value = role(*r).map(|v| Grant { role: v, may_grant: *may_grant, floor: None });
                    let frontier = (!w.unlisted.contains(&i)).then(|| Frontier::new(frontier.iter().map(|&j| model_cid(w, j))));
                    PartKind::Grant(GrantWrite { actor: self::actor(*actor), value, frontier })
                }
                Kind::Close => PartKind::Close,
                Kind::Make => PartKind::Delta(made::makes()),
                _ => PartKind::Delta(delta(w, i)),
            };
            let direct = k.direct.iter().fold(0, |m, &j| m | 1 << j);
            out.push(Part { on: tid(k.on), path: k.path.iter().map(|&t| tid(t)).collect(), direct, kind });
        }
        commits.push(Commit { id: cid(c as u64), ts: ms(first.ts as u64), author: tid(first.author), key: key(first.key), parts: out });
    }
    // a thing the world says nothing of the making of was made before it all (`World::made`)
    let said: BTreeSet<Tid> = (0..w.commits.len()).filter_map(|i| w.makes(i)).map(tid).collect();
    commits.extend(made::makings(&records).into_iter().filter(|c| !said.contains(&c.parts[0].on)));
    let trust = v.trust.iter().filter_map(|i| ids.get(i).copied()).collect();
    Input { records, commits, trust, ids }
}

/// The `expires` of `w`'s records.
pub fn expires(w: &World) -> Vec<(Tid, Option<Time>)> {
    w.expires.iter().map(|(&t, &x)| (tid(t), Some(Time(x as u64)))).collect()
}

/// Where `Paths` and the model read `v` of `w` otherwise, the first difference.
pub fn diff(w: &World, v: &View) -> Option<String> {
    let w = &as_known(w, v);
    let inp = input(w, v);
    let mut p = Paths::evaluate(&inp.records, inp.trust.clone(), &inp.commits);
    p.sync(&osis_perm::paths::Moves { expires: &expires(w), ..Default::default() }, &BTreeMap::new());
    compare(w, v, &inp, &p)
}

/// `w` as node view `v` can know it (issues/list-naming-a-snapshot-not-held.md, (a)): a
/// cover the view does not hold carries nothing, since what a snapshot carries is known only from
/// the snapshot, while roles-model's `World::names` reads every cover's carries world-wide. Nothing
/// else the model judges reads a commit the view does not hold.
pub fn as_known(w: &World, v: &View) -> World {
    let mut w = w.clone();
    for (i, k) in w.commits.iter_mut().enumerate() {
        if let Kind::Cover { carries } = &mut k.kind
            && !v.held.contains(&i)
        {
            carries.clear();
        }
    }
    w
}

pub fn compare(w: &World, v: &View, inp: &Input, p: &Paths) -> Option<String> {
    let rules = &rules();
    let rd = m::judge(w, rules, v);
    let words = loops::verdicts(w, rules, v);
    let (sure, may) = loops::content_of(w, rules, v);
    let untrusting = View { trust: m::Set::new(), ..v.clone() };
    let (low, high) = loops::content_of(w, rules, &untrusting);
    let acts = p.verdicts(false);
    for (&i, id) in &inp.ids {
        if matches!(w.commits[i].kind, Kind::Make) {
            continue;
        }
        if !w.grant_class(i) {
            let (a, b) = (rd.valid.contains(&i), p.content(id));
            if a != (b == Some(Content::Valid)) {
                return Some(format!("delta {i}: model valid {a}, here {b:?}"));
            }
            if matches!(w.commits[i].kind, Kind::Content | Kind::Vouch { .. }) {
                let c = inp.commits.iter().find(|c| c.id == id.0).unwrap();
                for (side, on) in [(Side::May, &high), (Side::Surely, &low)] {
                    let b = p.judge_as(c, id.1, side);
                    if on.contains(&i) != (b == Some(Content::Valid)) {
                        return Some(format!("delta {i} read as {side:?}: model {}, here {b:?}", on.contains(&i)));
                    }
                }
                assert!(sure.is_subset(&may));
            }
            continue;
        }
        // a self-removal and a write that leaves nothing give nothing, and the latter takes only with a list (the model
        // keeps an idle act for each)
        let bare = match w.commits[i].kind {
            Kind::Grant { role, .. } => w.leave(i) || role == roles_model::Role::None,
            _ => false,
        };
        if bare && w.unlisted.contains(&i) && !w.leave(i) {
            continue;
        }
        let word = words.get(&i).copied().unwrap_or_default();
        let (a, b) = (rd.applied.contains(&i) && (!bare || word[1].0), p.applies(id).unwrap());
        if a != b {
            return Some(format!("part {i}: model applies {a}, here {b}"));
        }
        // (a giving that only gives has an idle act more in either: what an act needing admin in its place would do)
        let a = word[0].1 && !bare || word[1].1 && loops::takes(w, i);
        let here = acts.get(id).is_some_and(|x| x.contains(&Some(Verdict::Open)));
        if a != here {
            let mine: Vec<_> = inp.ids.iter().filter_map(|(i, id)| Some((i, acts.get(id)?))).collect();
            return Some(format!("part {i}: model undecided {a}, here {here}\nmodel {words:?}\nhere {mine:?}\nloops {:?} {:?}", loops::open_loops(w, rules, v), loops::settled_loops(w, rules, v)));
        }
        if b && !p.could(id) {
            return Some(format!("part {i} applies, and it could not have applied"));
        }
    }
    let copied: BTreeSet<CommitId> = rd.copied.iter().map(|&i| model_cid(w, i)).collect();
    if copied != p.copies() {
        return Some(format!("copies: model {copied:?}, here {:?}", p.copies()));
    }
    // what a lowering made now along the path of one held would leave out of its list (spec/validity.md §1.8)
    let lowers: Vec<Id> = v.held.iter().copied().filter(|&r| w.lowers(r).is_some() && w.well(r)).collect();
    if let Some(&r) = lowers.get(v.held.len() % lowers.len().max(1)) {
        let hops = w.rests(r);
        let all: m::Set = v.held.iter().filter(|&&i| w.grant_class(i)).map(|&i| w.cid(i)).collect();
        let model: BTreeSet<CommitId> = loops::left_out(w, rules, v, hops, &all).into_iter().map(|i| model_cid(w, i)).collect();
        let here = p.unlisted(&all.iter().map(|&i| model_cid(w, i)).collect(), &hops.iter().map(|e| (actor(e.0), tid(e.1))).collect::<Vec<_>>());
        if model != here {
            return Some(format!("left out along {hops:?}: model {model:?}, here {here:?}"));
        }
    }
    // each request's right (spec/history.md §2 Holding a role); which deltas it names is the engine's
    for (&i, id) in &inp.ids {
        if let Some(r) = rd.rights.get(&i) {
            let (a, b) = (Right { admin: r.admin, write: r.write }, p.right(id));
            if Some(a) != b {
                return Some(format!("request {i}: model right {a:?}, here {b:?}"));
            }
        }
    }
    // what each grant gives over time, and in the end
    let grants: BTreeSet<m::Grant> = v.held.iter().filter_map(|&i| w.sets(i)).chain(v.held.iter().flat_map(|&i| w.rests(i).iter().copied())).chain(w.records.iter().copied()).collect();
    let times: BTreeSet<u32> = v.held.iter().flat_map(|i| [w.commits[*i].ts, w.commits[*i].ts + 1]).collect();
    let of: Vec<(m::Grant, m::Key)> = grants.iter().flat_map(|&e| times.iter().map(move |&t| (e, (t, 0, 0)))).collect();
    for ((e, k), model) in of.iter().zip(loops::roles_at(w, rules, v, &of)) {
        let (h, t, at) = (actor(e.0), tid(e.1), Key::start(ms(k.0 as u64)));
        let here = p.role_before(&h, &t, &at, Side::Own);
        if role(model) != here {
            return Some(format!("role of {e:?} at {}: model {model:?}, here {here:?}", k.0));
        }
        let values = p.values(&h, &t, Some(&at), Side::Own);
        if here.is_some() && values.first().map(|g| g.role) != here {
            return Some(format!("values of {e:?} at {}: {values:?}, not {here:?}", k.0));
        }
    }
    for (&(a, b), &r) in rd.roles.iter().chain(&rd.keys) {
        let here = p.last_role(&actor(a), &tid(b));
        if role(r) != here.0 {
            return Some(format!("in the end ({a}, {b}): model {r:?}, here {here:?}"));
        }
    }
    // and what it may give, or surely does, on every side
    let undecided = p.verdicts(true).values().flatten().any(|v| *v == Some(Verdict::Open));
    let parts = undecided.then(|| loops::sides_of(w, rules, &v.held));
    for &(e, k) in of.iter().filter(|_| undecided).step_by(7) {
        let (h, t, at) = (actor(e.0), tid(e.1), Key::start(ms(k.0 as u64)));
        for r in [roles_model::Role::Read, roles_model::Role::Write, roles_model::Role::Admin] {
            let model = loops::some_side(w, parts.as_ref().unwrap(), &[e], k, r);
            let sides = [Side::Surely, Side::May];
            let here = sides.map(|s| p.role_before(&h, &t, &at, s) >= role(r));
            if here != [model.0, model.1] {
                return Some(format!("{e:?} at {} giving {r:?} on every side and on some: model {model:?}, here {here:?}", k.0));
            }
            let values = sides.map(|s| p.values(&h, &t, Some(&at), s).iter().any(|g| Some(g.role) >= role(r)));
            if (here[0] && !values[0]) || (here[1] && !values[1]) || (h.thing().is_none() && values != here) {
                return Some(format!("values of {e:?} at {} giving {r:?}: {values:?}, not {here:?}", k.0));
            }
        }
    }
    let fork = |ls: Vec<Vec<Id>>| -> BTreeSet<BTreeSet<WriteId>> { ls.into_iter().map(|l| l.iter().map(|i| inp.ids[i]).collect()).collect() };
    let (open, settled) = (fork(loops::open_loops(w, rules, v)), fork(loops::settled_loops(w, rules, v)));
    let f = p.forks();
    if open != f.open.iter().cloned().collect() || settled != f.settled.iter().cloned().collect() {
        return Some(format!("forks: model {open:?} and {settled:?}, here {f:?}"));
    }
    None
}

/// The reading of `v` of `w`, with the input it read.
pub fn walk(w: &World, v: &View) -> (Input, Paths) {
    let inp = input(w, v);
    let p = Paths::evaluate(&inp.records, inp.trust.clone(), &inp.commits);
    (inp, p)
}

/// The verdict on model delta `i` in `v` of `w`.
pub fn verdict(w: &World, v: &View, i: Id) -> Option<Content> {
    let (inp, p) = walk(w, v);
    p.content(inp.ids.get(&i)?)
}

/// `diff`, panicking with the world's trace.
#[track_caller]
pub fn agree(w: &World, v: &View) {
    if let Some(d) = diff(w, v) {
        panic!("{d}\nheld {:?} trust {:?}\n{}", v.held, v.trust, m::tiny_trace(w));
    }
}

/// Every commit held, trusting `trust`.
pub fn all(w: &World, trust: &[Id]) -> View {
    View::all(w).trusting(trust)
}

/// `agree` with every commit held, trusting `trust`.
#[track_caller]
pub fn agree_all(w: &World, trust: &[Id]) {
    agree(w, &all(w, trust));
}

/// Every order of `w`'s commits coming reads as from scratch.
#[track_caller]
pub fn every_order(w: &World) {
    let inp = input(w, &all(w, &[]));
    let scratch = shapes::reading(&Paths::evaluate(&inp.records, BTreeSet::new(), &inp.commits));
    let add = |p: &mut Paths, _: &[usize], k: usize| { p.add(std::slice::from_ref(&inp.commits[k])); };
    crate::common::every_order(inp.commits.len().min(6), Paths::new(&inp.records, BTreeSet::new()), &mut { add }, &mut |p, order| {
        p.add(&inp.commits);
        assert!(shapes::reading(p) == scratch, "{order:?}");
    });
}

/// A named world, and the trust sets it is read under, every commit held.
pub type Row = (&'static str, fn() -> (World, Vec<Vec<Id>>));

/// Each row's world read alike by the walk and the model under each of its trust sets
/// (`agree_all`); every failing row named.
pub fn rows(rows: &[Row]) {
    let mut fails = Vec::new();
    for (name, world) in rows {
        let (w, trusts) = world();
        for t in &trusts {
            if let Some(d) = diff(&w, &all(&w, t)) {
                fails.push(format!("{name}, trusting {t:?}: {d}\n{}", m::tiny_trace(&w)));
            }
        }
    }
    assert!(fails.is_empty(), "{}", fails.join("\n\n"));
}

/// The model's A with H (mint), X and B paired by H at 1.
pub fn paired() -> (World, Id, Id) {
    let mut w = m::account();
    let gx = w.grant(m::H, 1, &[], m::A, m::X, roles_model::Role::Admin, &[]);
    let gb = w.grant(m::H, 1, &[], m::A, m::B, roles_model::Role::Admin, &[]);
    (w, gx, gb)
}

/// The model's may-grant world: A2 (K's) shares T1 at write and GU (A2's guests) holds read with
/// the flag, by H through A; K gives X write on A2.
pub fn may_grant_world() -> World {
    let mut w = m::account();
    w.push(m::H, 1, &[m::A], m::T1, Kind::set(m::A2, roles_model::Role::Write));
    w.push(m::H, 1, &[m::A], m::T1, Kind::set(m::GU, roles_model::Role::Read).may_grant());
    w.grant_flagged(m::K, 1, &[], m::A2, m::X, roles_model::Role::Write, &[]);
    w
}

/// The worlds a property reads, each at a node's view, by number.
type Worlds = dyn Fn(u64) -> Vec<(World, View)> + Sync;

/// `n` worlds from `seed` read as the model reads them: what differs, at most three a shard.
fn sample(n: u64, seed: u64, worlds: &Worlds) {
    let shard = |n: u64, seed: u64| {
        let from = seeded(seed) % (1 << 40);
        let each = (from..from + n).flat_map(|i| worlds(i).into_iter().map(move |x| (i, x)));
        let differ = each.filter_map(|(i, (w, v))| diff(&w, &v).map(|d| format!("world {i}: {d}\nheld {:?} trust {:?}\n{}", v.held, v.trust, m::tiny_trace(&w))));
        differ.take(3).collect::<Vec<_>>()
    };
    let fails = sharded(n, seed, shard).concat();
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

// spec/validity.md §1: small worlds of admins, of may-grant grants, of keys and of a detached thing written by marked direct
// hops, of honest parties and of a hostile one, under any trust set.
#[test]
#[ignore = "property"]
fn paths_tiny_agree_large() {
    const KINDS: [TinyKind; 4] = [TinyKind::Plain, TinyKind::Flags, TinyKind::Detached, TinyKind::Keys];
    sample(20_000, 0x5eed_0a1a, &|i| KINDS.iter().flat_map(|&k| [false, true].map(|honest| m::tiny_world(i, k, honest))).collect());
}

// spec/validity.md §2: small worlds of content, vouches, covers and purges (content.rs).
#[test]
#[ignore = "property"]
fn paths_content_agree_large() {
    sample(200_000, 0x5eed_0a1c, &|i| vec![content::world(i)]);
}

// spec/permissions.md §1.5 Close: un-makings, destructions and expiries of things that hold roles.
#[test]
#[ignore = "property"]
fn paths_close_agree_large() {
    sample(30_000, 0xc105_e0a1, &|i| {
        let w = m::close_world(i).w;
        let v = View::all(&w);
        vec![(w, v)]
    });
}

// spec/history.md §2: requests by honest parties and by a hostile one, destructions, copies read by a node holding only what
// was made after them, and own covers whose writer is removed later, each at every node's view.
#[test]
#[ignore = "property"]
fn paths_purge_agree_large() {
    sample(100_000, 0x5eed_0a1e, &|i| {
        let pw = m::purge_world(i, &rules());
        pw.nodes().into_iter().map(|n| (pw.w.clone(), pw.view_at(n, None))).collect()
    });
}
