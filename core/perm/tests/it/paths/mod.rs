//! `Paths` against its oracle, core/test/roles-model `paths` under `Judging::Spec` (spec/validity.md §1, §2, §5). For
//! a node's view of a world (what it holds, its trust set) both read: which acts stand and which are undecided, the
//! role of every grant at every time, which content is valid, and what of both may hold or surely does on every side,
//! the copies valid snapshots show, each purge request's right, and the forks, open and settled.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod close;
mod content;
mod counts;
mod hand;
mod hand_content;
mod hand_purge;
mod live;
mod made;
mod making;
mod purge;
mod shapes;

use crate::common::{seeded, sharded};
use osis_base::{Ak, CommitId, Actor, Role, KeyActorId, Tid, Ts, Time};
use osis_perm::paths::{Commit, Content, Delta, DeltaClass, GrantWrite, Key, Part, PartKind, Paths, Right, Side, Verdict};
use osis_perm::{Grant, Frontier, WriteId};
use roles_model::paths::loops::{self, Judging};
use roles_model::paths::{self as m, Honesty, Id, Kind, Rules, Thing, TinyMode, View, World};
use std::collections::{BTreeMap, BTreeSet};

/// The model's rules: the spec's.
pub fn rules() -> Rules {
    Rules { judging: Judging::Spec, ..Rules::purging() }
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
/// destruction on `created.0`), covers its snapshots, addenda on `addenda.0`.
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
        Kind::Addendum { removal, list } => ("addenda.0", DeltaClass::Addendum { entries: BTreeMap::from([(model_cid(w, *removal), ids(list))]) }),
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
                Kind::Grant { holder: actor, role: r, until, frontier, may_grant, finalize } => {
                    let value = role(*r).map(|v| Grant { role: v, until: until.map(|u| Time(u as u64)), may_grant: *may_grant, retain: false, floor: None });
                    let frontier = (!finalize && !w.unlisted.contains(&i)).then(|| Frontier::new(frontier.iter().map(|&j| model_cid(w, j))));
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

/// Where `Paths` and the model read `v` of `w` otherwise, the first difference.
pub fn diff(w: &World, v: &View) -> Option<String> {
    let w = &as_known(w, v);
    let inp = input(w, v);
    let mut p = Paths::evaluate(&inp.records, inp.trust.clone(), &inp.commits);
    let ends: Vec<_> = w.expires.iter().map(|(&t, &x)| (tid(t), Some(Time(x as u64)))).collect();
    p.sync(&osis_perm::paths::Moves { expires: &ends, ..Default::default() }, &BTreeMap::new());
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
            if matches!(w.commits[i].kind, Kind::Content | Kind::Addendum { .. }) {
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
        let (finalize, bare) = match w.commits[i].kind {
            Kind::Grant { role, until, finalize, .. } => (finalize, !finalize && (w.leave(i) || m::alive((role, until), w.commits[i].ts) == roles_model::Role::None)),
            _ => (false, false),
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
        let a = word[0].1 && !bare || word[1].1 && !w.unlisted.contains(&i);
        let here = acts.get(id).is_some_and(|x| x.contains(&Some(Verdict::Open)));
        if !finalize && a != here {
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
        let (hops, at) = (w.rests(r), w.commits.iter().map(|c| c.ts).max().unwrap() + 1);
        let all: m::Set = v.held.iter().filter(|&&i| w.grant_class(i)).map(|&i| w.cid(i)).collect();
        let model: BTreeSet<CommitId> = loops::left_out(w, rules, v, hops, at, &all).into_iter().map(|i| model_cid(w, i)).collect();
        let here = p.unlisted(&all.iter().map(|&i| model_cid(w, i)).collect(), &hops.iter().map(|e| (actor(e.0), tid(e.1))).collect::<Vec<_>>(), ms(at as u64));
        if model != here {
            return Some(format!("left out along {hops:?} at {at}: model {model:?}, here {here:?}"));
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
    let ends = |i: &Id| if let Kind::Grant { until, .. } = w.commits[*i].kind { until } else { None };
    let times: BTreeSet<u32> = v.held.iter().flat_map(|i| [Some(w.commits[*i].ts), ends(i)]).flatten().flat_map(|t| [t, t + 1]).collect();
    let of: Vec<(m::Grant, m::Key)> = grants.iter().flat_map(|&e| times.iter().map(move |&t| (e, (t, 0, 0)))).collect();
    for ((e, k), model) in of.iter().zip(loops::roles_at(w, rules, v, &of)) {
        let (h, t, at) = (actor(e.0), tid(e.1), Key::start(ms(k.0 as u64)));
        let here = p.role_before(&h, &t, &at, Side::Own);
        if role(model) != here {
            return Some(format!("role of {e:?} at {}: model {model:?}, here {here:?}", k.0));
        }
        let values = p.values(&h, &t, Some(&at), Side::Own);
        let alive = values.iter().filter(|g| g.alive_at(Some(at.ts))).map(|g| g.role).max();
        if here.is_some() && alive != here {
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
            let values = sides.map(|s| p.values(&h, &t, Some(&at), s).iter().any(|g| g.alive_at(Some(at.ts)) && Some(g.role) >= role(r)));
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

/// A world named for the roles-model test it mirrors (or the walk's own, said so), and the trust
/// sets that test reads it under, every commit held.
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

const MODES: [TinyMode; 12] = [
    TinyMode { flags: false, detached: false, keys: false, honest: Honesty::None },
    TinyMode { flags: true, detached: false, keys: false, honest: Honesty::None },
    TinyMode { flags: false, detached: true, keys: false, honest: Honesty::None },
    TinyMode { flags: false, detached: false, keys: false, honest: Honesty::Lists },
    TinyMode { flags: true, detached: false, keys: false, honest: Honesty::Lists },
    TinyMode { flags: false, detached: true, keys: false, honest: Honesty::Lists },
    TinyMode { flags: false, detached: false, keys: false, honest: Honesty::Writers },
    TinyMode { flags: true, detached: false, keys: false, honest: Honesty::Writers },
    TinyMode { flags: false, detached: true, keys: false, honest: Honesty::Writers },
    TinyMode { flags: false, detached: false, keys: true, honest: Honesty::None },
    TinyMode { flags: false, detached: false, keys: true, honest: Honesty::Lists },
    TinyMode { flags: false, detached: false, keys: true, honest: Honesty::Writers },
];

/// Tiny worlds `start..start + n` of every kind; the failures, at most three.
fn tiny_run(start: u64, n: u64) -> Vec<String> {
    let rules = rules();
    let mut fails = vec![];
    for mode in MODES {
        for i in start..start + n {
            let t = m::tiny_world(i, mode, &rules);
            if let Some(d) = diff(&t.w, &t.v) {
                fails.push(format!("tiny {mode:?} world {i}: {d}\ntrust {:?}\n{}", t.v.trust, m::tiny_trace(&t.w)));
                if fails.len() >= 3 {
                    return fails;
                }
            }
        }
    }
    fails
}

/// Story worlds `start..start + n`, at every node's view (honest nodes and those trusting
/// nothing); the failures, at most three.
fn story_run(start: u64, n: u64) -> Vec<String> {
    let mut fails = vec![];
    for i in start..start + n {
        let s = m::random_world(i, &Rules::fixed());
        for node in s.honest().into_iter().chain(s.untrusting()) {
            if !s.sync.contains_key(&node) {
                continue;
            }
            let v = s.view(node, &Rules::fixed());
            if let Some(d) = diff(&s.w, &v) {
                fails.push(format!("story world {i} node {node}: {d}"));
                if fails.len() >= 3 {
                    return fails;
                }
            }
        }
    }
    fails
}

// spec/validity.md §1: small worlds of admins, of may-grant grants and of a detached thing written by marked
// direct hops read as the model reads them, at every honesty.
#[test]
#[ignore = "property"]
fn paths_tiny_agree_plain() {
    let f = tiny_run(0, 150);
    assert!(f.is_empty(), "{}", f.join("\n"));
}

// spec/validity.md §1: the removed-node story's worlds read at every node as the model reads them.
#[test]
#[ignore = "property"]
fn paths_story_agree_plain() {
    let f = story_run(0, 36);
    assert!(f.is_empty(), "{}", f.join("\n"));
}

// spec/validity.md §1: as above, a sample of tiny worlds (a property).
#[test]
#[ignore = "property"]
fn paths_tiny_agree_large() {
    let f: Vec<String> = sharded(160_000, 0x5eed_0a1a, |n, seed| tiny_run(seeded(seed) % (1 << 40), n.div_ceil(MODES.len() as u64))).concat();
    assert!(f.is_empty(), "{}", f.join("\n"));
}

// spec/validity.md §1: as above, a sample of story worlds at every node (a property).
#[test]
#[ignore = "property"]
fn paths_story_agree_large() {
    let f: Vec<String> = sharded(8_000, 0x5eed_0a1b, |n, seed| story_run(seeded(seed) % (1 << 40), n)).concat();
    assert!(f.is_empty(), "{}", f.join("\n"));
}
