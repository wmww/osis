//! What an honest node writes: what its user asks, and what it owes unasked.
use crate::*;
use std::collections::BTreeSet;

/// The keys that somebody can open: of which actor, of which level, and the set that gave that key first.
pub type Ring = BTreeSet<(Actor, Role, Id)>;
pub const LEVELS: [Role; 3] = [Role::Admin, Role::Write, Role::Read];

/// People and what has been written. Time goes on by one with each event, and is every honest clock but where a play sets one (`View::clock`).
#[derive(Clone, Debug, Default)]
pub struct Game {
    pub w: World,
    pub at: u64,
    /// When each commit was made, by true time.
    pub made: Vec<u64>,
    pub views: Vec<View>,
    /// Whether data keys are followed.
    pub data: bool,
    /// People who lie.
    pub bad: BTreeSet<Person>,
    /// What has once counted at each.
    pub ever: Vec<Set>,
    /// What somebody honest named because who wrote it was still in, by their reading.
    pub known: Set,
    /// What went wrong as it was written (check.rs).
    pub faults: Vec<String>,
}
/// Who signs: the actor, its keys, their level, and the path from there in to the writer's own actor.
#[derive(Clone, Debug)]
pub struct SignsAs { pub actor: Actor, pub keys: Set, pub level: Role, pub path: Vec<Step> }

impl World {
    /// The keys that open to `me` from the seals of these commits: each level's is sealed to the key of that level of who has the role.
    pub fn ring(&self, me: Actor, held: impl Iterator<Item = Id> + Clone) -> Ring {
        let mut ring: Ring = LEVELS.map(|l| (me, l, FIRST)).into();
        // (and the new keys of its own successions)
        for c in held.clone().filter(|&c| self.commits[c].by == me && self.stays(c).is_none()) { if let Kind::Next(_, top) = self.commits[c].kind { ring.extend(LEVELS.into_iter().filter(|&l| l <= top).map(|l| (self.commits[c].author, l, c))); } }
        loop {
            let n = ring.len();
            for x in held.clone().flat_map(|c| self.commits[c].seals.iter().filter(move |s| !self.junk.contains(&(c, s.to)))) {
                for l in LEVELS.into_iter().filter(|&l| l <= x.role) { if x.ends.iter().all(|&e| self.opens(&ring, x.to, e, l)) || !self.on(Rule::Together) && x.ends.iter().any(|&e| self.opens(&ring, x.to, e, l)) { ring.insert((x.of, l, self.key_of(x.set, l))); } }
            }
            if ring.len() == n { return ring; }
        }
    }
    /// Whether a ring holds the key of this level of a set.
    pub fn opens(&self, ring: &Ring, a: Actor, set: Id, level: Role) -> bool { ring.contains(&(a, level, self.key_of(set, level))) }
}

impl Game {
    pub fn new(people: usize) -> Game {
        let mut g = Game { at: 1, ..Game::default() };
        g.w.behind = vec![None; people];
        g.views = (0..people).map(|me| View { me, ..View::default() }).collect();
        g
    }
    pub fn view(&self, p: Person) -> &View { &self.views[p] }
    pub fn role(&self, p: Person, t: Thing, a: Actor) -> Role { self.view(p).now().things[t].role(a) }
    pub fn counts(&self, p: Person, c: Id) -> bool { self.view(p).now().things[self.w.commits[c].on].counts(c) }

    // ---- Set up ----
    /// A new thing, minted with actor `a`; everybody knows that it is there.
    pub fn thing(&mut self, a: Actor) -> Thing { self.w.mint.push(a); for p in 0..self.views.len() { self.hear(p, &[]); } self.w.mint.len() - 1 }
    /// `p`, an admin of thing `t`, gives it an actor.
    pub fn actor(&mut self, p: Person, t: Thing) -> Actor {
        self.w.behind.push(Some(t));
        let f = self.w.behind.len() - 1;
        let seals = vec![Seal { of: f, set: FIRST, role: Role::Admin, had: Role::Admin, to: p, ends: [FIRST].into() }];
        let by = self.signs(p, t, Role::Admin, None).expect("an admin");
        let c = self.draft(p, t, by, Kind::Seal);
        self.add(p, Commit { seals, ..c });
        self.says(p);
        f
    }

    // ---- Hearing ----
    pub fn hear(&mut self, p: Person, l: &[Id]) { self.at += 1; self.views[p].passed = self.at; self.w.hear(&mut self.views[p], self.at, l, true); }
    /// A complete pass that brings nothing.
    pub fn pass(&mut self, p: Person) { self.at += 1; self.views[p].passed = self.at; }
    /// The same of a part of what there is.
    pub fn hear_part(&mut self, p: Person, l: &[Id]) { self.at += 1; self.w.hear(&mut self.views[p], self.at, l, false); }
    /// `to` hears all that `p` holds, as one batch, and writes what it owes.
    pub fn tell(&mut self, p: Person, to: &[Person]) {
        let l: Vec<Id> = self.views[p].held.keys().copied().collect();
        for &q in to { self.hear(q, &l); self.says(q); }
    }

    // ---- Writing ----
    /// How `p` signs on thing `t` for what takes `need`, as `only` or whichever of its actors has the role.
    pub fn signs(&self, p: Person, t: Thing, need: Role, only: Option<Actor>) -> Option<SignsAs> {
        self.signs_by(p, t, need, if need == Role::Admin { Role::Admin } else { Role::Write }, only)
    }
    /// The same with its key of this level, whatever role that takes.
    pub fn signs_by(&self, p: Person, t: Thing, need: Role, level: Role, only: Option<Actor>) -> Option<SignsAs> {
        let ring = self.w.ring(p, self.views[p].held.keys().copied());
        self.signs_in(p, t, need, level, only, &ring, &mut BTreeSet::new())
    }
    fn signs_in(&self, p: Person, t: Thing, need: Role, level: Role, only: Option<Actor>, ring: &Ring, seen: &mut BTreeSet<Actor>) -> Option<SignsAs> {
        let (v, now) = (&self.views[p], self.views[p].now());
        for (&a, &l) in &now.mine {
            if only.is_some_and(|x| x != a) || l < level || now.things[t].role(a) < need || seen.contains(&a) { continue; }
            let by = self.w.goes(v, t, a).0;
            // with a key of each end that it holds, those it does not go by among them
            let all = if self.w.on(Rule::Each) { self.w.ends(a, &v.ids(), &|l| l).0 } else { Set::new() };
            let has = |e: &Id| self.w.opens(ring, a, *e, level);
            let Some(&one) = by.iter().find(|e| has(e)) else { continue };
            let keys: Set = if self.w.on(Rule::Each) { by.iter().chain(&all).copied().filter(has).collect() } else { [one].into() };
            let path = match self.w.behind[a] {
                None => vec![],
                Some(b) => {
                    seen.insert(a);
                    let s = self.signs_in(p, b, level, level, None, ring, seen);
                    seen.remove(&a);
                    let Some(s) = s else { continue };
                    [vec![(s.actor, s.keys)], s.path].concat()
                }
            };
            return Some(SignsAs { actor: a, keys, level, path });
        }
        None
    }
    /// Its clock, and above all that it holds of the thing.
    fn stamp(&self, p: Person, t: Thing) -> u64 {
        let v = &self.views[p];
        let most = v.held.keys().map(|&c| &self.w.commits[c]).filter(|c| c.on == t).map(|c| c.ts + 1).max().unwrap_or(1);
        self.at.saturating_add_signed(v.clock).max(most)
    }
    pub fn draft(&self, p: Person, on: Thing, s: SignsAs, kind: Kind) -> Commit {
        Commit { on, author: s.actor, keys: s.keys, level: s.level, ts: self.stamp(p, on), kind, roles: Set::new(), content: Set::new(), against: Set::new(), path: s.path, seals: vec![], deputy: Deputy::None, history: true, under: Option::None, tells: vec![], by: p }
    }
    /// A commit made, by whomever, that nobody has heard of.
    pub fn push(&mut self, c: Commit) -> Id { self.w.commits.push(c); self.made.push(self.at); self.w.commits.len() - 1 }
    pub fn add(&mut self, p: Person, c: Commit) -> Id {
        if std::env::var_os("TRACE").is_some() { println!("{}: by {p} on {} as {} {:?} stays {:?} roles {:?} against {:?}", self.w.commits.len(), c.on, c.author, c.kind, c.under, c.roles, c.against); }
        let (i, passed) = (self.push(c), self.views[p].passed);
        self.hear(p, &[i]);
        self.views[p].passed = passed;
        i
    }
    /// What `p`'s user does on `t`, where it may: a grant, a text. Then what it owes.
    pub fn act(&mut self, p: Person, t: Thing, kind: Kind) -> Option<Id> { self.act_as(p, t, kind, None) }
    pub fn act_as(&mut self, p: Person, t: Thing, kind: Kind, a: Option<Actor>) -> Option<Id> {
        self.at += 1;
        if self.views[p].now().pending.contains(&t) { return None; }
        let need = if matches!(kind, Kind::Give(..) | Kind::Lower(..)) { Role::Admin } else { Role::Write };
        let s = match kind { Kind::Lower(x, _) if a == Some(x) => self.signs_leaving(p, t, x)?, _ => self.signs(p, t, need, a)? };
        let mut c = self.draft(p, t, s, kind.clone());
        if let Kind::Give(x, _) = kind { c.against = self.views[p].now().sides[t].ends.get(&x).map(|e| e.1.clone()).unwrap_or_else(|| self.w.goes(&self.views[p], t, x).1); }
        if let Kind::Lower(x, _) = kind { (c.roles, c.content) = self.list(p, t, x, c.author); }
        if self.data {
            let (v, r, n) = (&self.views[p], &self.views[p].now().things[t], self.w.commits.len());
            let all = r.held_by().filter(|&a| r.role(a) >= Role::Read);
            match kind {
                Kind::Lower(x, l) if l < Role::Read => c.tells = all.filter(|&a| a != x).map(|a| (Some(n), a)).collect(),
                Kind::Give(a, l) if l >= Role::Read => c.tells = vec![(self.w.data_key(v, t), a)],
                _ => c.under = self.w.data_key(v, t),
            }
        }
        // (issues/let-in-by-who-had-not-heard.md: what it lists by keys since replaced, of which the writer has not heard)
        if matches!(kind, Kind::Lower(..)) { let v = &self.views[p]; self.known.extend(c.roles.iter().chain(&c.content).filter(|&&c| (0..self.w.commits.len()).any(|s| self.w.is_next(s) && self.w.commits[s].author == self.w.commits[c].author && !v.held.contains_key(&s) && self.w.replaces(s, c)))); }
        let i = self.add(p, c);
        self.says(p);
        Some(i)
    }
    /// A grant by who is no admin and may let others in, where `p` has such a role by one of its actors.
    pub fn lets_in(&mut self, p: Person, t: Thing, a: Actor, role: Role, deputy: Deputy) -> Option<Id> {
        self.at += 1;
        let now = self.views[p].now();
        if now.pending.contains(&t) { return None; }
        let all: Vec<Actor> = now.mine.keys().copied().filter(|&x| now.things[t].role(x) >= role).collect();
        let c = all.into_iter().find_map(|x| {
            let by = self.signs(p, t, Role::Write, Some(x))?;
            let c = Commit { deputy, against: self.w.goes(&self.views[p], t, a).1, ..self.draft(p, t, by, Kind::Give(a, role)) };
            self.after(p, &c, |_, r, i| r.up(Node::Gives(i))).then_some(c)
        })?;
        let i = self.add(p, c);
        self.says(p);
        Some(i)
    }
    /// A leave takes the key for admin, and any role.
    fn signs_leaving(&self, p: Person, t: Thing, a: Actor) -> Option<SignsAs> {
        self.signs_by(p, t, Role::Sync, Role::Admin, Some(a))
    }
    /// What a lowering of `x` by `a` names: all of x's that counts here, what its vouches keep, and its successions gone by.
    pub fn list(&self, p: Person, t: Thing, x: Actor, a: Actor) -> (Set, Set) {
        let (w, v, r) = (&self.w, &self.views[p], &self.views[p].now().things[t]);
        let on = |c: &Id| w.commits[*c].on == t && !w.is_next(*c) && r.counts(*c);
        let mut l: Set = v.held.keys().copied().filter(|c| on(c) && w.commits[*c].author == x).collect();
        let kept: Set = l.iter().flat_map(|&c| w.commits[c].roles.iter().copied()).filter(|c| v.held.contains_key(c) && on(c)).collect();
        l.extend(kept);
        // (but not what takes the writer's own ground)
        l.retain(|&c| !matches!(w.commits[c].kind, Kind::Lower(y, _) if y == a && x != a));
        let (content, roles): (Set, Set) = l.into_iter().partition(|&c| w.is_content(c));
        (roles.into_iter().chain(w.goes(v, t, x).1).collect(), content)
    }

    /// A snapshot of all content that shows here, but for what came after the date of a succession that asks about it and that nobody has vouched for.
    pub fn compact(&mut self, p: Person, t: Thing) -> Option<Id> {
        let (w, v, r) = (&self.w, &self.views[p], &self.views[p].now().things[t]);
        let late = |c: Id| r.asks[&c].iter().any(|&s| !r.said(w, c, s) && v.held[&c] > w.commits[s].ts);
        let all: Set = v.held.keys().copied().filter(|&c| w.commits[c].on == t && w.commits[c].kind == Kind::Text && r.shows(w, c) && !(w.on(Rule::Guard) && late(c))).collect();
        self.at += 1;
        let by = self.signs(p, t, Role::Write, None).filter(|_| !self.views[p].now().pending.contains(&t))?;
        let c = self.draft(p, t, by, Kind::Snapshot(all));
        let i = self.add(p, c);
        self.check_folded(p);
        self.says(p);
        Some(i)
    }

    // ---- What it owes ----
    /// Writes what it owes, one commit after another, until it owes nothing. Whether it wrote.
    pub fn says(&mut self, p: Person) -> bool {
        for n in 0.. {
            if n == 60 { self.faults.push(format!("rest: {p} is never done")); return true; }
            self.at += 1;
            let Some(c) = self.owes(p) else { return n > 0 };
            let named: Vec<Id> = c.roles.union(&c.content).copied().filter(|&x| { let now = self.views[p].now(); self.w.is_in(x, &now.things, &now.sides, &now.mine) == Some(true) }).collect();
            self.known.extend(named);
            // (what came after the change, and by a clock that is wrong before it: README.md, What it costs)
            let wrong: Vec<Id> = c.roles.union(&c.content).copied().filter(|&x| c.against.union(&self.w.line(c.keys.iter().copied())).any(|&s| s != FIRST && self.made[x] > self.made[s] && (self.views[p].came(x) != self.views[p].held[&x] || self.w.commits[s].ts != self.made[s] && !self.bad.contains(&self.w.commits[s].by)))).collect();
            self.known.extend(wrong);
            let behind = self.views[p].behind.clone();
            self.add(p, c);
            self.check_seals(p, &behind);
        }
        true
    }
    /// Words first, then keys.
    pub fn owes(&self, p: Person) -> Option<Commit> {
        let now = self.views[p].now();
        let things: Vec<Thing> = (0..self.w.mint.len()).filter(|t| now.role(*t) > Role::None && !now.pending.contains(t)).collect();
        things.iter().find_map(|&t| self.answer(p, t)).or_else(|| (0..self.w.mint.len()).find_map(|t| self.own_word(p, t))).or_else(|| things.iter().find_map(|&t| self.vouch(p, t))).or_else(|| (self.w.mint.len() > 0).then(|| now.mine.keys().copied().collect::<Vec<_>>()).into_iter().flatten().find_map(|f| self.uphold(p, f).or_else(|| self.renew(p, f)).or_else(|| self.seal(p, f)))).or_else(|| (0..self.w.behind.len()).find_map(|f| self.hand_on(p, f))).or_else(|| things.iter().filter(|_| self.data && self.w.on(Rule::Tell)).find_map(|&t| {
            let l = self.w.untold(&self.views[p], t);
            let by = self.signs(p, t, Role::Write, None).filter(|_| !l.is_empty())?;
            Some(Commit { tells: l, ..self.draft(p, t, by, Kind::Seal) })
        }))
    }
    /// What asks about `c` here: the successions, and the lowerings that would take it but for a name.
    fn asked(&self, p: Person, c: Id) -> Set {
        let (w, com) = (&self.w, &self.w.commits[c]);
        let r = &self.views[p].now().things[com.on];
        let need = if matches!(com.kind, Kind::Give(..) | Kind::Lower(..)) || com.level == Role::Admin { Role::Admin } else { Role::Write };
        let cuts = self.views[p].held.keys().copied().filter(|&t| w.commits[t].on == com.on && t != c && w.key(t) > w.key(c) && matches!(w.commits[t].kind, Kind::Lower(a, l) if a == com.author && l < need) && r.up(Node::Takes(t)));
        r.asks.get(&c).into_iter().flatten().copied().chain(cuts).collect()
    }
    /// Whether `p` may speak for `c` against `x`: it had it before that, by its date and its coming; or, behind the author, who wrote it is in.
    pub fn may_say(&self, p: Person, c: Id, x: Id) -> bool {
        let (v, now) = (&self.views[p], self.views[p].now());
        // (who made the change knows by its own order what it had)
        let mine = self.w.on(Rule::Order) && self.w.commits[x].by == p;
        !self.w.on(Rule::InTime) || v.held[&c] < v.held[&x] && (mine || v.came(c) <= self.w.commits[x].ts)
            || self.w.on(Rule::Inner) && self.w.is_next(x) && self.w.is_in(c, &now.things, &now.sides, &now.mine) == Some(true)
    }
    fn may_name(&self, p: Person, c: Id) -> bool {
        let r = &self.views[p].now().things[self.w.commits[c].on];
        self.asked(p, c).into_iter().all(|x| r.said(&self.w, c, x) || self.may_say(p, c, x))
    }
    /// What `p`, who is behind F, knows to be F's of what is asked about there by all that these keys came of, as its word is against all of that. Of a thing that it has let go of it knows
    /// what it remembers.
    fn knows(&self, p: Person, t: Thing, by: &SignsAs) -> Vec<Id> {
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        let (r, line, f, level) = (&now.things[t], w.line(by.keys.iter().copied()), by.actor, by.level);
        let said = |c: Id, x: Id| v.held.keys().any(|&m| r.up(Node::Mine(m, c)) && w.speaks(m, c, x));
        let here = now.role(t) > Role::None;
        let asked = |c: Id| r.asks.get(&c).into_iter().flatten().copied().filter(|x| line.contains(x)).collect::<Vec<_>>();
        // (nor what its key could not sign, whoever's it is)
        v.held.keys().copied().filter(|&c| w.commits[c].on == t && w.commits[c].author == f && r.nodes.contains_key(&Node::Own(c)) && w.commits[c].level <= level && (here || v.left.get(&t).is_some_and(|l| l.contains(&c)))).filter(|&c| { let l = asked(c); !l.is_empty() && l.into_iter().all(|x| said(c, x) || self.may_say(p, c, x)) }).collect()
    }
    /// F's word for what it signed by replaced keys, where nobody has spoken for some of that. It takes no role, and no side.
    fn own_word(&self, p: Person, t: Thing) -> Option<Commit> {
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        if !w.on(Rule::Mine) || now.role(t) == Role::None && !v.left.contains_key(&t) { return None; }
        let all: Vec<Actor> = now.sides[t].ends.keys().copied().filter(|f| w.behind[*f].is_some() && now.mine.contains_key(f)).collect();
        for f in all { for s in now.sides[t].ends[&f].0.iter().copied().filter(|&s| s != FIRST) {
            let Some(by) = [Role::Admin, Role::Write].into_iter().find_map(|l| self.signs_by(p, t, Role::None, l, Some(f))) else { continue };
            let l = self.knows(p, t, &by);
            if l.is_empty() { continue; }
            // (spoken for whatever side one is on)
            let r = now.free(w, v, t);
            if !by.keys.iter().any(|&k| w.line([k]).contains(&s)) || l.iter().all(|&c| r.asks[&c].iter().all(|&x| !w.line([s]).contains(&x) || r.said(w, c, x))) { continue; }
            let mut c = self.draft(p, t, by, Kind::Vouch(None));
            (c.content, c.roles) = l.into_iter().partition(|&c| w.is_content(c));
            if self.after(p, &c, |_, r, i| r.up(Node::Own(i))) { return Some(c); }
        } }
        None
    }
    /// F's answer, by who is behind F and had T before the succession, where none stands: what it names is its word, and it ends the rest.
    fn answer(&self, p: Person, t: Thing) -> Option<Commit> {
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        let r = &now.things[t];
        let all: BTreeSet<Actor> = now.sides[t].ends.keys().copied().collect();
        for f in all {
            let own = now.mine.contains_key(&f) && w.behind[f].is_some();
            if !own && w.on(Rule::Alone) || r.role(f) == Role::None { continue; }
            for s in now.sides[t].ends[&f].0.iter().copied().filter(|&s| s != FIRST) {
                let had = v.since.get(&t).is_some_and(|&x| x < v.held[&s]);
                if !had && w.on(Rule::Had) { continue; }
                let need = if own { r.role(f).min(now.mine[&f]) } else { Role::Admin };
                // (signed by the key of the role that F has: an answer ends no more than that key would sign, so one for content says nothing of roles,
                // where it would stand by what it ends. An actor that only reads ends a leave of its own.)
                let Some(by) = (if need >= Role::Write { self.signs(p, t, need, own.then_some(f)) } else { self.signs_leaving(p, t, f) }) else { continue };
                if own && !by.keys.iter().any(|&k| w.line([k]).contains(&s)) { continue; }
                let stands = |x: Id| w.commits[x].level >= by.level && w.answers(x).is_some_and(|(a, z)| a == f && w.line([z]).contains(&s)) && r.up(Node::Own(x)) && (need < Role::Write || r.counts(x));
                if v.held.keys().any(|&x| w.commits[x].on == t && stands(x)) { continue; }
                let keep = self.knows(p, t, &by);
                let mut c = self.draft(p, t, by, Kind::Vouch(Some(s)));
                (c.content, c.roles) = keep.into_iter().partition(|&c| w.is_content(c));
                c.against = w.line([s]).into_iter().filter(|&x| x != FIRST).collect();
                // (not one that would be in a fork itself. One that comes to light as it ends what hid it is there for everybody else)
                let own = |l: &Vec<Node>, i: Id| l.iter().any(|n| matches!(n, Node::Ends(x, _) if *x == i));
                if self.after(p, &c, |_, r, i| r.up(Node::Own(i)) && !r.loops().iter().chain(&r.decided()).any(|l| own(l, i))) { return Some(c); }
            }
        }
        None
    }
    /// Names for all that it may speak for and that nobody has spoken for yet.
    fn vouch(&self, p: Person, t: Thing) -> Option<Commit> {
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        let r = &now.things[t];
        let mine = now.role(t);
        if mine < Role::Write { return None; }
        let bare = |c: Id| { let l = self.asked(p, c); l.iter().any(|&x| !r.said(w, c, x)) && self.may_name(p, c) };
        let l: Vec<Id> = v.held.keys().copied().filter(|&c| w.commits[c].on == t && !w.is_next(c) && w.need(c) <= mine && bare(c)).collect();
        for need in [Role::Admin, Role::Write] {
            let Some(by) = self.signs(p, t, need, None) else { continue };
            let of = |l: &[Id]| {
                let mut c = self.draft(p, t, by.clone(), Kind::Vouch(None));
                (c.content, c.roles) = l.iter().copied().partition(|&c| w.is_content(c));
                c.against = l.iter().flat_map(|&x| self.asked(p, x)).collect();
                c
            };
            let good = |l: &[Id]| !l.is_empty() && self.tries(p, &of(l), |w, r, i| r.up(Node::Own(i)) && l.iter().all(|&x| r.counts(x) && self.asked(p, x).into_iter().all(|y| r.said(w, x, y))));
            let l: Vec<Id> = l.iter().copied().filter(|&c| (w.need(c) == need) || need == Role::Admin).collect();
            if good(&l) { return Some(of(&l)); }
            // not what would open a fork, or not stand
            let each: Vec<Id> = l.iter().copied().filter(|&c| good(&[c])).collect();
            if good(&each) { return Some(of(&each)); }
            if let Some(&c) = each.first() { return Some(of(&[c])); }
        }
        None
    }
    /// What the node would make of the thing, were it to write this.
    fn after(&self, p: Person, c: &Commit, ok: impl Fn(&World, &Reading, Id) -> bool) -> bool {
        let (t, i) = (c.on, self.w.commits.len());
        let mut w = self.w.clone();
        w.commits.push(c.clone());
        let mut v = self.views[p].clone();
        v.held.insert(i, self.at + 1);
        ok(&w, &w.try_side(&v, t, self.at + 1, &BTreeSet::new()).1, i)
    }
    /// Whether it would open no fork, and read as it should.
    fn tries(&self, p: Person, c: &Commit, ok: impl Fn(&World, &Reading, Id) -> bool) -> bool {
        // (of roles: that a commit comes to be asked about, as a name for it falls, is no reason to keep silent of another)
        let forks = |r: &Reading| r.loops().iter().chain(&r.decided()).filter(|l| l.iter().any(|n| matches!(n, Node::Takes(_) | Node::Ends(..)))).count();
        self.after(p, c, |w, r, i| forks(r) <= forks(&self.views[p].now().things[c.on]) && ok(w, r, i))
    }

    // ---- Keys (README.md, The keys of an actor) ----
    /// Which of the keys of `f` that a node goes by it is to see replaced: those not good, and with them all that lead to one that this node will replace.
    pub fn due(&self, p: Person, f: Actor) -> Vec<(Id, Role)> {
        use std::collections::BTreeMap;
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        now.due.get_or_init(|| {
            let ring = w.ring(p, v.held.keys().copied());
            let can = |g: Actor, e: Id, l: Role| { let l = l.max(Role::Write); now.mine.get(&g).is_some_and(|&r| r >= l) && w.opens(&ring, g, e, l) && self.signs(p, w.behind[g].unwrap(), l, None).is_some() };
            let owned: Vec<(Actor, Set)> = now.mine.keys().filter_map(|&f| Some((f, w.goes_by(v, w.behind[f]?, f, true).0))).collect();
            let mut all: BTreeMap<Actor, Vec<(Id, Role)>> = owned.iter().map(|x| (x.0, vec![])).collect();
            // (of several good ends that open to it one will stay, and all who can tell know which: so a key is good by that one, also before the others are joined to it)
            let mut stay: BTreeMap<Actor, Id> = BTreeMap::new();
            loop {
                let mut more: Vec<(Actor, (Id, Role))> = owned.iter().flat_map(|&(f, _)| self.not_good(p, f, &stay).into_iter().map(move |x| (f, x))).collect();
                // what leads to a key that this node will replace: by one, or by several together that it all will
                for (f, ends) in owned.iter().filter(|_| w.on(Rule::Whole)) { for &e in ends { for l in LEVELS {
                    let goes = |g: Actor, y: Id| all.get(&g).is_some_and(|d| d.iter().any(|&(x, m)| m == l && can(g, x, l) && w.key_of(y, l) == w.key_of(x, l)));
                    let ends_of = |g: Actor| owned.iter().find(|x| x.0 == g).map(|x| &x.1);
                    let idle = |g: Actor, y: Id| ends_of(g).is_some_and(|e| !w.share(&[y].into(), e, l));
                    if can(*f, e, l) && self.seals_of(p, *f, e, l).any(|s| s.ends.iter().any(|&y| goes(s.to, y)) && s.ends.iter().all(|&y| goes(s.to, y) || idle(s.to, y))) { more.push((*f, (e, l))); }
                } } }
                let mut moved = false;
                for (f, x) in more { let d = all.get_mut(&f).unwrap(); if !d.contains(&x) { d.push(x); moved = true; } }
                let was = stay;
                stay = owned.iter().filter(|_| w.on(Rule::Stay)).filter_map(|(f, ends)| {
                    let good = |top: Role| -> Set { ends.iter().copied().filter(|&e| w.opens(&ring, *f, e, Role::Read)).filter(|e| !all[f].iter().any(|d| d.0 == *e && d.1 <= top)).collect() };
                    self.stays(&good(Role::Admin)).or_else(|| self.stays(&good(Role::Write))).map(|e| (*f, e))
                }).collect();
                if !moved && stay == was { return all; }
            }
        }).get(&f).cloned().unwrap_or_default()
    }
    /// The seals that count of the key of this level that a set has.
    fn seals_of(&self, p: Person, f: Actor, e: Id, l: Role) -> impl Iterator<Item = &Seal> + '_ {
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        let good = move |c: Id| if w.is_next(c) { !v.out.contains(&c) } else { now.things[w.commits[c].on].counts(c) };
        v.held.keys().filter(move |&&c| good(c)).flat_map(|&c| &w.commits[c].seals).filter(move |s| s.of == f && l <= s.role && w.key_of(s.set, l) == w.key_of(e, l))
    }
    /// Whether a node tells one end of `g`'s keys from another: it is behind `g`, or its user has chosen.
    fn tells(&self, p: Person, t: Thing, g: Actor) -> bool { let v = &self.views[p]; v.behind.contains(&g) || v.end.contains_key(&(t, g)) }
    /// The ends of `g`'s keys that a seal on `t` may be to: who can tell goes by their own; anybody else by all.
    fn ends_for(&self, p: Person, t: Thing, g: Actor, stay: &std::collections::BTreeMap<Actor, Id>) -> Set { let (w, v) = (&self.w, &self.views[p]); if let Some(&e) = stay.get(&g) { [e].into() } else if self.tells(p, t, g) { w.goes_by(v, t, g, true).0 } else { w.ends(g, &v.ids(), &|l| l).0 } }
    /// The keys of `f` that are open to who is not to have them: sealed to an actor without the role, or to a key that is no end; given by who is out; of a set that only these went on from.
    fn not_good(&self, p: Person, f: Actor, stay: &std::collections::BTreeMap<Actor, Id>) -> Vec<(Id, Role)> {
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        let Some(t) = w.behind[f].filter(|_| now.mine.contains_key(&f)) else { return vec![] };
        let stale = |s: &Seal, l: Role| { let e = self.ends_for(p, t, s.to, stay); now.things[t].role(s.to) < l || !s.ends.iter().any(|&x| w.share(&[x].into(), &e, l)) || !w.on(Rule::Together) && !s.ends.iter().all(|&x| w.share(&[x].into(), &e, l)) };
        // (what another side went on from is this side's end still)
        let ends = w.ends(f, &v.ids().difference(&v.aside).copied().collect(), &|l| l).0;
        w.goes_by(v, t, f, true).0.into_iter().flat_map(|e| LEVELS.map(|l| (e, l))).filter(|&(e, l)| !ends.contains(&e) || v.out.contains(&w.key_of(e, l)) || self.seals_of(p, f, e, l).any(|s| stale(s, l))).collect()
    }
    /// Of good ends, the one whose keys stay where all are joined: that by the last of those who made them, in an order of people that is the same for all. So of what one person made at once
    /// all stays, or none.
    fn stays(&self, of: &Set) -> Option<Id> { of.iter().copied().max_by_key(|&e| (e != FIRST).then(|| { let a = self.w.admin_set(e); (self.w.commits[if a == FIRST { e } else { a }].by, self.w.commits[e].by, self.w.key(e)) })) }
    /// What a set of `f`'s, which came of `of`, gives to each actor: up to which level, by its ends gone by, where these are good and it is not left out. Where that is less than it is to have, a
    /// succession says so, by one for nothing; and so, by who can tell, of other ends of it that what the set came of speaks of.
    fn seals(&self, p: Person, f: Actor, set: Id, of: &Set, has: Role) -> Vec<Seal> {
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        let t = w.behind[f].unwrap();
        // (whatever it was given to, in a succession or since)
        let before = |g: Actor| -> Set { let said = of.iter().map(|&e| w.says_of(e, Role::Read)).filter(|&e| e != FIRST).flat_map(|e| &w.commits[e].seals); said.chain(v.held.keys().flat_map(|&c| &w.commits[c].seals).filter(|s| s.of == f && s.role >= Role::Read && of.iter().any(|&e| w.key_of(s.set, Role::Read) == w.key_of(e, Role::Read)))).filter(|s| s.to == g).flat_map(|s| s.ends.iter().copied()).collect() };
        now.sides[t].ends.keys().filter(|&&g| g != f).flat_map(|&g| {
            let ends = w.ends_to(v, now, t, g);
            // (a seal for a level has those below it with it: so up to the first that is due, or that it is left out of)
            let role = LEVELS.into_iter().filter(|&l| l <= now.things[t].role(g).min(has)).find(|&l| !LEVELS.into_iter().filter(|&m| m <= l).any(|m| w.on(Rule::Sound) && self.leads_to_due(p, g, &ends, m) || of.iter().all(|&e| w.left_out(v, now, t, e, g, m)))).unwrap_or(Role::None);
            let line = w.line(ends.iter().copied());
            let others: Vec<Id> = if self.tells(p, t, g) { before(g).into_iter().filter(|x| !line.contains(x)).collect() } else { vec![] };
            let had = now.things[t].role(g).min(has);
            [Seal { of: f, set, role, had, to: g, ends }].into_iter().chain(others.into_iter().map(move |x| Seal { of: f, set, role: Role::None, had, to: g, ends: [x].into() })).collect::<Vec<_>>()
        }).collect()
    }
    /// Whether the key of this level of some of these ends of `g`, or any that its seed is sealed to and so on, is due.
    fn leads_to_due(&self, p: Person, g: Actor, ends: &Set, l: Role) -> bool {
        let (mut seen, mut todo): (BTreeSet<(Actor, Id)>, Vec<(Actor, Id)>) = (BTreeSet::new(), ends.iter().map(|&e| (g, e)).collect());
        while let Some(x) = todo.pop() {
            if !seen.insert(x) { continue; }
            if self.due(p, x.0).iter().any(|d| d.1 == l && self.w.key_of(d.0, l) == self.w.key_of(x.1, l)) { return true; }
            for s in self.views[p].held.keys().flat_map(|&c| &self.w.commits[c].seals).filter(|s| s.of == x.0 && l <= s.role && self.w.key_of(s.set, l) == self.w.key_of(x.1, l)) { todo.extend(s.ends.iter().map(|&e| (s.to, e))); }
        }
        false
    }
    /// New keys of `f`, where some are due that this node may replace: in place of all ends that it holds, and of those by who is out that nobody in went on from.
    fn renew(&self, p: Person, f: Actor) -> Option<Commit> {
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        let t = w.behind[f]?;
        let ring = w.ring(p, v.held.keys().copied());
        let level = [Role::Admin, Role::Write].into_iter().find(|&l| now.mine[&f] >= l)?;
        let of: Set = w.goes_by(v, t, f, true).0.into_iter().filter(|&e| w.opens(&ring, f, e, level) && !v.out.contains(&e)).collect();
        let over = |s: Id| v.held.keys().any(|&n| !v.out.contains(&n) && !v.aside.contains(&n) && matches!(&w.commits[n].kind, Kind::Next(l, _) if l.contains(&s)));
        let bad: Set = v.out.iter().copied().filter(|&s| w.on(Rule::Replace) && w.commits[s].author == f && w.opens(&ring, f, s, level) && !over(s)).collect();
        // (a new key for write helps nothing where others went on for admin from the admin set that it is of, or joined what it came of: it would be no end)
        let over = |e: Id| { let line = w.line([e]); v.held.keys().any(|&n| w.commits[n].author == f && !line.contains(&n) && matches!(&w.commits[n].kind, Kind::Next(l, Role::Admin) if if w.stays(n).is_some() { !l.is_disjoint(&line) } else { l.iter().any(|&x| w.admin_set(x) == w.admin_set(e)) })) };
        // (so who holds the key for write of the set that is, if given by who is out, goes on from that one)
        let of: Set = if level == Role::Write && bad.iter().any(|&e| !over(e)) { of.into_iter().filter(|&e| !over(e)).collect() } else { of };
        let due: Vec<(Id, Role)> = self.due(p, f).into_iter().filter(|(e, l)| of.contains(e) && *l <= level && (level == Role::Admin || !over(*e))).collect();
        let good: Set = of.iter().copied().filter(|e| due.iter().all(|d| d.0 != *e)).collect();
        // (one that is good stays, and nothing that leads to it is touched: who made it says so, or anybody where others are open to who is out)
        let stays = self.stays(&good);
        if stays.is_some_and(|k| due.is_empty() && bad.is_empty() && (of.len() == 1 || w.commits[k].by != p)) || stays.is_none() && due.is_empty() && bad.is_empty() { return None; }
        let set = w.commits.len();
        let mut of: Set = of.union(&bad).copied().collect();
        let one = |of: &Set| of.iter().map(|&x| w.admin_set(x)).collect::<Set>().len() == 1;
        let kind = if stays.is_some() { if one(&of) { Role::Write } else { level } } else if !bad.is_empty() || !one(&of) { level } else { due.iter().map(|d| d.1).max().unwrap_or(Role::Write).min(level) };
        // (who holds the key for write alone replaces within one admin set)
        if kind < Role::Admin { let a = w.admin_set(stays.or_else(|| of.iter().copied().find(|&e| !over(e))).or(of.first().copied())?); of.retain(|&x| w.admin_set(x) == a); }
        if stays.is_some() && of.len() == 1 { return None; }
        let level = if kind == Role::Admin { Role::Admin } else { Role::Write };
        let s = self.signs(p, t, level, None)?;
        let path = [vec![(s.actor, s.keys)], s.path].concat();
        let mut c = self.draft(p, t, SignsAs { actor: f, keys: of.clone(), level, path }, Kind::Next(of.clone(), kind));
        // (by the clock alone: whoever dates something ahead in A would push this on, and who is out has that long)
        c.ts = self.at.saturating_add_signed(v.clock);
        c.against = v.held.keys().copied().filter(|&x| w.commits[x].on == t && matches!(w.commits[x].kind, Kind::Lower(..))).collect();
        let has = if kind == Role::Admin || of.iter().any(|&e| w.opens(&ring, f, e, Role::Admin)) { Role::Admin } else { Role::Write };
        c.under = stays;
        c.seals = self.seals(p, f, set, &of, has);
        Some(c)
    }
    /// Its word that who made the keys of an end of `f`'s is in, where they signed by keys since replaced of an actor that this node is behind: others cannot tell.
    fn uphold(&self, p: Person, f: Actor) -> Option<Commit> {
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        let t = w.behind[f].filter(|_| w.on(Rule::Upheld))?;
        let old = |s: Id| { let Kind::Next(_, l) = w.commits[s].kind else { return false }; w.commits[s].path.iter().any(|(g, keys)| w.behind[*g].is_some() && w.ends(*g, &v.ids(), &|l| l).0.into_iter().any(|e| !w.share(&[e].into(), keys, l.max(Role::Write)))) };
        let l: Set = w.goes_by(v, t, f, true).0.into_iter().flat_map(|e| LEVELS.map(|l| w.key_of(e, l)).into_iter().chain([e])).filter(|&s| s != FIRST && !v.out.contains(&s) && old(s) && w.is_in(s, &now.things, &now.sides, &now.mine) == Some(true) && !w.upheld(v, now, s)).collect();
        let by = self.signs(p, t, Role::Write, None).filter(|_| !l.is_empty())?;
        Some(Commit { roles: l, ..self.draft(p, t, by, Kind::Seal) }).filter(|c| self.after(p, c, |_, r, i| r.counts(i)))
    }
    /// Seals for those that are to have the keys of an end and lack them.
    fn seal(&self, p: Person, f: Actor) -> Option<Commit> {
        let (w, v) = (&self.w, &self.views[p]);
        let t = w.behind[f]?;
        let ring = w.ring(p, v.held.keys().copied());
        let by = self.signs(p, t, Role::Write, None)?;
        let mut l = vec![];
        for e in w.goes_by(v, t, f, true).0 {
            let Some(has) = LEVELS.into_iter().find(|&l| w.opens(&ring, f, e, l)).filter(|_| !v.out.contains(&e)) else { continue };
            // (one that it opens by keys that are current alone)
            let lacks = |s: &Seal| { let to = if v.behind.contains(&s.to) { s.ends.clone() } else { w.ends(s.to, &v.ids(), &|l| l).0 }; LEVELS.into_iter().filter(|&l| l <= s.role).any(|l| !v.held.keys().flat_map(|&c| &w.commits[c].seals).any(|x| (x.of, x.to) == (f, s.to) && x.role >= l && w.key_of(x.set, l) == w.key_of(e, l) && x.ends.iter().all(|&y| w.share(&[y].into(), &to, l)))) };
            // (not to keys that this node has only just made, which those of somebody else's may yet stand in place of: that would spoil a good one)
            let new = |x: Id| x != FIRST && w.commits[x].by == p && v.held[&x] > v.passed && w.on(Rule::Answered);
            l.extend(self.seals(p, f, e, &[e].into(), has).into_iter().filter(|s| s.role >= Role::Read && !s.ends.iter().any(|&x| new(x)) && lacks(s)));
        }
        (!l.is_empty()).then(|| Commit { seals: l, ..self.draft(p, t, by, Kind::Seal) })
    }
    /// Who made the keys of an end and is out seals them to those who are in, who then replace them with their own. It takes no role: whoever opens a seed
    /// checks it against the key.
    fn hand_on(&self, p: Person, f: Actor) -> Option<Commit> {
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        let t = w.behind[f].filter(|t| w.on(Rule::Hands) && !now.mine.contains_key(&f) && v.since.contains_key(t))?;
        let ends = w.ends(f, &v.ids(), &|l| l).0;
        let l: Vec<Seal> = ends.into_iter().filter(|&e| e != FIRST && w.commits[e].by == p).flat_map(|e| now.sides[t].ends.iter().map(move |x| (e, x))).filter_map(|(e, (&g, (to, _)))| {
            let Kind::Next(_, top) = w.commits[e].kind else { return None };
            let role = now.things[t].role(g).min(top);
            let has = v.held.keys().flat_map(|&c| &w.commits[c].seals).any(|x| (x.of, x.set, x.to) == (f, e, g) && x.role >= role);
            (role >= Role::Read && g != f && !has).then(|| Seal { of: f, set: e, role, had: role, to: g, ends: to.clone() })
        }).collect();
        let by = SignsAs { actor: p, keys: [FIRST].into(), level: Role::Write, path: vec![] };
        (!l.is_empty()).then(|| Commit { seals: l, ..self.draft(p, t, by, Kind::Seal) })
    }
}
