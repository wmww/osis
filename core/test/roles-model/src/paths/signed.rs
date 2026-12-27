//! Which acts of a removed party stand (notes/studies/removed-acts.md): a rule studied, not the
//! design. Whoever holds admin may sign another's act: a removal signs what its list names, and an
//! addendum on the act's thing signs it against the removals it names. A signed act is read as
//! its voucher's own write beside the act (`expand`), resting on the voucher's path at the act's
//! date, or from `World::since` where the voucher came later. It falls to a removal of a hop of the
//! voucher's path that does not name the act and the vouch, and to one of a hop of the act's own path that does
//! not name it, unless the signature is dated before that removal or written against it
//! (`questions` in `paths`); and to one naming a removal that names the act, but not the act
//! (`withheld`).
//!
//! `run` plays honest admins of a team A and a thing D it administers, some not syncing D, and then
//! what removed parties make up. Checks: `forks` (no open fork where no removal takes another
//! down), `kept` (an act a admin who still is one had received before every removal it falls to stands),
//! `moved` (what removed parties make up after everyone heard changes no reading that trusts the
//! removals it held first).

use super::*;

/// How a signature counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum How {
    Rule,
    /// Control: the voucher's standing is read when it signs, not at the act's date.
    AtSigning,
    /// Control: a list answers removals dated before it too.
    AnyDate,
    /// Control: a removal of the voucher keeps what it signed by naming its signature alone.
    Planted,
    /// Control: a removal of the voucher keeps every vouch for an act it names, one dated back too.
    ActNamed,
    /// Variant: a list is only its writer's word: an act through the lowered hop never stands by
    /// its own path.
    Word,
    /// Control: a removal of one already removed asks after no act, as today.
    FirstAsks,
    /// Control: only lists sign (no addendum of acts).
    ListsOnly,
}

pub fn rules(how: Option<How>) -> Rules {
    Rules { signed: how, ..Rules::fixed() }
}

/// `w` with every signed act beside the acts.
fn expand(w: &World, how: How, admin_at: &dyn Fn(Id) -> bool) -> World {
    let mut out = w.clone();
    let mut groups: BTreeMap<(Id, Id, Thing), Vec<Id>> = BTreeMap::new();
    for c in 0..w.commits.len() {
        let by = &w.commits[c];
        let (acts, against): (Vec<Id>, Vec<Id>) = match &by.kind {
            Kind::Grant { frontier, .. } if w.lowers(c).is_some() && !w.leave(c) => (frontier.iter().copied().collect(), w.against.get(&c).cloned().unwrap_or_default()),
            // one signature against several removals is an addendum for each, alike but for it
            Kind::Addendum { removal, list } if how != How::ListsOnly => {
                let twin = |j: &Id| *j != c && w.commits[*j].author == by.author && w.commits[*j].ts == by.ts && w.commits[*j].on == by.on;
                let more: Vec<Id> = (0..w.commits.len()).filter(twin).collect();
                if more.iter().any(|&j| j < c) {
                    continue;
                }
                let keyed = more.iter().filter_map(|&j| match &w.commits[j].kind { Kind::Addendum { removal, .. } => Some(*removal), _ => None });
                (list.iter().copied().collect(), std::iter::once(*removal).chain(keyed).collect())
            }
            _ => continue,
        };
        for p in acts.into_iter().flat_map(|a| w.part_ids(w.cid(a)).collect::<Vec<_>>()) {
            let act = &w.commits[p];
            let Kind::Grant { role, until, .. } = act.kind else { continue };
            if act.leave || !act.well || w.cid(p) == w.cid(c) || act.author == by.author || w.key(p) >= w.key(c) || w.key_write(p) {
                continue;
            }
            let chain = w.chain(p);
            let path: Vec<Thing> = if act.on == by.on {
                by.path.clone()
            } else if let (Kind::Grant { .. }, Some(k)) = (&by.kind, chain.iter().position(|&t| t == by.on)) {
                by.path.iter().copied().chain([by.on]).chain(chain[k + 1..].iter().copied()).collect()
            } else {
                continue;
            };
            let ts = act.ts.max(w.since.get(&c).copied().unwrap_or(0));
            if alive((role, until), ts) == Role::None && alive((role, until), act.ts) != Role::None {
                continue;
            }
            if how == How::AtSigning && !admin_at(c) {
                continue;
            }
            let i = out.push(by.author, if how == How::AtSigning { act.ts } else { ts }, &path, act.on, act.kind.clone());
            if out.commits[i].leave || !out.commits[i].well {
                out.commits.pop();
                continue;
            }
            if how == How::AtSigning {
                out.commits[i].rest.clear();
            }
            out.commits[i].signed = Some(Signed { of: p, by: c, against: against.clone() });
            groups.entry((c, w.cid(p), act.on)).or_default().push(i);
        }
    }
    for ids in groups.values() {
        for &i in ids {
            out.commits[i].cid = ids[0];
        }
    }
    out
}

/// Which held parts could have applied: one pass in key order, where nothing ever takes a grant
/// down. A part's hops each need a record grant or an earlier write that could have applied and
/// meets the least it could apply by; the grant a self-removal lowers once gave more than it leaves. `literal`: a part applies as the walk applies it there, so a
/// may-grant grant needs its holder to have none, and a finalize an ended grant.
#[derive(Clone, Copy, PartialEq)]
pub enum Could {
    Rule,
    Literal,
}

pub fn could(w: &World, held: &Set, how: Could) -> Set {
    use Role::{Admin, None as Gone, Write};
    // per grant, the (role, what it lets grant) of its writes so far
    let mut gives: BTreeMap<Grant, Vec<(Role, Role)>> = BTreeMap::new();
    let mut out = Set::new();
    for i in order(w, held) {
        let c = &w.commits[i];
        let had = |e: Grant| w.is_record(e).then_some((Admin, Admin)).into_iter().chain(gives.get(&e).into_iter().flatten().copied()).collect::<Vec<_>>();
        let hops = w.rests(i);
        // (a thing holds nothing before a making of it that could have applied)
        let made = |e: Grant| w.made(e.0, w.key(i), out.iter().copied());
        let all = |ok: &dyn Fn((Role, Role)) -> bool| hops.iter().all(|&e| made(e) && had(e).into_iter().any(ok));
        let e = w.sets(i);
        let value = match &c.kind {
            Kind::Grant { role, may_grant, .. } => (*role, grantable(*role, *may_grant)),
            _ => (Gone, Gone),
        };
        let fin = matches!(c.kind, Kind::Grant { finalize: true, .. });
        let mut ok = w.well(i)
            && if fin {
                how != Could::Literal && all(&|(r, _)| r >= Write)
            } else {
                all(&|(r, _)| r == Admin) || flag_grant(w, i).is_some_and(|r| all(&|(_, g)| g >= r) && (how != Could::Literal || had(e.unwrap()).is_empty()))
            };
        if w.leave(i) {
            // (a value with an `until` leaves nothing)
            let left = if matches!(&c.kind, Kind::Grant { until: Some(_), .. }) { (Gone, Gone) } else { value };
            ok &= made(e.unwrap()) && had(e.unwrap()).into_iter().any(|(r, g)| r > left.0 || g > left.1);
        }
        if ok {
            out.insert(i);
            if let Some(e) = e.filter(|_| value.0 > Gone) {
                gives.entry(e).or_default().push(value);
            }
        }
    }
    out
}

/// A world a node judges: its commits and the signed acts among what it holds.
pub struct Judged {
    pub w: World,
    pub v: View,
    pub rd: Reading,
    rules: Rules,
}

pub fn judge_signed(w: &World, rules: &Rules, v: &View) -> Judged {
    let Some(how) = rules.signed else { return Judged { rd: judge(w, rules, v), w: w.clone(), v: v.clone(), rules: *rules } };
    let base = (how == How::AtSigning).then(|| judge(w, &Rules { signed: None, ..*rules }, v));
    let admin_at = |c: Id| base.as_ref().is_none_or(|rd| w.rests(c).iter().all(|&e| value(w, rd, e, w.key(c)) == Role::Admin));
    let x = expand(w, how, &admin_at);
    let takes = could(w, &v.held, Could::Rule);
    let mut v = v.clone();
    for i in w.commits.len()..x.commits.len() {
        let s = x.commits[i].signed.as_ref().expect("a signed act");
        // (an act nodes may refuse, spec/validity.md §1.9, cannot be signed)
        if takes.contains(&s.of) && v.held.contains(&s.by) {
            v.held.insert(i);
        }
    }
    Judged { rd: judge(&x, rules, &v), w: x, v, rules: *rules }
}

/// What grant `e` gives just before `k` in `rd`.
fn value(w: &World, rd: &Reading, e: Grant, k: Key) -> Role {
    let rec = if w.is_record(e) { (Role::Admin, None) } else { (Role::None, None) };
    alive(rd.hist.get(&e).and_then(|h| h.iter().rev().find(|(x, _)| *x < k)).map_or(rec, |x| x.1), k.0)
}

impl Judged {
    /// The acts that apply, by their own path or a voucher's.
    pub fn acts(&self) -> Set {
        acts(&self.w, &self.rd)
    }
    pub fn forks(&self) -> Vec<Id> {
        forks_by(&self.w, &self.rules, &self.v, |a, b| acts(&self.w, a) != acts(&self.w, b) || a.valid != b.valid || a.roles != b.roles)
    }
    fn path_admin(&self, n: Thing, path: &[Thing], on: Thing, at: u32) -> Option<u32> {
        let mut probe = self.w.clone();
        let i = probe.content(n, at, path, on);
        let hops = probe.rests(i).to_vec();
        let gives = |k: Key| hops.iter().all(|&e| value(&self.w, &self.rd, e, k) == Role::Admin);
        if !gives((at, 0, 0)) {
            return None;
        }
        // from the last write before which the path did not give admin
        let keys = hops.iter().flat_map(|e| self.rd.hist.get(e).into_iter().flatten().map(|x| x.0)).filter(|k| k.0 < at && !gives(*k)).max();
        Some(keys.map_or(0, |k| k.0))
    }
}

fn acts(w: &World, rd: &Reading) -> Set {
    rd.applied.iter().map(|&i| w.act(i)).collect()
}

const D: Thing = T1;
const PEOPLE: usize = 6;
const LAST: u32 = 60;
/// What removed parties make up.
const MADE_UP: Thing = 9;

pub struct Play {
    pub w: World,
    held: Vec<Set>,
    got: BTreeMap<(usize, Id), u32>,
    trust: Vec<Set>,
    syncs_d: Vec<bool>,
    /// The acts each person has read as applied, each with the removals it stood despite when last read.
    stood: Vec<BTreeMap<Id, Set>>,
    now: u32,
    pub signatures: u64,
}

impl Play {
    fn judged(&self, n: usize, r: &Rules) -> Judged {
        judge_signed(&self.w, r, &View { held: self.held[n].clone(), trust: self.trust[n].clone() })
    }
    fn paths(on: Thing) -> Vec<Vec<Thing>> {
        if on == A { vec![vec![]] } else { vec![vec![A], vec![]] }
    }
    fn admin(&self, j: &Judged, n: usize, on: Thing) -> Option<(Vec<Thing>, u32)> {
        // the path held longest, so that a signature reaches furthest back
        Self::paths(on).into_iter().filter_map(|p| j.path_admin(n as Thing, &p, on, self.now).map(|s| (p, s))).min_by_key(|x| x.1)
    }
    fn made(&mut self, n: usize, i: Id) {
        self.held[n].insert(i);
        self.got.insert((n, i), self.now);
    }
    /// Person `n` writes lowering `role` of `who` on `on`, listing by the writers' rule (L3).
    fn lower(&mut self, n: usize, who: Thing, on: Thing, role: Role, plant: Option<Id>, r: &Rules) -> bool {
        let j = self.judged(n, r);
        let Some((path, since)) = self.admin(&j, n, on) else { return false };
        let e = (who, on);
        let i = self.w.push(n as Thing, self.now, &path, on, Kind::set(who, role));
        if self.w.commits[i].leave {
            return false;
        }
        self.w.since.insert(i, since);
        let mut all: Vec<Id> = self.held[n].iter().copied().filter(|&x| self.w.rests(x).contains(&e) || (self.w.leave(x) && self.w.sets(x) == Some(e))).collect();
        all.extend(j.v.held.iter().copied().filter(|&x| j.w.commits[x].signed.is_some() && j.w.rests(x).contains(&e)).map(|x| j.w.act(x)));
        // and what the removals it names keep, as far as it has it
        let kept: Vec<Id> = all.iter().filter_map(|&x| match &self.w.commits[x].kind { Kind::Grant { frontier, .. } if self.w.lowers(x).is_some() => Some(frontier.iter().copied().filter(|&y| self.held[n].contains(&y)).collect::<Vec<_>>()), _ => None }).flatten().collect();
        if r.signed.is_some() {
            all.extend(kept);
        }
        all.sort_by_key(|&x| (self.got[&(n, x)], x));
        all.dedup();
        // it names the acts that stand for its writer, against what they stand despite
        if r.signed.is_some() {
            let stands = j.acts();
            all.retain(|&x| !self.w.grant_class(x) || stands.contains(&x));
            let despite: Set = all.iter().filter(|&&x| self.w.grant_class(x)).flat_map(|&x| self.falls(&j, x).iter().copied().collect::<Vec<_>>()).collect();
            self.w.against.insert(i, despite.iter().copied().collect());
        }
        self.made(n, i);
        self.trust[n].insert(i);
        let end = |me: &mut Play, l: &[Id]| {
            me.w.edit(i, |k| k.listing(list(l)));
            let j = me.judged(n, r);
            end_of(&j.w, &j.rd, i)
        };
        if end(self, &all) != End::Never {
            let (acts, mut keep): (Vec<Id>, Vec<Id>) = all.into_iter().partition(|&x| self.w.grant_class(x));
            let mut best = end(self, &keep);
            for x in acts {
                keep.push(x);
                let e = end(self, &keep);
                if e >= best {
                    best = e;
                } else {
                    keep.pop();
                }
            }
            end(self, &keep);
        }
        if let Some(p) = plant {
            self.w.edit(i, |k| if let Kind::Grant { frontier, .. } = &k { let mut f = frontier.clone(); f.insert(p); k.listing(f) } else { k });
        }
        true
    }
    /// Person `n` takes `new`, then signs what stood there and falls.
    fn take(&mut self, n: usize, new: &Set, r: &Rules) -> bool {
        let new: Vec<Id> = new.iter().copied().filter(|i| !self.held[n].contains(i) && (self.syncs_d[n] || self.w.commits[*i].on == A)).collect();
        if new.is_empty() {
            return false;
        }
        let was = self.judged(n, r);
        for p in was.acts() {
            let despite = self.falls(&was, p);
            self.stood[n].insert(p, despite);
        }
        for i in new {
            self.made(n, i);
        }
        if r.signed.is_none() || r.signed == Some(How::ListsOnly) {
            return true;
        }
        // until it owes none: one signature can bring back a removal another act falls to
        for _ in 0..8 {
            let mut signed = false;
            let j = self.judged(n, r);
            // an act that falls, or that only the order of two removals holds up
            let stands: Set = j.acts().into_iter().filter(|&p| self.robust(&j, p, r)).collect();
            // whatever once stood here, so a node that comes to hold admin later signs then
            let once: Vec<Id> = self.stood[n].keys().copied().filter(|p| !stands.contains(p)).collect();
            for p in once {
                let now = self.judged(n, r);
                let on = self.w.commits[p].on;
                if self.w.leave(p) || (now.acts().contains(&p) && self.robust(&now, p, r)) {
                    continue;
                }
                // the removals it falls to, each made after it came
                let falls = self.falls(&now, p);
                let despite = &self.stood[n][&p];
                if falls.is_empty() || falls.iter().any(|x| self.w.commits[*x].ts <= self.got[&(n, p)] && !despite.contains(x)) {
                    continue;
                }
                let Some((path, since)) = self.admin(&now, n, on) else { continue };
                let keep = self.w.clone();
                let ids: Vec<Id> = falls.iter().map(|&x| self.w.addendum(n as Thing, self.now, &path, on, x, &[p])).collect();
                // several acts signed at once are one signature each: a stamp apart
                for &i in &ids {
                    self.w.since.insert(i, since);
                    self.made(n, i);
                }
                let then = self.judged(n, r).acts();
                // it signs nothing that undoes what stands, but an earlier act on the grant this one sets
                let undone = |x: &Id| !then.contains(x) && !(self.w.sets(*x) == self.w.sets(p) && self.w.key(*x) < self.w.key(p));
                if now.acts().iter().any(undone) || !then.contains(&p) {
                    for i in &ids {
                        self.held[n].remove(i);
                        self.got.remove(&(n, *i));
                    }
                    self.w = keep;
                    continue;
                }
                signed = true;
                self.signatures += 1;
                self.now += 1;
            }
            if !signed {
                break;
            }
        }
        true
    }
    /// The applied removals act `p` rests under and that do not name it.
    fn falls(&self, j: &Judged, p: Id) -> Set {
        j.rd.applied.iter().copied().filter(|&x| self.falls_to(&j.w, x, p)).map(|x| j.w.act(x)).collect()
    }
    /// Act `p`, applied, stands whichever of the removals held came first: none leaves it out, or
    /// one signature answers all that do.
    fn robust(&self, j: &Judged, p: Id, r: &Rules) -> bool {
        let falls: Vec<Id> = j.rd.applied.iter().copied().filter(|&x| self.falls_to(&j.w, x, p)).collect();
        falls.is_empty() || j.rd.applied.iter().any(|&c| j.w.commits[c].signed.as_ref().is_some_and(|s| s.of == p) && falls.iter().all(|&x| !withheld(&j.w, x, c) && answers_removal(&j.w, r, c, x)))
    }
    fn falls_to(&self, w: &World, r: Id, p: Id) -> bool {
        w.lowers(r).is_some() && !w.leave(r) && w.key(p) < w.key(r) && !w.in_frontier(r, p) && (w.rests(p).contains(&w.sets(r).unwrap()) || withheld(w, r, p))
    }
    fn settle(&mut self, among: &[usize], r: &Rules) {
        for _ in 0..12 {
            let mut moved = false;
            for &a in among {
                for &b in among {
                    if a != b {
                        self.now += 1;
                        let h = self.held[a].clone();
                        moved |= self.take(b, &h, r);
                    }
                }
            }
            if !moved {
                return;
            }
        }
    }
}

/// Honest play `seed`: what a planted grant names is made at the start and held by nobody.
pub fn play(seed: u64, r: &Rules) -> (Play, Id) {
    let mut rng = Rng::thread(0x51d, seed as usize);
    let n = PEOPLE + 1;
    let mut m = Play { w: World::new(&[(1, A), (A, D)]), held: vec![Set::new(); n], got: BTreeMap::new(), trust: vec![Set::new(); n], syncs_d: (0..n).map(|_| rng.below(4) > 0).collect(), stood: vec![BTreeMap::new(); n], now: 1, signatures: 0 };
    let planter = 2 + rng.below(2);
    let planted = m.w.grant(5 - planter as Thing, 4, &[], A, MADE_UP, Role::Admin, &[]);
    for p in 2..=3 {
        let g = m.w.grant(1, 1, &[], A, p, Role::Admin, &[]);
        for x in 1..n {
            m.made(x, g);
        }
        m.now = 5;
    }
    while m.now < LAST {
        m.now += 1;
        let a = 1 + rng.below(PEOPLE);
        if rng.below(3) > 0 {
            let b = 1 + rng.below(PEOPLE);
            let h = m.held[a].clone();
            if a != b {
                m.take(b, &h, r);
            }
            continue;
        }
        let j = m.judged(a, r);
        let on = if m.syncs_d[a] && rng.below(2) == 0 { D } else { A };
        let who = 1 + rng.below(PEOPLE) as Thing;
        if rng.below(3) == 0 && on == D {
            let path = if rng.below(2) == 0 { vec![A] } else { vec![] };
            let i = m.w.content(a as Thing, m.now, &path, D);
            let gives = m.w.rests(i).to_vec().iter().all(|&e| value(&j.w, &j.rd, e, (m.now, 0, 0)) >= Role::Write);
            if gives { m.made(a, i) } else { m.w.commits.pop(); }
            continue;
        }
        if who as usize == a {
            continue;
        }
        let has = j.rd.role(who, on);
        if has == Role::None {
            if let Some((path, _)) = m.admin(&j, a, on) {
                let role = if on == A || rng.below(3) == 0 { Role::Admin } else { Role::Write };
                let i = m.w.grant(a as Thing, m.now, &path, on, who, role, &[]);
                m.made(a, i);
            }
        } else if rng.below(3) > 0 {
            m.lower(a, who, on, Role::None, (a == planter).then_some(planted), r);
        }
    }
    m.now = LAST + 1;
    m.settle(&(1..n).collect::<Vec<_>>(), r);
    (m, planted)
}

/// Every seed's checks under `how`.
pub fn run(seeds: std::ops::Range<u64>, how: Option<How>) -> crate::Findings<u64> {
    run_by(seeds, &rules(how))
}

pub fn run_by(seeds: std::ops::Range<u64>, r: &Rules) -> crate::Findings<u64> {
    crate::on_every_core(|th, threads, f: &mut crate::Findings<u64>| {
        for s in (seeds.start + th as u64..seeds.end).step_by(threads) {
            f.worlds += 1;
            let fails = check_play(s, r, f);
            f.failed(fails, &s);
        }
    })
}

fn check_play(seed: u64, r: &Rules, f: &mut crate::Findings<u64>) -> Vec<String> {
    let (m, planted) = play(seed, r);
    let w = &m.w;
    let mut held: Set = (0..w.commits.len()).collect();
    held.remove(&planted);
    let all = View { held, trust: Set::new() };
    let j = judge_signed(w, r, &all);
    let mut fails = vec![];
    f.count("signatures", m.signatures);
    let lows: Vec<Id> = j.v.held.iter().copied().filter(|&i| j.w.lowers(i).is_some() && !j.w.leave(i)).collect();
    f.count("removals", lows.iter().filter(|&&i| i < w.commits.len()).count() as u64);
    // removals conflict: one falls where another is trusted, or all are, or its own walk takes one down
    let lowers = |j: &Judged| -> Set { j.acts().iter().copied().filter(|&i| w.lowers(i).is_some() && !w.leave(i)).collect() };
    let made: Set = lows.iter().map(|&i| j.w.act(i)).collect();
    let trusting = |t: Set| lowers(&judge_signed_trusting(judge_signed(w, r, &all), t));
    let against = lowers(&j) != made || trusting(lows.iter().copied().collect()) != made || lows.iter().any(|&l| trusting(Set::from([l])) != made);
    f.count(if against { "contested" } else { "plain" }, 1);
    let open = j.forks();
    f.count("contested with a fork", u64::from(against && !open.is_empty()));
    if !against && !open.is_empty() {
        fails.push(format!("forks: {open:?}"));
    }
    let stands = j.acts();
    f.count("acts", w.commits.iter().filter(|c| matches!(c.kind, Kind::Grant { .. })).count() as u64);
    f.count("acts fallen", all.held.iter().filter(|&&i| w.grant_class(i) && !stands.contains(&i)).count() as u64);
    f.count("content fallen", all.held.iter().filter(|&&i| w.commits[i].kind == Kind::Content && !j.rd.valid.contains(&i)).count() as u64);
    if !against {
        for p in all.held.iter().copied().filter(|&p| w.grant_class(p) && !stands.contains(&p) && !w.leave(p)) {
            let falls: Vec<Id> = j.rd.applied.iter().copied().filter(|&x| m.falls_to(&j.w, x, p)).collect();
            let on = w.commits[p].on;
            // with every grant of its own path still standing at its date but for those removals
            let v = (1..=PEOPLE).find(|&v| {
                w.commits[p].author != v as Thing && w.sets(p).is_some_and(|e| e.0 != v as Thing) && m.stood[v].contains_key(&p) && m.admin(&j, v, on).is_some_and(|(_, s)| s < w.commits[p].ts) && m.got.get(&(v, p)).is_some_and(|&t| falls.iter().all(|&x| t < w.commits[j.w.act(x)].ts))
            });
            // (one made after its author was removed is not wanted)
            let late = w.rests(p).iter().any(|&e| value(&j.w, &j.rd, e, w.key(p)) < Role::Admin);
            // (nor one a later act on its grant replaces)
            let late = late || j.rd.applied.iter().any(|&x| j.w.sets(x) == w.sets(p) && j.w.key(x) > w.key(p));
            if let (Some(v), false, false) = (v, falls.is_empty(), late) {
                fails.push(format!("kept: act {p} received by {v}, falls to {falls:?}"));
            }
        }
    }
    // the hostile end: some of the removed make up what they like, their planted grant comes out
    let roles = |j: &Judged| -> BTreeMap<Grant, Role> { j.rd.roles.iter().filter(|x| *x.1 > Role::None).map(|(e, r)| (*e, *r)).collect() };
    let out: Vec<Thing> = (1..=PEOPLE as Thing).filter(|&p| [A, D].iter().all(|&t| j.rd.role(p, t) == Role::None) && lows.iter().any(|&l| j.rd.applied.contains(&l) && w.commits.get(l).is_some_and(|_| w.sets(l) == Some((p, A))))).collect();
    if out.is_empty() || against {
        return fails;
    }
    f.count("hostile ends", 1);
    // each lowering held and applied first is trusted (spec/validity.md §5.2 Held first)
    let trust: Set = lows.iter().copied().filter(|&l| j.rd.applied.contains(&l)).collect();
    let calm = judge(&j.w, r, &View { held: j.v.held.clone(), trust: trust.clone() });
    let calm = Judged { rd: calm, w: j.w.clone(), v: j.v.clone(), rules: *r };
    if roles(&calm) != roles(&j) || !calm.rd.void.is_empty() {
        f.count("trusted apart", 1);
        return fails;
    }
    let mut rng = Rng::thread(0xbad, seed as usize);
    for _ in 0..4 {
        let mut x = w.clone();
        let old = w.commits.len();
        // the withheld grant comes out where its author and who named it are both removed
        let released = [2, 3].iter().all(|p| out.contains(p));
        for _ in 0..1 + rng.below(5) {
            let who = |rng: &mut Rng| if rng.below(4) == 0 { MADE_UP } else { out[rng.below(out.len())] };
            let (a, ts) = (who(&mut rng), 1 + rng.below(LAST as usize + 40) as u32);
            let on = if rng.below(2) == 0 { A } else { D };
            let path: &[Thing] = if on == D && rng.below(3) > 0 { &[A] } else { &[] };
            let some = |rng: &mut Rng, x: &World| -> Vec<Id> { (0..x.commits.len()).filter(|_| rng.below(3) == 0).collect() };
            let i = match rng.below(5) {
                0 | 1 => { let to = who(&mut rng); x.grant(a, ts, path, on, to, Role::Admin, &[]) }
                2 => { let to = 1 + rng.below(PEOPLE) as Thing; let l = some(&mut rng, &x); x.grant(a, ts, path, on, to, Role::None, &l) }
                3 if !lows.is_empty() => {
                    let l = some(&mut rng, &x);
                    let on_r: Vec<Id> = (0..x.commits.len()).filter(|&i| x.lowers(i).is_some()).collect();
                    let k = on_r[rng.below(on_r.len())];
                    x.addendum(a, ts, path, on, k, &l)
                }
                _ => x.content(a, ts, path, on),
            };
            x.since.insert(i, rng.below(ts as usize + 1) as u32);
        }
        // the signed acts trusted keep their place: the trust set names commits, a signed one by its own
        let e = judge_signed(&x, r, &View { held: (0..x.commits.len()).filter(|&i| released || i != planted).collect(), trust: Set::new() });
        f.count("planted grants out", u64::from(released));
        let same = |i: Id| if i < old { Some(i) } else {
            let s = j.w.commits[i].signed.as_ref().unwrap();
            (old..e.w.commits.len()).find(|&k| e.w.commits[k].signed.as_ref().is_some_and(|t| t.of == s.of && t.by == s.by))
        };
        let t: Set = trust.iter().filter_map(|&i| same(i)).collect();
        let late = judge_signed_trusting(e, t);
        // what nodes may refuse (spec/validity.md §1.9) changes nothing
        {
            let held: Set = late.v.held.iter().copied().filter(|&i| i < x.commits.len()).collect();
            let takes = could(&x, &held, Could::Rule);
            let taken: Set = held.iter().copied().filter(|&i| !x.grant_class(i) || takes.contains(&i)).collect();
            f.count("acts refused", (held.len() - taken.len()) as u64);
            let less = judge_signed(&x, r, &View { held: taken, trust: Set::new() });
            let more = judge_signed(&x, r, &View { held, trust: Set::new() });
            if less.acts() != more.acts() || less.rd.valid != more.rd.valid || roles(&less) != roles(&more) {
                fails.push(format!("refused: {:?}: acts {:?} / {:?}, {:?} / {:?}", x.commits.iter().enumerate().skip(old).map(|(i, c)| (i, c.author, c.ts, c.path.clone(), c.on, c.kind.clone())).collect::<Vec<_>>(), less.acts(), more.acts(), roles(&less), roles(&more)));
            }
        }
        let olds = |s: &Set| -> Set { s.iter().copied().filter(|&i| i < old && i != planted).collect() };
        if roles(&late) != roles(&calm) || olds(&late.acts()) != olds(&calm.acts()) || late.rd.valid.iter().any(|&i| i >= old && x.commits[i].kind == Kind::Content) || olds(&late.rd.valid) != olds(&calm.rd.valid) {
            // the walk's own hole, today's too: a removal stands whose author holds nothing there
            // (`repro_a_removal_whose_author_was_out_applies_nowhere`)
            if late.rd.applied.iter().any(|&i| i >= old && late.w.lowers(i).is_some() && late.w.rests(i).iter().any(|&e| value(&late.w, &late.rd, e, late.w.key(i)) != Role::Admin)) {
                f.count("a verdict without its ground", 1);
                continue;
            }
            if std::env::var("SHOW").is_ok() {
                println!("trust {trust:?} -> {:?}, void {:?}, dropper {:?}\n{}", late.v.trust, late.rd.void, late.rd.dropper, trace_acts(&late));
            }
            fails.push(format!("moved: {:?} -> {:?}, acts {:?} -> {:?}, content {:?} -> {:?}", roles(&calm), roles(&late), olds(&calm.acts()), olds(&late.acts()), olds(&calm.rd.valid), late.rd.valid));
        }
    }
    fails
}

/// The world's commits, a line each, with whether each applies or is valid.
pub fn trace_acts(j: &Judged) -> String {
    let mut ids: Vec<Id> = (0..j.w.commits.len()).collect();
    ids.sort_by_key(|&i| j.w.key(i));
    ids.iter().map(|&i| {
        let c = &j.w.commits[i];
        let does = if j.rd.shows(i) { "+" } else { "-" };
        format!("  {does}{i} at {} by {} {:?} on {}: {:?} since {:?} {}\n", c.ts, c.author, c.path, c.on, c.kind, j.w.since.get(&i), c.signed.as_ref().map_or(String::new(), |s| format!("{s:?}")))
    }).collect()
}

fn judge_signed_trusting(j: Judged, trust: Set) -> Judged {
    let v = View { held: j.v.held, trust };
    Judged { rd: judge(&j.w, &j.rules, &v), w: j.w, v, rules: j.rules }
}

#[cfg(test)]
mod tests;
