//! Two words on an earlier removal (notes/studies/vouching.md), studied, not the design: an admin's **vouch**, by which
//! the removal does not strike the acts it lists, and its own writer's **withdrawal**, by which it falls. Both are acts
//! that need admin and stand as any act does (spec/validity.md §1.4), and both are later than the removal. The rest is
//! the rule of spec/validity.md §1.4-§1.5, built here a second time and compared with `loops`
//! (`the_rule_without_the_two_words_is_the_specs_plain`).
//!
//! Whoever names an act gives a word for it: a removal by its list, an admin by a vouch. A word falls, as what its writer
//! did does, to a later removal of its writer that names not the act (`Builder::word`).
//!
//! A vouch is `Kind::Addendum`; one in `Facts::backs` is a withdrawal and lists nothing. Content is judged as an act that
//! needs write, without a path granted again (§2.5) or snapshots. There is no `until` and no finalize
//! (issues/drop-expiring-grants.md): `lasting` takes them out of a world.

use super::*;

/// The rule, and each of its clauses off as a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct How {
    /// A word falls to a later removal of its writer that names not the act it is for. Off: a list keeps what it names for
    /// good, and a vouch falls to a removal that names not the vouch.
    pub act: bool,
    /// In a loop that trust does not settle, a withdrawn taking falls that surely has not what it needs, whether it is
    /// read as standing or as fallen: no side can hold it.
    pub concede: bool,
    /// ... Off: read as standing alone.
    pub reason: bool,
    /// Control: ... before trust is asked.
    pub first: bool,
    /// A vouch and a withdrawal are later than the removal they are on.
    pub later: bool,
    /// Variant: a thing's grants give only while a making of it stands, not from one that could have applied.
    pub made: bool,
    /// A vouch speaks for acts on its own thing alone.
    pub own_thing: bool,
    /// A vouch needs what the act it is for needs. Off: write is enough.
    pub admins: bool,
    /// A vouch falls to a removal of its writer. Off: it counts once made.
    pub falls: bool,
    /// A removal may be withdrawn by its writer alone.
    pub own_back: bool,
    /// Variant: only where, read as standing, its withdrawal surely stands (a ring of odd length then stays open).
    pub narrow: bool,
    /// Control: a withdrawn taking of a loop falls wherever its withdrawal has ground if nothing else strikes.
    pub eager: bool,
    /// Variant: any taking no side can hold falls, withdrawn or not, so that a leave dated back ends a fork.
    pub any: bool,
    /// Off: a list keeps for good the content it names, and an addendum falls to a removal that names not the addendum.
    pub content: bool,
}

pub const RULE: How = How { act: true, concede: true, reason: true, first: false, later: true, made: false, own_thing: true, admins: true, falls: true, own_back: true, narrow: false, eager: false, any: false, content: true };

#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub w: World,
    pub backs: Set,
}

#[derive(Clone, Debug)]
struct Cut {
    by: usize,
    /// It strikes only where one of these stands, if any are given.
    with: Vec<usize>,
    /// It does not strike where one of each of these stands.
    but: Vec<Vec<usize>>,
}

#[derive(Clone, Debug)]
struct Way {
    by: Option<usize>,
    cuts: Vec<Cut>,
}

#[derive(Clone, Debug, Default)]
struct Node {
    needs: Vec<Vec<Way>>,
    strikes: bool,
    /// Its author's withdrawals of it.
    backs: Vec<usize>,
}

/// What asks for a grant.
struct Ask {
    i: Id,
    key: Key,
    need: Need,
    /// What a later removal must name, each, not to strike it.
    names: Vec<Id>,
    leaves: bool,
}

struct Builder<'a> {
    f: &'a Facts,
    how: How,
    rules: Rules,
    ids: Vec<Id>,
    vouches: Vec<Id>,
    give: BTreeMap<Id, usize>,
    take: BTreeMap<Id, usize>,
    nodes: Vec<Node>,
    words: BTreeMap<(Id, Id), usize>,
}

fn only_gives(w: &World, i: Id) -> bool {
    w.unlisted.contains(&i) && w.lowers(i).is_some() && !w.leave(i)
}
/// A lowering made as an explicit write: what vouches and withdrawals are on.
pub fn removal(w: &World, i: Id) -> bool {
    w.lowers(i).is_some() && !w.leave(i) && !only_gives(w, i)
}
pub fn takes(w: &World, i: Id) -> bool {
    !only_gives(w, i) && (w.lowers(i).is_some() || w.closes(i).is_some())
}
/// What a grant write leaves, and what that lets grant.
fn left(w: &World, i: Id) -> (Role, Role) {
    match &w.commits[i].kind {
        Kind::Grant { role, may_grant, .. } => (*role, grantable(*role, *may_grant)),
        _ => (Role::None, Role::None),
    }
}
fn list_of(w: &World, i: Id) -> Option<&Set> {
    match &w.commits[i].kind {
        Kind::Grant { frontier, .. } => Some(frontier),
        Kind::Addendum { list, .. } => Some(list),
        _ => None,
    }
}
fn names(w: &World, i: Id, x: Id) -> bool {
    list_of(w, i).is_some_and(|l| l.iter().any(|&c| w.cid(c) == w.cid(x)))
}
fn is_content(w: &World, i: Id) -> bool {
    matches!(w.commits[i].kind, Kind::Content)
}
pub fn key(w: &World, i: Id) -> Key {
    if is_content(w, i) { w.pos(i) } else { w.key(i) }
}
/// The removal a vouch or a withdrawal is on.
pub fn on_removal(w: &World, v: Id) -> Option<Id> {
    match w.commits[v].kind {
        Kind::Addendum { removal, .. } => Some(removal),
        _ => None,
    }
}
/// `w` with every grant untimed.
pub fn lasting(mut w: World) -> World {
    for c in &mut w.commits {
        if let Kind::Grant { until, finalize, .. } = &mut c.kind {
            (*until, *finalize) = (None, false);
        }
    }
    w
}
fn never() -> Vec<Vec<usize>> {
    vec![vec![]]
}

impl Builder<'_> {
    fn node(&mut self) -> usize {
        self.nodes.push(Node::default());
        self.nodes.len() - 1
    }

    /// The words by which removal `r` does not strike `x`.
    fn answers(&mut self, r: Id, x: Id) -> Vec<usize> {
        let w = &self.f.w;
        let mut out = vec![];
        let listed = names(w, r, x);
        let vs: Vec<Id> = self.vouches.iter().copied().filter(|&v| {
            on_removal(w, v).is_some_and(|o| w.cid(o) == w.cid(r)) && names(w, v, x) && v != x && (!self.how.own_thing || w.commits[v].on == w.commits[x].on) && (!self.how.later || w.key(v) > w.key(r))
        }).collect();
        if listed {
            out.push(self.word(r, x));
        }
        for v in vs {
            out.push(self.word(v, x));
        }
        out
    }

    /// The word for `x` that commit `c` gives.
    fn word(&mut self, c: Id, x: Id) -> usize {
        if let Some(&n) = self.words.get(&(c, x)) {
            return n;
        }
        let n = self.node();
        self.words.insert((c, x), n);
        let w = &self.f.w;
        let role = if self.how.admins && !is_content(w, x) { Role::Admin } else { Role::Write };
        let act = self.how.act && (self.how.content || !is_content(w, x));
        let names = vec![if act { x } else { c }];
        if !self.how.falls && on_removal(w, c).is_some() {
            return n;
        }
        let list = on_removal(w, c).is_none();
        if list && !act {
            return n;
        }
        for e in w.rests(c).to_vec() {
            let q = Ask { i: c, key: w.key(c), need: Need::Role(role), names: names.clone(), leaves: false };
            // (a list speaks where its removal stands, so its ground is asked there, and may be what it names)
            let ways = if list { vec![Way { by: None, cuts: self.later(&q, e, true) }] } else { self.ways(&q, e) };
            self.nodes[n].needs.push(ways);
        }
        n
    }

    /// The removals on `e` later than what asks that strike it.
    fn later(&mut self, q: &Ask, e: Grant, list: bool) -> Vec<Cut> {
        let w = &self.f.w;
        let of = |r: Id| w.sets(r) == Some(e) && removal(w, r) && w.cid(r) != w.cid(q.i) && w.key(r) > q.key && (q.leaves || { let (a, h) = left(w, r); !q.need.met(a, h) });
        let rs: Vec<Id> = self.ids.iter().copied().filter(|&r| of(r)).collect();
        rs.into_iter().filter_map(|r| {
            let by = self.take[&r];
            if !list {
                return Some(Cut { by, with: vec![], but: q.names.iter().map(|&x| self.answers(r, x)).collect() });
            }
            let but = q.names.iter().filter(|&&x| x != q.i).map(|&x| self.answers(r, x)).collect();
            // (one that names not the removal `q.i` strikes that itself)
            let with = self.answers(r, q.i);
            (!with.is_empty()).then_some(Cut { by, with, but })
        }).collect()
    }

    fn ways(&mut self, q: &Ask, e: Grant) -> Vec<Way> {
        let w = &self.f.w;
        if !w.made(e.0, q.key, self.ids.iter().copied()) {
            return vec![];
        }
        let met = |i: Id| { let (a, g) = left(w, i); q.need.met(a, g) };
        let gives = |&g: &Id| w.sets(g) == Some(e) && !w.leave(g) && w.key(g) < q.key && w.cid(g) != w.cid(q.i) && met(g) && (q.leaves || w.commits[g].ts <= q.key.0);
        let mut by: Vec<Option<Id>> = self.ids.iter().copied().filter(gives).map(Some).collect();
        if w.is_record(e) && q.need.met(Role::Admin, Role::Admin) {
            by.push(None);
        }
        let later = self.later(q, e, false);
        let earlier = |g: Option<Id>, r: Id| match w.closes(r) {
            Some(t) => t == e.0 && w.commits[r].ts < q.key.0,
            _ => w.sets(r) == Some(e) && !only_gives(w, r) && w.cid(r) != w.cid(q.i) && w.key(r) < q.key && g.is_none_or(|g| w.key(r) > w.key(g)) && !met(r),
        };
        by.into_iter().map(|g| {
            let cuts = self.ids.iter().filter(|&&r| earlier(g, r)).map(|r| Cut { by: self.take[r], with: vec![], but: never() }).chain(later.iter().cloned()).collect();
            Way { by: g.map(|g| self.give[&g]), cuts }
        }).collect()
    }
}

/// The acts a node holds, each with its reasons.
pub struct Built {
    nodes: Vec<Node>,
    give: BTreeMap<Id, usize>,
    pub take: BTreeMap<Id, usize>,
    words: BTreeMap<(Id, Id), usize>,
    /// Whether a node is a word.
    word: Vec<bool>,
    /// ... and one a vouch gives.
    vouched: Vec<bool>,
}

pub fn build(f: &Facts, how: How, held: &Set) -> Built {
    let w = &f.w;
    let rules = Rules::fixed();
    let could = signed::could(w, held, signed::Could::Rule);
    let mut ids: Vec<Id> = held.iter().copied().filter(|&i| w.grant_class(i) && w.well(i) && could.contains(&i)).collect();
    ids.sort_by_key(|&i| w.key(i));
    let on: Vec<Id> = held.iter().copied().filter(|&i| w.well(i) && on_removal(w, i).is_some()).collect();
    let (backs, vouches): (Vec<Id>, Vec<Id>) = on.into_iter().partition(|i| f.backs.contains(i));
    let content: Vec<Id> = held.iter().copied().filter(|&i| w.well(i) && is_content(w, i)).collect();
    let flagged = |i: Id| flag_grant(w, i).is_some_and(|r| r < Role::Admin);
    let two = |i: Id| flagged(i) || (takes(w, i) && matches!(w.commits[i].kind, Kind::Grant { role, .. } if role > Role::None));
    let mut b = Builder { f, how, rules, ids: ids.clone(), vouches, give: BTreeMap::new(), take: BTreeMap::new(), nodes: vec![], words: BTreeMap::new() };
    for &i in ids.iter().chain(&backs).chain(&content) {
        let n = b.node();
        b.give.insert(i, n);
        let t = if two(i) { b.node() } else { n };
        b.take.insert(i, t);
        b.nodes[t].strikes = (w.grant_class(i) && takes(w, i)) || backs.contains(&i);
    }
    for &i in ids.iter().chain(&backs).chain(&content) {
        let mut atoms = vec![(b.give[&i], flagged(i))];
        if two(i) {
            atoms.push((b.take[&i], false));
        }
        for (n, flag) in atoms {
            for e in w.rests(i).to_vec() {
                let need = if w.grant_class(i) { need(w, &b.rules, i, e, flag) } else { Need::Role(if is_content(w, i) { Role::Write } else { Role::Admin }) };
                let ways = b.ways(&Ask { i, key: key(w, i), need, names: vec![i], leaves: false }, e);
                b.nodes[n].needs.push(ways);
            }
            for e in w.rests(i).to_vec() {
                let makes: Vec<Id> = ids.iter().copied().filter(|&m| w.makes(m) == Some(e.0) && w.key(m) < key(w, i)).collect();
                if how.made && !makes.is_empty() {
                    let ways = makes.iter().map(|m| Way { by: Some(b.give[m]), cuts: vec![] }).collect();
                    b.nodes[n].needs.push(ways);
                }
            }
            if w.leave(i) && !w.rests(i).contains(&w.sets(i).unwrap()) {
                let e = w.sets(i).unwrap();
                let need = need(w, &b.rules, i, e, false);
                let ways = b.ways(&Ask { i, key: key(w, i), need, names: vec![i], leaves: true }, e);
                b.nodes[n].needs.push(ways);
            }
        }
    }
    // a withdrawal strikes the removal it is on, whole
    for &x in &backs {
        let o = on_removal(w, x).unwrap();
        for r in w.part_ids(w.cid(o)).filter(|r| b.take.contains_key(r) && removal(w, *r)) {
            let own = w.commits[r].author == w.commits[x].author && w.commits[r].on == w.commits[x].on;
            if (own || !how.own_back) && (!how.later || w.key(x) > w.key(r)) {
                let (g, t, by) = (b.give[&r], b.take[&r], b.take[&x]);
                for n in BTreeSet::from([g, t]) {
                    b.nodes[n].needs.push(vec![Way { by: None, cuts: vec![Cut { by, with: vec![], but: never() }] }]);
                }
                b.nodes[t].backs.push(by);
            }
        }
    }
    // a may-grant grant stands only where its actor has no grant, or as an admin's word
    for &i in ids.iter().filter(|&&i| flagged(i)) {
        let (e, at) = (w.sets(i).unwrap(), w.commits[i].ts);
        let mut ways = vec![];
        if w.made(e.0, w.key(i), ids.iter().copied()) {
            let has = |g: &Id| w.sets(*g) == Some(e) && !w.leave(*g) && w.key(*g) < w.key(i) && w.cid(*g) != w.cid(i) && left(w, *g).0 > Role::None;
            let after = |r: &Id, g: Option<Id>| (w.closes(*r) == Some(e.0) && w.commits[*r].ts < at) || (w.sets(*r) == Some(e) && !only_gives(w, *r) && w.key(*r) < w.key(i) && g.is_none_or(|g| w.key(g) < w.key(*r)) && left(w, *r).0 == Role::None);
            for g in w.is_record(e).then_some(None).into_iter().chain(ids.iter().copied().filter(has).map(Some)) {
                let cuts = ids.iter().filter(|r| after(r, g)).map(|r| Cut { by: b.take[r], with: vec![], but: never() }).collect();
                ways.push(Way { by: g.map(|g| b.give[&g]), cuts });
            }
        }
        let has = b.node();
        b.nodes[has].needs.push(ways);
        let free = b.node();
        let word = b.take[&i];
        b.nodes[free].needs.push(vec![Way { by: None, cuts: vec![Cut { by: has, with: vec![], but: never() }] }, Way { by: Some(word), cuts: vec![] }]);
        let g = b.give[&i];
        b.nodes[g].needs.push(vec![Way { by: Some(free), cuts: vec![] }]);
    }
    let mut word = vec![false; b.nodes.len()];
    b.words.values().for_each(|&n| word[n] = true);
    let mut vouched = vec![false; b.nodes.len()];
    b.words.iter().filter(|x| on_removal(w, x.0 .0).is_some()).for_each(|x| vouched[*x.1] = true);
    Built { word, vouched, nodes: b.nodes, give: b.give, take: b.take, words: b.words }
}

type Fixed = Vec<Option<bool>>;

impl Built {
    fn stands(&self, strike: &dyn Fn(usize) -> bool, fixed: &Fixed) -> Vec<bool> {
        let mut out = vec![false; self.nodes.len()];
        loop {
            let mut moved = false;
            for i in 0..out.len() {
                if out[i] {
                    continue;
                }
                let way = |v: &Way| v.by.is_none_or(|g| out[g]) && !v.cuts.iter().any(|c| strike(c.by) && (c.with.is_empty() || c.with.iter().any(|&x| strike(x))) && !c.but.iter().all(|a| a.iter().any(|&x| out[x])));
                if fixed[i].unwrap_or_else(|| self.nodes[i].needs.iter().all(|n| n.iter().any(way))) {
                    out[i] = true;
                    moved = true;
                }
            }
            if !moved {
                return out;
            }
        }
    }
    /// What stands where of the takings only those `strike` holds do.
    fn only(&self, strike: &dyn Fn(usize) -> bool, fixed: &Fixed) -> Vec<bool> {
        let words = self.stands(&|x| self.word[x] || strike(x), fixed);
        self.stands(&|x| (self.word[x] && words[x]) || strike(x), fixed)
    }
    /// Whether `r` surely has not what it needs where `low` surely stands and `high` may.
    fn gone(&self, r: usize, low: &[bool], high: &[bool]) -> bool {
        !self.nodes[r].needs.iter().all(|n| n.iter().any(|v| v.by.is_none_or(|g| high[g]) && !v.cuts.iter().any(|c| low[c.by] && (c.with.is_empty() || c.with.iter().any(|&x| low[x])) && !c.but.iter().all(|a| a.iter().any(|&x| high[x])))))
    }
    /// What surely stands, and what may.
    fn known(&self, fixed: &Fixed) -> (Vec<bool>, Vec<bool>) {
        let mut low = vec![false; self.nodes.len()];
        loop {
            let high = self.stands(&|r| low[r], fixed);
            let next = self.stands(&|r| high[r], fixed);
            if next == low {
                return (low, high);
            }
            low = next;
        }
    }
    fn loops(&self, low: &[bool], high: &[bool]) -> Vec<Vec<usize>> {
        let n = low.len();
        let open: Vec<bool> = (0..n).map(|i| high[i] && !low[i]).collect();
        let reads = |i: usize| -> Vec<usize> {
            let mut out = vec![];
            for v in self.nodes[i].needs.iter().flatten() {
                let dead = |c: &Cut| low[c.by] && (c.with.is_empty() || c.with.iter().any(|&x| low[x])) && c.but.iter().any(|a| !a.iter().any(|&x| high[x]));
                if v.by.is_some_and(|g| !high[g]) || v.cuts.iter().any(dead) {
                    continue;
                }
                out.extend(v.by);
                for c in v.cuts.iter().filter(|c| high[c.by] && (c.with.is_empty() || c.with.iter().any(|&x| high[x])) && !c.but.iter().all(|a| a.iter().any(|&x| low[x]))) {
                    out.push(c.by);
                    out.extend(&c.with);
                    out.extend(c.but.iter().flatten());
                }
            }
            out.retain(|&x| open[x]);
            out
        };
        let next: Vec<Vec<usize>> = (0..n).map(|i| if open[i] { reads(i) } else { vec![] }).collect();
        let reach: Vec<Vec<bool>> = (0..n).map(|i| {
            let mut seen = vec![false; n];
            let mut todo = next[i].clone();
            while let Some(x) = todo.pop() {
                if !std::mem::replace(&mut seen[x], true) {
                    todo.extend(&next[x]);
                }
            }
            seen
        }).collect();
        (0..n).filter(|&i| open[i]).filter_map(|i| {
            let all: Vec<usize> = (0..n).filter(|&j| reach[i][j]).collect();
            (all.iter().all(|&j| reach[j][i]) && all.first() == Some(&i)).then_some(all)
        }).collect()
    }
    fn defends(&self, of: &[usize], low: &[bool], grounds: &[bool], fixed: &Fixed) -> Vec<usize> {
        let mut set = of.to_vec();
        loop {
            let left = self.stands(&|x| low[x] || set.contains(&x), fixed);
            let given: Fixed = (0..left.len()).map(|x| fixed[x].or((!grounds[x]).then_some(false))).collect();
            let held = self.stands(&|x| left[x], &given);
            let was = set.len();
            set.retain(|&r| held[r]);
            if set.len() == was {
                return set;
            }
        }
    }
    fn rests(&self, l: &[usize], of: &[usize], all: &dyn Fn(usize) -> bool, fixed: &Fixed, how: How) -> bool {
        let mut f = fixed.clone();
        for &r in of {
            f[r] = Some(true);
        }
        let on = self.settle_from(f, &|_| false, &|_| false, how).stands;
        let (mut near, mut up, mut k) = (l.to_vec(), l.to_vec(), 0);
        while let Some(&a) = up.get(k) {
            k += 1;
            for v in self.nodes[a].needs.iter().flatten() {
                near.extend(v.cuts.iter().map(|c| c.by));
                for g in v.by.into_iter().chain(v.cuts.iter().flat_map(|c| c.but.iter().flatten().copied())) {
                    if !up.contains(&g) {
                        up.push(g);
                    }
                }
            }
        }
        near.iter().all(|&r| !on[r] || !self.nodes[r].strikes || all(r))
    }
    fn settle_from(&self, mut fixed: Fixed, trust: &dyn Fn(usize) -> bool, picks: &dyn Fn(usize) -> bool, how: How) -> Settled {
        let n = self.nodes.len();
        let strikes = |r: usize| self.nodes[r].strikes;
        let asked: BTreeSet<usize> = self.nodes.iter().flat_map(|x| x.needs.iter().flatten().flat_map(|v| v.cuts.iter().map(|c| c.by))).filter(|&x| !strikes(x)).chain((0..n).filter(|&x| self.word[x] && !self.vouched[x])).collect();
        let trusted = |r: usize| trust(r);
        let up = self.only(&trusted, &vec![None; n]);
        let mut decided = vec![];
        loop {
            let (low, high) = self.known(&fixed);
            let loops = self.loops(&low, &high);
            let mut moved = false;
            for l in &loops {
                let of: Vec<usize> = l.iter().copied().filter(|&r| strikes(r)).collect();
                // beside a taking a user chose, that strikes what it stands on, a loop may hold none: its words fall
                if of.is_empty() {
                    l.iter().filter(|&&x| self.word[x]).for_each(|&x| fixed[x] = Some(false));
                    moved |= l.iter().any(|&x| self.word[x]);
                    continue;
                }
                let own = |r: usize| !self.only(&|x| low[x] || x == r, &fixed)[r];
                let conceded = |r: usize| how.concede && (how.any || self.nodes[r].backs.iter().any(|&b| high[b])) && {
                    let read = |v: bool| {
                        let mut f = fixed.clone();
                        f[r] = Some(v);
                        self.known(&f)
                    };
                    let falls = |v: bool| { let (low, high) = read(v); self.gone(r, &low, &high) };
                    if how.eager {
                        !self.stands(&|x| low[x] || x == r || self.nodes[r].backs.contains(&x), &fixed)[r]
                    } else {
                        falls(true) && (!how.narrow || self.nodes[r].backs.iter().any(|&b| read(true).0[b])) && (!how.reason || falls(false))
                    }
                };
                let mut taken: Vec<usize> = of.iter().copied().filter(|&r| own(r) || (how.first && conceded(r))).collect();
                if !taken.is_empty() {
                    taken.iter().for_each(|&r| fixed[r] = Some(false));
                    moved = true;
                    continue;
                }
                let mine: Vec<usize> = l.iter().copied().filter(|&r| trusted(r)).collect();
                let grounds: Vec<bool> = (0..n).map(|x| up[x] || low[x] || strikes(x) || asked.contains(&x)).collect();
                let mut stand = if mine.is_empty() {
                    vec![]
                } else if self.rests(l, &mine, &trusted, &fixed, how) {
                    mine
                } else {
                    self.defends(&mine, &low, &grounds, &fixed)
                };
                if stand.is_empty() {
                    taken = of.iter().copied().filter(|&r| conceded(r)).collect();
                    if !taken.is_empty() {
                        taken.iter().for_each(|&r| fixed[r] = Some(false));
                        moved = true;
                        continue;
                    }
                    stand = of.iter().copied().filter(|&r| picks(r)).collect();
                }
                if !stand.is_empty() {
                    stand.iter().for_each(|&r| fixed[r] = Some(true));
                    decided.push(l.clone());
                    moved = true;
                }
            }
            if !moved {
                return Settled { open: (0..n).map(|i| high[i] && !low[i]).collect(), stands: low, loops, decided };
            }
        }
    }
}

struct Settled {
    stands: Vec<bool>,
    open: Vec<bool>,
    loops: Vec<Vec<usize>>,
    decided: Vec<Vec<usize>>,
}

/// What each act a node holds is read as.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// What each part gives and what it takes: whether it stands, and whether it is undecided. A withdrawal's and a
    /// delta's two are one.
    pub on: BTreeMap<Id, [(bool, bool); 2]>,
    /// The words that stand, by the commit that gives them and the act they are for.
    pub words: BTreeSet<(Id, Id)>,
    /// The open forks, each its takings.
    pub forks: Vec<Vec<Id>>,
    /// The loops trust settled.
    pub decided: Vec<Vec<Id>>,
}

/// Reads what `held` holds under `trust`, a user choosing `picks` in what would be an open fork.
pub fn read_choosing(f: &Facts, how: How, held: &Set, trust: &Set, picks: &Set) -> Reading {
    let b = build(f, how, held);
    let at = |s: &Set| b.take.iter().filter(|(i, _)| s.contains(i)).map(|x| *x.1).collect::<BTreeSet<usize>>();
    let (t, p) = (at(trust), at(picks));
    let s = b.settle_from(vec![None; b.nodes.len()], &|r| t.contains(&r), &|r| p.contains(&r), how);
    let parts = |l: &Vec<usize>| b.take.iter().filter(|(_, n)| l.contains(n) && b.nodes[**n].strikes).map(|x| *x.0).collect::<Vec<Id>>();
    Reading {
        on: b.give.iter().map(|(&i, &g)| (i, [g, b.take[&i]].map(|n| (s.stands[n], s.open[n])))).collect(),
        words: b.words.iter().filter(|x| s.stands[*x.1]).map(|x| *x.0).collect(),
        forks: s.loops.iter().map(parts).collect(),
        decided: s.decided.iter().map(parts).collect(),
    }
}

pub fn read(f: &Facts, how: How, held: &Set, trust: &Set) -> Reading {
    read_choosing(f, how, held, trust, &Set::new())
}

/// The trust a user's choice of `r` leaves (spec/validity.md §5.2).
pub fn choose(f: &Facts, how: How, held: &Set, trust: &Set, r: Id) -> Set {
    let now = read(f, how, held, trust);
    let mut trust = trust.clone();
    if !now.forks.iter().any(|l| l.contains(&r)) {
        now.decided.iter().filter(|l| l.contains(&r)).flatten().for_each(|i| { trust.remove(i); });
    }
    read_choosing(f, how, held, &trust, &Set::from_iter([r])).trust(f)
}

/// Whether each of `new` falls where the rest is read as `on`.
pub fn falls_by(f: &Facts, how: How, held: &Set, on: &Reading, new: &Set) -> bool {
    let b = build(f, how, held);
    let mut fixed: Fixed = vec![None; b.nodes.len()];
    for (i, [g, t]) in on.on.iter().filter(|x| !new.contains(x.0)) {
        if let (Some(&a), Some(&c)) = (b.give.get(i), b.take.get(i)) {
            fixed[c] = Some(t.0);
            fixed[a] = Some(g.0);
        }
    }
    let (_, high) = b.known(&fixed);
    b.give.iter().chain(&b.take).filter(|x| new.contains(x.0)).all(|x| !high[*x.1]) && b.words.iter().filter(|x| new.contains(&x.0 .0)).all(|x| !high[*x.1])
}

/// Whether `trust` alone takes each of `new` down.
pub fn taken_by(f: &Facts, how: How, held: &Set, trust: &Set, new: &Set) -> bool {
    let b = build(f, how, held);
    let t: BTreeSet<usize> = b.take.iter().filter(|(i, _)| trust.contains(i)).map(|x| *x.1).collect();
    let up = b.only(&|x| t.contains(&x), &vec![None; b.nodes.len()]);
    b.give.iter().chain(&b.take).filter(|x| new.contains(x.0)).all(|x| !up[*x.1]) && b.words.iter().filter(|x| new.contains(&x.0 .0)).all(|x| !up[*x.1])
}

impl Reading {
    pub fn gives(&self, i: Id) -> bool {
        self.on.get(&i).is_some_and(|x| x[0].0)
    }
    pub fn takes(&self, i: Id) -> bool {
        self.on.get(&i).is_some_and(|x| x[1].0)
    }
    pub fn any(&self, i: Id) -> bool {
        self.gives(i) || self.takes(i)
    }
    /// What a node trusts after this reading: the takings that stand, a withdrawal among them.
    pub fn trust(&self, f: &Facts) -> Set {
        self.on.iter().filter(|(i, x)| x[1].0 && (f.backs.contains(i) || (f.w.grant_class(**i) && takes(&f.w, **i)))).map(|x| *x.0).collect()
    }
    /// The role grant `e` gives at `k`.
    pub fn role(&self, f: &Facts, e: Grant, k: Key) -> Role {
        let w = &f.w;
        let sets = |r: Id| w.sets(r) == Some(e) && w.key(r) < k;
        if !w.made(e.0, k, self.on.keys().copied()) || self.on.keys().any(|&r| w.closes(r) == Some(e.0) && self.takes(r) && w.commits[r].ts < k.0) {
            return Role::None;
        }
        let after = |g: Option<Id>, had: Role| self.on.keys().filter(|&&r| sets(r) && takes(w, r) && self.takes(r) && g.is_none_or(|g| w.key(g) < w.key(r))).map(|&r| left(w, r).0).fold(had, Role::min);
        let given = self.on.keys().filter(|&&g| sets(g) && !w.leave(g) && self.gives(g)).map(|&g| after(Some(g), left(w, g).0));
        given.chain(w.is_record(e).then(|| after(None, Role::Admin))).max().unwrap_or(Role::None)
    }
    /// The role `who` has at `on` along `path` at `k`.
    pub fn along(&self, f: &Facts, who: Thing, path: &[Thing], on: Thing, k: Key) -> Role {
        let all: Vec<Thing> = std::iter::once(who).chain(path.iter().copied()).chain([on]).collect();
        all.windows(2).map(|p| self.role(f, (p[0], p[1]), k)).min().unwrap()
    }
    pub fn now(&self, f: &Facts, who: Thing, on: Thing) -> Role {
        self.role(f, (who, on), (u32::MAX, 0, 0))
    }
}

impl Facts {
    pub fn all(&self) -> Set {
        (0..self.w.commits.len()).collect()
    }
    pub fn vouch(&mut self, by: Thing, ts: u32, path: &[Thing], on: Thing, r: Id, list: &[Id]) -> Id {
        self.w.addendum(by, ts, path, on, r, list)
    }
    pub fn withdraw(&mut self, by: Thing, ts: u32, path: &[Thing], on: Thing, r: Id) -> Id {
        let i = self.w.addendum(by, ts, path, on, r, &[]);
        self.backs.insert(i);
        i
    }
}

#[cfg(test)]
mod tests;
