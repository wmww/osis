//! People behind actors, who revoke each other apart, replace keys, say words and hear of
//! it all in the end: whether all read alike then, one who comes new among them, and nothing honest is lost. `RUNS`: how many.
use roles_model::model::*;
use roles_model::{Rng, Role::{self, Admin, Read, Write}};
use std::collections::{BTreeMap, BTreeSet};

/// The actors of the things that have one, and those things; the last thing has none.
const F: [Tid; 2] = [21, 22];
const A: [Tid; 2] = [61, 62];
const T: Tid = 50;

fn pick(r: &mut Rng, n: usize) -> usize {
    ((r.next().wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) % n.max(1) as u64) as usize
}

/// The writers' rules, each to be left out, and the model's.
#[derive(Clone, Copy, Debug)]
struct How {
    off: Off,
    /// Whoever made the later of two rivals, both of people who are in, replaces both.
    joins: bool,
    /// An admin that has nothing to say for what is hidden says that.
    empty: bool,
    words: bool,
    /// A succession says which lines it names were made by who is out.
    puts: bool,
    /// Who made an end and is out hands it over.
    hands: bool,
    /// Who made the latest is asked of admin sets, then within one; and an end is handed over to one of another admin set alone.
    bases: bool,
    /// An end that a node does not come to, and that is due by what is not so on every side, is the other side's to replace.
    sides: bool,
    /// In place of `sides`: a succession is another side's where who made it is out, not surely, or in and a cause of it does not stand, not surely;
    /// but one the node went by before is not; no end of such a line is tended; and (`Some(true)`) it is passed over in going by the keys too.
    left: Option<bool>,
    /// Of some ends a node does not know who made them, and puts them out.
    unknown: bool,
}
const HOW: How = How { off: Off { public: false, round: false, base: false, first: false, answers: false, anyone: false, camps: false }, joins: true, empty: true, words: true, puts: true, hands: true, bases: true, sides: true, left: None, unknown: false };

/// Who wrote it, one step behind its author: the actor, and the keys it signed with, and so on in.
#[derive(Clone, Debug)]
struct Inner { on: Tid, by: Tid, keys: BTreeSet<KeyId>, inner: Option<Box<Inner>> }

/// Key `key` of an actor sealed to actor `to` by its key `by`, for its level.
#[derive(Clone, Debug)]
struct Seal { key: KeyId, to: Tid, by: KeyId, level: Role }

#[derive(Clone, Debug)]
struct Rec { who: Tid, inner: Option<Inner>, seals: Vec<Seal>, level: Role, causes: Set }

#[derive(Clone)]
struct Node {
    v: View,
    scope: BTreeSet<Tid>,
    opened: BTreeSet<KeyId>,
    /// Commits that counted once, before what came last.
    had: Set,
}

#[derive(Clone)]
struct Net {
    how: How,
    w: World,
    rec: Vec<Rec>,
    n: BTreeMap<Tid, Node>,
    now: u64,
    fresh: KeyId,
    /// Past so many commits a run is left off.
    most: usize,
    log: Vec<String>,
}

type Way = (Tid, BTreeSet<KeyId>, Option<Inner>);

impl Net {
    fn new(people: Tid, how: How) -> Net {
        let mut actors: BTreeMap<Tid, Keys> = (1..=people).map(|p| (p, Keys(Some(p), p, p))).collect();
        actors.extend(F.map(|f| (f, Keys(Some(f * 100), f * 100 + 1, f * 100 + 1))));
        let w = World { actors, things: [(A[0], 1), (A[1], F[0]), (T, F[1])].into(), off: how.off, ..World::default() };
        let node = |p: Tid| (p, Node { v: View::default(), scope: BTreeSet::new(), opened: [p].into(), had: Set::new() });
        Net { how, w, rec: vec![], n: (1..=people).map(node).collect(), now: 10, fresh: 10_000, most: usize::MAX, log: vec![] }
    }
    fn behind(f: Tid) -> Option<Tid> { F.iter().position(|&x| x == f).map(|i| A[i]) }
    fn actor_of(x: Tid) -> Option<Tid> { A.iter().position(|&a| a == x).map(|i| F[i]) }
    fn model(&self, p: Tid) -> Model<'_> { Model::new(&self.w, &self.n[&p].v) }

    fn roles_in(&self, m: &Model, x: Tid) -> BTreeMap<Tid, Role> {
        let vs = m.verdicts(false);
        let mut l: Vec<_> = vs.keys().filter(|i| self.w.on(i.0) == Some(x)).filter_map(|&i| if let Piece::Grant { actor, role, .. } = self.w.parts(i.0)[i.1] { Some(((self.w.commits[i.0].ts, self.w.commits[i.0].author, i.0), i, actor, role)) } else { None }).collect();
        l.sort();
        let mut out = BTreeMap::from([(self.w.things[&x], Admin)]);
        for (_, i, a, role) in l {
            let up = |k: usize| vs[&i][k].is_some_and(|b| b.0);
            let r = out.entry(a).or_insert(Role::None);
            if up(0) && self.w.gives(i) { *r = role.max(*r) }
            if up(1) && self.w.takes(i) { *r = role.min(*r) }
        }
        out.retain(|_, r| *r > Role::None);
        out
    }

    fn describe(&self, i: Id) -> String {
        let c = &self.w.commits[i];
        format!("{i}: P{} as {} by {:?} at {}: {:?}{}", self.rec[i].who, c.author, c.keys, c.ts, c.kind, self.w.puts.get(&i).map(|f| format!(" puts out {f:?}")).unwrap_or_default() + &self.w.to.get(&i).map(|t| format!(" to {t}")).unwrap_or_default())
    }

    fn hear(&mut self, p: Tid, ids: &[Id]) -> bool {
        let new: Vec<Id> = {
            let n = &self.n[&p];
            let mine = |i: Id| self.w.on(i).is_none_or(|x| n.scope.contains(&x));
            ids.iter().copied().filter(|i| !n.v.held.contains_key(i) && mine(*i)).collect()
        };
        if new.is_empty() { return false }
        self.now += 1;
        let had = self.counts(p);
        let now = self.now;
        let n = self.n.get_mut(&p).unwrap();
        n.had = had;
        n.v.held.extend(new.iter().map(|&i| (i, now)));
        self.log.push(format!("  at {now} P{p} takes {new:?}"));
        self.open(p);
        // (who is out may turn on what it goes by: settled within the batch, one left out staying so)
        let v = &mut self.n.get_mut(&p).unwrap().v;
        v.out.clear();
        v.aside.clear();
        for _ in 0..4 {
            let out = self.out(p);
            let aside = if self.how.left == Some(true) { self.aside(p) } else { Set::new() };
            let v = &self.n[&p].v;
            if out.is_subset(&v.out) && aside.is_subset(&v.aside) { break }
            let v = &mut self.n.get_mut(&p).unwrap().v;
            v.out.extend(out);
            v.aside.extend(aside);
        }
        let m = self.model(p);
        let (t, k) = (m.stood(), m.goes_by());
        let n = self.n.get_mut(&p).unwrap();
        (n.v.trust, n.v.keys) = (t, k);
        true
    }

    fn open(&mut self, p: Tid) {
        let n = &self.n[&p];
        let seals: Vec<Seal> = n.v.held.keys().filter(|&&i| match self.w.on(i) { Some(x) => n.scope.contains(&x), None => Net::behind(self.w.commits[i].author).is_some_and(|a| n.scope.contains(&a)) }).flat_map(|&i| self.rec[i].seals.clone()).collect();
        let mut opened = n.opened.clone();
        loop {
            let more: Vec<KeyId> = seals.iter().filter(|s| opened.contains(&s.by) && !opened.contains(&s.key)).map(|s| s.key).collect();
            if more.is_empty() { break }
            opened.extend(more);
        }
        self.n.get_mut(&p).unwrap().opened = opened;
    }

    /// The successions made by who is out, by what P reads.
    fn out(&self, p: Tid) -> Set {
        let m = self.model(p);
        let l = self.levels(p, &m);
        self.n[&p].v.held.keys().copied().filter(|&i| self.w.on(i).is_none() && (self.known_in(p, i, &m, &l) == Some(false) || self.rec[i].inner.is_none() && !self.w.to.contains_key(&i) && Net::behind(self.w.commits[i].author).is_some_and(|a| self.n[&p].scope.contains(&a)))).collect()
    }

    /// The successions of another side, by what P reads (`How::left`).
    fn aside(&self, p: Tid) -> Set {
        let m = self.model(p);
        let l = self.levels(p, &m);
        let v = &self.n[&p].v;
        let (stood, unsure) = (m.stood(), m.unsure());
        // (one made by keys alone, of an actor one step in, that come of another side's)
        let come: BTreeSet<KeyId> = v.held.keys().copied().filter(|&i| self.w.on(i).is_none() && !self.w.to.contains_key(&i) && !v.keys.contains(&i) && m.line_of(self.w.commits[i].author, i).is_some_and(|l| !l.is_disjoint(&v.aside)))
            .filter_map(|i| if let Kind::Next(Some(k), _) = self.w.commits[i].kind { Some([k.0, Some(k.1)]) } else { None }).flatten().flatten().collect();
        let strange = |i: Id| std::iter::successors(self.rec[i].inner.as_ref(), |n| n.inner.as_deref()).any(|n| n.by >= 20 && n.keys.iter().all(|k| come.contains(k)));
        v.held.keys().copied().filter(|&i| self.w.on(i).is_none() && !v.keys.contains(&i) && Net::behind(self.w.commits[i].author).is_some_and(|a| self.n[&p].scope.contains(&a)))
            .filter(|&i| strange(i) || if self.known_in(p, i, &m, &l) == Some(false) { self.may_be_in(p, i, &m, &l) } else { self.rec[i].causes.iter().any(|c| unsure.contains(c) && !stood.iter().any(|t| t.0 == *c)) }).collect()
    }
    /// The takings on `x` that last took from each of `from`, or `f`'s ends' inner authors, what they had.
    fn causes(&self, p: Tid, x: Tid, from: &BTreeSet<Tid>) -> Set {
        let m = self.model(p);
        let stood = m.stood();
        let last = |g: &Tid| self.n[&p].v.held.keys().copied().filter(|&c| self.w.on(c) == Some(x) && stood.iter().any(|t| t.0 == c) && self.w.parts(c).iter().any(|a| matches!(a, Piece::Grant { actor, list: Some(_), .. } if actor == g))).max_by_key(|&c| self.w.commits[c].ts);
        from.iter().filter_map(last).collect()
    }
    /// Notes the causes of succession `s` of P's, which replaced `ends` of `f`, with the roles before.
    fn note_causes(&mut self, p: Tid, s: Id, a: Tid, ends: &[(Id, Keys)], roles: &BTreeMap<Tid, Role>) {
        let mut from = BTreeSet::new();
        for t in ends {
            for l in [Admin, Write] {
                if let Some(k) = acting_key(t.1, l) { from.extend(self.sealed(p, k).iter().filter(|s| roles.get(&s.to) < Some(&s.level)).map(|s| s.to)) }
            }
            if t.0 != FIRST && self.n[&p].v.out.contains(&t.0) { from.extend(self.rec[t.0].inner.as_ref().map(|i| i.by)) }
        }
        self.rec[s].causes = self.causes(p, a, &from);
    }

    /// Whether who wrote c is in; none: P is not behind its author.
    fn known_in(&self, p: Tid, i: Id, m: &Model, lev: &BTreeMap<Tid, Role>) -> Option<bool> {
        let r = &self.rec[i];
        self.inner_in(p, r.inner.as_ref()?, r.level, m, lev, false)
    }
    /// Whether who wrote it may be in on some side.
    fn may_be_in(&self, p: Tid, i: Id, m: &Model, lev: &BTreeMap<Tid, Role>) -> bool {
        let r = &self.rec[i];
        r.inner.as_ref().is_some_and(|n| self.inner_in(p, n, r.level, m, lev, true) == Some(true))
    }
    /// Whether `g` has `l` on `x` on some side.
    fn may_have(&self, m: &Model, x: Tid, g: Tid, l: Role) -> bool {
        m.sides(&[(g, x)])[&((g, x), l)].1
    }
    fn inner_in(&self, p: Tid, n: &Inner, l: Role, m: &Model, lev: &BTreeMap<Tid, Role>, may: bool) -> Option<bool> {
        if !self.n[&p].scope.contains(&n.on) { return None }
        if self.roles_in(m, n.on).get(&n.by) < Some(&l) && !(may && self.may_have(m, n.on, n.by, l)) { return Some(false) }
        if n.by < 20 { return Some(true) }
        if let Some(b) = n.inner.as_ref().and_then(|x| self.inner_in(p, x, l, m, lev, may)) { return Some(b) }
        Some(m.tips(n.by)[0].iter().all(|t| acting_key(t.1, l).is_some_and(|k| n.keys.contains(&k))))
    }

    /// The role each actor and thing gives P, through what it has.
    fn levels(&self, p: Tid, m: &Model) -> BTreeMap<Tid, Role> {
        let mut lev = BTreeMap::from([(p, Admin)]);
        loop {
            let mut moved = false;
            for &x in &self.n[&p].scope {
                let best = self.roles_in(m, x).into_iter().filter_map(|(h, r)| lev.get(&h).map(|&l| r.min(l))).max();
                for y in [Some(x), Net::actor_of(x)].into_iter().flatten() {
                    if best > lev.get(&y).copied() { lev.insert(y, best.unwrap()); moved = true; }
                }
            }
            if !moved { return lev }
        }
    }

    /// The keys with which P signs as `f`: of each line's last set, those it holds, where that covers what it goes by.
    fn signs(&self, p: Tid, f: Tid, l: Role, m: &Model) -> Option<BTreeSet<KeyId>> {
        if f < 20 { return (f == p).then(|| [p].into()) }
        let [own, all] = m.tips(f);
        let of = |t: &[(Id, Keys)]| t.iter().filter_map(|t| acting_key(t.1, l)).collect::<BTreeSet<_>>();
        let (own, all, n) = (of(&own), of(&all), &self.n[&p]);
        (!own.is_empty() && own.is_subset(&n.opened)).then(|| all.union(&own).filter(|k| n.opened.contains(k)).copied().collect())
    }

    /// How P may act on `x` at `l`, itself first.
    fn ways(&self, p: Tid, x: Tid, l: Role, m: &Model, lev: &BTreeMap<Tid, Role>, on: &mut BTreeSet<Tid>) -> Vec<Way> {
        let mut out = vec![];
        for (h, r) in self.roles_in(m, x) {
            if r < l || lev.get(&h) < Some(&l) { continue }
            let Some(keys) = self.signs(p, h, l, m) else { continue };
            let Some(y) = Net::behind(h) else { out.push((h, keys, None)); continue };
            if on.insert(y) {
                if let Some((g, k, inner)) = self.ways(p, y, l, m, lev, on).into_iter().next() {
                    out.push((h, keys, Some(Inner { on: y, by: g, keys: k, inner: inner.map(Box::new) })));
                }
                on.remove(&y);
            }
        }
        out.sort_by_key(|w| w.0 != p);
        out
    }

    /// The commits, but successions, of which every part and word is its author's, or content counts, as P reads.
    fn counts(&self, p: Tid) -> Set {
        let m = self.model(p);
        let hidden = m.hidden();
        let texts = m.contents();
        self.n[&p].v.held.keys().copied().filter(|&i| self.w.on(i).is_some() && !hidden.contains(&i) && !self.is_text(i) || texts.get(&(i, 0)).is_some_and(|t| t.0.contains(&Write))).collect()
    }
    fn is_text(&self, i: Id) -> bool { self.w.parts(i).iter().any(|p| matches!(p, Piece::Content { .. })) }

    fn push(&mut self, p: Tid, c: Commit, inner: Option<Inner>, seals: Vec<Seal>, level: Role) -> Id {
        self.w.commits.push(c);
        self.rec.push(Rec { who: p, inner, seals, level, causes: Set::new() });
        let i = self.w.commits.len() - 1;
        self.log.push(self.describe(i));
        self.hear(p, &[i]);
        i
    }
    fn write(&mut self, p: Tid, x: Tid, way: Way, l: Role, parts: Vec<Piece>, names: Set, against: Set, seals: Vec<Seal>) -> Id {
        self.now += 1;
        let c = Commit { author: way.0, keys: way.1, ts: self.now, kind: Kind::On { on: x, parts, names, against } };
        self.push(p, c, way.2, seals, l)
    }
    fn way(&self, p: Tid, x: Tid, l: Role) -> Option<Way> {
        let m = self.model(p);
        let lev = self.levels(p, &m);
        self.ways(p, x, l, &m, &lev, &mut BTreeSet::new()).into_iter().next()
    }

    /// What a lowering of `h` on `x`, or its leave, lists.
    fn list(&self, p: Tid, h: Tid, x: Tid) -> Set {
        let n = &self.n[&p];
        let mut out: Set = n.v.held.keys().copied().filter(|&c| self.w.commits[c].author == h && self.w.on(c).is_none_or(|y| y == x)).collect();
        for c in out.clone() {
            for i in self.w.parts(c) { if let Piece::Grant { list: Some(l), .. } = i { out.extend(l.iter().filter(|c| n.v.held.contains_key(c))) } }
        }
        let (hidden, goes, vs) = { let m = self.model(p); (m.hidden(), m.goes_by(), m.verdicts(false)) };
        // (nor what holds acts, all of them fallen)
        let fell = |c: &Id| vs.keys().any(|i| i.0 == *c) && vs.iter().filter(|x| x.0 .0 == *c).all(|x| !x.1.iter().flatten().any(|b| b.0));
        out.retain(|c| !hidden.contains(c) && !fell(c) && (self.w.on(*c).is_some() || goes.contains(c)));
        out
    }

    fn grant(&mut self, p: Tid, x: Tid, h: Tid, role: Role) -> bool {
        let m = self.model(p);
        let lev = self.levels(p, &m);
        let had = self.roles_in(&m, x).get(&h).copied().unwrap_or(Role::None);
        let Some(way) = self.ways(p, x, Admin, &m, &lev, &mut BTreeSet::new()).into_iter().next() else { return false };
        if had == role || h == way.0 { return false }
        let list = (role < had).then(|| self.list(p, h, x));
        // (the seeds a new role takes: added after, by whoever holds them)
        self.write(p, x, way, Admin, vec![Piece::Grant { actor: h, role, flag: false, list }], Set::new(), Set::new(), vec![]);
        true
    }
    fn leave(&mut self, p: Tid, x: Tid) -> bool {
        // (whatever its role, by the admin key)
        let way = {
            let m = self.model(p);
            let lev = self.levels(p, &m);
            self.ways(p, x, Read, &m, &lev, &mut BTreeSet::new()).into_iter().filter(|w| lev.get(&w.0) == Some(&Admin)).find_map(|w| Some((w.0, self.signs(p, w.0, Admin, &m)?, w.2)))
        };
        let Some(way) = way else { return false };
        let list = Some(self.list(p, way.0, x));
        let a = way.0;
        self.write(p, x, way, Admin, vec![Piece::Grant { actor: a, role: Role::None, flag: false, list }], Set::new(), Set::new(), vec![]);
        true
    }
    fn text(&mut self, p: Tid, x: Tid) -> bool {
        let Some(way) = self.way(p, x, Write) else { return false };
        self.write(p, x, way, Write, vec![Piece::Content { needs: Write }], Set::new(), Set::new(), vec![]);
        true
    }

    // ---- by itself ----

    /// Words P has to say; whether it said any.
    fn words(&mut self, p: Tid) -> bool {
        if !self.how.words { return false }
        for x in self.n[&p].scope.clone() {
            for l in [Admin, Write] {
                let m = self.model(p);
                let lev = self.levels(p, &m);
                let ways = self.ways(p, x, l, &m, &lev, &mut BTreeSet::new());
                let held = self.n[&p].v.held.clone();
                let on: Vec<Id> = held.keys().copied().filter(|&c| self.w.on(c) == Some(x) && (l == Admin || self.is_text(c) || self.w.parts(c).is_empty())).collect();
                let beside = |c: Id, f: Tid| f >= 20 && {
                    let [own, all] = m.tips(f);
                    let of = |l: &[(Id, Keys)]| l.iter().flat_map(|t| [t.1 .0, Some(t.1 .1)]).flatten().collect::<BTreeSet<_>>();
                    let (own, all) = (of(&own), of(&all));
                    self.w.commits[c].keys.iter().any(|k| all.contains(k)) && !self.w.commits[c].keys.iter().any(|k| own.contains(k))
                };
                let goes = m.goes_by();
                let roles = self.roles_in(&m, x);
                let may = |a: Tid, f: Tid| a == f || roles.get(&a) >= Some(&l);
                let counts = self.counts(p);
                let takings: Vec<Id> = held.keys().copied().filter(|&s| match self.w.on(s) {
                    None => goes.contains(&s),
                    Some(y) => y == x && m.stood().iter().any(|t| t.0 == s) && self.w.parts(s).iter().any(|a| matches!(a, Piece::Grant { list: Some(_), .. })),
                }).collect();
                let mut say: BTreeMap<Set, Set> = BTreeMap::new();
                for &c in &on {
                    let f = self.w.commits[c].author;
                    let mut against = Set::new();
                    for &s in takings.iter().filter(|&&s| s != c) {
                        let com = &self.w.commits[s];
                        let next = self.w.on(s).is_none();
                        if next && com.author != f || !next && !matches!(self.w.parts(s)[0], Piece::Grant { actor, .. } if actor == f) || !next && com.ts < self.w.commits[c].ts { continue }
                        if !next && self.w.parts(s).iter().any(|a| matches!(a, Piece::Grant { list: Some(l), .. } if l.contains(&c))) { continue }
                        // somebody says so already: one whose word stands with it
                        let said = held.keys().any(|&v| matches!(&self.w.commits[v].kind, Kind::On { on, names, against, .. } if *on == x && names.contains(&c) && against.contains(&s)) && counts.contains(&v) && may(self.w.commits[v].author, f));
                        if said { continue }
                        let in_time = held[&c] < held[&s] && held[&c] <= com.ts && (counts.contains(&c) || self.n[&p].had.contains(&c));
                        // (while a rival's end stands, nothing for what is signed with its keys: each side would speak for the other's words)
                        let mine = next && !beside(c, f) && (self.rec[c].who == p || self.known_in(p, c, &m, &lev) == Some(true));
                        // (one made by keys after s needs none)
                        if (in_time || mine) && self.asks(&m, c, s) { against.insert(s); }
                    }
                    for s in against { say.entry([s].into()).or_default().insert(c); }
                }
                // nothing to say for what is hidden, and nobody has spoken
                if self.how.empty && l == Admin {
                    for &s in &goes {
                        if say.contains_key(&Set::from([s])) { continue }
                        let f = self.w.commits[s].author;
                        let old = !m.answered(s, x, Admin) && on.iter().any(|&c| self.w.commits[c].author == f && !counts.contains(&c) && self.asks(&m, c, s));
                        if old { say.insert([s].into(), Set::new()); }
                    }
                }
                for (against, names) in say {
                    // (first by an actor whose word stands for who had nothing in time too)
                    let empty = names.is_empty();
                    let mut tried: Vec<(bool, Way, Set)> = vec![];
                    for way in &ways {
                        // (nor by who is spoken against by it)
                        let own = against.iter().any(|&s| self.w.parts(s).iter().any(|a| matches!(a, Piece::Grant { actor, .. } if *actor == way.0)));
                        if own { continue }
                        // (nor for what takes its own role)
                        let names: Set = names.iter().copied().filter(|&c| !self.w.parts(c).iter().any(|a| matches!(a, Piece::Grant { actor, role: Role::None | Read, .. } if *actor == way.0))).collect();
                        if names.is_empty() && !empty { continue }
                        // the word is to do something: some of it counts by it that would not, or it answers
                        let c = Commit { author: way.0, keys: way.1.clone(), ts: self.now + 1, kind: Kind::On { on: x, parts: vec![], names: names.clone(), against: against.clone() } };
                        let mut w = self.w.clone();
                        w.commits.push(c);
                        let mut v = self.n[&p].v.clone();
                        v.held.insert(self.w.commits.len(), self.now + 1);
                        if Model::new(&w, &v).hidden().contains(&self.w.commits.len()) { continue }
                        let after = Model::new(&w, &v);
                        let next: Vec<Id> = against.iter().copied().filter(|&s| self.w.on(s).is_none()).collect();
                        let alone = !next.iter().all(|&s| after.answered(s, x, l));
                        // (one that names nothing is said only to answer)
                        if names.is_empty() && alone { continue }
                        tried.push((alone, way.clone(), names));
                    }
                    tried.sort_by_key(|t| t.0);
                    if let Some((_, way, names)) = tried.into_iter().next() {
                        self.write(p, x, way, l, vec![], names, against, vec![]);
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Whether succession or lowering `s` asks something of `c`: `c` is signed with a key that `s` replaced on its line.
    fn asks(&self, m: &Model, c: Id, s: Id) -> bool {
        if self.w.on(s).is_some() { return true }
        m.asks_of(c, s, if self.is_text(c) || self.w.parts(c).is_empty() { Write } else { Admin })
    }

    fn sealed(&self, p: Tid, key: KeyId) -> Vec<Seal> {
        self.n[&p].v.held.keys().flat_map(|&i| self.rec[i].seals.iter()).filter(|s| s.key == key).cloned().collect()
    }
    /// The keys an actor has now, for a level, as P reads.
    fn current(&self, m: &Model, g: Tid, l: Role) -> BTreeSet<KeyId> {
        if g < 20 { return [g].into() }
        m.tips(g)[0].iter().filter_map(|t| acting_key(t.1, l)).collect()
    }
    /// What key `k` leads back to.
    fn leads(&self, p: Tid, k: KeyId) -> BTreeSet<KeyId> {
        let (mut out, mut todo) = (BTreeSet::new(), vec![k]);
        while let Some(k) = todo.pop() {
            if out.insert(k) { todo.extend(self.sealed(p, k).iter().map(|s| s.by)); }
        }
        out
    }

    /// Whether actor `g` is left out: one of its keys, of whatever level, leads back to one of `old`.
    fn leads_to(&self, p: Tid, m: &Model, g: Tid, old: &BTreeSet<KeyId>) -> bool {
        g >= 20 && [Admin, Write].iter().flat_map(|&l| self.current(m, g, l)).any(|b| !self.leads(p, b).is_disjoint(old))
    }

    /// Replaces keys of `f` where they are due, or `at_once`; whether it did.
    fn replace(&mut self, p: Tid, i: usize) -> bool {
        let (f, a) = (F[i], A[i]);
        if !self.n[&p].scope.contains(&a) { return false }
        let m = self.model(p);
        // (nor where the thing behind it is pending, or one behind that)
        let pends = m.undecided();
        if pends.contains(&a) || pends.contains(&A[0]) && a == A[1] && self.roles_in(&m, a).get(&p).is_none() { return false }
        let lev = self.levels(p, &m);
        let roles = self.roles_in(&m, a);
        let [own, mut all] = m.tips(f);
        // (one that it does not come to, and that something here is against but not surely, is the other side's)
        let beside = |t: &(Id, Keys)| {
            let lacks = |s: &Seal| roles.get(&s.to) < Some(&s.level) && self.may_have(&m, a, s.to, s.level);
            let out = |i: Id| i != FIRST && self.n[&p].v.out.contains(&i) && self.may_be_in(p, i, &m, &lev);
            [Admin, Write].iter().filter_map(|&l| acting_key(t.1, l)).flat_map(|k| self.sealed(p, k)).any(|s| lacks(&s)) || out(t.0) || out(m.base_of(f, t.0))
        };
        match self.how.left {
            None if self.how.sides => all.retain(|t| own.contains(t) || !beside(t)),
            None => {}
            Some(true) => { let near = m.near(f); all.retain(|t| own.contains(t) || near.contains(&t.0)) }
            Some(false) => { let v = View { aside: self.aside(p), ..self.n[&p].v.clone() }; let near = Model::new(&self.w, &v).near(f); all.retain(|t| own.contains(t) || near.contains(&t.0)) }
        }
        // (who made an end and is out hands it over to the one of those still in)
        let mine = |t: &&(Id, Keys)| t.0 != FIRST && t.1 .0.is_some_and(|k| self.n[&p].opened.contains(&k)) && self.rec[t.0].who == p && self.n[&p].v.out.contains(&t.0) && (!self.how.sides || !self.may_be_in(p, t.0, &m, &lev));
        let rest: Vec<&(Id, Keys)> = all.iter().filter(|t| !self.n[&p].v.out.contains(&t.0) && t.0 != FIRST).collect();
        // (within one admin set that leads round)
        let apart = |t: &(Id, Keys), y: &(Id, Keys)| !self.how.bases || m.base_of(f, t.0) != m.base_of(f, y.0);
        if let (true, Some(t), [y]) = (self.how.hands, all.iter().find(|t| mine(t) && rest.iter().all(|y| apart(t, y))).cloned(), &rest[..]) {
            let (names, keys, y) = (Set::from([t.0]), y.1, y.0);
            self.now += 1;
            self.w.to.insert(self.w.commits.len(), y);
            let c = Commit { author: f, keys: [t.1 .0.unwrap()].into(), ts: self.now, kind: Kind::Next(Some(keys), names) };
            self.push(p, c, None, vec![], Admin);
            return true;
        }
        let Some(&level) = lev.get(&a) else { return false };
        let opened = &self.n[&p].opened;
        let out = &self.n[&p].v.out;
        if own.len() != 1 && !own.iter().all(|t| acting_key(t.1, Write).is_some_and(|k| opened.contains(&k))) { return false }
        // (sealed to who is out, or to a key that is current on no line; or made by who is out)
        let bad = |t: &(Id, Keys), l: Role| {
            let k = acting_key(t.1, l).unwrap();
            self.sealed(p, k).iter().any(|s| s.level == l && (roles.get(&s.to) < Some(&l) || s.to >= 20 && !m.tips(s.to)[1].iter().any(|t| acting_key(t.1, l) == Some(s.by)))) || t.0 != FIRST && out.contains(&t.0)
        };
        let live: Vec<&(Id, Keys)> = all.iter().filter(|t| own.contains(t) || level == Admin && t.1 .0.is_some_and(|k| opened.contains(&k))).collect();
        // (rivals are replaced by who made the latest: of admin sets where the ends are of several, else of the write sets)
        let later = |l: Role, base: Id| self.how.joins && {
            let bases: Set = all.iter().map(|t| m.base_of(f, t.0)).collect();
            let of: Set = if l == Admin && self.how.bases && bases.len() > 1 { bases } else { all.iter().map(|t| t.0).filter(|&t| l == Admin || m.base_of(f, t) == base).collect() };
            let made: Vec<Id> = of.into_iter().filter(|&t| t != FIRST && !out.contains(&t)).collect();
            made.len() > 1 && made.iter().max_by_key(|&&s| (self.w.commits[s].ts, s)).is_some_and(|&s| self.rec[s].who == p)
        };
        // (one who writes only: in each admin's set by itself, on lines it does not go by too, but those of who is out)
        let made_in = |t: &(Id, Keys)| !out.contains(&t.0) && !out.contains(&m.base_of(f, t.0));
        let beside = |t: &&(Id, Keys)| made_in(t) && level == Write && !own.contains(t) && acting_key(t.1, Write).is_some_and(|k| opened.contains(&k)) && bad(t, Write);
        if let Some(t) = all.iter().find(beside).cloned() {
            if let Some(way) = self.ways(p, a, Write, &m, &lev, &mut BTreeSet::new()).into_iter().next() {
                let (k, now) = (self.fresh, self.now + 1);
                let seals = roles.iter().filter(|x| *x.1 >= Write).flat_map(|(&g, _)| self.current(&m, g, Write).into_iter().take(1).map(move |by| Seal { key: k, to: g, by, level: Write })).collect();
                self.fresh += 1;
                self.now = now;
                self.push(p, Commit { author: f, keys: [t.1 .1].into(), ts: now, kind: Kind::Next(Some(Keys(None, k, k)), [t.0].into()) }, Some(Inner { on: a, by: way.0, keys: way.1, inner: way.2.map(Box::new) }), seals, Write);
                let s = self.w.commits.len() - 1;
                self.note_causes(p, s, a, &[t], &roles);
                self.n.get_mut(&p).unwrap().opened.insert(k);
                return true;
            }
        }
        // (who holds the admin key makes an admin succession)
        let admin = level == Admin && own.iter().any(|t| t.1 .0.is_some_and(|k| opened.contains(&k)));
        let bad = |t: &(Id, Keys), l: Role| bad(t, l) || l == Admin && bad(t, Write);
        for l in [if admin { Admin } else { Write }] {
            if level < l || !(live.iter().any(|t| bad(t, l)) || later(l, m.base_of(f, own.first().map_or(FIRST, |t| t.0)))) { continue }
            // each set that ends a line, whose key it holds; the one it follows its own
            let mut of: Vec<(Id, Keys)> = all.iter().filter(|t| acting_key(t.1, l).is_some_and(|k| opened.contains(&k))).cloned().collect();
            let Some(first) = own.iter().find(|t| of.contains(t)).cloned() else { continue };
            if !admin { of.retain(|t| t.1 .0 == first.1 .0); }
            if of.len() < 2 && !live.iter().any(|t| bad(t, l)) { continue }
            let names: Set = of.iter().map(|t| t.0).collect();
            let keys: BTreeSet<KeyId> = of.iter().filter_map(|t| acting_key(t.1, l)).collect();
            let Some(way) = self.ways(p, a, l, &m, &lev, &mut BTreeSet::new()).into_iter().next() else { continue };
            let gone: BTreeSet<KeyId> = of.iter().flat_map(|t| [acting_key(t.1, Write), acting_key(t.1, Admin).filter(|_| admin)]).flatten().collect();
            let (k, now) = (self.fresh, self.now + 1);
            let new = Keys(admin.then_some(k), k + 1, k + 1);
            let mut seals = vec![];
            for (l, key) in [(Admin, new.0), (Write, Some(new.1))] {
                let Some(key) = key else { continue };
                for (&g, _) in roles.iter().filter(|x| *x.1 >= l) {
                    let by = self.current(&m, g, l);
                    if self.leads_to(p, &m, g, &gone) { continue }
                    seals.extend(by.iter().take(1).map(|&by| Seal { key, to: g, by, level: l }));
                }
            }
            // (those that who is out made)
            let puts: Set = if self.how.puts { of.iter().filter(|t| t.0 != first.0 && (!made_in(t) || self.how.unknown && self.rec[t.0 % self.rec.len()].who != p && (t.0 + p as usize) % 3 == 0)).map(|t| t.0).collect() } else { Set::new() };
            self.fresh += 2;
            self.now = now;
            if !puts.is_empty() { self.w.puts.insert(self.w.commits.len(), puts); }
            self.push(p, Commit { author: f, keys, ts: now, kind: Kind::Next(Some(new), names) }, Some(Inner { on: a, by: way.0, keys: way.1, inner: way.2.map(Box::new) }), seals, l);
            let s = self.w.commits.len() - 1;
            self.note_causes(p, s, a, &of, &roles);
            self.n.get_mut(&p).unwrap().opened.extend(new.0.into_iter().chain([new.1]));
            return true;
        }
        // seals that some lack, by who holds the key, of the ends it comes to
        let mut seals = vec![];
        for t in &own {
            for l in [Admin, Write] {
                let Some(key) = acting_key(t.1, l).filter(|k| opened.contains(k) && level >= l) else { continue };
                let there = self.sealed(p, key);
                for (&g, _) in roles.iter().filter(|x| *x.1 >= l) {
                    let by = self.current(&m, g, l);
                    if there.iter().any(|s| s.to == g && by.contains(&s.by)) || self.leads_to(p, &m, g, &t.1 .0.into_iter().chain([t.1 .1]).collect()) { continue }
                    seals.extend(by.iter().take(1).map(|&by| Seal { key, to: g, by, level: l }));
                }
            }
        }
        if seals.is_empty() { return false }
        let Some(way) = self.ways(p, a, Write, &m, &lev, &mut BTreeSet::new()).into_iter().next() else { return false };
        self.write(p, a, way, Write, vec![], Set::new(), Set::new(), seals);
        true
    }

    /// All it has to do by itself; whether it comes to an end, and whether it did anything.
    fn alone(&mut self, p: Tid) -> Result<bool, String> {
        for k in 0..40 {
            if self.w.commits.len() > self.most { return Err("(left off, too many commits)".into()) }
            if !(self.words(p) || self.replace(p, 0) || self.replace(p, 1)) { return Ok(k > 0) }
        }
        Err("one node goes on without end".into())
    }

    fn sync(&mut self, p: Tid, q: Tid) -> bool {
        let ids: Vec<Id> = self.n[&q].v.held.keys().copied().collect();
        self.hear(p, &ids)
    }
    fn all_hear(&mut self, live: &[Tid]) {
        while live.iter().flat_map(|&p| live.iter().map(move |&q| (p, q))).collect::<Vec<_>>().into_iter().fold(false, |a, (p, q)| self.sync(p, q) || a) {}
    }
    fn settle(&mut self, live: &[Tid], r: &mut Rng) -> Result<(), String> {
        for round in 0..14 {
            self.all_hear(live);
            // some act at once, not having heard of each other
            let mut did = false;
            let some: Vec<Tid> = if round % 2 == 0 { live.iter().copied().filter(|_| pick(r, 2) == 0).collect() } else { vec![] };
            for &p in if some.is_empty() { live } else { &some } {
                did |= self.alone(p)?;
                if some.is_empty() { self.all_hear(live); }
            }
            if !did && some.is_empty() { return Ok(()) }
        }
        Err("never at rest".into())
    }

    /// What P reads on T: roles, and the texts that count.
    fn reading(&self, p: Tid) -> (BTreeMap<Tid, Role>, Set) {
        let m = self.model(p);
        (self.roles_in(&m, T), self.counts(p).into_iter().filter(|&c| self.is_text(c) && self.w.on(c) == Some(T)).collect())
    }
    /// Whether P is shown a fork, or asked.
    fn shown(&self, p: Tid) -> bool {
        let m = self.model(p);
        !m.forks().is_empty() || !m.read().s.decided.is_empty() || !m.key_forks().is_empty()
    }
    /// One who comes new to T, and takes all at once.
    fn new_one(&mut self, live: &[Tid]) -> (BTreeMap<Tid, Role>, Set, bool) {
        let p = 19;
        let n = Node { v: View::default(), scope: [T].into(), opened: BTreeSet::new(), had: Set::new() };
        self.n.insert(p, n);
        let ids: Vec<Id> = (0..self.w.commits.len()).filter(|i| live.iter().any(|q| self.n[q].v.held.contains_key(i))).collect();
        self.hear(p, &ids);
        let (a, b) = self.reading(p);
        let asked = self.shown(p) || self.model(p).matters().contains(&T);
        self.n.remove(&p);
        (a, b, asked)
    }
}

fn acting_key(k: Keys, l: Role) -> Option<KeyId> {
    if l == Admin { k.0 } else { Some(k.1) }
}

/// The things and who has what on them in the beginning, all heard.
fn begin(r: &mut Rng, how: How, loops: bool) -> Net {
    let people = 3 + pick(r, 2) as Tid;
    let some = |r: &mut Rng| [Write, Admin, Admin][pick(r, 3)];
    let mut on: Vec<(Tid, Vec<(Tid, Role)>)> = vec![(A[0], (2..=people).filter_map(|p| (pick(r, 3) > 0).then(|| (p, some(r)))).collect()), (A[1], (1..=people).filter_map(|p| (pick(r, 3) == 0).then(|| (p, some(r)))).collect()), (T, (1..=people).filter_map(|p| (pick(r, 4) == 0).then(|| (p, some(r)))).collect())];
    if loops { on[0].1.push((F[1], some(r))); }
    start(people, how, on)
}

fn start(people: Tid, how: How, on: Vec<(Tid, Vec<(Tid, Role)>)>) -> Net {
    let mut s = Net::new(people, how);
    for n in s.n.values_mut() { n.scope = [A[0], A[1], T].into(); }
    for (x, l) in on {
        let mint = s.w.things[&x];
        let first = |f: Tid, l: Role| if f < 20 { f } else { acting_key(s.w.actors[&f], l).unwrap() };
        let seals = Net::actor_of(x).map(|f| l.iter().copied().chain([(mint, Admin)]).flat_map(|(g, r)| [Admin, Write].into_iter().filter(move |&l| l <= r).map(move |l| (g, l))).map(|(g, l)| Seal { key: first(f, l), to: g, by: first(g, l), level: l }).collect()).unwrap_or_default();
        let c = Commit { author: mint, keys: [first(mint, Admin)].into(), ts: 1, kind: Kind::On { on: x, parts: l.iter().map(|&(actor, role)| Piece::Grant { actor, role, flag: false, list: None }).collect(), names: Set::new(), against: Set::new() } };
        s.w.commits.push(c);
        s.rec.push(Rec { who: 0, inner: None, seals, level: Admin, causes: Set::new() });
        let i = s.w.commits.len() - 1;
        s.log.push(s.describe(i));
    }
    for p in 1..=people { s.hear(p, &[0, 1, 2]); }
    // (each syncs what it has a role on, and through that)
    for p in 1..=people {
        let m = s.model(p);
        let lev = s.levels(p, &m);
        let scope: BTreeSet<Tid> = [A[0], A[1], T].into_iter().filter(|x| lev.contains_key(x)).collect();
        let n = s.n.get_mut(&p).unwrap();
        n.v.held.retain(|i, _| scope.contains(&[A[0], A[1], T][*i]));
        n.scope = scope;
    }
    s
}

/// People on the thing behind F, P1 its mint admin.
fn behind(l: &[(Tid, Role)], how: How) -> Net {
    start(1 + l.len() as Tid, how, vec![(A[0], l.to_vec()), (A[1], vec![]), (T, vec![])])
}
fn ends(s: &Net, p: Tid) -> usize { s.model(p).tips(F[0])[1].len() }

/// Two admins each replaced the keys apart, and a writer then the write keys of each: both ends are its own, and it may make no admin
/// set. Who made the latest admin set ends it.
#[test]
fn who_made_the_latest_admin_set_ends_a_fork() {
    let run = |how: How| {
        let mut s = behind(&[(2, Admin), (3, Write), (4, Write), (5, Write)], how);
        for p in [1, 2] { assert!(s.grant(p, A[0], 4, Role::None)); s.alone(p).unwrap(); }
        assert!(s.leave(5, A[0]));
        for p in [1, 2, 5] { s.sync(3, p); }
        s.alone(3).unwrap();
        assert_eq!((ends(&s, 3), s.rec.iter().filter(|r| r.who == 3).count() >= 2), (2, true), "{}", s.log.join("\n"));
        s.settle(&[1, 2, 3], &mut Rng::thread(1, 1)).unwrap();
        ends(&s, 1)
    };
    assert_eq!((run(HOW), run(How { bases: false, ..HOW })), (1, 2));
}

/// A writer made a write set, was made admin, and left; another writer made one of the same admin set apart. Handed over to that, both are
/// replaced: it leads round, and it would hand over again without end.
#[test]
fn none_is_handed_over_within_one_admin_set() {
    let run = |how: How| {
        let mut s = behind(&[(2, Write), (3, Write), (4, Write)], how);
        assert!(s.leave(4, A[0]));
        for p in [2, 3] { s.sync(p, 4); s.alone(p).unwrap(); }
        assert!(s.grant(1, A[0], 2, Admin));
        s.alone(1).unwrap();
        s.sync(2, 1);
        assert!(s.leave(2, A[0]));
        s.sync(2, 3);
        assert_eq!(ends(&s, 2), 2, "{}", s.log.join("\n"));
        s.alone(2)
    };
    assert!(run(HOW).is_ok());
    assert!(run(How { bases: false, ..HOW }).is_err());
}

/// Two admins revoke each other, and of two more each heard another first, so it is on that one's side. One of them replaces the keys for a
/// reason of its own: each then finds the last ones sealed to somebody who is out for it.
#[test]
fn two_sides_of_a_fork_come_to_rest() { for how in [HOW, LEFT] { two_sides(how) } }
fn two_sides(how: How) {
    let mut s = behind(&[(2, Admin), (3, Admin), (4, Admin), (5, Write)], how);
    for (p, q) in [(1, 2), (2, 1)] { assert!(s.grant(p, A[0], q, Role::None)); s.alone(p).unwrap(); }
    s.sync(3, 1);
    s.sync(4, 2);
    s.sync(3, 2);
    assert!(s.grant(3, A[0], 5, Role::None));
    s.alone(3).unwrap();
    // (without the rule one more succession each time either hears the other)
    let made = |s: &Net| s.w.commits.iter().filter(|c| c.author == F[0] && matches!(c.kind, Kind::Next(..))).count();
    let mut w = Net { how: How { sides: false, left: None, ..HOW }, ..s.clone() };
    let was = made(&w);
    for (p, q) in [(4, 3), (3, 4)] { w.sync(p, q); w.alone(p).unwrap(); }
    assert_eq!(made(&w), was + 2, "control");
    s.settle(&[3, 4], &mut Rng::thread(1, 1)).unwrap();
    // (the one P5's going asks for on the other side)
    assert_eq!((ends(&s, 3), ends(&s, 4), made(&s)), (2, 2, was + 1), "{}", s.log.join("\n"));
    // one side revokes the other again, and that ends the fork: its keys are surely amiss, and go with the next succession
    let (way, list) = (s.way(3, A[0], Admin).unwrap(), s.list(3, 2, A[0]));
    s.write(3, A[0], way, Admin, vec![Piece::Grant { actor: 2, role: Role::None, flag: false, list: Some(list) }], Set::new(), Set::new(), vec![]);
    for p in [4, 3, 4, 3] { s.all_hear(&[3, 4]); s.alone(p).unwrap(); }
    assert_eq!((ends(&s, 3), ends(&s, 4)), (1, 1), "{}", s.log.join("\n"));
}

const LEFT: How = How { left: Some(true), ..HOW };

/// Whether the end that one outside goes by, who takes `first` and then all, is one of which P2 opens the keys.
fn open_to_2(s: &mut Net, first: &[Id]) -> bool {
    s.n.insert(18, Node { v: View::default(), scope: BTreeSet::new(), opened: BTreeSet::new(), had: Set::new() });
    s.hear(18, first);
    let all: Vec<Id> = (0..s.w.commits.len()).collect();
    s.hear(18, &all);
    let l = s.model(18).tips(F[0])[0].clone();
    s.n.remove(&18);
    s.open(2);
    l.iter().all(|t| s.n[&2].opened.contains(&t.1 .1))
}

/// P3 revokes P4, not having heard that P1 revokes P2; P2 made a revoke of P1 before, and shows it to P1 after that. P1 hears of P3's end. Then P3
/// comes back, on the side of P1 (`Some(1)`), of P2, or not at all, and goes on: it revokes P5. Then who is on the side of P1 (or of P2, `ends`)
/// revokes the other again. Whether P2 has the keys of who had P3's end first, before P3 is back and after each; what F's ends are at P1 and P3 at
/// last, and how many successions were made.
fn left_open(how: How, back: Option<Tid>, ends_by: Tid) -> Result<(Vec<bool>, usize, usize, usize, String), String> {
    let mut s = behind(&[(2, Admin), (3, Admin), (4, Write), (5, Write)], how);
    assert!(s.grant(3, A[0], 4, Role::None));
    s.alone(3)?;
    let first: Vec<Id> = s.n[&3].v.held.keys().copied().collect();
    s.sync(2, 3);
    let made = s.w.commits.len();
    assert!(s.grant(2, A[0], 1, Role::None));
    assert!(s.grant(1, A[0], 2, Role::None));
    let r1 = s.w.commits.len() - 1;
    s.alone(1)?;
    s.hear(1, &[made]);
    s.sync(1, 3);
    s.alone(1)?;
    let mut open = vec![open_to_2(&mut s, &first)];
    if let Some(side) = back {
        s.hear(3, &[if side == 1 { r1 } else { made }]);
        s.sync(3, 1);
        s.settle(&[1, 3], &mut Rng::thread(1, 1)).map_err(|e| format!("{e}, P3 back\n{}", s.log.join("\n")))?;
        open.push(open_to_2(&mut s, &first));
        assert!(s.grant(3, A[0], 5, Role::None), "P3 is an admin still");
        s.alone(3)?;
        s.settle(&[1, 3], &mut Rng::thread(1, 1)).map_err(|e| format!("{e}, P3 having revoked P5\n{}", s.log.join("\n")))?;
        open.push(open_to_2(&mut s, &first));
        let (p, out) = if ends_by == 1 { (1, 2) } else { (3, 1) };
        if ends_by == 1 || side == 2 {
            let (way, list) = (s.way(p, A[0], Admin).unwrap(), s.list(p, out, A[0]));
            s.write(p, A[0], way, Admin, vec![Piece::Grant { actor: out, role: Role::None, flag: false, list: Some(list) }], Set::new(), Set::new(), vec![]);
            s.settle(&[1, 3], &mut Rng::thread(1, 1)).map_err(|e| format!("{e}, the fork over\n{}", s.log.join("\n")))?;
            open.push(open_to_2(&mut s, &first));
        }
    }
    Ok((open, ends(&s, 1), ends(&s, 3), s.w.commits.iter().filter(|c| matches!(c.kind, Kind::Next(..))).count(), s.log.join("\n")))
}

#[test]
#[ignore = "by hand: prints"]
fn stories_of_an_end_left_open() {
    for (name, how) in [("today", HOW), ("no pass", How { left: Some(false), ..HOW }), ("the rule", LEFT)] {
        for back in [None, Some(1), Some(2)] {
            for ends_by in [1, 2] {
                match left_open(how, back, ends_by) {
                    Ok(x) => println!("{name}, back {back:?}, ended by {ends_by}: open {:?}, ends {} {}, successions {}", x.0, x.1, x.2, x.3),
                    Err(e) => println!("{name}, back {back:?}, ended by {ends_by}: ERR {}", e.lines().next().unwrap()),
                }
            }
        }
    }
}

/// With no fork behind it, people who are in and replaced keys apart join them.
#[test]
fn honest_rivals_are_joined() {
    let mut s = behind(&[(2, Admin), (3, Write), (4, Write)], HOW);
    for (p, q) in [(1, 3), (2, 4)] { assert!(s.grant(p, A[0], q, Role::None)); s.alone(p).unwrap(); }
    s.settle(&[1, 2], &mut Rng::thread(1, 1)).unwrap();
    assert_eq!((ends(&s, 1), ends(&s, 2)), (1, 1), "{}", s.log.join("\n"));
}

/// People on the thing behind F, one of them P2, hostile: it made a revoke of one of them before that one's of it, and shows it after. They act apart,
/// in any order of hearing, and one may be gone for good. Then those left hear all: they come to rest, and where they have P2 out neither they nor one
/// outside, that heard of keys alone and bit by bit, go by an end open to it.
fn forked(seed: u64, how: How, t: &mut Tally) {
    let mut r = Rng::thread(seed, 13);
    let l: Vec<(Tid, Role)> = [(2, Admin), (3, Admin), (4, Admin), (5, Write)].into_iter().take(2 + pick(&mut r, 3)).collect();
    let mut s = behind(&l, how);
    s.most = 60;
    let live: Vec<Tid> = (1..=1 + l.len() as Tid).filter(|&p| p != 2).collect();
    let mut add = |what: &str, s: &Net, more: String| {
        let story = format!("{}\n{more}", s.log.join("\n"));
        let e = t.wrong.entry(what.into()).or_insert((0, story.clone()));
        e.0 += 1;
        if story.len() < e.1.len() { e.1 = story }
    };
    t.runs += 1;
    // one outside, that hears of keys alone, bit by bit
    s.n.insert(18, Node { v: View::default(), scope: BTreeSet::new(), opened: BTreeSet::new(), had: Set::new() });
    let mut made: Vec<Id> = vec![];
    let own = BTreeSet::<KeyId>::new();
    macro_rules! alone { ($p:expr) => { if let Err(e) = s.alone($p) { add(&e, &s, String::new()); return } } }
    // each of some acts apart; P2 has made a revoke of one of them before that one's of it, and shows it to whom it likes
    let x = live[pick(&mut r, live.len())];
    let others: Vec<Tid> = live.iter().copied().filter(|&p| p != x).collect();
    let act = |s: &mut Net, r: &mut Rng, p: Tid| {
        let q = live[pick(r, live.len())];
        if pick(r, 3) > 0 { s.grant(p, A[0], q, Role::None) } else { s.grant(p, A[0], q, [Write, Admin][pick(r, 2)]) }
    };
    for &p in &others {
        if pick(&mut r, 3) > 0 && act(&mut s, &mut r, p) { alone!(p); s.sync(2, p); if pick(&mut r, 2) == 0 { s.sync(18, p); } }
    }
    let c = Commit { author: 2, keys: [2].into(), ts: s.now + 1, kind: Kind::On { on: A[0], parts: vec![Piece::Grant { actor: x, role: Role::None, flag: false, list: Some(s.n[&2].v.held.keys().copied().filter(|_| pick(&mut r, 2) == 0).collect()) }], names: Set::new(), against: Set::new() } };
    s.now += 1;
    made.push(add_made(&mut s, c));
    if s.grant(x, A[0], 2, Role::None) { alone!(x); }
    if pick(&mut r, 3) == 0 { s.sync(18, x); }
    for _ in 0..pick(&mut r, 6) {
        let (p, q) = (live[pick(&mut r, live.len())], live[pick(&mut r, live.len())]);
        match pick(&mut r, 4) {
            0 => { s.hear(p, &made); }
            1 | 2 => { s.sync(p, q); }
            _ => { act(&mut s, &mut r, p); }
        }
        alone!(p);
    }
    s.sync(18, live[pick(&mut r, live.len())]);
    // now and then one is gone for good, whose keys went out before
    let mut live = live.clone();
    if live.len() > 2 && pick(&mut r, 3) > 0 {
        let g = others[pick(&mut r, others.len())];
        s.sync(18, g);
        live.retain(|&p| p != g);
    }
    for &p in &live { s.hear(p, &made); s.sync(p, 18); }
    let end = s.settle(&live, &mut r);
    if let Err(e) = end { add(&e, &s, String::new()); return }
    if live.iter().any(|&p| !s.model(p).undecided().is_empty()) { t.asked += 1; return }
    s.sync(2, 1);
    for &p in &live { s.sync(18, p); s.sync(2, p); }
    let all_out = live.iter().all(|&p| { let m = s.model(p); s.levels(p, &m).get(&A[0]).is_none() || !s.roles_in(&m, A[0]).contains_key(&2) });
    let any_in = live.iter().any(|&p| { let m = s.model(p); s.levels(p, &m).contains_key(&A[0]) });
    if !all_out || !any_in { return }
    t.forks += 1;
    let open = |s: &Net, k: &Keys| s.n[&2].opened.contains(&k.1) || own.contains(&k.1);
    let bad = |s: &Net, i: Id| i != FIRST && s.rec[i].who == 2;
    let first = s.model(18).tips(F[0])[0].clone();
    if first.iter().all(|x| open(&s, &x.1) && !s.line_has(18, x.0, &bad)) { add("one outside goes by an honest end open to it", &s, format!("{first:?}")); return }
    for &p in &live {
        let m = s.model(p);
        if !s.levels(p, &m).contains_key(&A[0]) { continue }
        if m.tips(F[0])[0].iter().all(|x| open(&s, &x.1)) { add("one behind F goes by an end open to it", &s, format!("P{p}")); return }
    }
}
fn add_made(s: &mut Net, c: Commit) -> Id { add(s, 2, c) }
impl Net {
    /// Whether some succession on the line of end `i` at P is such.
    fn line_has(&self, p: Tid, i: Id, is: &impl Fn(&Net, Id) -> bool) -> bool {
        i != FIRST && self.model(p).line(F[0], i)[0].iter().any(|&x| is(self, x))
    }
}
#[test]
#[ignore = "by hand: a search"]
fn a_made_up_fork_leaves_no_honest_end_open() {
    let n = std::env::var("RUNS").ok().and_then(|x| x.parse().ok()).unwrap_or(500);
    for (name, how) in [("the rule", LEFT), ("today", HOW), ("no pass", How { left: Some(false), ..HOW }), ("no sides", How { sides: false, ..HOW })] {
        if std::env::var("ONLY").is_ok_and(|o| o != name) { continue }
        many(&format!("forked: {name}"), n, |i, t| forked(i, how, t));
    }
}

#[derive(Default, Debug)]
struct Tally { runs: u64, forks: u64, asked: u64, commits: usize, wrong: BTreeMap<String, (u64, String)> }

fn one(seed: u64, how: How, loops: bool, gone: bool, t: &mut Tally) {
    let mut r = Rng::thread(seed, 9);
    let mut s = begin(&mut r, how, loops);
    let people = s.n.len();
    let any = |r: &mut Rng| 1 + pick(r, people) as Tid;
    let mut bad = None;
    for _ in 0..2 + pick(&mut r, 7) {
        let (p, q, x) = (any(&mut r), any(&mut r), [A[0], A[1], T][pick(&mut r, 3)]);
        let h = if pick(&mut r, 4) == 0 && x != A[0] { F[pick(&mut r, 2)] } else { q };
        let did = match pick(&mut r, 12) {
            0..=3 => s.grant(p, x, h, Role::None),
            4 => s.grant(p, x, h, Read),
            5 => { s.grant(p, x, q, [Write, Admin][pick(&mut r, 2)]) }
            6..=8 => s.text(p, x),
            9 if pick(&mut r, 3) == 0 => s.leave(p, x),
            _ => { s.sync(p, q); false }
        };
        if did { if let Err(e) = s.alone(p) { bad = Some(e); break } }
    }
    let lost = gone.then(|| any(&mut r));
    let live: Vec<Tid> = (1..=people as Tid).filter(|&p| Some(p) != lost).collect();
    if let Some(g) = lost { let to = live[pick(&mut r, live.len())]; s.sync(to, g); }
    let bad = match bad { Some(e) => Err(e), None => s.settle(&live, &mut r) };
    t.runs += 1;
    t.commits += s.w.commits.len();
    let mut add = |what: &str, more: String| {
        let story = format!("{}\n{more}", s.log.join("\n"));
        let e = t.wrong.entry(what.into()).or_insert((0, story.clone()));
        e.0 += 1;
        if story.len() < e.1.len() { e.1 = story }
    };
    if live.iter().any(|&p| s.shown(p)) { t.forks += 1; if bad.is_err() { add("(a fork) never at rest", String::new()) } return }
    if let Err(e) = bad { add(&e, String::new()); return }
    // those who sync T still, or did
    let on: Vec<Tid> = live.iter().copied().filter(|&p| s.n[&p].scope.contains(&T) && s.levels(p, &s.model(p)).contains_key(&T)).collect();
    let l: Vec<_> = on.iter().map(|&p| (p, s.reading(p))).collect();
    let Some(a) = l.first() else { return };
    if let Some(b) = l.iter().find(|b| b.1 .0 != a.1 .0) { add("roles read apart", format!("P{}: {:?}\nP{}: {:?}", a.0, a.1, b.0, b.1)); return }
    if let Some(b) = l.iter().find(|b| b.1 .1 != a.1 .1) { add("texts read apart", format!("P{}: {:?}\nP{}: {:?}", a.0, a.1, b.0, b.1)); return }
    let a = a.clone();
    // what is still its author's to say
    for i in 0..s.w.commits.len() {
        let w = s.rec[i].who;
        if s.is_text(i) && s.w.on(i) == Some(T) && live.contains(&w) && !a.1 .1.contains(&i) {
            let m = s.model(w);
            let lev = s.levels(w, &m);
            if s.ways(w, T, Write, &m, &lev, &mut BTreeSet::new()).iter().any(|x| x.0 == s.w.commits[i].author) { add("(lost) a text whose writer is here and may write", format!("{i}")); break }
        }
    }
    let (roles, texts, asked) = s.new_one(&live);
    t.asked += u64::from(asked);
    if !asked && roles != a.1 .0 { let what = format!("P{}: {:?}\nnew: {roles:?}", a.0, a.1); let mut s2 = vec![what]; let story = format!("{}\n{}", s.log.join("\n"), s2.remove(0)); let e = t.wrong.entry("one new reads other roles".into()).or_insert((0, story.clone())); e.0 += 1; if story.len() < e.1.len() { e.1 = story } }
    else if !asked && texts != a.1 .1 { let story = format!("{}\nP{}: {:?}\nnew: {texts:?}", s.log.join("\n"), a.0, a.1); let e = t.wrong.entry("one new reads other texts".into()).or_insert((0, story.clone())); e.0 += 1; if story.len() < e.1.len() { e.1 = story } }
}

fn many(name: &str, n: u64, f: impl Fn(u64, &mut Tally) + Sync) -> Tally {
    let f = &f;
    let l: Vec<Tally> = std::thread::scope(|s| {
        let h: Vec<_> = (0..12u64).map(|k| s.spawn(move || { let mut t = Tally::default(); (k..n).step_by(12).for_each(|i| f(i, &mut t)); t })).collect();
        h.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut out = Tally::default();
    for t in l {
        out.runs += t.runs; out.forks += t.forks; out.asked += t.asked; out.commits += t.commits;
        for (k, (n, s)) in t.wrong { let e = out.wrong.entry(k).or_insert((0, s.clone())); e.0 += n; if s.len() < e.1.len() { e.1 = s } }
    }
    println!("== {name}: {} runs, {} forks, {} new ones asked, {} commits; {:?}", out.runs, out.forks, out.asked, out.commits, out.wrong.iter().map(|x| (x.0, x.1 .0)).collect::<Vec<_>>());
    if std::env::var_os("STORY").is_some() { for (k, (_, s)) in &out.wrong { println!("-- {k}\n{s}") } }
    out
}

#[test]
#[ignore = "by hand: a search"]
fn honest_people_come_to_one_reading() {
    let n = std::env::var("RUNS").ok().and_then(|x| x.parse().ok()).unwrap_or(500);
    let only = std::env::var("ONLY").ok();
    for (name, how) in [
        ("the rules", HOW),
        ("another side's are passed over", LEFT),
        ("no words", How { words: false, ..HOW }),
        ("nothing is answered", How { off: Off { answers: true, ..HOW.off }, empty: false, ..HOW }),
        ("nobody says nothing", How { empty: false, ..HOW }),
        ("nothing is put out", How { puts: false, ..HOW }),
        ("nobody hands over", How { hands: false, ..HOW }),
        ("the other side's keys are replaced too", How { sides: false, ..HOW }),
        ("the latest of any end", How { bases: false, ..HOW }),
        ("who made some is not known", How { unknown: true, ..HOW }),
        ("rivals stay", How { joins: false, ..HOW }),
    ] {
        if only.as_ref().is_some_and(|o| o != name) { continue }
        for (loops, gone) in [(false, false), (false, true), (true, false)] {
            many(&format!("{name}{}{}", if loops { ", loops" } else { "" }, if gone { ", one gone" } else { "" }), n, |i, t| one(i, how, loops, gone, t));
        }
    }
}

/// Something `bad` can sign, at any date: with every key it ever opened, and those it gives itself (`own`).
fn made_up(s: &mut Net, bad: Tid, own: &mut BTreeSet<KeyId>, r: &mut Rng) -> Id {
    let i = pick(r, 2);
    let mut opened: Vec<KeyId> = s.n[&bad].opened.union(own).copied().collect();
    opened.sort();
    let ts = 2 + pick(r, s.now as usize) as u64;
    let n = s.w.commits.len();
    let c = if pick(r, 2) == 0 {
        // a succession of F's: of any sets whose key it holds
        let f = F[i];
        let mut sets: Vec<(Id, Keys)> = vec![(FIRST, s.w.actors[&f])];
        sets.extend(s.w.commits.iter().enumerate().filter(|c| c.1.author == f).filter_map(|(j, c)| if let Kind::Next(Some(k), _) = c.kind { Some((j, k)) } else { None }));
        let write = pick(r, 3) == 0;
        let of = |k: &Keys| if write { Some(k.1) } else { k.0 };
        let may: Vec<(Id, Keys)> = sets.iter().copied().filter(|x| of(&x.1).is_some_and(|k| opened.contains(&k))).collect();
        if may.is_empty() { return made_up_on(s, bad, &opened, ts, r) }
        let l: Vec<(Id, Keys)> = (0..1 + pick(r, 2)).map(|_| may[pick(r, may.len())]).collect();
        let mut names: Set = l.iter().map(|x| x.0).collect();
        if !write { names.extend(sets.iter().filter(|x| x.1 .0.is_none() && pick(r, 3) == 0).map(|x| x.0)); }
        if pick(r, 3) == 0 { let p = names.iter().copied().filter(|_| pick(r, 2) == 0).collect(); s.w.puts.insert(n, p); }
        if pick(r, 6) == 0 && !write { let t = sets[pick(r, sets.len())].0; s.w.to.insert(n, t); }
        let k = s.fresh;
        s.fresh += 2;
        own.extend([k, k + 1]);
        Commit { author: f, keys: l.iter().filter_map(|x| of(&x.1)).collect(), ts, kind: Kind::Next(Some(Keys((!write).then_some(k), k + 1, k + 1)), names) }
    } else {
        return made_up_on(s, bad, &opened, ts, r);
    };
    let i = add(s, bad, c);
    // (now and then it shares the keys with all, so that who replaces them may take this for one of theirs)
    if let (Kind::Next(Some(k), _), true) = (&s.w.commits[i].kind, pick(r, 2) == 0) {
        let people: Vec<Tid> = s.n.keys().copied().collect();
        let l = [(Admin, k.0), (Write, Some(k.1))].into_iter().filter_map(|(l, k)| Some((l, k?)));
        s.rec[i].seals = l.flat_map(|(level, key)| people.iter().map(move |&p| Seal { key, to: p, by: p, level })).collect();
    }
    i
}
fn add(s: &mut Net, bad: Tid, c: Commit) -> Id {
    s.w.commits.push(c);
    // (it says it is who made it, as itself)
    s.rec.push(Rec { who: bad, inner: None, seals: vec![], level: Admin, causes: Set::new() });
    let i = s.w.commits.len() - 1;
    let more = s.describe(i);
    s.log.push(format!("made up {more}"));
    i
}
fn made_up_on(s: &mut Net, bad: Tid, opened: &[KeyId], ts: u64, r: &mut Rng) -> Id {
    let on = [A[0], A[1], T][pick(r, 3)];
    let author = [bad, F[0], F[1]][pick(r, 3)];
    let n = s.w.commits.len();
    let some = |r: &mut Rng| -> Set { (0..n).filter(|_| pick(r, 3) == 0).collect() };
    let who = |r: &mut Rng| [bad, F[0], F[1], 1 + pick(r, 3) as Tid][pick(r, 4)];
    let part = match pick(r, 5) {
        0 => vec![Piece::Content { needs: Write }],
        1 | 2 => vec![Piece::Grant { actor: who(r), role: Role::None, flag: false, list: Some(some(r)) }],
        3 => vec![Piece::Grant { actor: who(r), role: [Admin, Write][pick(r, 2)], flag: false, list: None }],
        _ => vec![],
    };
    let takes: Vec<Id> = (0..n).filter(|&c| matches!(s.w.commits[c].kind, Kind::Next(..)) || !s.w.parts(c).is_empty() && s.w.takes((c, 0))).collect();
    let (names, against) = if part.is_empty() || pick(r, 4) == 0 { (some(r), takes.into_iter().filter(|_| pick(r, 2) == 0).collect()) } else { Default::default() };
    // signed with one or two of the keys it has
    let keys = if author == bad { [bad].into() } else { (0..1 + pick(r, 3)).map(|_| opened[pick(r, opened.len())]).collect() };
    add(s, bad, Commit { author, keys, ts, kind: Kind::On { on, parts: part, names, against } })
}

/// Somebody is revoked wherever it has a role, all hear and replace keys. Then honest ones go on, and it makes up what it likes: no batch of
/// that changes what a node reads, or is shown as a fork, and in the end all read alike.
fn hostile(seed: u64, how: How, t: &mut Tally) {
    let mut r = Rng::thread(seed, 11);
    let mut s = begin(&mut r, how, false);
    let people = s.n.len();
    let bad = 1 + pick(&mut r, people) as Tid;
    let live: Vec<Tid> = (1..=people as Tid).filter(|&p| p != bad).collect();
    let everyone: Vec<Tid> = (1..=people as Tid).collect();
    let act = |s: &mut Net, r: &mut Rng, who: &[Tid]| {
        let (p, q, x) = (who[pick(r, who.len())], who[pick(r, who.len())], [A[0], A[1], T][pick(r, 3)]);
        let did = match pick(r, 8) { 0 | 1 => s.grant(p, x, q, Role::None), 2 => s.grant(p, x, q, [Write, Admin][pick(r, 2)]), 3..=5 => s.text(p, x), 6 => s.leave(p, x), _ => { s.sync(p, q); false } };
        !did || s.alone(p).is_ok()
    };
    for _ in 0..pick(&mut r, 5) { if !act(&mut s, &mut r, &everyone) { return } s.all_hear(&everyone); }
    for x in [A[0], A[1], T] { for &p in &live { s.grant(p, x, bad, Role::None); s.all_hear(&live); } }
    if s.settle(&live, &mut r).is_err() || live.iter().any(|&p| s.shown(p)) { return }
    let out = live.iter().all(|&p| { let m = s.model(p); [A[0], A[1], T].iter().all(|&x| !s.n[&p].scope.contains(&x) || !s.roles_in(&m, x).contains_key(&bad)) && F.iter().all(|&f| m.tips(f)[1].iter().all(|k| !s.n[&bad].opened.contains(&k.1 .1) && k.1 .0.is_none_or(|k| !s.n[&bad].opened.contains(&k)))) });
    if !out { return }
    t.runs += 1;
    let mut add_wrong = |what: &str, s: &Net, more: String| {
        let story = format!("{}\n{more}", s.log.join("\n"));
        let e = t.wrong.entry(what.into()).or_insert((0, story.clone()));
        e.0 += 1;
        if story.len() < e.1.len() { e.1 = story }
    };
    let (mut made, mut own) = (vec![], BTreeSet::new());
    for _ in 0..2 + pick(&mut r, 4) {
        if !act(&mut s, &mut r, &live) { add_wrong("one node goes on without end", &s, String::new()); return }
        if pick(&mut r, 2) == 0 { s.all_hear(&live); }
        let k = 1 + pick(&mut r, 3);
        for _ in 0..k { made.push(made_up(&mut s, bad, &mut own, &mut r)); }
        let p = live[pick(&mut r, live.len())];
        if s.shown(p) { continue }
        let was = s.reading(p);
        let new = if pick(&mut r, 2) == 0 { made.clone() } else { made[made.len() - k..].to_vec() };
        s.hear(p, &new);
        let is = s.reading(p);
        if s.model(p).undecided().is_empty() && was != is { add_wrong("made up things move a node", &s, format!("P{p}: {was:?}\nthen {is:?}")); return }
        if s.counts(p).iter().any(|i| made.contains(i) && (s.is_text(*i) || !s.w.parts(*i).is_empty())) && !s.model(p).stood().is_empty() {
            let m = s.model(p);
            let vs = m.verdicts(false);
            if let Some(i) = made.iter().find(|&&i| vs.get(&(i, 0)).is_some_and(|v| v.iter().flatten().any(|b| b.0)) || s.is_text(i) && s.counts(p).contains(&i)) { add_wrong("something made up counts", &s, format!("{i} at P{p}")); return }
        }
    }
    let end = s.settle(&live, &mut r);
    if live.iter().any(|&p| !s.model(p).undecided().is_empty()) { t.forks += 1; return }
    if end.is_err() { add_wrong("never at rest", &s, String::new()); return }
    let on: Vec<Tid> = live.iter().copied().filter(|&p| s.n[&p].scope.contains(&T) && s.levels(p, &s.model(p)).contains_key(&T)).collect();
    if let Some(&a) = on.first() { if let Some(&b) = on.iter().find(|&&b| s.reading(b) != s.reading(a)) { let more = format!("P{a}: {:?}\nP{b}: {:?}", s.reading(a), s.reading(b)); add_wrong("they read apart in the end", &s, more); } }
}

#[test]
#[ignore = "by hand: a search"]
fn made_up_things_move_nobody() {
    let n = std::env::var("RUNS").ok().and_then(|x| x.parse().ok()).unwrap_or(500);
    let only = std::env::var("ONLY").ok();
    for (name, how) in [("the rules", HOW), ("another side's are passed over", LEFT), ("nothing is put out", How { puts: false, ..HOW })] {
        if only.as_ref().is_some_and(|o| o != name) { continue }
        many(&format!("made up: {name}"), n, |i, t| hostile(i, how, t));
    }
}
