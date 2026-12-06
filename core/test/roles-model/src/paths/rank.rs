//! Admin rank (notes/rank-design.md): every admin grant carries a rank (u32, 0 the most senior);
//! a write touches a grant only where its author outranks the grant's holder or is it. The role
//! timeline of spec/permissions.md §5.1 restricted to grant writes, with rank added and the trust
//! set gone; self-contained (it shares no code with the walk in `paths`).
//!
//! The world: thing T minted with S (record grant, admin rank 0) and thing G minted with A (admin
//! rank 0 on G); parties S, A, B, X, Y, R, and G, a holder on T that its admins act through
//! (path [G]: the author's grant on G, then G's grant on T). Each party signs as itself (keys are
//! holders like any; the key hop is left out). Values: removed, write, admin at a rank; no
//! `until`, may-grant or content.
//!
//! Rules (`RankRules::spec`):
//! - A part applies iff its path gives admin (every hop admin, read in the state before its
//!   commit) and its author's rank (the path's last hop's rank) outranks the holder's current
//!   admin grant (a holder below admin has no rank), and an admin value it writes is at the
//!   author's rank or junior. A self-removal (the holder is the path's last member) applies iff
//!   it lowers (rank only to a junior one); via G it needs the author's admin on G.
//! - A commit's parts are judged against the state before it (self-removals ordered last, as on
//!   the wire), so one commit may grant at its author's rank and lower its author.
//! - A lowering is an explicit write taking its hop down from the hop as restored: in role, or in
//!   rank (a re-rank to a junior rank). It puts in question the earlier parts of other commits
//!   resting on its hop whose need there the restored hop met and its value does not; its list's
//!   unnamed ones drop with their commits; it is void where its drops take its own authority.
//!   Passes, drops and verdicts as in §5.1. A part's need on its path's last hop is admin at the
//!   most junior rank still allowing it; a self-removal's, the value it lowered; one no pass has
//!   applied yet, the hop as restored.
//! - **Reach**: an author reaches the values one rank junior to its own and below. A lowering
//!   reads the hop as restored only as far as its author reaches (no list voids what its author
//!   could not have touched), and an explicit write resets the hop as restored only where the
//!   restored value is within its author's reach (what it could not judge stays for a senior's
//!   lowering to judge).
//! - An applied verdict applies whatever its path gives where it does not raise its hop as
//!   restored, but never to a holder that outranks its author there.
//!
//! Controls, each failing a property (the last four rarely in random worlds; each fails its hand
//! world): `-equal` (equal ranks touch each other), `-any` (no rank: today's rules without
//! trust), `-first-hop` (rank read on the path's first hop), `-rerank-free` (a re-rank to a
//! junior rank puts nothing in question), `-no-reach` (a lowering reads the whole restored hop),
//! `-full-restore` (every explicit write resets the restored hop), `-verdict-any` (an applied
//! verdict lands on any holder), `-least-need` (an unapplied part needs any admin).
//!
//! Properties, each a message kind:
//! - `order`: the reading is a function of the held commits: the same from any arrival order.
//!   There is no other input (no trust set, no receipt order).
//! - `dispute`: no lowering's fate is a choice: trusting it (today's trust set: its seeds, the
//!   unlisted earlier parts resting on its hop by authors it outranked there, dropped from the
//!   start; void and seeds lost where it then does not apply) never changes whether it applies.
//!   Today (every admin outranking every other) two admins' lowerings of each other, each
//!   unlisting the other's, fail this.
//! - `undone`, `survived`: a lowering L (an explicit write below its hop's value) that applies
//!   without the commits made after it resting on its hop (the lowered party's later acts,
//!   backdated or not, but those made where their author outranked L's author: a holder that
//!   moved itself junior acts as the senior it was at an earlier `ts`) still applies with them, and
//!   none of them but a self-removal applies with a need on L's hop that L's value does not meet;
//!   `kept`: what L lists resting on its hop that applies without them applies with them (a
//!   backdated self-removal undoes nothing L kept). L is the last explicit write on its hop, by
//!   real time and by `ts`.
//! - `honest`: in honest histories (each write valid in its writer's view, stamped by real time,
//!   listing everything received resting on its hop) the reading is today's (`-any`) unless rank
//!   acted: refused or voided a write, capped a lowering's reach, or judged a re-rank.

use crate::{each_world, Findings, Rng};
use std::collections::{BTreeMap, BTreeSet};

pub type Party = u8;
pub const S: Party = 0;
pub const A: Party = 1;
pub const B: Party = 2;
pub const X: Party = 3;
pub const Y: Party = 4;
pub const R: Party = 5;
/// G as a holder on T.
pub const G: Party = 6;
pub const AUTHORS: [Party; 6] = [S, A, B, X, Y, R];

/// Things with grants: T, and G as a target.
pub type Tgt = u8;
pub const T: Tgt = 0;
pub const GT: Tgt = 1;

/// A grant: (target, holder).
pub type Hop = (Tgt, Party);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Val {
    Gone,
    Write,
    Admin(u32),
}

impl Val {
    /// Power: removed < write < admin, a senior rank above a junior one.
    fn power(self) -> (u8, u32) {
        match self {
            Val::Gone => (0, 0),
            Val::Write => (1, 0),
            Val::Admin(r) => (2, u32::MAX - r),
        }
    }
    fn meets(self, need: Val) -> bool {
        self.power() >= need.power()
    }
    fn rank(self) -> Option<u32> {
        match self {
            Val::Admin(r) => Some(r),
            _ => None,
        }
    }
}

/// The least need: admin at any rank.
const ANY_ADMIN: Val = Val::Admin(u32::MAX);

/// The rank a plain admin grant gives by default (notes/rank-design.md).
pub fn default_rank(granter: u32) -> u32 {
    granter.saturating_add(10)
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Part {
    pub holder: Party,
    pub val: Val,
}

/// A commit: one author, one `ts`, one path (direct on `on`, or [G] onto T), grant writes on one
/// target, and its list (commit IDs: indexes in the world, which is in real-time order).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Commit {
    pub author: Party,
    pub ts: u32,
    pub on: Tgt,
    pub via: bool,
    pub parts: Vec<Part>,
    pub list: BTreeSet<usize>,
}

impl Commit {
    fn hops(&self) -> Vec<Hop> {
        if self.via {
            vec![(GT, self.author), (T, G)]
        } else {
            vec![(self.on, self.author)]
        }
    }
    fn rests_on(&self, h: Hop) -> bool {
        self.hops().contains(&h)
    }
    fn is_self(&self, p: &Part) -> bool {
        p.holder == if self.via { G } else { self.author }
    }
    fn hop(&self, p: &Part) -> Hop {
        (self.on, p.holder)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Check {
    Strict,
    Equal,
    None,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RankRules {
    pub check: Check,
    pub first_hop: bool,
    pub rerank_falls: bool,
    /// A lowering judges only as far as its author reaches.
    pub reach: bool,
    /// An explicit write restores its hop only as far as its author reaches.
    pub restore_reach: bool,
    /// An applied verdict never applies to a holder outranking its author.
    pub verdict_rank: bool,
    /// A part the pass has not applied needs the hop as restored (else any admin).
    pub unapplied_restored: bool,
}

impl RankRules {
    pub fn spec() -> RankRules {
        RankRules { check: Check::Strict, first_hop: false, rerank_falls: true, reach: true, restore_reach: true, verdict_rank: true, unapplied_restored: true }
    }
    /// Today's rules (admins equal), trust aside.
    pub fn today() -> RankRules {
        RankRules { check: Check::None, first_hop: false, rerank_falls: false, reach: false, restore_reach: false, verdict_rank: false, unapplied_restored: false }
    }
    pub fn named(mode: &str) -> Option<RankRules> {
        let s = RankRules::spec();
        Some(match mode.strip_prefix("rank").unwrap_or(mode) {
            "" => s,
            "-equal" => RankRules { check: Check::Equal, ..s },
            "-any" => RankRules::today(),
            "-first-hop" => RankRules { first_hop: true, ..s },
            "-rerank-free" => RankRules { rerank_falls: false, ..s },
            "-no-reach" => RankRules { reach: false, ..s },
            "-full-restore" => RankRules { restore_reach: false, ..s },
            "-verdict-any" => RankRules { verdict_rank: false, ..s },
            "-least-need" => RankRules { unapplied_restored: false, ..s },
            _ => return None,
        })
    }
}

pub type State = BTreeMap<Hop, Val>;
pub type PartId = (usize, usize);

fn initial() -> State {
    BTreeMap::from([((T, S), Val::Admin(0)), ((GT, A), Val::Admin(0))])
}

fn get(st: &State, h: Hop) -> Val {
    st.get(&h).copied().unwrap_or(Val::Gone)
}

fn rank_hop(rules: &RankRules, c: &Commit) -> Hop {
    let hs = c.hops();
    if rules.first_hop {
        hs[0]
    } else {
        *hs.last().unwrap()
    }
}

/// The author's rank along the commit's path, where the path gives admin in `pre`.
fn author_rank(rules: &RankRules, pre: &State, c: &Commit) -> Option<u32> {
    if !c.hops().iter().all(|&h| get(pre, h).rank().is_some()) {
        return None;
    }
    get(pre, rank_hop(rules, c)).rank()
}

fn outranks(rules: &RankRules, ar: u32, hr: u32) -> bool {
    match rules.check {
        Check::Strict => ar < hr,
        Check::Equal => ar <= hr,
        Check::None => true,
    }
}

/// Whether part `p` of `c` applies, judged in the state before its commit. The second value:
/// refused for rank alone (its path gave admin).
fn allowed(rules: &RankRules, pre: &State, c: &Commit, p: &Part) -> (bool, bool) {
    let h = c.hop(p);
    if c.on == GT && p.holder == G {
        return (false, false);
    }
    if c.is_self(p) {
        let path = !c.via || get(pre, (GT, c.author)).rank().is_some();
        return (path && p.val.power() <= get(pre, h).power(), false);
    }
    let Some(ar) = author_rank(rules, pre, c) else { return (false, false) };
    let holder_ok = get(pre, h).rank().map_or(true, |hr| outranks(rules, ar, hr));
    let val_ok = rules.check == Check::None || p.val.rank().map_or(true, |r| r >= ar);
    let ok = holder_ok && val_ok;
    (ok, !ok)
}

/// Whether the author of `c` outranks the holder `p` touches (a holder below admin has no rank;
/// an author whose path gives no admin has none either).
fn holder_outranked(rules: &RankRules, pre: &State, c: &Commit, p: &Part) -> bool {
    let ar = author_rank(rules, pre, c).unwrap_or(u32::MAX);
    get(pre, c.hop(p)).rank().map_or(true, |hr| rules.check == Check::None || outranks(rules, ar, hr))
}

/// What part `p` of `c` needs on hop `e` of its path, as applied in `pre`: a self-removal the value
/// it lowered.
fn need_at(rules: &RankRules, pre: &State, c: &Commit, p: &Part, e: Hop) -> Val {
    if c.is_self(p) && e == c.hop(p) {
        return get(pre, e);
    }
    if c.is_self(p) || e != rank_hop(rules, c) || rules.check == Check::None {
        return ANY_ADMIN;
    }
    let mut nr = u32::MAX;
    if let Some(hr) = get(pre, c.hop(p)).rank() {
        nr = nr.min(if rules.check == Check::Strict { hr.saturating_sub(1) } else { hr });
    }
    if let Some(r) = p.val.rank() {
        nr = nr.min(r);
    }
    Val::Admin(nr)
}

/// The most powerful value the author of `c` may touch, read in `pre`: one rank junior to its own
/// (none where rank is not checked or it has none).
fn reach(rules: &RankRules, pre: &State, c: &Commit) -> Option<Val> {
    match (rules.check, author_rank(rules, pre, c)) {
        (Check::Strict, Some(ar)) => Some(Val::Admin(ar.saturating_add(1))),
        (Check::Equal, Some(ar)) => Some(Val::Admin(ar)),
        _ => None,
    }
}

fn takes_down(rules: &RankRules, v: Val, restored: Val) -> bool {
    if rules.rerank_falls {
        v.power() < restored.power()
    } else {
        v.power().0 < restored.power().0
    }
}

/// The reading: the final roster, the parts applied, and whether rank refused a part (or voided a
/// lowering) or a re-rank was judged as a lowering in some pass (`rank_acted`).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Reading {
    pub roster: BTreeMap<Hop, Val>,
    pub applied: BTreeSet<PartId>,
    pub needs: BTreeMap<PartId, Vec<(Hop, Val)>>,
    pub rank_acted: bool,
    /// The state before each commit with an applied part.
    pub pre: BTreeMap<usize, State>,
}

/// Held commits in key order: (`ts`, author, ID).
fn order(w: &[Commit], held: &[usize]) -> Vec<usize> {
    let mut o: Vec<usize> = held.to_vec();
    o.sort_by_key(|&i| (w[i].ts, w[i].author, i));
    o.dedup();
    o
}

/// The state before commit `stop` (or at the end), applying parts by the rules alone: verdicts
/// kept, nothing judged.
fn replay(w: &[Commit], rules: &RankRules, ord: &[usize], d: &BTreeSet<PartId>, verdict: &BTreeMap<PartId, bool>, stop: Option<usize>) -> State {
    let mut cur = initial();
    let mut restored = initial();
    for &ci in ord {
        if Some(ci) == stop {
            break;
        }
        let c = &w[ci];
        let pre = cur.clone();
        for (pi, p) in c.parts.iter().enumerate() {
            let id = (ci, pi);
            if d.contains(&id) || verdict.get(&id) == Some(&false) {
                continue;
            }
            let h = c.hop(p);
            if applies_by_verdict(rules, &pre, &restored, c, p, verdict.get(&id) == Some(&true)) || allowed(rules, &pre, c, p).0 {
                cur.insert(h, p.val);
                restore(rules, &pre, &mut restored, c, p);
            }
        }
    }
    cur
}

/// An applied verdict applies whatever its path gives where it does not raise its hop as restored,
/// but never to a holder that outranks its author there.
fn applies_by_verdict(rules: &RankRules, pre: &State, restored: &State, c: &Commit, p: &Part, applied: bool) -> bool {
    applied && p.val.power() <= get(restored, c.hop(p)).power() && (!rules.verdict_rank || holder_outranked(rules, pre, c, p))
}

/// An explicit write restores its hop as far as its author reaches: what it could not judge stays
/// for a senior's lowering to judge.
fn restore(rules: &RankRules, pre: &State, restored: &mut State, c: &Commit, p: &Part) {
    let h = c.hop(p);
    if !c.is_self(p) && reach(rules, pre, c).filter(|_| rules.restore_reach).map_or(true, |r| !get(restored, h).meets(r) || get(restored, h) == r) {
        restored.insert(h, p.val);
    }
}

enum Pass {
    Restart,
    Settled(Reading),
}

fn pass(w: &[Commit], rules: &RankRules, ord: &[usize], d: &mut BTreeSet<PartId>, verdict: &mut BTreeMap<PartId, bool>, acted: &mut bool) -> Pass {
    let mut cur = initial();
    let mut restored = initial();
    let mut rd = Reading::default();
    for (pos, &ci) in ord.iter().enumerate() {
        let c = &w[ci];
        let pre = cur.clone();
        let mut restart = false;
        for (pi, p) in c.parts.iter().enumerate() {
            let id = (ci, pi);
            if d.contains(&id) || verdict.get(&id) == Some(&false) {
                continue;
            }
            let h = c.hop(p);
            let explicit = !c.is_self(p);
            let (ok, refused) = allowed(rules, &pre, c, p);
            let applies = match verdict.get(&id) {
                Some(_) => applies_by_verdict(rules, &pre, &restored, c, p, true) || ok,
                None => ok,
            };
            *acted |= (refused && verdict.get(&id).is_none()) || (verdict.get(&id).is_some() && !holder_outranked(rules, &pre, c, p));
            if !applies {
                continue;
            }
            if explicit && verdict.get(&id).is_none() && takes_down(rules, p.val, get(&restored, h)) {
                // judge the lowering
                let rv = get(&restored, h);
                *acted |= p.val.power().0 == rv.power().0;
                // the hop as restored, as far as the author reaches: no list voids what its author
                // could not have touched
                let reach = reach(rules, &pre, c).filter(|_| rules.reach).unwrap_or(rv);
                let restored_here = rv;
                let rv = if rv.meets(reach) && rv != reach {
                    *acted = true;
                    reach
                } else {
                    rv
                };
                let mut drops = BTreeSet::new();
                for &cj in &ord[..pos] {
                    let c2 = &w[cj];
                    if !c2.rests_on(h) || c.list.contains(&cj) {
                        continue;
                    }
                    let questioned = (0..c2.parts.len()).any(|qi| {
                        let q = (cj, qi);
                        if d.contains(&q) || verdict.get(&q) == Some(&false) {
                            return false;
                        }
                        let need = rd.needs.get(&q).and_then(|ns| ns.iter().find(|(e, _)| *e == h)).map_or(if rules.unapplied_restored { restored_here } else { ANY_ADMIN }, |&(_, n)| n);
                        rv.meets(need) && !p.val.meets(need)
                    });
                    if questioned {
                        drops.extend((0..c2.parts.len()).map(|qi| (cj, qi)).filter(|q| !d.contains(q) && verdict.get(q) != Some(&false)));
                    }
                }
                if !drops.is_empty() {
                    let mut d2 = d.clone();
                    d2.extend(drops.iter().copied());
                    let pre2 = replay(w, rules, ord, &d2, verdict, Some(ci));
                    let (ok2, refused2) = allowed(rules, &pre2, c, p);
                    if !ok2 {
                        *acted |= refused2;
                        verdict.insert(id, false);
                        continue;
                    }
                }
                verdict.insert(id, true);
                restart |= !drops.is_empty();
                d.extend(drops);
            }
                        rd.pre.entry(ci).or_insert_with(|| pre.clone());
            cur.insert(h, p.val);
            restore(rules, &pre, &mut restored, c, p);
            rd.applied.insert(id);
            rd.needs.insert(id, c.hops().into_iter().map(|e| (e, need_at(rules, &pre, c, p, e))).collect());
        }
        if restart {
            return Pass::Restart;
        }
    }
    rd.roster = cur.into_iter().filter(|(_, v)| *v != Val::Gone).collect();
    Pass::Settled(rd)
}

fn walk_from(w: &[Commit], rules: &RankRules, held: &[usize], d0: BTreeSet<PartId>) -> Reading {
    let ord = order(w, held);
    let mut d = d0;
    let mut verdict = BTreeMap::new();
    let mut acted = false;
    loop {
        if let Pass::Settled(mut rd) = pass(w, rules, &ord, &mut d, &mut verdict, &mut acted) {
            rd.rank_acted |= acted;
            return rd;
        }
    }
}

/// The reading of the commits `held`, in whatever order they came.
pub fn judge(w: &[Commit], rules: &RankRules, held: &[usize]) -> Reading {
    walk_from(w, rules, held, BTreeSet::new())
}

/// Today's seeds of a trusted part (spec/permissions.md §5.1 Trust set): the parts of unlisted
/// earlier commits resting on its hop, where its value is below admin (the least need); with
/// rank, only of commits whose author its author outranked there (in `base`, the untrusted
/// reading): a list voids only what its author could have touched.
fn seeds(w: &[Commit], rules: &RankRules, base: &Reading, held: &[usize], r: PartId) -> BTreeSet<PartId> {
    let c = &w[r.0];
    let junior_there = |j: usize| {
        let Some(pre) = base.pre.get(&j) else { return true };
        match (author_rank(rules, pre, c), author_rank(rules, pre, &w[j])) {
            (_, None) => true,
            (None, Some(_)) => rules.check == Check::None,
            (Some(a), Some(b)) => outranks(rules, a, b),
        }
    };
    let p = &c.parts[r.1];
    let h = c.hop(p);
    let key = |i: usize| (w[i].ts, w[i].author, i);
    let mut out = BTreeSet::new();
    if p.val.meets(ANY_ADMIN) {
        return out;
    }
    for &j in held {
        if j != r.0 && key(j) < key(r.0) && w[j].rests_on(h) && !c.list.contains(&j) && junior_there(j) {
            out.extend((0..w[j].parts.len()).map(|qi| (j, qi)));
        }
    }
    out
}

/// The reading with `trust` as today's trust set: seeds dropped from the start, a trusted part the
/// settled walk does not apply void and its seeds lost, until none is.
pub fn judge_trusting(w: &[Commit], rules: &RankRules, held: &[usize], trust: &[PartId]) -> Reading {
    let base = judge(w, rules, held);
    let mut void = BTreeSet::new();
    loop {
        let d0: BTreeSet<PartId> = trust.iter().filter(|r| !void.contains(*r)).flat_map(|&r| seeds(w, rules, &base, held, r)).collect();
        let rd = walk_from(w, rules, held, d0);
        let newly: Vec<_> = trust.iter().filter(|r| !rd.applied.contains(*r) && !void.contains(*r)).copied().collect();
        if newly.is_empty() {
            return rd;
        }
        void.extend(newly);
    }
}

/// A party's rank on T: the most senior over its paths (direct, or through G).
pub fn rank_on_t(rd: &Reading, p: Party) -> Option<u32> {
    let direct = rd.roster.get(&(T, p)).and_then(|v| v.rank());
    let via = rd.roster.get(&(GT, p)).and_then(|v| v.rank()).and(rd.roster.get(&(T, G)).and_then(|v| v.rank()));
    direct.into_iter().chain(via).min()
}

#[derive(Clone, Debug)]
pub struct RankWorld {
    pub commits: Vec<Commit>,
    pub honest: bool,
}

const RANKS: [u32; 5] = [0, 5, 10, 15, 20];

fn pick<T: Copy>(rng: &mut Rng, xs: &[T]) -> T {
    xs[rng.below(xs.len())]
}

fn admin_or(rng: &mut Rng, ar: u32) -> Val {
    match rng.below(6) {
        0 => Val::Gone,
        1 => Val::Write,
        2 => Val::Admin(ar),
        3 => Val::Admin(default_rank(ar)),
        _ => Val::Admin(pick(rng, &RANKS)),
    }
}

/// A random world: setup by S (on T) and A (on G), then 2 to 7 moves by random authors from
/// their own views (each received earlier commit held with probability one half). Adversarial
/// worlds backdate a third of the moves, list a random part of what was received, and half the
/// time hand the next move to the party the last explicit write lowered, unaware of it.
pub fn rank_world(rng: &mut Rng, honest: bool, rules: &RankRules) -> RankWorld {
    let mut cs = vec![];
    let mut setup = vec![];
    for h in [A, B, X, Y, G] {
        if rng.below(5) > 0 {
            let v = if h == Y && rng.below(3) == 0 { Val::Write } else { Val::Admin(pick(rng, &RANKS[1..])) };
            setup.push(Part { holder: h, val: v });
        }
    }
    cs.push(Commit { author: S, ts: 1, on: T, via: false, parts: setup, list: BTreeSet::new() });
    let mut on_g = vec![];
    for h in [X, B] {
        if rng.below(2) == 0 {
            on_g.push(Part { holder: h, val: Val::Admin(pick(rng, &RANKS[1..])) });
        }
    }
    cs.push(Commit { author: A, ts: 2, on: GT, via: false, parts: on_g, list: BTreeSet::new() });
    let mut held: BTreeMap<Party, BTreeSet<usize>> = AUTHORS.iter().map(|&p| (p, BTreeSet::from([0, 1]))).collect();
    let mut clock = 2;
    let moves = 2 + rng.below(6);
    let mut last_lowered: Option<(Party, usize)> = None;
    for _ in 0..moves {
        clock += 2;
        let (author, blind) = match last_lowered {
            Some((p, at)) if !honest && p != G && rng.below(2) == 0 => (p, Some(at)),
            _ => (pick(rng, &AUTHORS), None),
        };
        for i in 0..cs.len() {
            if Some(i) != blind && rng.below(2) == 0 {
                held.get_mut(&author).unwrap().insert(i);
            }
        }
        let mine: Vec<usize> = held[&author].iter().copied().filter(|&i| Some(i) != blind).collect();
        let view = judge(&cs, rules, &mine);
        let st: State = view.roster.clone();
        let mut made = None;
        for _try in 0..6 {
            let via = rng.below(3) == 0 && get(&st, (GT, author)).rank().is_some();
            let on = if via || rng.below(4) > 0 { T } else { GT };
            let c0 = Commit { author, ts: 0, on, via, parts: vec![], list: BTreeSet::new() };
            let ar = author_rank(rules, &st, &c0).unwrap_or(10);
            let me = if via { G } else { author };
            let others: Vec<Party> = [A, B, X, Y, R, G].into_iter().filter(|&h| h != me && !(on == GT && h == G)).collect();
            let mut parts = match rng.below(6) {
                0 => vec![Part { holder: me, val: pick(rng, &[Val::Gone, Val::Write, Val::Admin(default_rank(get(&st, (on, me)).rank().unwrap_or(ar)))]) }],
                1 if on == T && !via => vec![Part { holder: R, val: Val::Admin(ar) }, Part { holder: me, val: Val::Admin(default_rank(ar)) }],
                2 => {
                    let h1 = pick(rng, &others);
                    let h2 = pick(rng, &others);
                    let mut v = vec![Part { holder: h1, val: admin_or(rng, ar) }];
                    if h2 != h1 {
                        v.push(Part { holder: h2, val: admin_or(rng, ar) });
                    }
                    v
                }
                _ => vec![Part { holder: pick(rng, &others), val: admin_or(rng, ar) }],
            };
            if author == R && parts.iter().any(|p| p.holder == R) && !via {
                parts.retain(|p| p.holder == me);
            }
            let ts = if !honest && rng.below(3) == 0 { 1 + rng.below(clock as usize) as u32 } else { clock };
            let c = Commit { ts, parts, ..c0 };
            if honest && !c.parts.iter().all(|p| allowed(rules, &st, &c, p).0) {
                continue;
            }
            made = Some(c);
            break;
        }
        let Some(mut c) = made else { continue };
        let hs: Vec<Hop> = c.parts.iter().filter(|p| !c.is_self(p)).map(|p| c.hop(p)).collect();
        for &i in &mine {
            if hs.iter().any(|&h| cs[i].rests_on(h)) && (honest || rng.below(2) == 0) {
                c.list.insert(i);
            }
        }
        if let Some(p) = c.parts.iter().find(|p| !c.is_self(p) && p.val.power() < get(&st, c.hop(p)).power()) {
            last_lowered = Some((p.holder, cs.len()));
        }
        held.get_mut(&author).unwrap().insert(cs.len());
        cs.push(c);
    }
    RankWorld { commits: cs, honest }
}

pub type RankStats = Findings<RankWorld>;

fn every(w: &[Commit]) -> Vec<usize> {
    (0..w.len()).collect()
}

/// The properties of the module doc over one world.
pub fn rank_check(rw: &RankWorld, rules: &RankRules, rng: &mut Rng, st: &mut RankStats) {
    let w = &rw.commits;
    let all = every(w);
    let rd = judge(w, rules, &all);
    let mut fails = vec![];
    st.worlds += 1;

    // order: any arrival order reads alike
    let shuffled: Vec<usize> = rng.perm(w.len());
    if judge(w, rules, &shuffled) != rd {
        fails.push("order: another arrival order reads otherwise".to_string());
    }

    // dispute: trusting a lowering never changes whether it applies
    for (ci, c) in w.iter().enumerate() {
        for (pi, p) in c.parts.iter().enumerate() {
            if c.is_self(p) {
                continue;
            }
            st.count("lowerings probed", 1);
            let rt = judge_trusting(w, rules, &all, &[(ci, pi)]);
            if rt.applied.contains(&(ci, pi)) != rd.applied.contains(&(ci, pi)) {
                fails.push(format!("dispute: trusting part {ci}.{pi} flips whether it applies"));
            } else if rt.roster != rd.roster || rt.applied != rd.applied {
                st.count("trust drops more", 1);
            }
        }
    }

    // undone, survived: a lowering's lowered party's later acts
    for (li, lc) in w.iter().enumerate() {
        for (lp, l) in lc.parts.iter().enumerate() {
            if lc.is_self(l) {
                continue;
            }
            let h = lc.hop(l);
            let explicit_on = |j: usize| w[j].parts.iter().any(|p| !w[j].is_self(p) && w[j].hop(p) == h);
            if (0..w.len()).any(|j| j != li && explicit_on(j) && (j > li || w[j].ts >= lc.ts)) {
                continue;
            }
            // the lowered party's later acts but those it made outranking L's author there (a
            // holder that moved itself junior acts as the senior it was at an earlier `ts`)
            let senior_there = |j: usize| {
                rd.pre.get(&j).map_or(false, |pre| match (author_rank(rules, pre, &w[j]), author_rank(rules, pre, lc)) {
                    (Some(a), Some(b)) => outranks(rules, a, b),
                    (Some(_), None) => true,
                    _ => false,
                })
            };
            let late: Vec<usize> = (li + 1..w.len()).filter(|&j| w[j].rests_on(h) && !senior_there(j)).collect();
            if late.is_empty() {
                continue;
            }
            let rest: Vec<usize> = all.iter().copied().filter(|j| !late.contains(j)).collect();
            let without = judge(w, rules, &rest);
            if !without.applied.contains(&(li, lp)) || !without.pre.get(&li).map_or(false, |pre| l.val.power() < get(pre, h).power()) {
                continue;
            }
            st.count("lowerings with later acts", 1);
            if late.iter().any(|&j| w[j].ts < lc.ts) {
                st.count("backdated later acts", 1);
            }
            if !rd.applied.contains(&(li, lp)) {
                fails.push(format!("undone: part {li}.{lp} applies without the lowered party's later acts, not with them"));
            }
            for &j in &lc.list {
                for qi in 0..w.get(j).map_or(0, |c| c.parts.len()) {
                    if w[j].rests_on(h) && without.applied.contains(&(j, qi)) && !rd.applied.contains(&(j, qi)) {
                        fails.push(format!("kept: part {j}.{qi}, listed by part {li}.{lp}, applies without the later acts, not with them"));
                    }
                }
            }
            for &j in &late {
                for qi in (0..w[j].parts.len()).filter(|&qi| !w[j].is_self(&w[j].parts[qi])) {
                    if let Some(ns) = rd.needs.get(&(j, qi)) {
                        if ns.iter().any(|&(e, n)| e == h && !l.val.meets(n)) {
                            fails.push(format!("survived: part {j}.{qi} applies with a need on {h:?} that part {li}.{lp} takes"));
                        }
                    }
                }
            }
        }
    }

    // honest: today's reading unless rank acted
    if rw.honest {
        let today = judge(w, &RankRules::today(), &all);
        if rd.rank_acted {
            st.count("honest worlds where rank acted", 1);
        } else if today.roster != rd.roster || today.applied != rd.applied {
            fails.push("honest: reads otherwise than today though rank refused nothing".to_string());
        }
        if (0..w.len()).any(|ci| (0..w[ci].parts.len()).any(|pi| !w[ci].is_self(&w[ci].parts[pi]) && judge_trusting(w, &RankRules::today(), &all, &[(ci, pi)]).applied.contains(&(ci, pi)) != today.applied.contains(&(ci, pi)))) {
            st.count("honest worlds with a dispute today", 1);
        }
    }
    st.failed(fails, rw);
}

/// `-- N rank[-control]`: N worlds, one in four honest, each generated and checked under the
/// mode's rules.
pub fn rank_run(samples: u64, mode: &str) -> u64 {
    let Some(rules) = RankRules::named(mode) else {
        eprintln!("unknown mode {mode}");
        return 1;
    };
    let st = rank_search(samples, &rules);
    st.print(mode);
    for (f, w) in &st.fail {
        println!("{f}\n  world: {w:?}");
    }
    st.failures
}

pub fn rank_search(samples: u64, rules: &RankRules) -> RankStats {
    each_world(0x4a2c, 0..samples, |rng, st: &mut RankStats| {
        let honest = rng.below(4) == 0;
        let rw = rank_world(rng, honest, rules);
        rank_check(&rw, rules, rng, st);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Val::{Admin, Gone, Write};

    fn c(author: Party, ts: u32, parts: &[(Party, Val)], list: &[usize]) -> Commit {
        Commit { author, ts, on: T, via: false, parts: parts.iter().map(|&(holder, val)| Part { holder, val }).collect(), list: list.iter().copied().collect() }
    }
    fn via(author: Party, ts: u32, parts: &[(Party, Val)], list: &[usize]) -> Commit {
        Commit { via: true, ..c(author, ts, parts, list) }
    }
    fn on_g(author: Party, ts: u32, parts: &[(Party, Val)]) -> Commit {
        Commit { on: GT, ..c(author, ts, parts, &[]) }
    }
    fn read(w: &[Commit], rules: RankRules) -> Reading {
        judge(w, &rules, &every(w))
    }
    fn on_t(rd: &Reading, p: Party) -> Val {
        rd.roster.get(&(T, p)).copied().unwrap_or(Gone)
    }
    fn control(m: &str) -> RankRules {
        RankRules::named(m).unwrap()
    }

    // spec: notes/rank-design.md (Rules: outranks); ability 1, a senior lowers a junior
    #[test]
    fn a_juniors_counter_removal_is_void_whatever_its_ts() {
        // S removes X at 10 listing the setup; X, removed, removes S stamped 5
        let w = [c(S, 1, &[(X, Admin(10))], &[]), c(S, 10, &[(X, Gone)], &[0]), c(X, 5, &[(S, Gone)], &[0])];
        let rd = read(&w, RankRules::spec());
        assert_eq!((on_t(&rd, S), on_t(&rd, X)), (Admin(0), Gone));
        // without rank the backdated counter-removal wins, and trusting S's removal flips it: a dispute
        let today = read(&w, RankRules::today());
        assert_eq!((on_t(&today, S), on_t(&today, X)), (Gone, Admin(10)));
        assert!(judge_trusting(&w, &RankRules::today(), &every(&w), &[(1, 0)]).applied.contains(&(1, 0)));
    }

    // spec: notes/rank-design.md (Rules: outranks)
    #[test]
    fn equal_ranks_cannot_touch_each_other() {
        let w = [c(S, 1, &[(A, Admin(10)), (B, Admin(10))], &[]), c(A, 2, &[(B, Gone)], &[0])];
        assert_eq!(on_t(&read(&w, RankRules::spec()), B), Admin(10));
        assert_eq!(on_t(&read(&w, control("rank-equal")), B), Gone);
    }

    // spec: notes/rank-design.md (Rules: a holder may lower its own grant); ability 2
    #[test]
    fn a_holder_moves_itself_junior_and_never_senior() {
        let w = [c(S, 1, &[(X, Admin(10)), (Y, Admin(20))], &[]), c(X, 2, &[(X, Admin(5))], &[]), c(X, 3, &[(X, Admin(30))], &[]), c(Y, 4, &[(X, Gone)], &[0, 1, 2])];
        let rd = read(&w, RankRules::spec());
        assert!(!rd.applied.contains(&(1, 0)), "moving itself senior");
        assert_eq!(on_t(&rd, X), Gone, "at 30, Y at 20 outranks it");
    }

    // spec: notes/rank-design.md (Rules: a grant gives any rank up to the granter's own); ability 3
    #[test]
    fn a_grant_gives_a_rank_up_to_the_granters_own() {
        let w = [c(S, 1, &[(X, Admin(10))], &[]), c(X, 2, &[(Y, Admin(10)), (A, Admin(default_rank(10)))], &[]), c(X, 3, &[(B, Admin(5))], &[])];
        let rd = read(&w, RankRules::spec());
        assert_eq!((on_t(&rd, Y), on_t(&rd, A), on_t(&rd, B)), (Admin(10), Admin(20), Gone));
        // X removes the default-ranked grant it gave, not the equal one
        let w2 = [w[0].clone(), w[1].clone(), c(X, 4, &[(A, Gone), (Y, Gone)], &[1])];
        let rd2 = read(&w2, RankRules::spec());
        assert_eq!((on_t(&rd2, Y), on_t(&rd2, A)), (Admin(10), Gone));
    }

    // spec: notes/rank-design.md (Rules: a commit judged against the state before it); ability 4
    #[test]
    fn one_commit_puts_a_recovery_holder_senior_to_its_author() {
        // S grants R at its own rank 0 and moves itself to 10 in one commit
        let w = [c(S, 1, &[(R, Admin(0)), (S, Admin(10))], &[]), c(S, 2, &[(R, Gone)], &[0]), c(R, 3, &[(S, Gone)], &[0])];
        let rd = read(&w, RankRules::spec());
        assert!(rd.applied.contains(&(0, 0)) && rd.applied.contains(&(0, 1)));
        assert_eq!((on_t(&rd, R), on_t(&rd, S)), (Admin(0), Gone));
    }

    // spec: notes/rank-design.md (Rules: rank through a holder is the path's last hop's); ability 5
    #[test]
    fn rank_through_a_holder_is_the_last_hops() {
        // G at 15 on T; A, G's mint admin, is rank 0 on G; X admin on G and 25 on T directly
        let setup = [c(S, 1, &[(G, Admin(15)), (B, Admin(5)), (Y, Admin(20)), (X, Admin(25))], &[]), on_g(A, 2, &[(X, Admin(5))])];
        let mut w = setup.to_vec();
        w.push(via(A, 3, &[(B, Gone)], &[]));
        w.push(via(A, 4, &[(Y, Gone)], &[0]));
        let rd = read(&w, RankRules::spec());
        assert_eq!((on_t(&rd, B), on_t(&rd, Y)), (Admin(5), Gone));
        assert_eq!(rank_on_t(&rd, X), Some(15), "the most senior over its paths");
        assert_eq!(on_t(&read(&w, control("rank-first-hop")), B), Gone);
    }

    // spec: notes/rank-design.md (What follows: the lowering's list)
    #[test]
    fn a_seniors_list_keeps_what_it_names_and_voids_the_juniors_backdated_rest() {
        // X grants Y before S removes it (listed); X, removed, grants A stamped 5 and removes itself stamped 6
        let w = [c(S, 1, &[(X, Admin(10))], &[]), c(X, 3, &[(Y, Admin(20))], &[0]), c(S, 10, &[(X, Gone)], &[0, 1]), c(X, 5, &[(A, Admin(10))], &[]), c(X, 6, &[(X, Gone)], &[])];
        let rd = read(&w, RankRules::spec());
        assert_eq!((on_t(&rd, Y), on_t(&rd, A)), (Admin(20), Gone));
        assert!(!rd.applied.contains(&(4, 0)), "a backdated self-removal would undo what S kept");
    }

    // spec: notes/rank-design.md (Rules: re-rank is a touch); a re-rank to a junior rank judges as a lowering
    #[test]
    fn a_rerank_junior_voids_the_backdated_acts_it_takes() {
        // S moves X from 5 to 20 at 10; X then removes Y (10) stamped 5, and A (25) stamped 6
        let w = [c(S, 1, &[(X, Admin(5)), (Y, Admin(10)), (A, Admin(25))], &[]), c(S, 10, &[(X, Admin(20))], &[0]), c(X, 5, &[(Y, Gone)], &[0]), c(X, 6, &[(A, Gone)], &[0])];
        let rd = read(&w, RankRules::spec());
        assert_eq!(on_t(&rd, Y), Admin(10));
        assert_eq!(on_t(&rd, A), Gone, "at 20 X still outranks A");
        assert_eq!(on_t(&read(&w, control("rank-rerank-free")), Y), Gone);
    }

    // spec: notes/rank-design.md (Rank and the walk: reach)
    #[test]
    fn a_list_never_voids_what_its_author_could_not_have_touched() {
        // A, through G at 15, moves X from 20 to 25; X, senior on G, has G leave T down to write,
        // then removes G's grant, its list naming only G's leave
        let w = [c(S, 1, &[(X, Admin(20)), (G, Admin(15))], &[]), on_g(A, 2, &[(X, Admin(5))]), via(A, 3, &[(X, Admin(25))], &[]), via(X, 6, &[(G, Write)], &[]), c(X, 7, &[(G, Gone)], &[3])];
        assert_eq!(on_t(&read(&w, RankRules::spec()), X), Admin(25), "A's act was beyond X's reach");
        assert_eq!(on_t(&read(&w, control("rank-no-reach")), X), Admin(20));
    }

    // spec: notes/rank-design.md (Rank and the walk: reach)
    #[test]
    fn a_juniors_lowering_leaves_the_seniors_acts_for_a_senior_to_judge() {
        // X (10) grants R at its own rank and moves itself to 20; R lowers X, listing nothing; S
        // then removes X, listing nothing either: X's grant of R falls with S's removal
        let w = [c(S, 1, &[(X, Admin(10))], &[]), c(X, 2, &[(R, Admin(10)), (X, Admin(20))], &[]), c(R, 3, &[(X, Write)], &[]), c(S, 4, &[(X, Gone)], &[0])];
        let rd = read(&w, RankRules::spec());
        assert_eq!(on_t(&rd, R), Gone);
        assert_eq!(on_t(&read(&w, control("rank-full-restore")), R), Admin(10));
    }

    // spec: notes/rank-design.md (Rank and the walk: an applied verdict)
    #[test]
    fn an_applied_lowering_never_lands_on_a_holder_that_outranks_its_author() {
        // Y (15) leaves to write; X (20) lowers Y's write grant to write; S removes Y, its list
        // not naming Y's leave, which then falls: Y is back at 15 until S's removal, and X's lowering,
        // judged once, does not land on it
        let w = [c(S, 1, &[(X, Admin(20)), (Y, Admin(15))], &[]), c(Y, 2, &[(Y, Write)], &[]), c(X, 3, &[(Y, Write)], &[0]), c(Y, 4, &[(A, Admin(15))], &[]), c(S, 5, &[(Y, Gone)], &[0, 3])];
        let rd = read(&w, RankRules::spec());
        assert!(rd.applied.contains(&(3, 0)), "Y's grant of A at 4, when Y held 15 again, stands");
        assert!(!rd.applied.contains(&(2, 0)));
        assert!(!read(&w, control("rank-verdict-any")).applied.contains(&(3, 0)));
    }

    // spec: notes/rank-design.md (Rank and the walk: unapplied parts)
    #[test]
    fn a_rerank_questions_the_juniors_acts_no_pass_applied_yet() {
        // S moves B from 5 to 20 at 8; B, after it, grants R at 5 stamped 6 (unapplied while its
        // other backdated act, stamped 2, has it at 25) and grants R at 15 moving itself to 25 stamped 2
        let w = [c(S, 1, &[(B, Admin(5))], &[]), c(S, 8, &[(B, Admin(20))], &[0]), c(B, 6, &[(R, Admin(5)), (B, Admin(15))], &[]), c(B, 2, &[(R, Admin(15)), (B, Admin(25))], &[])];
        let rd = read(&w, RankRules::spec());
        assert_eq!(on_t(&rd, R), Gone);
        assert_eq!(on_t(&read(&w, control("rank-least-need")), R), Admin(5));
    }

    // spec: none (the search)
    #[test]
    #[ignore = "property"]
    fn rank_worlds_hold_plain() {
        let st = rank_search(3_000, &RankRules::spec());
        st.print("rank");
        assert_eq!(st.failures, 0, "{:?}", st.fail.first());
        assert!(st.get("backdated later acts") > 0 && st.get("honest worlds where rank acted") > 0);
    }

    // spec: none (the controls)
    #[test]
    #[ignore = "property"]
    fn each_rank_control_fails_plain() {
        for (m, kind) in [("rank-equal", "dispute"), ("rank-any", "dispute"), ("rank-first-hop", "undone"), ("rank-rerank-free", "survived")] {
            let st = rank_search(3_000, &control(m));
            st.print(m);
            assert!(st.kinds.get(kind).copied().unwrap_or(0) > 0, "{m} fails no {kind}");
        }
    }
}

