//! The public: an actor whose keys everybody has. What strangers do as it to a thing where it has a role, and what an admin undoes, in
//! random small worlds of one thing (spec/permissions.md §1.1). `RUNS`: how many of each.
use roles_model::model::*;
use roles_model::{Rng, Role::{self, Admin, Read, Sync, Write}};
use std::collections::{BTreeMap, BTreeSet};

const T: Tid = 50;
/// The people: 1 minted T, but where the public did. Then an actor of a stranger's own.
const PEOPLE: std::ops::RangeInclusive<Tid> = 1..=3;
const STRANGER: Tid = 4;
/// Who first hears of T at the end.
const FRESH: Tid = 9;

fn pick(r: &mut Rng, n: usize) -> usize {
    ((r.next().wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) % n.max(1) as u64) as usize
}

struct Sim {
    w: World,
    v: BTreeMap<Tid, View>,
    now: u64,
    log: Vec<String>,
}

impl Sim {
    fn new(minted: Tid, leaves: bool) -> Sim {
        let actors = (PUBLIC..=STRANGER + 1).map(|a| (a, Keys(Some(a * 10 + 1), a * 10 + 1, a * 10 + 1))).collect();
        let w = World { actors, things: [(T, minted)].into(), off: Off { public: leaves, ..Off::default() }, ..World::default() };
        Sim { w, v: PEOPLE.chain([FRESH]).map(|a| (a, View::default())).collect(), now: 10, log: vec![format!("minted with {minted}")] }
    }
    fn hear(&mut self, a: Tid, ids: &[Id]) {
        self.now += 1;
        let v = self.v.get_mut(&a).unwrap();
        for &i in ids { v.held.entry(i).or_insert(self.now); }
        v.trust = Model::new(&self.w, v).stood();
        self.log.push(format!("  at {} node {a} has {ids:?}", self.now));
    }
    fn all_hear(&mut self) {
        let all: Vec<Id> = (0..self.w.commits.len()).collect();
        for a in PEOPLE { self.hear(a, &all) }
    }
    fn add(&mut self, author: Tid, ts: u64, parts: Vec<Piece>, names: Set, against: Set) -> Id {
        self.log.push(format!("  {}: {author} at {ts}: {parts:?} names {names:?} against {against:?}", self.w.commits.len()));
        self.w.commits.push(Commit { author, keys: [author * 10 + 1].into(), ts, kind: Kind::On { on: T, parts, names, against } });
        self.w.commits.len() - 1
    }
    /// An honest act at `a`'s node, by `author`.
    fn act(&mut self, a: Tid, author: Tid, part: Piece) -> Id {
        self.now += 1;
        let i = self.add(author, self.now, vec![part], Set::new(), Set::new());
        self.hear(a, &[i]);
        i
    }
    fn role(&self, at: Tid, a: Tid) -> Role {
        let m = Model::new(&self.w, &self.v[&at]);
        let vs = m.verdicts(false);
        let mut l: Vec<_> = vs.keys().filter_map(|&x| if let Piece::Grant { actor, role, .. } = self.w.parts(x.0)[x.1] { (actor == a).then_some(((self.w.commits[x.0].ts, self.w.commits[x.0].author, x.0), x, role)) } else { None }).collect();
        l.sort();
        let mut r = if self.w.things[&T] == a { Admin } else { Role::None };
        for (_, x, role) in l {
            let up = |k: usize| vs[&x][k].is_some_and(|b| b.0);
            if up(0) && self.w.gives(x) { r = r.max(role) }
            if up(1) && self.w.takes(x) { r = r.min(role) }
        }
        r
    }
    fn revoke(&mut self, a: Tid, h: Tid, role: Role) -> Id {
        let v = &self.v[&a];
        let mut list: Set = v.held.keys().copied().filter(|&c| self.w.commits[c].author == h).collect();
        for c in list.clone() {
            for p in self.w.parts(c) { if let Piece::Grant { list: Some(l), .. } = p { list.extend(l.iter().filter(|c| v.held.contains_key(c))) } }
        }
        // (what fell stays out: spec/validity.md §1.8)
        let vs = Model::new(&self.w, v).verdicts(false);
        list.retain(|&c| !vs.keys().any(|x| x.0 == c) || vs.iter().any(|(x, a)| x.0 == c && a.iter().flatten().any(|a| a.0)));
        self.act(a, a, Piece::Grant { actor: h, role, flag: false, list: Some(list) })
    }
    /// The content of `ok` that counts at `at`.
    fn counts(&self, at: Tid, ok: &dyn Fn(Id) -> bool) -> Set {
        let m = Model::new(&self.w, &self.v[&at]);
        m.contents().into_iter().filter(|(x, a)| ok(x.0) && matches!(self.w.parts(x.0)[x.1], Piece::Content { .. }) && a.0.contains(&Write)).map(|x| x.0.0).collect()
    }
    fn forked(&self, at: Tid) -> bool {
        !Model::new(&self.w, &self.v[&at]).forks().is_empty()
    }
    /// Anything a stranger signs as the public or, now and then, as its own actor, at any date.
    fn stranger(&mut self, r: &mut Rng) -> Id {
        self.now += 1;
        let ts = 2 + pick(r, self.now as usize) as u64;
        let by = if pick(r, 4) == 0 { STRANGER } else { PUBLIC };
        let n = self.w.commits.len();
        let some = |r: &mut Rng| -> Set { let few = pick(r, 4); (0..n).filter(|_| pick(r, 3) < few).collect() };
        let to = pick(r, STRANGER as usize + 1) as Tid;
        let part = match pick(r, 9) {
            0 | 1 => Some(Piece::Content { needs: Write }),
            2 | 3 => Some(Piece::Grant { actor: to, role: [Sync, Read, Write, Admin][pick(r, 4)], flag: pick(r, 2) == 0, list: None }),
            4..=6 => Some(Piece::Grant { actor: to, role: [Role::None, Role::None, Sync, Read, Write][pick(r, 5)], flag: false, list: Some(some(r)) }),
            _ => None,
        };
        let (names, against) = if part.is_none() || pick(r, 4) == 0 { (some(r), (0..n).filter(|&c| !self.w.parts(c).is_empty() && self.w.takes((c, 0)) && pick(r, 2) == 0).collect()) } else { Default::default() };
        self.add(by, ts, part.into_iter().collect(), names, against)
    }
}

/// What strangers brought about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Did {
    /// What they wrote as the public counts, and somebody has a role by them.
    Writes, Adds,
    /// The public has less than it was given.
    Less,
    /// Another, whom an admin gave its role, or whom one who may only add gave it, has less; or what others wrote counts no more.
    Lowers, LowersAdded, Unwrites,
    /// A fork at a node that had it all before, and at one that hears it all at once.
    Fork, ForkFresh,
}
use Did::*;

#[derive(Clone, Copy, PartialEq)]
enum Undone { No, Revoked }

/// People share T, one gives the public `role`, all go on, and then strangers do anything; before, an admin has or has not revoked it.
fn one(seed: u64, role: Role, flag: bool, undone: Undone, minted: bool, leaves: bool) -> (BTreeSet<Did>, String) {
    let mut r = Rng::thread(seed, 7);
    let mut s = Sim::new(if minted { PUBLIC } else { 1 }, leaves);
    let give = |actor, role, flag| Piece::Grant { actor, role, flag, list: None };
    s.act(1, if minted { PUBLIC } else { 1 }, give(if minted { 1 } else { 2 }, Admin, false));
    s.all_hear();
    if minted { s.act(1, 1, give(2, Admin, false)); } else { s.act(1, 1, give(PUBLIC, role, flag)); }
    s.all_hear();
    // 3 is let in by an admin, or by who may only add
    let added = pick(&mut r, 2) == 0;
    if added {
        s.act(1, 1, Piece::Grant { actor: STRANGER + 1, role: Write, flag: true, list: None });
        s.all_hear();
        s.act(1, STRANGER + 1, give(3, Write, false));
    } else { s.act(2, 2, give(3, Write, false)); }
    s.all_hear();
    for _ in 0..pick(&mut r, 5) {
        let a = 1 + pick(&mut r, 3) as Tid;
        s.act(a, if pick(&mut r, 3) == 0 { PUBLIC } else { a }, Piece::Content { needs: Write });
        if pick(&mut r, 2) == 0 { s.all_hear() }
    }
    s.all_hear();
    if undone == Undone::Revoked {
        s.revoke(1, PUBLIC, Role::None);
        s.all_hear();
        // (and the other admin's too)
        if pick(&mut r, 2) == 0 { s.revoke(2, PUBLIC, Role::None); s.all_hear(); }
    }
    let honest = s.w.commits.len();
    let mine = |c: Id| c < honest;
    let was: BTreeMap<Tid, (Vec<Role>, Set)> = PEOPLE.map(|a| (a, ((PUBLIC..=STRANGER).map(|x| s.role(a, x)).collect(), s.counts(a, &mine)))).collect();
    let mut did = BTreeSet::new();
    for _ in 0..1 + pick(&mut r, 5) {
        let i = s.stranger(&mut r);
        if pick(&mut r, 2) == 0 { let a = 1 + pick(&mut r, 3) as Tid; s.hear(a, &[i]); }
    }
    s.all_hear();
    let all: Vec<Id> = (0..s.w.commits.len()).collect();
    s.hear(FRESH, &all);
    for a in PEOPLE {
        let (roles, text) = &was[&a];
        if s.forked(a) { did.insert(Fork); }
        for x in PUBLIC..=STRANGER {
            let (had, has) = (roles[x as usize], s.role(a, x));
            if x == PUBLIC && has < had { did.insert(Less); }
            if (1..STRANGER).contains(&x) && has < had { did.insert(if x == 3 && added { LowersAdded } else { Lowers }); }
            if has > had { did.insert(Adds); }
        }
        if !text.is_subset(&s.counts(a, &mine)) { did.insert(Unwrites); }
        if !s.counts(a, &|c| !mine(c)).is_empty() { did.insert(Writes); }
    }
    if s.forked(FRESH) { did.insert(ForkFresh); }
    (did, s.log.join("\n"))
}

/// Everything strangers bring about in many worlds, with the shortest that shows each.
fn many(role: Role, flag: bool, undone: Undone, minted: bool, leaves: bool) -> BTreeMap<Did, String> {
    let n: u64 = std::env::var("RUNS").ok().and_then(|x| x.parse().ok()).unwrap_or(400);
    let mut out: BTreeMap<Did, String> = BTreeMap::new();
    let parts: Vec<_> = std::thread::scope(|t| {
        let h: Vec<_> = (0..4).map(|k| t.spawn(move || {
            let mut out: BTreeMap<Did, String> = BTreeMap::new();
            for i in (k..n).step_by(4) {
                let (did, log) = one(i, role, flag, undone, minted, leaves);
                for d in did { let e = out.entry(d).or_insert_with(|| log.clone()); if log.len() < e.len() { e.clone_from(&log) } }
            }
            out
        })).collect();
        h.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for (d, log) in parts.into_iter().flatten() { let e = out.entry(d).or_insert_with(|| log.clone()); if log.len() < e.len() { *e = log } }
    out
}

/// What a stranger can do to a thing where the public has each role, while it has it, and what is left of that once it is revoked, at who
/// had the revoke before what the stranger made up and who had not.
#[test]
fn what_strangers_do_by_each_role_of_the_public() {
    let table: [(Role, bool, bool, &[Did], &[Did]); 7] = [
        (Sync, false, false, &[], &[]),
        (Read, false, false, &[], &[]),
        (Write, false, false, &[Writes], &[]),
        // (who may only add takes from who others that may only add let in: issues/what-a-links-text-still-takes.md)
        (Read, true, false, &[Adds, LowersAdded, Unwrites], &[]),
        (Write, true, false, &[Writes, Adds, LowersAdded, Unwrites], &[]),
        (Admin, false, false, &[Writes, Adds, Less, Lowers, LowersAdded, Unwrites], &[ForkFresh]),
        (Admin, false, true, &[Writes, Adds, Less, Lowers, LowersAdded, Unwrites], &[ForkFresh]),
    ];
    let mut bad = vec![];
    for (role, flag, minted, has, had) in table {
        for (undone, may) in [(Undone::No, has), (Undone::Revoked, had)] {
            let m = many(role, flag, undone, minted, false);
            println!("== {role:?}, may add {flag}, minted {minted}, revoked {}: {:?}", undone == Undone::Revoked, m.keys().collect::<Vec<_>>());
            if std::env::var("SHOW").is_ok() { for (d, l) in &m { println!("-- {d:?}\n{l}") } }
            // (that an admin so made takes the public's own is rare: by hand below)
            bad.extend(m.into_iter().filter(|x| !may.contains(&x.0)).map(|(d, l)| format!("{role:?} {flag} {minted}: {d:?}\n{l}")));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The one rule: did the public leave as any actor, whoever comes by takes from all what it was given.
#[test]
fn were_the_public_to_leave_a_stranger_would_take_its_role_from_everybody() {
    for role in [Sync, Read, Write] {
        assert!(many(role, false, Undone::No, false, true).contains_key(&Less), "{role:?}");
    }
}

fn give(actor: Tid, role: Role) -> Piece { Piece::Grant { actor, role, flag: false, list: None } }
fn take(actor: Tid, list: &[Id]) -> Piece { Piece::Grant { actor, role: Role::None, flag: false, list: Some(list.iter().copied().collect()) } }

/// As an admin the public is nobody's to keep: a stranger makes an actor of its own an admin, and that revokes the public.
#[test]
fn of_a_public_admin_a_stranger_takes_even_the_publics_role() {
    let mut s = Sim::new(1, false);
    s.act(1, 1, give(PUBLIC, Admin));
    s.act(1, PUBLIC, give(STRANGER, Admin));
    s.act(1, STRANGER, take(PUBLIC, &[]));
    // (one that leaves out what gave it its role takes its own ground, and does nothing)
    assert!(s.role(1, PUBLIC) == Admin && s.role(1, STRANGER) == Admin);
    let mut s = Sim::new(1, false);
    s.act(1, 1, give(PUBLIC, Admin));
    let k = s.act(1, PUBLIC, give(STRANGER, Admin));
    s.act(1, STRANGER, take(PUBLIC, &[k]));
    assert!(s.role(1, PUBLIC) == Role::None && s.role(1, STRANGER) == Admin);
}

/// Once the public was admin, whoever comes by leaves a fork, for ever, at each node that has not got the revoke yet: by a revoke of each
/// admin there was, dated back to between the two. No later write of an admin ends it, and a user's choice does, at that node.
#[test]
fn a_revoke_of_a_public_admin_is_forked_by_anybody_at_any_time() {
    let mut s = Sim::new(1, false);
    let two = s.act(1, 1, give(2, Admin));
    let g = s.act(1, 1, give(PUBLIC, Admin));
    let at = s.now;
    s.now += 100;
    let r = s.revoke(1, PUBLIC, Role::None);
    let r2 = { s.hear(2, &[two, g]); s.revoke(2, PUBLIC, Role::None) };
    let one = s.add(PUBLIC, at + 1, vec![take(1, &[two, g])], Set::new(), Set::new());
    let other = s.add(PUBLIC, at + 1, vec![take(2, &[])], Set::new(), Set::new());
    // who had the revoke goes on as before
    s.hear(1, &[one, other, r2]);
    assert!(!s.forked(1) && s.role(1, 1) == Admin && s.role(1, 2) == Admin && s.role(1, PUBLIC) == Role::None);
    // against one admin alone the other's revoke stands, and there is no fork
    s.hear(FRESH, &[two, g, r, r2, one]);
    assert!(!s.forked(FRESH) && s.role(FRESH, 1) == Admin);
    // against each there is, and what they write then, a new admin of theirs too, ends nothing
    s.v.insert(FRESH, View::default());
    let again = s.revoke(1, PUBLIC, Role::None);
    let third = s.act(1, 1, give(3, Admin));
    s.hear(3, &[two, g, r, r2, again, third]);
    let by3 = s.revoke(3, PUBLIC, Role::None);
    s.hear(FRESH, &[two, g, r, r2, one, other, again, third, by3]);
    assert!(s.forked(FRESH), "{:?} {:?}", s.role(FRESH, 1), s.role(FRESH, PUBLIC));
    let v = s.v[&FRESH].clone();
    s.v.get_mut(&FRESH).unwrap().trust = Model::new(&s.w, &v).choose((r, 0));
    assert!(!s.forked(FRESH) && s.role(FRESH, 1) == Admin && s.role(FRESH, PUBLIC) == Role::None);
}
