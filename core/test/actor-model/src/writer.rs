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
        for c in held.clone().filter(|&c| self.commits[c].by == me) { if let Kind::Next(_, top) = self.commits[c].kind { ring.extend(LEVELS.into_iter().filter(|&l| l <= top).map(|l| (self.commits[c].author, l, c))); } }
        loop {
            let n = ring.len();
            for x in held.clone().flat_map(|c| &self.commits[c].seals) {
                for l in LEVELS.into_iter().filter(|&l| l <= x.role) { if x.ends.iter().any(|&e| self.opens(&ring, x.to, e, l)) { ring.insert((x.of, l, self.key_of(x.set, l))); } }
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
        let seals = vec![Seal { of: f, set: FIRST, role: Role::Admin, to: p, ends: [FIRST].into() }];
        let by = self.signs(p, t, Role::Admin, None).expect("an admin");
        let c = self.draft(p, t, by, Kind::Seal);
        self.add(p, Commit { seals, ..c });
        self.says(p);
        f
    }

    // ---- Hearing ----
    pub fn hear(&mut self, p: Person, l: &[Id]) { self.at += 1; self.w.hear(&mut self.views[p], self.at, l, true); }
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
        if std::env::var_os("TRACE").is_some() { println!("{}: by {p} on {} as {} {:?} roles {:?} against {:?}", self.w.commits.len(), c.on, c.author, c.kind, c.roles, c.against); }
        let i = self.push(c);
        self.hear(p, &[i]);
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
            self.add(p, c);
            self.check_seals(p);
        }
        true
    }
    /// Words first, then keys.
    pub fn owes(&self, p: Person) -> Option<Commit> {
        let now = self.views[p].now();
        let things: Vec<Thing> = (0..self.w.mint.len()).filter(|t| now.role(*t) > Role::None && !now.pending.contains(t)).collect();
        things.iter().find_map(|&t| self.answer(p, t)).or_else(|| (0..self.w.mint.len()).find_map(|t| self.own_word(p, t))).or_else(|| things.iter().find_map(|&t| self.vouch(p, t).or_else(|| self.close(p, t)))).or_else(|| (self.w.mint.len() > 0).then(|| now.mine.keys().copied().collect::<Vec<_>>()).into_iter().flatten().find_map(|f| self.renew(p, f).or_else(|| self.seal(p, f)))).or_else(|| (0..self.w.behind.len()).find_map(|f| self.hand_on(p, f))).or_else(|| things.iter().filter(|_| self.data && self.w.on(Rule::Tell)).find_map(|&t| {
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
    /// The lowering by which an admin closes who left and might let others in: else it still could, by any date.
    fn close(&self, p: Person, t: Thing) -> Option<Commit> {
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        let r = &now.things[t];
        let on = |c: Id| w.commits[c].on == t && r.counts(c);
        let a = v.held.keys().copied().filter(|&l| w.leaves(l) && on(l)).map(|l| (l, w.commits[l].author)).find(|&(l, a)| r.role(a) == Role::None && !now.mine.contains_key(&a)
            && v.held.keys().any(|&g| on(g) && matches!(w.commits[g].kind, Kind::Give(x, _) if x == a) && w.commits[g].deputy > Deputy::None)
            && !v.held.keys().any(|&x| on(x) && !w.leaves(x) && matches!(w.commits[x].kind, Kind::Lower(y, _) if y == a) && w.key(x) > w.key(l)))?.1;
        let by = self.signs(p, t, Role::Admin, None).filter(|_| w.on(Rule::Close))?;
        let mut c = self.draft(p, t, by, Kind::Lower(a, Role::None));
        (c.roles, c.content) = self.list(p, t, a, c.author);
        self.tries(p, &c, |_, r, i| r.up(Node::Takes(i))).then_some(c)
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

    // ---- Keys ----
    /// Of the ends of `f`'s keys that a node goes by, the keys that are sealed to one that is no end's or to an actor without the role; and those
    /// given by who is out.
    pub fn due(&self, p: Person, f: Actor) -> Vec<(Id, Role)> {
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        let Some(t) = w.behind[f].filter(|_| now.mine.contains_key(&f)) else { return vec![] };
        let r = &now.things[t];
        let good = |c: Id| if w.is_next(c) { !v.out.contains(&c) } else { now.things[w.commits[c].on].counts(c) };
        let seals: Vec<&Seal> = v.held.keys().filter(|&&c| good(c)).flat_map(|&c| &w.commits[c].seals).filter(|s| s.of == f).collect();
        // (no end at all; or, for who is behind that actor or whose user has chosen, none that they go by. Who merely heard of one rival first
        // leaves the seals to another as they are: else two with a role here, one behind that actor and one not, would replace for ever)
        let held = v.ids();
        // (nor does one to another side's end of that actor: who that is, is open here until the fork ends)
        let theirs = |x: Id| w.on(Rule::Theirs) && x != FIRST && (v.aside.contains(&x) || v.out.contains(&x)) && (w.of_a_side(v, now, x) || !w.on(Rule::Only));
        let stale = |s: &Seal, l: Role| { let e = if v.behind.contains(&s.to) || v.end.contains_key(&(t, s.to)) { w.goes_by(v, t, s.to, true).0 } else { w.ends(s.to, &held, &|l| l).0 }; r.role(s.to) < l || s.ends.iter().any(|&x| !w.share(&[x].into(), &e, l) && !(theirs(x) && w.share(&[x].into(), &w.ends(s.to, &held, &|l| l).0, l))) };
        // (and all of one that only somebody out, or another side, went on from: to everybody else it is no end)
        let ends = w.ends(f, &held, &|l| l).0;
        w.goes_by(v, t, f, true).0.into_iter().flat_map(|e| LEVELS.map(|l| (e, l))).filter(|&(e, l)| !ends.contains(&e) || v.out.contains(&w.key_of(e, l)) || seals.iter().any(|s| l <= s.role && w.key_of(s.set, l) == w.key_of(e, l) && stale(s, l))).collect()
    }
    /// Seals of a set of `f`'s for all that have the role behind it: but to no key that is due itself or leads to one that is.
    fn seals(&self, p: Person, f: Actor, set: Id, has: Role) -> Vec<Seal> {
        let (w, now) = (&self.w, self.views[p].now());
        let t = w.behind[f].unwrap();
        let v = &self.views[p];
        now.sides[t].ends.keys().filter(|&&g| g != f).filter_map(|&g| {
            let ends = &w.goes_by(v, t, g, true).0;
            // (each level's goes to that level's key: so up to the first that is due)
            let due: BTreeSet<Role> = if w.on(Rule::Sound) { self.leads_to_due(p, g, ends) } else { BTreeSet::new() };
            let role = LEVELS.into_iter().filter(|&l| l <= now.things[t].role(g).min(has)).find(|&l| due.iter().all(|&d| d > l))?;
            Some(Seal { of: f, set, role, to: g, ends: ends.clone() })
        }).collect()
    }
    /// The levels of which these keys of `g`, or any that their seeds are sealed to and so on, are due.
    fn leads_to_due(&self, p: Person, g: Actor, ends: &Set) -> BTreeSet<Role> {
        let (mut seen, mut todo, mut out): (BTreeSet<(Actor, Id)>, Vec<(Actor, Id)>, BTreeSet<Role>) = (BTreeSet::new(), ends.iter().map(|&e| (g, e)).collect(), BTreeSet::new());
        while let Some(x) = todo.pop() {
            if !seen.insert(x) { continue; }
            out.extend(self.due(p, x.0).into_iter().filter(|d| d.0 == x.1).map(|d| d.1));
            for s in self.views[p].held.keys().flat_map(|&c| &self.w.commits[c].seals).filter(|s| (s.of, s.set) == x) { todo.extend(s.ends.iter().map(|&e| (s.to, e))); }
        }
        out
    }
    /// New keys of `f`, where some of it is due.
    fn renew(&self, p: Person, f: Actor) -> Option<Commit> {
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        let t = w.behind[f]?;
        if w.on(Rule::Pending) && now.pending.contains(&t) { return None; }
        let ring = w.ring(p, v.held.keys().copied());
        let level = [Role::Admin, Role::Write].into_iter().find(|&l| now.mine[&f] >= l)?;
        let all = w.goes_by(v, t, f, true).0;
        let of: Set = all.iter().copied().filter(|&e| w.opens(&ring, f, e, level) && !v.out.contains(&e)).collect();
        // made by somebody out, and replaced by nobody in
        let over = |s: Id| v.held.keys().any(|&n| !v.out.contains(&n) && !v.aside.contains(&n) && matches!(&w.commits[n].kind, Kind::Next(l, _) if l.contains(&s)));
        let bad: Set = v.out.iter().copied().filter(|&s| w.on(Rule::Replace) && w.commits[s].author == f && w.opens(&ring, f, s, level) && !over(s)).collect();
        // (a new key for write does not help where others went on from the admin set that it is of)
        let sets: Set = w.ends(f, &v.ids(), &|l| l).0.into_iter().map(|e| w.admin_set(e)).collect();
        let due = self.due(p, f).into_iter().filter(|(e, l)| of.contains(e) && *l <= level && (level == Role::Admin || sets.contains(&w.admin_set(*e)))).map(|x| x.1).max();
        // who made the latest joins several: of the admin sets that they are of, or where that is one, of the write sets
        let sets: Set = all.iter().map(|&x| w.admin_set(x)).collect();
        let (among, joiner) = if sets.len() > 1 { (sets, level == Role::Admin) } else { (all.clone(), true) };
        let joins = joiner && among.len() > 1 && of.len() > 1 && among.iter().max_by_key(|&&s| (s != FIRST).then(|| w.key(s))).is_some_and(|&s| s != FIRST && w.commits[s].by == p);
        if due.is_none() && bad.is_empty() && !joins { return None; }
        let set = w.commits.len();
        let mut of: Set = of.union(&bad).copied().collect();
        let one = of.iter().map(|&x| w.admin_set(x)).collect::<Set>().len() == 1;
        let kind = if !bad.is_empty() || !one { level } else { due.unwrap_or(Role::Write).min(level) };
        // (who holds the key for write alone replaces within one admin set)
        if kind < Role::Admin { let a = w.admin_set(*of.first()?); of.retain(|&x| w.admin_set(x) == a); }
        let level = if kind == Role::Admin { Role::Admin } else { Role::Write };
        let s = self.signs(p, t, level, None)?;
        let path = [vec![(s.actor, s.keys)], s.path].concat();
        let mut c = self.draft(p, t, SignsAs { actor: f, keys: of.clone(), level, path }, Kind::Next(of.clone(), kind));
        c.against = v.held.keys().copied().filter(|&x| w.commits[x].on == t && matches!(w.commits[x].kind, Kind::Lower(..))).collect();
        let has = if kind == Role::Admin || of.iter().any(|&e| w.opens(&ring, f, e, Role::Admin)) { Role::Admin } else { Role::Write };
        c.seals = self.seals(p, f, set, has);
        Some(c)
    }
    /// Seals for those that are to have the keys of an end and lack them.
    fn seal(&self, p: Person, f: Actor) -> Option<Commit> {
        let (w, v, now) = (&self.w, &self.views[p], self.views[p].now());
        let t = w.behind[f]?;
        if w.on(Rule::Pending) && now.pending.contains(&t) { return None; }
        let ring = w.ring(p, v.held.keys().copied());
        let by = self.signs(p, t, Role::Write, None)?;
        let mut l = vec![];
        for e in w.goes_by(v, t, f, true).0 {
            let has = LEVELS.into_iter().find(|&l| w.opens(&ring, f, e, l));
            let Some(has) = has.filter(|_| !v.out.contains(&e)) else { continue };
            // (who is not behind an actor cannot tell why whoever gave these keys left it out: they add it only where it was let in since)
            let since = |g: Actor| e == FIRST || v.behind.contains(&g) || w.behind[g].is_none() || v.held.keys().any(|&c| w.commits[c].on == t && w.key(c) > w.key(e) && matches!(w.commits[c].kind, Kind::Give(a, _) if a == g) && now.things[t].counts(c));
            l.extend(self.seals(p, f, e, has).into_iter().filter(|s| since(s.to)).filter(|s| !v.held.keys().flat_map(|&c| &w.commits[c].seals).any(|x| (x.of, x.set, x.to) == (f, e, s.to) && x.role >= s.role && LEVELS.into_iter().filter(|&l| l <= s.role).all(|l| w.share(&if v.behind.contains(&s.to) { s.ends.clone() } else { w.ends(s.to, &v.ids(), &|l| l).0 }, &x.ends, l)))));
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
            (role >= Role::Read && g != f && !has).then(|| Seal { of: f, set: e, role, to: g, ends: to.clone() })
        }).collect();
        let by = SignsAs { actor: p, keys: [FIRST].into(), level: Role::Write, path: vec![] };
        (!l.is_empty()).then(|| Commit { seals: l, ..self.draft(p, t, by, Kind::Seal) })
    }
}
