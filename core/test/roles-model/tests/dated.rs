//! What a succession takes by its date (spec/actors.md §4.2), in random small worlds of one thing. `RUNS`: how many of each.
use roles_model::model::*;
use roles_model::{Rng, Role::{self, Admin, Read, Write}};
use std::collections::BTreeMap;
const T: Tid = 50;

fn pick(r: &mut Rng, n: usize) -> usize {
    ((r.next().wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) % n.max(1) as u64) as usize
}
/// The spec's rules, and those of notes/studies/succession-rules.md.
const NOW: Rules = Rules { line: false, answered: false, leaves: false, raises: false, comes: false, brings: false };
const STUDY: Rules = Rules { line: true, answered: true, leaves: true, raises: true, comes: false, brings: false };
type Said = BTreeMap<(Id, usize), String>;

struct Sim {
    w: World,
    v: BTreeMap<Tid, View>,
    now: u64,
    fresh: KeyId,
    /// Each actor's newest keys, for admin and for write.
    key: BTreeMap<Tid, (KeyId, KeyId)>,
    first_key: BTreeMap<Tid, KeyId>,
    log: Vec<String>,
}
impl Sim {
    fn new(n: Tid, founder: Tid, rules: Rules) -> Sim {
        let key: BTreeMap<Tid, KeyId> = (1..=n).map(|a| (a, a * 10)).collect();
        let w = World { actors: key.iter().map(|(&a, &k)| (a, Keys(Some(k), k + 1, k + 1))).collect(), things: [(T, founder)].into(), commits: vec![], ..World::default() };
        Sim { w, v: (1..=n).map(|a| (a, View { rules, ..View::default() })).collect(), now: 10, fresh: 1000, first_key: key.clone(), key: key.iter().map(|(&a, &k)| (a, (k, k + 1))).collect(), log: vec![format!("founder {founder}")] }
    }
    fn hear(&mut self, a: Tid, ids: &[Id]) {
        self.now += 1;
        let v = self.v.get_mut(&a).unwrap();
        let new: Vec<Id> = ids.iter().copied().filter(|i| !v.held.contains_key(i)).collect();
        if new.is_empty() { return }
        v.held.extend(new.iter().map(|&i| (i, self.now)));
        let m = Model::new(&self.w, v);
        let (t, k) = (m.stood(), m.goes_by());
        (v.trust, v.keys) = (t, k);
        self.log.push(format!("  at {} node {a} takes {new:?}", self.now));
    }
    fn sync(&mut self, a: Tid, b: Tid) {
        let ids: Vec<Id> = self.v[&b].held.keys().copied().collect();
        self.hear(a, &ids);
    }
    fn add(&mut self, c: Commit) -> Id {
        self.log.push(format!("  {}: {} by {:?} at {}: {:?}", self.w.commits.len(), c.author, c.keys, c.ts, c.kind));
        self.w.commits.push(c);
        self.w.commits.len() - 1
    }
    fn role(&self, at: Tid, a: Tid) -> Role {
        let m = Model::new(&self.w, &self.v[&at]);
        let vs = m.verdicts(false);
        let mut l: Vec<_> = vs.keys().filter(|x| self.w.on(x.0) == Some(T)).filter_map(|&x| if let Piece::Grant { actor, role, .. } = self.w.parts(x.0)[x.1] { (actor == a).then_some(((self.w.commits[x.0].ts, self.w.commits[x.0].author, x.0), x, role)) } else { None }).collect();
        l.sort();
        let mut r = if self.w.things[&T] == a { Admin } else { Role::None };
        for (_, x, role) in l {
            let up = |k: usize| vs[&x][k].is_some_and(|b| b.0);
            if up(0) && self.w.gives(x) { r = r.max(role) }
            if up(1) && self.w.takes(x) { r = r.min(role) }
        }
        r
    }
    fn revoked(&self, at: Tid, a: Tid) -> bool {
        let m = Model::new(&self.w, &self.v[&at]);
        let vs = m.verdicts(false);
        let of = |ok: &dyn Fn((Id, usize)) -> bool| vs.iter().filter(|(&x, _)| matches!(self.w.parts(x.0)[x.1], Piece::Grant { actor, .. } if actor == a) && ok(x)).map(|(x, _)| (self.w.commits[x.0].ts, self.w.commits[x.0].author, x.0)).max();
        let up = |x: (Id, usize), k: usize| vs[&x][k].is_some_and(|b| b.0);
        let r = of(&|x| up(x, 1) && self.w.commits[x.0].author != a && matches!(self.w.parts(x.0)[x.1], Piece::Grant { role: Role::None | Read, list: Some(_), .. }));
        r.is_some() && r >= of(&|x| self.w.gives(x) && up(x, 0))
    }
    /// All a node reads of the commits `ok`.
    fn said(&self, at: Tid, ok: &dyn Fn(Id) -> bool) -> Said {
        let m = Model::new(&self.w, &self.v[&at]);
        let mut out: Said = m.verdicts(false).into_iter().map(|(x, a)| (x, format!("{:?}", a.map(|a| a.filter(|a| a.0 || a.1))))).collect();
        out.extend(m.contents().into_iter().filter(|(x, _)| !matches!(self.w.parts(x.0)[x.1], Piece::Grant { .. })).map(|(x, a)| (x, format!("{:?}", a.0))));
        // (what comes to be one that could have applied, and falls, is nothing read)
        out.retain(|x, v| ok(x.0) && v != "[None, None]");
        out
    }
    fn on(&self, author: Tid, ts: u64, parts: Vec<Piece>) -> Commit {
        // (an admin's grant is signed as an admin's)
        let write = parts.iter().all(|p| match p { Piece::Content { .. } => true, Piece::Grant { role: Read | Write, list: None, .. } => self.role(author, author) < Admin, _ => false });
        let k = if write { self.key[&author].1 } else { self.key[&author].0 };
        Commit { author, keys: [k].into(), ts, kind: Kind::On { on: T, parts, names: Set::new(), against: Set::new() } }
    }
    /// The sets of `author` with key `of`, as a whole succession replaces them, or a lower one.
    fn sets(&self, author: Tid, of: KeyId, lower: bool) -> Set {
        let given = self.w.commits.iter().enumerate().filter(|x| x.1.author == author).filter_map(|(i, c)| if let Kind::Next(Some(k), _) = &c.kind { Some((i, *k)) } else { None });
        std::iter::once((FIRST, self.w.actors[&author])).chain(given).filter(|(_, k)| if lower { k.1 == of } else { k.0 == Some(of) }).map(|x| x.0).collect()
    }
    fn next(&mut self, author: Tid, ts: u64, of: KeyId) -> (Commit, KeyId) {
        self.fresh += 2;
        let k = self.fresh;
        (Commit { author, keys: [of].into(), ts, kind: Kind::Next(Some(Keys(Some(k), k + 1, k + 1)), self.sets(author, of, false)) }, k)
    }
    /// A lower one, by write key `of`: it gives that key alone.
    fn lower(&mut self, author: Tid, ts: u64, of: KeyId) -> (Commit, KeyId) {
        self.fresh += 2;
        let k = self.fresh;
        (Commit { author, keys: [of].into(), ts, kind: Kind::Next(Some(Keys(None, k, k)), self.sets(author, of, true)) }, k)
    }
    /// What an honest lowering of `h` by node `a` lists.
    fn list(&self, a: Tid, h: Tid) -> Set {
        let v = &self.v[&a];
        let hidden = Model::new(&self.w, v).hidden();
        let mut out: Set = v.held.keys().copied().filter(|&c| self.w.commits[c].author == h).collect();
        for c in out.clone() {
            for p in self.w.parts(c) {
                if let Piece::Grant { list: Some(l), .. } = p { out.extend(l.iter().filter(|c| v.held.contains_key(c))) }
            }
        }
        out.retain(|c| !hidden.contains(c));
        out
    }
    /// `by` gives `a` role `role` and that it may add others, and all hear.
    fn lets_add(&mut self, by: Tid, a: Tid, role: Role) {
        self.now += 1;
        let c = self.on(by, self.now, vec![Piece::Grant { actor: a, role, flag: true, list: None }]);
        let i = self.add(Commit { keys: [self.key[&by].0].into(), ..c });
        for x in self.v.keys().copied().collect::<Vec<_>>() { self.hear(x, &[i]); }
    }
    /// An act of actor `a`, honest, at its own node. None where it may not.
    fn act(&mut self, a: Tid, h: Tid, k: usize) -> Option<Id> {
        self.now += 1;
        let (mine, his) = (self.role(a, a), self.role(a, h));
        let part = match k {
            0..=2 if mine == Admin && a != h && his < Admin => Piece::Grant { actor: h, role: [Admin, Admin, Write][k], flag: k == 2 && self.now % 2 == 0, list: None },
            2 if mine == Write && a != h && his == Role::None => Piece::Grant { actor: h, role: Write, flag: false, list: None },
            3 | 4 if mine == Admin && a != h && his > Role::None => Piece::Grant { actor: h, role: if k == 3 { Role::None } else { Read }, flag: false, list: Some(self.list(a, h)) },
            5 if mine > Role::None => Piece::Grant { actor: a, role: Role::None, flag: false, list: self.v[&a].rules.leaves.then(|| self.list(a, a)) },
            6 | 7 if mine >= Write => Piece::Content { needs: Write },
            _ => return None,
        };
        let c = self.on(a, self.now, vec![part]);
        let i = self.add(c);
        self.hear(a, &[i]);
        Some(i)
    }
    /// Whether a fork that a succession's taking is in is shown at `at`, open or settled by trust.
    fn shown(&self, at: Tid) -> bool {
        let m = Model::new(&self.w, &self.v[&at]);
        let r = m.read();
        r.s.loops.iter().chain(&r.s.decided).any(|l| r.takings_of(l).iter().any(|x| x.1 >= 100))
    }
}

/// Anything `bad` can sign, at any date.
fn hostile(s: &mut Sim, bad: Tid, keys: &mut Vec<KeyId>, r: &mut Rng) -> Id {
    s.now += 1;
    let ts = 2 + pick(r, s.now as usize) as u64;
    // (admin keys are even)
    let k = keys[pick(r, keys.len())];
    let n = s.v.len();
    let mut c = match pick(r, 10) {
        0 | 1 => { let (c, k) = s.next(bad, ts, k & !1); keys.extend([k, k + 1]); puts(s, &c, r); return s.add(c) }
        2 | 3 => { let (c, k) = { let k = if pick(r, 2) == 0 { k | 1 } else { k }; s.lower(bad, ts, k) }; keys.push(k); puts(s, &c, r); return s.add(c) }
        4 | 5 => { let h = 1 + pick(r, n) as Tid; let l = (0..s.w.commits.len()).filter(|_| pick(r, 3) == 0).collect(); s.on(bad, ts, vec![Piece::Grant { actor: h, role: Role::None, flag: false, list: (h != bad || s.v[&bad].rules.leaves).then_some(l) }]) }
        6 => { let h = 1 + pick(r, n) as Tid; s.on(bad, ts, vec![Piece::Grant { actor: h, role: [Admin, Admin, Write, Read][pick(r, 4)], flag: pick(r, 3) == 0, list: None }]) }
        7 => s.on(bad, ts, vec![Piece::Content { needs: Write }]),
        _ => s.on(bad, ts, vec![]),
    };
    c.keys = [k].into();
    if let Kind::On { parts, names, against, .. } = &mut c.kind {
        if parts.is_empty() || pick(r, 4) == 0 {
            *names = (0..s.w.commits.len()).filter(|_| pick(r, 2) == 0).collect();
            *against = (0..s.w.commits.len()).filter(|&c| matches!(s.w.commits[c].kind, Kind::Next(..)) || !s.w.parts(c).is_empty() && s.w.takes((c, 0))).filter(|_| pick(r, 2) == 0).collect();
        }
    }
    s.add(c)
}
/// `c`, that now and then puts out some of what it names.
fn puts(s: &mut Sim, c: &Commit, r: &mut Rng) {
    if let Kind::Next(_, names) = &c.kind { if pick(r, 2) == 0 { let l = names.iter().copied().filter(|_| pick(r, 2) == 0).collect(); s.w.puts.insert(s.w.commits.len(), l); } }
}

/// One who is revoked makes up anything: where a node reads it as revoked, nothing it read of others' or of what the revoked one did before changes.
/// `to`: 3 to revoke it, 4 to leave it read.
fn revoked(seed: u64, leave: bool, to: usize, rules: Rules) -> Result<bool, String> {
    let mut r = Rng::thread(seed, 1);
    let n = 3 + pick(&mut r, 2) as Tid;
    let founder = 1 + pick(&mut r, n as usize) as Tid;
    let bad = 1 + pick(&mut r, n as usize) as Tid;
    let mut s = Sim::new(n, founder, rules);
    let any = |r: &mut Rng| 1 + pick(r, n as usize) as Tid;
    for _ in 0..3 + pick(&mut r, 8) {
        let (a, b, k) = (any(&mut r), any(&mut r), pick(&mut r, 8));
        if k != 5 || leave { s.act(a, b, k); }
        for _ in 0..pick(&mut r, 4) { let (a, b) = (any(&mut r), any(&mut r)); s.sync(a, b); }
    }
    // (now and then two actors of one party)
    let two = [bad, if pick(&mut r, 3) == 0 { any(&mut r) } else { bad }];
    let good: Vec<Tid> = (1..=n).filter(|a| !two.contains(a)).collect();
    for &a in &good { s.sync(a, two[0]); s.sync(a, two[1]); }
    let by: Vec<Tid> = good.iter().copied().filter(|&a| s.role(a, a) == Admin && s.role(a, bad) > Role::None).collect();
    if by.is_empty() { return Ok(false) }
    let b = by[pick(&mut r, by.len())];
    s.act(b, bad, to);
    if two[1] != bad { s.act(b, two[1], to); }
    let mut keys = two.map(|b| vec![s.first_key[&b], s.first_key[&b] + 1]);
    let mut made = Set::new();
    let mut did = false;
    for _ in 0..1 + pick(&mut r, 8) {
        if pick(&mut r, 3) == 0 { let (a, b) = (good[pick(&mut r, good.len())], good[pick(&mut r, good.len())]); s.act(a, b, [0, 2, 3, 5, 6][pick(&mut r, 5)]); s.sync(b, a); }
        let new: Vec<Id> = (0..1 + pick(&mut r, 3)).map(|_| { let k = pick(&mut r, 2); hostile(&mut s, two[k], &mut keys[if two[1] == bad { 0 } else { k }], &mut r) }).collect();
        made.extend(&new);
        let all: Vec<Id> = made.iter().copied().collect();
        let a = good[pick(&mut r, good.len())];
        if s.role(a, a) == Role::None || two.iter().any(|&b| !s.revoked(a, b)) { continue }
        did = true;
        // (what its own grant gave aside: a leave of its own that is hidden gives it back what the lowering left)
        let own = |c: Id| s.w.parts(c).iter().any(|p| matches!(p, Piece::Grant { actor, .. } if two.contains(actor)));
        let others: Set = (0..s.w.commits.len()).filter(|&c| !made.contains(&c) && !own(c)).collect();
        let left = |b: Tid| s.v[&a].held.keys().any(|&c| s.w.commits[c].author == b && own(c));
        let had = two.map(|b| s.role(a, b).max(if left(b) { Read } else { Role::None }));
        let was = s.said(a, &|c| others.contains(&c));
        s.hear(a, if pick(&mut r, 2) == 0 { &new } else { &all });
        let is = s.said(a, &|c| others.contains(&c));
        if let Some(b) = two.iter().zip(had).find(|&(&b, had)| s.role(a, b) > had).map(|x| x.0) {
            return Err(format!("{}\nnode {a}: {b} has more than it was left", s.log.join("\n")));
        }
        if was != is {
            let d: Vec<_> = was.iter().filter(|(x, v)| is.get(x) != Some(v)).map(|(x, v)| (x, v, is.get(x))).collect();
            return Err(format!("{}\nnode {a}, bad {bad}: {d:?}", s.log.join("\n")));
        }
    }
    Ok(did)
}

/// F's keys are replaced by an honest succession; one who had the old ones shows what it makes up to who has not heard. `adds`: F writes
/// and may add others, and never has more.
fn honest(seed: u64, adds: bool, forks: &mut u64, rules: Rules) -> Result<bool, String> {
    let mut r = Rng::thread(seed, 2);
    let n = 3 + pick(&mut r, 2) as Tid;
    let f = 1 + pick(&mut r, n as usize) as Tid;
    let founder = if adds { 1 + f % n } else { 1 + pick(&mut r, n as usize) as Tid };
    let mut s = Sim::new(n, founder, rules);
    if adds { s.lets_add(founder, f, Write) }
    let good: Vec<Tid> = (1..=n).filter(|&a| a != f).collect();
    for _ in 0..2 + pick(&mut r, 5) {
        let (a, b, k) = (1 + pick(&mut r, n as usize) as Tid, 1 + pick(&mut r, n as usize) as Tid, pick(&mut r, 8));
        if k != 5 && !(adds && b == f) { s.act(a, b, k); }
        for a in 1..=n { for b in 1..=n { s.sync(a, b); } }
    }
    if s.role(f, f) < Write { return Ok(false) }
    s.now += 1;
    // (whole, or lower, where who is out had write alone)
    let k = s.first_key[&f];
    let ((c, new), mut old) = if pick(&mut r, 3) > 0 { (s.next(f, s.now, k), vec![k, k + 1]) } else { (s.lower(f, s.now, k + 1), vec![k + 1]) };
    let new = if old.len() > 1 { (new, new + 1) } else { (k, new) };
    let had = old.len();
    let next = s.add(c);
    let mut made = Set::new();
    for _ in 0..1 + pick(&mut r, 3) {
        let mut i = hostile(&mut s, f, &mut old, &mut r);
        while matches!(s.w.commits[i].kind, Kind::Next(..)) { { s.w.commits.pop(); s.w.puts.remove(&s.w.commits.len()); } s.log.pop(); old.truncate(had); i = hostile(&mut s, f, &mut old, &mut r); }
        made.insert(i);
        let a = good[pick(&mut r, good.len())];
        s.hear(a, &[i]);
    }
    s.key.insert(f, new);
    for a in 1..=n { s.hear(a, &[next]); }
    // and honest ones go on: those who had the succession first say so against a lowering that does not
    for _ in 0..pick(&mut r, 6) {
        let (a, b, k) = (1 + pick(&mut r, n as usize) as Tid, if pick(&mut r, 2) == 0 { f } else { 1 + pick(&mut r, n as usize) as Tid }, [0, 1, 2, 3, 3, 4, 5, 6][pick(&mut r, 8)]);
        s.act(a, b, k);
        if pick(&mut r, 2) == 0 { let b = 1 + pick(&mut r, n as usize) as Tid; s.sync(b, a); }
    }
    for a in 1..=n {
        if s.shown(a) { *forks += 1; continue }
        if s.role(a, a) == Role::None { continue }
        let on = s.said(a, &|c| made.contains(&c));
        if let Some(x) = on.iter().find(|x| x.1.contains("true, ") || x.1.contains("Write") || x.1.contains("Admin")) {
            return Err(format!("{}\nnode {a}: {x:?} counts", s.log.join("\n")));
        }
    }
    Ok(true)
}

/// A link's key L, which `role` and may add others, held by whoever has the link's text. Some join by it, others are let in, all write.
/// Whatever such a one makes up as L, nobody but L has less at any node, nor counts less of what others wrote. L has nothing behind it, so
/// no succession of it is ever held (spec/actors.md §2), but with `keys`. With `more` it leaves as
/// L too, and grants less than L has (issues/what-a-links-text-still-takes.md).
fn link(seed: u64, more: bool, keys: bool, rules: Rules) -> Result<bool, String> {
    let mut r = Rng::thread(seed, 3);
    let n = 4 + pick(&mut r, 2) as Tid;
    let (l, founder) = (n, 1);
    let mut s = Sim::new(n, founder, rules);
    s.lets_add(founder, l, [Write, Read][pick(&mut r, 2)]);
    let few = (n - 1) as usize;
    for _ in 0..3 + pick(&mut r, 8) {
        let (a, b) = (1 + pick(&mut r, few) as Tid, 1 + pick(&mut r, few) as Tid);
        if pick(&mut r, 2) == 0 {
            if s.role(l, b) == Role::None {
                s.now += 1;
                let mut c = s.on(l, s.now, vec![Piece::Grant { actor: b, role: s.role(l, l), flag: false, list: None }]);
                c.keys = [s.first_key[&l]].into();
                let i = s.add(c);
                s.hear(l, &[i]);
            }
        } else {
            s.act(a, b, [0, 1, 2, 6, 7][pick(&mut r, 5)]);
        }
        for a in 1..=n { for b in 1..=n { s.sync(a, b); } }
    }
    let (mut had, mut made) = (vec![s.first_key[&l], s.first_key[&l] + 1], Set::new());
    for _ in 0..1 + pick(&mut r, 6) {
        let i = hostile(&mut s, l, &mut had, &mut r);
        let own = s.w.parts(i).iter().any(|p| matches!(p, Piece::Grant { actor, .. } if *actor == l));
        let less = s.w.parts(i).iter().any(|p| matches!(p, Piece::Grant { role, list: None, .. } if *role < s.role(founder, l)));
        if matches!(s.w.commits[i].kind, Kind::Next(..)) && !keys || (own || less) && !more { { s.w.commits.pop(); s.w.puts.remove(&s.w.commits.len()); } s.log.pop(); had.truncate(2); continue }
        made.insert(i);
        let a = 1 + pick(&mut r, few) as Tid;
        let reads = |s: &Sim| -> (Vec<Role>, Set) {
            let on = s.said(a, &|c| !made.contains(&c));
            ((1..n).map(|b| s.role(a, b)).collect(), on.into_iter().filter(|x| matches!(s.w.parts(x.0.0)[x.0.1], Piece::Content { .. }) && x.1 != "{}").map(|x| x.0.0).collect())
        };
        let was = reads(&s);
        s.hear(a, &[i]);
        let is = reads(&s);
        if was.0.iter().zip(&is.0).any(|(a, b)| b < a) || !was.1.is_subset(&is.1) {
            return Err(format!("{}\nnode {a}: {was:?}, then {is:?}", s.log.join("\n")));
        }
    }
    Ok(!made.is_empty())
}

fn many(name: &str, n: u64, f: impl Fn(u64, &mut u64) -> Result<bool, String> + Sync) -> u64 {
    let f = &f;
    let l: Vec<(u64, u64, Vec<String>)> = std::thread::scope(|s| {
        let h: Vec<_> = (0..8u64).map(|k| s.spawn(move || {
            let (mut ran, mut forks, mut bad) = (0, 0, vec![]);
            for i in (k..n).step_by(8) {
                match f(i, &mut forks) { Ok(x) => ran += x as u64, Err(e) => bad.push(e) }
            }
            (ran, forks, bad)
        })).collect();
        h.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let bad: Vec<&String> = l.iter().flat_map(|x| &x.2).collect();
    println!("== {name}: {} ran, {} forks shown, {} wrong", l.iter().map(|x| x.0).sum::<u64>(), l.iter().map(|x| x.1).sum::<u64>(), bad.len());
    if let Some(s) = bad.iter().min_by_key(|s| s.len()) { println!("{s}") }
    bad.len() as u64
}

fn runs() -> u64 { std::env::var("RUNS").ok().and_then(|x| x.parse().ok()).unwrap_or(1500) }

// spec/actors.md, One revoked takes nobody along
#[test]
fn one_revoked_takes_nobody_along() {
    for (to, name) in [(3, "revoked"), (4, "left read")] {
        assert_eq!(many(name, runs(), |i, _| revoked(i, false, to, NOW)), 0);
        assert_eq!(many(&format!("{name}, others leave"), runs(), |i, _| revoked(i, true, to, NOW)), 0);
    }
}

// spec/actors.md, Replaced keys give nothing
#[test]
fn what_came_after_an_honest_date_counts_for_nothing() {
    assert_eq!(many("honest", runs(), |i, f| honest(i, false, f, NOW)), 0);
    assert_eq!(many("honest, F may only add", runs(), |i, f| honest(i, true, f, NOW)), 0);
}

// spec/links.md, Bounded. (The control: were L's keys replaced, they would)
#[test]
fn who_holds_a_links_key_takes_nothing_from_others() {
    assert_eq!(many("a link's key", runs(), |i, _| link(i, false, false, NOW)), 0);
    assert!(many("a link's key, replaced", runs(), |i, _| link(i, false, true, NOW)) > 0);
}

#[test]
#[ignore = "issues/what-a-links-text-still-takes.md"]
fn who_holds_a_links_key_takes_nothing_by_its_leave_or_a_lesser_grant() {
    assert_eq!(many("a link's leave, a lesser grant", runs(), |i, _| link(i, true, false, NOW)), 0);
}

/// An admin leaves, others go on; then who left makes up anything: at a node that had the leave nothing of others' changes.
fn left(seed: u64, rules: Rules) -> Result<bool, String> {
    let mut r = Rng::thread(seed, 4);
    let n = 3 + pick(&mut r, 2) as Tid;
    let founder = 1 + pick(&mut r, n as usize) as Tid;
    let bad = 1 + pick(&mut r, n as usize) as Tid;
    let mut s = Sim::new(n, founder, rules);
    for _ in 0..3 + pick(&mut r, 6) {
        let (a, b, k) = (1 + pick(&mut r, n as usize) as Tid, 1 + pick(&mut r, n as usize) as Tid, [0, 1, 2, 3, 6][pick(&mut r, 5)]);
        s.act(a, b, k);
        for a in 1..=n { for b in 1..=n { s.sync(a, b); } }
    }
    if s.role(bad, bad) < Admin { return Ok(false) }
    let Some(_) = s.act(bad, bad, 5) else { return Ok(false) };
    for a in 1..=n { s.sync(a, bad); }
    let mut keys = vec![s.first_key[&bad], s.first_key[&bad] + 1];
    let mut made = Set::new();
    for _ in 0..1 + pick(&mut r, 6) {
        let i = hostile(&mut s, bad, &mut keys, &mut r);
        made.insert(i);
        let a = 1 + pick(&mut r, n as usize) as Tid;
        if a == bad || s.role(a, a) == Role::None { continue }
        let reads = |s: &Sim| (1..=n).filter(|&b| b != bad).map(|b| s.role(a, b)).collect::<Vec<_>>();
        let (was, text) = (reads(&s), s.said(a, &|c| !made.contains(&c)));
        s.hear(a, &[i]);
        if was != reads(&s) || text != s.said(a, &|c| !made.contains(&c)) {
            let is = s.said(a, &|c| !made.contains(&c));
            let d: Vec<_> = text.iter().filter(|(x, v)| is.get(x) != Some(v)).map(|(x, v)| (x, v, is.get(x))).collect();
            return Err(format!("{}\nnode {a}, {bad} left: {was:?}, then {:?}; {d:?}", s.log.join("\n"), reads(&s)));
        }
    }
    Ok(!made.is_empty())
}

// notes/studies/succession-rules.md: the study's rules hold what the spec's do, and what those do not
#[test]
#[ignore = "study"]
fn study() {
    let n = runs();
    let mut bad = vec![];
    for (name, rules) in [("now", NOW), ("line", Rules { line: true, ..NOW }), ("leaves, raises", Rules { line: false, answered: false, ..STUDY }), ("study", STUDY)] {
        if std::env::var("ONLY").is_ok_and(|x| x != name) { continue }
        let mut say = |what: &str, k: u64| bad.push(format!("{name}: {what}: {k}"));
        say("revoked", many("revoked", n, |i, _| revoked(i, false, 3, rules)));
        say("revoked, others leave", many("revoked, others leave", n, |i, _| revoked(i, true, 3, rules)));
        say("left read, others leave", many("left read, others leave", n, |i, _| revoked(i, true, 4, rules)));
        say("honest", many("honest", n, |i, f| honest(i, false, f, rules)));
        say("honest, adds", many("honest, adds", n, |i, f| honest(i, true, f, rules)));
        say("link", many("link", n, |i, _| link(i, true, false, rules)));
        say("left", many("left", n, |i, _| left(i, rules)));
    }
    println!("{}", bad.join("\n"));
}

fn grants(actor: Tid, role: Role, list: Option<Set>) -> Vec<Piece> { vec![Piece::Grant { actor, role, flag: false, list }] }

/// F mints T, lets in Ann, is revoked by her, replaces its own keys and says a word against that. Whether it matters to Ben, let in by
/// Ann after that: having all at once, or T's record with a text of F's first. `answers`: Ann has said hers.
fn founder(rules: Rules, first: bool) -> (bool, Role) {
    let (f, ann, ben) = (1, 2, 3);
    let mut s = Sim::new(3, f, rules);
    let go = |s: &mut Sim, a: Tid, ts: u64, parts: Vec<Piece>, names: Set, against: Set| {
        let c = Commit { author: a, keys: [s.key[&a].0].into(), ts, kind: Kind::On { on: T, parts, names, against } };
        let i = s.add(c); s.hear(a, &[i]); i
    };
    let g = go(&mut s, f, 11, grants(ann, Admin, None), Set::new(), Set::new());
    s.sync(ann, f);
    let r = go(&mut s, ann, 20, grants(f, Role::None, Some([g].into())), Set::new(), Set::new());
    s.now = 30;
    let (c, k) = s.next(f, 30, 10);
    let next = s.add(c);
    s.key.insert(f, (k, k + 1));
    let text = s.add(Commit { author: f, keys: [k].into(), ts: 31, kind: Kind::On { on: T, parts: vec![Piece::Content { needs: Write }], names: Set::new(), against: Set::new() } });
    let word = s.add(Commit { author: f, keys: [k].into(), ts: 32, kind: Kind::On { on: T, parts: vec![], names: [text].into(), against: [next].into() } });
    s.hear(ann, &[next]);
    let ann_says = go(&mut s, ann, 40, vec![], [g].into(), [next].into());
    let b = go(&mut s, ann, 50, grants(ben, Write, None), Set::new(), Set::new());
    s.now = 60;
    if first { s.hear(ben, &[next, text, word]); }
    s.hear(ben, &[g, r, next, text, word, ann_says, b]);
    let m = Model::new(&s.w, &s.v[&ben]);
    let had = (m.matters().contains(&T), s.role(ben, ben));
    assert_eq!((s.role(ann, ann), s.role(ann, f)), (Admin, Role::None));
    had
}

/// F, an account and T's one admin, has replaced its keys. Who was put out of it makes up a leave of F's by the old ones: whether that
/// matters to who comes new.
fn made_up_leave(rules: Rules) -> bool {
    let (f, ben) = (1, 2);
    let mut s = Sim::new(2, f, rules);
    let (c, k) = s.next(f, 20, 10);
    let g = s.add(Commit { author: f, keys: [10].into(), ts: 12, kind: Kind::On { on: T, parts: grants(ben, Write, None), names: Set::new(), against: Set::new() } });
    let next = s.add(c);
    let word = s.add(Commit { author: f, keys: [k].into(), ts: 21, kind: Kind::On { on: T, parts: vec![], names: [g].into(), against: [next].into() } });
    let leave = s.add(Commit { author: f, keys: [10].into(), ts: 11, kind: Kind::On { on: T, parts: grants(f, Role::None, Some(Set::new())), names: Set::new(), against: Set::new() } });
    s.now = 40;
    s.hear(ben, &[g, next, word, leave]);
    Model::new(&s.w, &s.v[&ben]).matters().contains(&T)
}

// issues/a-revoked-founder-speaks-to-who-comes-after.md
#[test]
fn two_camps_ask_who_comes_new() {
    assert_eq!(founder(NOW, false), (false, Role::None));
    for first in [false, true] { assert_eq!(founder(STUDY, first), (true, Role::None)); }
    assert!(!made_up_leave(NOW) && !made_up_leave(STUDY));
}

// Two admins revoke each other; one gives way by a leave dated now whose list lacks its revoke: that falls everywhere, asked of nobody.
#[test]
fn who_leaves_without_its_revoke_gives_way() {
    for (lists, names) in [(true, false), (true, true), (false, false)] {
        let mut s = Sim::new(4, 1, STUDY);
        let all = |s: &mut Sim, i: Id| for a in 1..=4 { s.hear(a, &[i]); };
        let on = |a: Tid, ts, parts| Commit { author: a, keys: [a * 10].into(), ts, kind: Kind::On { on: T, parts, names: Set::new(), against: Set::new() } };
        let (g, h) = (s.add(on(1, 5, grants(2, Admin, None))), s.add(on(1, 6, grants(3, Write, None))));
        all(&mut s, g); all(&mut s, h);
        let a = s.add(on(1, 20, grants(2, Role::None, Some(Set::new()))));
        let b = s.add(on(2, 21, grants(1, Role::None, Some([g, h].into()))));
        s.now = 30;
        s.hear(1, &[a]); s.hear(2, &[b]); s.hear(3, &[b]);
        let forks = |s: &Sim, p: Tid| !Model::new(&s.w, &s.v[&p]).forks().is_empty();
        s.hear(4, &[a, b]);
        assert!(forks(&s, 4));
        for p in 1..=3 { s.hear(p, &[a, b]); }
        let l = if lists { grants(2, Role::None, Some(if names { [b].into() } else { Set::new() })) } else { grants(2, Role::None, None) };
        let l = s.add(on(2, 40, l));
        all(&mut s, l);
        let roles: Vec<_> = (1..=4).map(|p| (s.role(p, 1), s.role(p, 2), s.role(p, 3), forks(&s, p))).collect();
        let done = roles.iter().all(|r| *r == (Admin, Role::None, Write, false));
        assert_eq!(done, lists && !names, "{roles:?}");
    }
}

/// spec/validity.md §1.5, 2: a node is on Eve's side of a fork (she revoked Ben, he Ann, by whose grant she is in). A succession of Ann's then takes a
/// vouch of hers by its date. That vouch is for a grant that came in time and needs none, so trust stays at rest, and the node where it was.
#[test]
fn a_date_that_takes_a_word_nobody_needs_moves_no_side() {
    const ANN: Tid = 1;
    const BEN: Tid = 2;
    const DAN: Tid = 3;
    const EVE: Tid = 4;
    let on = |author: Tid, ts, parts: Vec<Piece>, names: &[Id], against: &[Id]| Commit { author, keys: [10 * author].into(), ts, kind: Kind::On { on: T, parts, names: names.iter().copied().collect(), against: against.iter().copied().collect() } };
    let grant = |ts, actor| on(ANN, ts, vec![Piece::Grant { actor, role: Admin, flag: false, list: None }], &[], &[]);
    let revoke = |by, ts, actor, list: &[Id]| on(by, ts, vec![Piece::Grant { actor, role: Role::None, flag: false, list: Some(list.iter().copied().collect()) }], &[], &[]);
    let w = World {
        actors: (1..=4).map(|a| (a, Keys(Some(10 * a), 10 * a, 10 * a))).collect(),
        things: [(T, ANN)].into(),
        commits: vec![
            grant(1, BEN),
            grant(2, DAN),
            grant(3, EVE),
            Commit { author: ANN, keys: [10].into(), ts: 6, kind: Kind::Next(Some(Keys(Some(11), 11, 11)), [FIRST].into()) },
            on(DAN, 7, vec![], &[2], &[3]),
            on(ANN, 25, vec![], &[1], &[3]),
            revoke(BEN, 36, ANN, &[0]),
            revoke(EVE, 37, BEN, &[6]),
        ],
        ..World::default()
    };
    let mut v = View::default();
    for (at, came) in [(4, vec![0, 1, 2, 4, 7]), (40, vec![5, 6]), (41, vec![3])] {
        v.held.extend(came.into_iter().map(|c| (c, at)));
        let m = Model::new(&w, &v);
        assert_eq!((m.verdicts(false)[&(7, 0)][1], m.forks().len()), (Some((true, false)), 0), "at {at}");
        let (trust, keys) = (m.stood(), m.goes_by());
        (v.trust, v.keys) = (trust, keys);
    }
}
