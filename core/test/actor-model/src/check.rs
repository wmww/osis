//! What must hold after every step, asked from above: here it is known who wrote what, and who can open what.
use crate::*;
use std::collections::{BTreeMap, BTreeSet};

impl Game {
    pub fn honest(&self) -> Vec<Person> { (0..self.views.len()).filter(|p| !self.bad.contains(p)).collect() }
    fn fault(&mut self, s: String) { if !self.faults.contains(&s) { self.faults.push(s); } }
    /// After each step: all that needs no rest.
    pub fn check(&mut self) {
        self.ever.resize(self.views.len(), Set::new());
        for p in 0..self.views.len() { let l: Vec<Id> = self.views[p].held.keys().copied().filter(|&c| !self.w.is_next(c) && self.counts(p, c)).collect(); self.ever[p].extend(l); }
        self.check_alike(); self.check_out(); self.check_grounds(); self.check_reasons(); self.check_listed(); self.check_alone(); self.check_left(); self.check_known(); }


    /// Two nodes that hold the same commits read alike, but for the sides that both show.
    pub fn check_alike(&mut self) {
        let (l, mut bad) = (self.honest(), vec![]);
        for t in 0..self.w.mint.len() { for &p in &l { for &q in &l { if p != q { if let Some(x) = self.strays(t, p, q) { bad.push(x); } } } } }
        for x in bad { self.fault(x); }
    }
    /// What `p` reads otherwise than `q` though it holds the same, and not for any side that it shows.
    pub fn strays(&self, t: Thing, p: Person, q: Person) -> Option<String> {
        let (w, a, b) = (&self.w, &self.views[p], &self.views[q]);
        let held = |v: &View| -> Set { v.held.keys().copied().filter(|&c| w.is_next(c) || w.commits[c].on == t).collect() };
        if held(a) != held(b) || held(a).is_empty() { return None; }
        let (ra, rb) = (&a.now().things[t], &b.now().things[t]);
        let says = |r: &Reading| -> Set { held(a).into_iter().filter(|&c| r.counts(c)).collect() };
        if says(ra) == says(rb) && !says(ra).is_empty() && ra.loops() == rb.loops() { return None; }
        // as p, but on q's side of all that p does not show
        let shown = w.entries(a, t);
        let named = |c: Id, s: Id| shown.iter().any(|e| e.fork == Fork::Commits(w.commits[c].author, s) && (e.kept.contains(&c) || e.out.contains(&c) || e.open.contains(&c)));
        let passes = |v: &View, f: Actor| w.goes(v, t, f).0 != w.ends(f, &v.ids(), &|l| l).0;
        let (sa, sb) = (w.side(a, t, self.at), w.side(b, t, self.at));
        let mut mix = sa.clone();
        for (f, e) in &sb.ends { if !shown.iter().any(|x| x.fork == Fork::Keys(*f)) && !passes(b, *f) { mix.ends.insert(*f, e.clone()); } }
        // (nor for what it keeps or leaves out in a fork of roles that it shows)
        let in_roles = |c: Id| shown.iter().any(|e| matches!(e.fork, Fork::Roles(_)) && (e.kept.contains(&c) || e.out.contains(&c) || e.open.contains(&c)));
        for k in sa.keeps.keys().chain(sb.keeps.keys()) { if !named(k.0, k.1) && !in_roles(k.0) { match sb.keeps.get(k) { Some(&x) => mix.keeps.insert(*k, x), None => mix.keeps.remove(k) }; } }
        // (on another side of a fork of roles that it shows it trusts other takings, those that follow from that side among them)
        let other = shown.iter().any(|e| matches!(&e.fork, Fork::Roles(l) if l.iter().any(|&n| ra.up(n) != rb.up(n))));
        // (nor does it trust q's in what it shows that it keeps or leaves out)
        let listed = |c: Id| shown.iter().any(|e| e.kept.contains(&c) || e.out.contains(&c) || e.open.contains(&c));
        let its = |n: &Node| matches!(*n, Node::Takes(c) | Node::Ends(c, _) if listed(c));
        mix.trust = if other { sa.trust.clone() } else { sb.trust.iter().filter(|n| !its(n)).chain(sa.trust.iter().filter(|n| its(n))).copied().collect() };
        let r = w.read(t, &a.ids(), &mix, &|_| false);
        let diff: Vec<Id> = held(a).into_iter().filter(|&c| r.counts(c) != ra.counts(c) && rb.counts(c) != ra.counts(c) && !listed(c)).collect();
        (!diff.is_empty()).then(|| format!("alike: {p} reads {diff:?} of {t} otherwise than {q}, unshown"))
    }

    /// Nothing by somebody who is out counts at a node that heard, but in a fork that it shows, or by the word of somebody who lies.
    pub fn check_out(&mut self) {
        let mut bad = vec![];
        for p in self.honest() { for c in self.views[p].ids() {
            let com = &self.w.commits[c];
            if !self.bad.contains(&com.by) || self.known.contains(&c) || self.w.is_next(c) || !self.counts(p, c) { continue; }
            let (t, now) = (com.on, self.views[p].now());
            let r = &now.things[t];
            let need = if matches!(com.kind, Kind::Give(..) | Kind::Lower(..)) && com.level == Role::Admin { Role::Admin } else { Role::Write };
            // put out of its author by an honest change of keys
            let by_keys = now.sides[t].ends[&com.author].1.iter().copied().find(|&s| s < c && !self.bad.contains(&self.w.commits[s].by) && self.w.replaces(s, c) && {
                let ring = self.w.ring(com.by, 0..self.w.commits.len());
                !self.w.opens(&ring, com.author, s, com.level)
            });
            // or its author put out of the thing
            let by_role = self.views[p].ids().into_iter().find(|&x| x < c && !self.bad.contains(&self.w.commits[x].by) && matches!(self.w.commits[x].kind, Kind::Lower(a, l) if a == com.author && l < need) && self.w.commits[x].on == t && r.up(Node::Takes(x))
                && !self.views[p].ids().iter().any(|&g| g > x && matches!(self.w.commits[g].kind, Kind::Give(a, _) if a == com.author) && r.counts(g)));
            let by_keys = by_keys.filter(|&s| self.put_out(com.by, com.author, com.level, s));
            let by_role = by_role.filter(|_| !self.w.leaves(c));
            let Some(x) = by_keys.or(by_role) else { continue };
            let helped = r.nodes.keys().any(|&n| matches!(n, Node::Says(v, d) if d == c && r.up(n) && self.may_help(p, v, c)));
            let shown = self.w.entries(&self.views[p], t).iter().any(|e| e.kept.contains(&c) || e.fork == Fork::Keys(com.author) || matches!(e.fork, Fork::Roles(_)));
            if !helped && !shown { bad.push(format!("out: {c} counts at {p}, which goes by {x}, unshown")); }
        } }
        for x in bad { self.fault(x); }
    }

    /// Whether all behind `f` who have heard of succession `s` read `q` as out, or as without this role.
    fn put_out(&self, q: Person, f: Actor, level: Role, s: Id) -> bool {
        let b = self.w.behind[f].unwrap();
        let l: Vec<Person> = self.honest().into_iter().filter(|&x| self.views[x].held.contains_key(&s) && self.views[x].now().mine.contains_key(&f) && !self.views[x].now().pending.contains(&b)).collect();
        !l.is_empty() && l.iter().all(|&x| self.may_be(x, q).get(&f).is_none_or(|&l| l < level))
    }
    /// Whether the word of a liar for `c` is one that anybody in may give: they have the role for it still, or whoever put them out had `c` and named the word.
    fn may_help(&self, p: Person, v: Id, c: Id) -> bool {
        let (w, com, now) = (&self.w, &self.w.commits[v], self.views[p].now());
        if !self.bad.contains(&com.by) { return false; }
        let out = self.views[p].held.keys().copied().filter(|&x| !self.bad.contains(&w.commits[x].by) && matches!(w.commits[x].kind, Kind::Lower(a, _) if a == com.author) && w.commits[x].on == com.on && now.things[com.on].up(Node::Takes(x)) && x > v).min();
        now.things[com.on].role(com.author) >= w.need(c) || w.is_content(c) || out.is_some_and(|x| { let l = &self.views[w.commits[x].by].held; l.get(&c).is_some_and(|at| *at < l[&x]) })
    }
    /// What a liar who is out made up since takes nothing from a node that goes by what put them out. `ids` are to come to `p` at once.
    pub fn hear_made_up(&mut self, p: Person, ids: &[Id]) {
        let w = &self.w;
        let v = &self.views[p];
        let idle = |&c: &Id| {
            let com = &w.commits[c];
            let (f, r) = (com.author, &v.now().things[com.on]);
            if !self.bad.contains(&com.by) { return false; }
            // (the actor's keys changed since, honestly, and not for them; or the actor has nothing there by an honest lowering)
            let keys = v.now().sides.iter().filter_map(|x| x.ends.get(&f)).any(|e| e.1.iter().any(|&s| s < c && !self.bad.contains(&w.commits[s].by) && !LEVELS.iter().any(|&l| w.opens(&w.ring(com.by, 0..w.commits.len()), f, s, l)) && self.put_out(com.by, f, Role::Read, s)));
            let role = !w.is_next(c) && w.behind[f].is_none() && r.role(f) == Role::None && v.held.keys().any(|&x| x < c && !self.bad.contains(&w.commits[x].by) && matches!(w.commits[x].kind, Kind::Lower(a, Role::None) if a == f) && w.commits[x].on == com.on && r.up(Node::Takes(x)));
            keys || role
        };
        // (what waited for it comes with it)
        let all = ids.iter().chain(&v.waits).all(idle) && !ids.is_empty();
        let reads: Vec<bool> = (0..w.mint.len()).map(|t| v.role(t) > Role::None).collect();
        let was: Vec<(Thing, Id, bool)> = v.held.keys().filter(|&&c| !w.is_next(c)).map(|&c| (w.commits[c].on, c, v.now().things[w.commits[c].on].counts(c))).collect();
        let at: Vec<usize> = (0..w.mint.len()).map(|t| self.views[p].now().pending.contains(&t) as usize).collect();
        self.hear(p, ids);
        if !all { return; }
        let now: Vec<Id> = was.iter().filter(|(t, c, on)| at[*t] == 0 && reads[*t] && self.views[p].now().things[*t].counts(*c) != *on).map(|x| x.1).collect();
        let asked = (0..at.len()).any(|t| at[t] == 0 && reads[t] && self.views[p].now().pending.contains(&t));
        if !now.is_empty() || asked { self.fault(format!("moved: what was made up in {ids:?} changes {now:?} at {p}, at {}", self.at)); }
    }
    /// What an honest admin's lowering names of the honest, in reach of every succession that it does not name, is in no fork with one.
    pub fn check_listed(&mut self) {
        let mut bad = vec![];
        for p in self.honest() { for t in 0..self.w.mint.len() {
            let (w, r) = (&self.w, &self.views[p].now().things[t]);
            // (one whose own ground is not what it lists)
            let free = self.views[p].now().free(w, &self.views[p], t);
            for e in w.entries(&self.views[p], t) { if let Fork::Commits(f, s) = e.fork { for &c in e.kept.iter().chain(&e.out).chain(&e.open) {
                let listed = self.views[p].held.keys().find(|&&l| matches!(w.commits[l].kind, Kind::Lower(a, _) if a == f && w.commits[l].author != f) && w.commits[l].on == t && r.up(Node::Takes(l)) && free.up(Node::Takes(l)) && !self.bad.contains(&w.commits[l].by) && w.names(l, c) && !w.commits[l].roles.contains(&s));
                if let Some(l) = listed { if !self.bad.contains(&w.commits[c].by) { bad.push(format!("listed: {c}, which {l} names, is in a fork with {s} at {p}")); } }
            } } }
        } }
        for x in bad { self.fault(x); }
    }
    /// Who left lets nobody in from when somebody honest, an admin all along, had heard of that.
    fn check_left(&mut self) {
        let mut bad = vec![];
        for p in self.honest() { for c in self.views[p].ids() {
            let (w, v, com) = (&self.w, &self.views[p], &self.w.commits[c]);
            if !self.bad.contains(&com.by) || !matches!(com.kind, Kind::Give(..)) || !self.counts(p, c) || v.now().role(com.on) < Role::Admin || v.now().pending.contains(&com.on) || self.known.contains(&c) { continue; }
            let r = &v.now().things[com.on];
            let left = v.held.keys().copied().filter(|&l| w.leaves(l) && w.commits[l].on == com.on && w.commits[l].author == com.author && v.held[&l] < self.made[c] && r.counts(l)).max_by_key(|&l| w.key(l));
            let Some(l) = left else { continue };
            // (who was an admin when it heard of the leave, and not since is by a fork; or its author was let in anew)
            if v.since.get(&com.on).is_none_or(|&s| s > v.held[&l]) || !w.entries(v, com.on).is_empty() || r.role(com.author) > Role::None || v.held.keys().any(|&g| matches!(w.commits[g].kind, Kind::Give(x, _) if x == com.author) && w.commits[g].on == com.on && w.key(g) > w.key(l)) { continue; }
            let named = v.held.keys().any(|&x| x != c && w.names(x, c) && r.up(Node::Own(x)));
            if !named && v.ids().iter().all(|&g| !matches!(w.commits[g].kind, Kind::Give(x, Role::Admin) if v.now().mine.contains_key(&x)) || v.held[&g] < v.held[&l]) { bad.push(format!("left: {c} lets somebody in at {p}, by who had left with {l}")); }
        } }
        for x in bad { self.fault(x); }
    }
    /// Nobody is asked about what an actor is made to do by keys that whoever let it in knew to be replaced, or by a rival of those that they knew, and that nobody speaks for.
    fn check_known(&mut self) {
        let mut bad = vec![];
        for p in self.honest() { for t in 0..self.w.mint.len() {
            let (w, v) = (&self.w, &self.views[p]);
            let r = &v.now().things[t];
            if !v.now().pending.contains(&t) { continue; }
            for n in r.nodes.keys() { let (Node::Gives(c) | Node::Takes(c)) = *n else { continue };
                let a = w.commits[c].author;
                if !r.open(*n) || a == w.mint[t] && !v.held.keys().any(|&x| matches!(w.commits[x].kind, Kind::Lower(y, Role::None) if y == a) && r.up(Node::Takes(x)) && w.key(x) < w.key(c)) { continue; }
                let old = |g: Id| w.commits[g].against.iter().any(|&s| w.commits[s].author == a && w.replaces(s, c));
                let given: Vec<Id> = v.held.keys().copied().filter(|&g| matches!(w.commits[g].kind, Kind::Give(x, _) if x == a) && w.commits[g].on == t && r.may(Node::Gives(g)) && w.key(g) < w.key(c)
                    && !v.held.keys().any(|&x| matches!(w.commits[x].kind, Kind::Lower(y, Role::None) if y == a) && r.up(Node::Takes(x)) && w.key(x) > w.key(g) && w.key(x) < w.key(c))).collect();
                if !given.is_empty() && given.iter().all(|&g| old(g)) && !v.held.keys().any(|&x| x != c && w.names(x, c)) { bad.push(format!("known: {p} is asked about {c}, by keys that who let {a} in knew to be replaced")); }
            }
        } }
        for x in bad { self.fault(x); }
    }
    /// Who starts anew from what `p` holds: in which order it comes says nothing; a store serves whom `p` gives a role; and a user who is asked can come to what `p` reads. `parts`: that, cut.
    pub fn check_anew(&mut self, p: Person, me: Actor, parts: &[Vec<Id>]) {
        let all: Vec<Id> = self.views[p].held.keys().copied().collect();
        let fresh = || View { me, ..View::default() };
        let (mut one, mut two, w) = (fresh(), fresh(), self.w.clone());
        self.at += parts.len() as u64 + 2;
        w.hear(&mut one, self.at, &all, true);
        for (i, l) in parts.iter().enumerate() { w.hear(&mut two, self.at - (parts.len() - i) as u64, l, false); }
        w.hear(&mut two, self.at, &all, true);
        let mut bad = vec![];
        for t in 0..w.mint.len() {
            let (r, a, b) = (&self.views[p].now().things[t], one.now(), two.now());
            let says = |n: &Now| (n.pending.contains(&t), all.iter().copied().filter(|&c| w.commits[c].on == t && n.things[t].counts(c)).collect::<Set>());
            if says(a) != says(b) { bad.push(format!("order: who starts anew as {me} reads {t} by what came first")); }
            let some = w.from_no_side(&one, t);
            if let Some(x) = r.held_by().find(|&x| some.may_have(x) == Role::None) { bad.push(format!("serves: a store refuses {x}, who has a role on {t} at {p}")); }
            // (by all that it is asked, answered as p reads)
            let mut v = one.clone();
            for _ in 0..30 {
                if !v.now().pending.contains(&t) { break; }
                let like = |k: &Pick| match k { Pick::Commits(l, s, k) => l.iter().all(|&c| r.up(Node::Keeps(c, *s)) == *k || r.up(Node::Own(c)) == *k), Pick::End(a, e) => self.views[p].now().sides[t].ends[a].0.contains(e), Pick::Taking(n) => r.up(*n) };
                let forks = w.forks(&v.now().things[t], &v.now().sides[t]);
                let l: Vec<Pick> = forks.iter().filter_map(|f| f.iter().find(|k| like(k)).cloned()).collect();
                if l.is_empty() { if !forks.is_empty() && !self.views[p].now().pending.contains(&t) { /* two leaves of one actor say different things of what it did, and nobody is in by either */ if forks.iter().flatten().any(|k| !matches!(k, Pick::Taking(Node::Takes(c)) if w.leaves(*c))) { bad.push(format!("choice: {me} cannot come to what {p} reads of {t}: {forks:?}")); } } break; }
                self.at += 1;
                w.choose(&mut v, self.at, t, &l);
            }
        }
        for x in bad { self.fault(x); }
    }
    /// Once all have met, who has the role for it still has as its author's all of the honest that counted for them and that they had in time, or whose writer is in.
    fn check_lost(&mut self, l: &[Person]) {
        let mut bad = vec![];
        for &p in l { for &c in &self.ever[p] {
            let (w, now) = (&self.w, self.views[p].now());
            let t = w.commits[c].on;
            let r = &now.things[t];
            if self.bad.contains(&w.commits[c].by) || now.pending.contains(&t) || now.role(t) < w.need(c) || matches!(w.commits[c].kind, Kind::Vouch(_) | Kind::Seal) { continue; }
            // (nor for what falls for want of its author's role, whoever's it is)
            if r.role(w.commits[c].author) < w.need_of(c, w.commits[c].author) { continue; }
            // (nobody speaks for what takes the role that they would speak by)
            if matches!(w.commits[c].kind, Kind::Lower(a, _) if now.mine.contains_key(&a)) { continue; }
            // (nor a leave beside another that stands: the actor left all the same)
            if w.leaves(c) && self.views[p].held.keys().any(|&x| x != c && w.leaves(x) && w.commits[x].on == t && w.commits[x].author == w.commits[c].author && r.up(Node::Takes(x))) { continue; }
            // (nor where one who lies keeps the actor's new keys, so that nobody else can speak)
            if now.mine.contains_key(&w.commits[c].author) && self.signs_by(p, t, Role::None, w.commits[c].level, Some(w.commits[c].author)).is_none() { continue; }
            if !r.up(Node::Own(c)) && r.asks[&c].iter().all(|&s| self.had(p, c, s)) && !w.entries(&self.views[p], t).iter().any(|e| matches!(e.fork, Fork::Roles(_) | Fork::Keys(_))) { bad.push(format!("lost: {c} counted at {p}, who had it in time, and is its author's no more")); }
        } }
        for x in bad { self.fault(x); }
    }
    /// Nor does a fork of commits stay, where somebody behind the author had the thing before the keys changed, and has the role there.
    fn check_ended(&mut self, l: &[Person]) {
        let mut bad = vec![];
        for &p in l { for t in 0..self.w.mint.len() {
            let (w, v) = (&self.w, &self.views[p]);
            let all = w.entries(v, t);
            if v.now().pending.contains(&t) || all.iter().any(|e| !matches!(e.fork, Fork::Commits(..))) { continue; }
            for e in &all { let Fork::Commits(f, s) = e.fork else { continue };
                let Some(&role) = v.now().mine.get(&f) else { continue };
                let role = role.min(v.now().things[t].role(f));
                // (nor where its answer, or the role it answers by, stands by a side of its own alone)
                let (r, free) = (&v.now().things[t], v.now().free(w, v, t));
                if r.nodes.keys().any(|&n| match n { Node::Ends(..) => true, Node::Gives(g) => matches!(w.commits[g].kind, Kind::Give(a, _) if a == f), _ => false } && r.up(n) && free.open(n)) { continue; }
                // (an actor that may have left, as an act of its own in such a fork says, may have no role to answer by)
                let left = |c: &Id| matches!(w.commits[*c].kind, Kind::Lower(a, _) if a == f);
                if all.iter().flat_map(|e| e.kept.iter().chain(&e.out).chain(&e.open)).any(left) { continue; }
                if w.goes(v, t, f).0.contains(&s) && !self.bad.contains(&w.commits[s].by) && v.since.get(&t).is_some_and(|x| *x < v.held[&s]) { for &c in e.kept.iter().chain(&e.out).chain(&e.open) { if role >= w.need(c) { bad.push(format!("ended: {c} is in a fork with {s} at {p}, who could have answered")); } } }
            }
        } }
        for x in bad { self.fault(x); }
    }
    /// A snapshot of somebody honest carries nothing unvouched that came after the date of a succession which its writer had heard of.
    pub fn check_folded(&mut self, p: Person) {
        let c = self.w.commits.len() - 1;
        let Kind::Snapshot(l) = self.w.commits[c].kind.clone() else { return };
        let r = &self.views[p].now().things[self.w.commits[c].on];
        let late = l.into_iter().find(|&x| r.asks[&x].iter().any(|&s| self.views[p].held[&x] > self.w.commits[s].ts && !r.said(&self.w, x, s)));
        if let Some(x) = late { self.fault(format!("folded: {x} came late, and {c} by {p} carries it")); }
    }
    /// What these people write once they have met counts at each of them, where no fork is open to them.
    pub fn check_live(&mut self, l: &[Person]) {
        for &p in l { for t in 0..self.w.mint.len() {
            if self.views[p].now().pending.contains(&t) || self.views[p].role(t) < Role::Write { continue; }
            self.at += 1;
            let Some(s) = self.signs(p, t, Role::Write, None) else { continue };
            let c = self.draft(p, t, s, Kind::Text);
            let c = self.push(c);
            for &q in l { self.hear(q, &[c]); }
            for &q in l {
                // (a fork over who has which role, or over the author's keys)
                let act = |c: &Id| matches!(self.w.commits[*c].kind, Kind::Give(..) | Kind::Lower(..));
                let forked = [p, q].iter().flat_map(|&x| self.w.entries(&self.views[x], t)).any(|e| match &e.fork { Fork::Roles(_) => true, Fork::Keys(a) => *a == self.w.commits[c].author && !self.w.goes(&self.views[q], t, *a).0.is_subset(&self.w.commits[c].keys), Fork::Commits(..) => false } || e.kept.iter().chain(&e.out).chain(&e.open).any(act))
                    || self.w.goes(&self.views[q], t, self.w.commits[c].author).0.iter().any(|&e| e != FIRST && self.bad.contains(&self.w.commits[e].by));
                let forked = forked || self.views[q].now().things[t].role(self.w.commits[c].author) < Role::Write;
                if !forked && !self.views[q].now().pending.contains(&t) && self.views[q].role(t) > Role::None && !self.counts(q, c) { self.fault(format!("live: {c}, written by {p} once all had met, does not count at {q}")); }
            }
        } }
    }

    /// What stands has a ground that does not rest on it: nothing holds itself up through what it holds up.
    pub fn check_grounds(&mut self) {
        let mut bad = vec![];
        for p in self.honest() { for t in 0..self.w.mint.len() {
            let (v, r) = (&self.views[p], &self.views[p].now().things[t]);
            // the same reading with its takings struck as they strike there, and nothing trusted
            let free = Side { trust: BTreeSet::new(), ..v.now().sides[t].clone() };
            let n = self.w.grounds(t, &v.ids(), &free, r);
            for c in n { bad.push(format!("ground: {c} counts at {p} by what it holds up")); }
        } }
        for x in bad { self.fault(x); }
    }

    /// A thing read by itself reads as all things read together, from what the node found before of who made each succession: that is a side of its own, and
    /// from nothing it may come out otherwise where things have roles on each other (README.md; `FRESH`, by hand).
    pub fn check_alone(&mut self) {
        if self.w.behind.iter().flatten().count() < 2 { return; }
        let mut bad = vec![];
        for p in self.honest() { for t in 0..self.w.mint.len() { for kept in [true, false].into_iter().take(1 + std::env::var_os("FRESH").is_some() as usize) {
            let v = &self.views[p];
            let (all, one) = (&v.now().things[t], self.w.read_alone(v, t, self.at, kept));
            if v.held.keys().any(|&c| all.counts(c) != one.things[t].counts(c)) { bad.push(format!("alone: {t} reads otherwise by itself at {p}, from what was found before: {kept}, at {}", self.at)); }
        } } }
        for x in bad { self.fault(x); }
    }

    /// What settles with no side is so at every node: a side answers the forks and nothing else.
    pub fn check_reasons(&mut self) {
        let mut bad = vec![];
        for p in self.honest() { for t in 0..self.w.mint.len() {
            let (r, none) = (&self.views[p].now().things[t], self.views[p].now().free(&self.w, &self.views[p], t));
            for &n in none.nodes.keys() { if !none.open(n) && (r.open(n) || none.up(n) != r.up(n)) { bad.push(format!("reasons: {n:?} of {t} settles with no side, and is otherwise at {p}")); } }
        } }
        for x in bad { self.fault(x); }
    }

    // ---- Keys ----
    /// Whether nobody of these can replace the keys of `g`, or those of one level that are due.
    fn stuck(&self, l: &[Person], g: Actor) -> bool {
        let Some(t) = self.w.behind[g] else { return false };
        let has = |x: Person, e: Id, l: Role| { let v = &self.views[x]; v.now().mine.get(&g).is_some_and(|&r| r >= l) && self.w.opens(&self.w.ring(x, v.held.keys().copied()), g, e, l) };
        let any = l.iter().any(|&x| self.w.goes_by(&self.views[x], t, g, true).0.iter().any(|&e| has(x, e, Role::Write)));
        let due: BTreeSet<(Id, Role)> = l.iter().filter(|&&x| !self.views[x].now().pending.contains(&t)).flat_map(|&x| self.due(x, g)).map(|x| (x.0, x.1.max(Role::Write))).collect();
        // (by who finds it due: one on another side, to whom it is not, leaves it)
        !any || due.into_iter().any(|(e, d)| !l.iter().any(|&x| has(x, e, d) && self.due(x, g).contains(&(e, d))))
    }
    /// The actors that `q` may act by, as far as `p` can tell: where `p` does not read what is behind one, it may.
    pub fn may_be(&self, p: Person, q: Person) -> BTreeMap<Actor, Role> {
        let (w, now) = (&self.w, self.views[p].now());
        let mut l: BTreeMap<Actor, Role> = [(q, Role::Admin)].into();
        for (a, t) in w.behind.iter().enumerate() { if t.is_some() && !now.mine.contains_key(&a) && a != q { l.insert(a, Role::Admin); } }
        loop {
            let more: Vec<(Actor, Role)> = now.mine.keys().filter_map(|&a| { let r = &now.things[w.behind[a]?]; Some((a, l.iter().map(|(&g, &x)| x.min(r.role(g))).max().unwrap())) }).filter(|x| x.1 >= Role::Read && l.get(&x.0) != Some(&x.1)).collect();
            if more.is_empty() { return l; }
            l.extend(more);
        }
    }
    /// Whether `q`, or an actor that they may act by, is in on some side of a fork of what is behind `g`, or of what is behind an actor there
    /// (issues/keys-between-nested-actors.md, 1).
    fn on_a_side(&self, p: Person, q: Person, g: Actor) -> bool {
        let (w, v) = (&self.w, &self.views[p]);
        let Some(t) = w.behind[g].filter(|_| v.now().mine.contains_key(&g)) else { return false };
        let forked = |t: Thing| w.entries(v, t).iter().any(|e| matches!(e.fork, Fork::Roles(_)));
        let near: Vec<Thing> = v.now().things[t].held_by().filter_map(|a| w.behind[a]).chain([t]).collect();
        near.into_iter().any(|t| forked(t) && w.from_no_side(v, t).may_have(q) >= Role::Read)
    }
    /// The last commit of `p`, who was behind these actors as it wrote it, seals nothing to anybody out by its own reading.
    pub fn check_seals(&mut self, p: Person, behind: &BTreeSet<Actor>) {
        let c = self.w.commits.len() - 1;
        if self.w.commits[c].seals.is_empty() || self.w.commits[c].by != p { return; }
        for q in 0..self.views.len() {
            if q == p { continue; }
            let may = self.may_be(p, q);
            // (by what `p` knows of: who was let in again meanwhile opens more, and is in)
            let ring = self.w.ring(q, self.views[p].held.keys().copied().filter(|&x| x < c));
            let seals: Vec<Seal> = self.w.commits[c].seals.iter().filter(|s| s.role >= Role::Read).cloned().collect();
            // (what is behind an actor that it came to be behind by this very commit it could not tell)
            for s in seals { if (s.to == q || self.w.behind[s.to].is_none() || behind.contains(&s.to) || !self.views[p].behind.contains(&s.to)) && may.get(&s.of).is_none_or(|&l| l < Role::Read) && !self.on_a_side(p, q, s.to) && s.ends.iter().any(|&e| self.w.opens(&ring, s.to, e, Role::Read)) { self.fault(format!("seal: {c} by {p} seals {}'s keys to {}, which {q} opens, who is out there", s.of, s.to)); } }
        }
    }
    /// No end that somebody honest goes by is open to one who is out for everybody behind the actor, where one of these could replace it.
    pub fn check_ends(&mut self, l: &[Person]) {
        let mut bad = vec![];
        let g = &*self;
        for f in 0..self.w.behind.len() {
            let Some(b) = self.w.behind[f] else { continue };
            let behind: Vec<Person> = l.iter().copied().filter(|&p| self.views[p].now().mine.contains_key(&f) && !self.views[p].now().pending.contains(&b)).collect();
            let gone: Vec<Person> = (0..self.views.len()).filter(|&q| !behind.is_empty() && behind.iter().all(|&p| self.may_be(p, q).get(&f).is_none_or(|&l| l < Role::Read))).collect();
            let ends: Set = l.iter().flat_map(|&p| (0..g.w.mint.len()).flat_map(move |t| g.w.goes(&g.views[p], t, f).0)).collect();
            // (nor one open to them through another actor whose keys nobody left can replace: issues/keys-between-nested-actors.md)
            for e in ends { for &q in &gone {
                if behind.iter().any(|&p| self.views[p].now().things[b].held_by().any(|g| g != f && self.stuck(l, g))) { continue; }
                // (as far as these know: who was let in by one since gone is none that they put out)
                let has = |x: Person, p: Person, l: Role| self.w.opens(&self.w.ring(x, self.views[p].held.keys().copied()), f, e, l);
                // (where one in holds a key of the level that this one has: a key for write replaces none for admin)
                let top = |p: Person| LEVELS.into_iter().find(|&l| has(q, p, l));
                if behind.iter().any(|&p| top(p).is_some_and(|l| { let l = l.max(Role::Write); self.views[p].now().mine[&f] >= l && has(p, p, l) })) { bad.push(format!("end: {e} of {f} stays open to {q}")); }
            } }
        }
        for x in bad { self.fault(x); }
    }

    /// Whoever has a role behind an actor holds a key of that level, of an end that they go by.
    pub fn check_keys(&mut self, l: &[Person]) {
        let mut bad = vec![];
        for &p in l { let (w, v, now) = (&self.w, &self.views[p], self.views[p].now()); for (&f, &role) in &now.mine {
            let Some(t) = w.behind[f].filter(|t| !now.pending.contains(t)) else { continue };
            let ring = w.ring(p, v.held.keys().copied());
            // (nor one who is on a side of a fork behind some actor that others, who hold the keys, are not on)
            if now.mine.keys().filter_map(|&g| w.behind[g]).any(|t| !now.things[t].decided().is_empty() && w.entries(v, t).iter().any(|e| matches!(e.fork, Fork::Roles(_)))) { continue; }
            // (one who lies and is in may keep new keys to themselves until they are put out)
            let ends = w.goes(v, t, f).0;
            let lies = |g: Actor| w.behind[g].is_some_and(|t| w.goes(v, t, g).0.iter().any(|&e| w.line([e]).iter().any(|&e| e != FIRST && self.bad.contains(&w.commits[e].by))));
            if now.mine.keys().any(|&g| lies(g)) { continue; }
            // (who is in by an actor whose keys were given together with a liar's rival of them waits for the user of who gave them: issues/keys-between-nested-actors.md, 2)
            let with = |g: Actor| v.held.keys().flat_map(|&c| &w.commits[c].seals).any(|s| s.of == f && s.to == g && ends.iter().any(|&e| w.key_of(s.set, Role::Read) == w.key_of(e, Role::Read)) && s.ends.iter().any(|&e| e != FIRST && self.bad.contains(&w.commits[e].by)));
            if now.mine.keys().any(|&g| with(g)) { continue; }
            // (nor is there a way where whoever held the keys is gone for good, of this actor or of one that leads to it: README.md, Faults found)
            let lacks = |x: Person, g: Actor, role: Role| { let ring = w.ring(x, self.views[x].held.keys().copied()); w.behind[g].is_some_and(|t| !w.goes(v, t, g).0.iter().any(|&e| w.opens(&ring, g, e, role))) };
            let stuck = |g: Actor, role: Role| lacks(p, g, role) && l.iter().all(|&x| lacks(x, g, role) || self.views[x].now().mine.get(&g).is_none_or(|&r| r < role.max(Role::Write)));
            if now.mine.iter().any(|(&g, &role)| stuck(g, role) || self.stuck(l, g)) { continue; }
            if !ends.iter().any(|&e| LEVELS.iter().filter(|&&l| l <= role).all(|&l| w.opens(&ring, f, e, l))) { bad.push(format!("keys: {p} has {role:?} behind {f}, and holds no key of it for that")); }
        } }
        for x in bad { self.fault(x); }
    }

    // ---- Rest ----
    /// These people tell each other all they hold until nobody has more to say.
    pub fn rest(&mut self, l: &[Person]) {
        for n in 0.. {
            if n == 6 { self.fault("rest: never".into()); return; }
            let mut moved = false;
            for &p in l {
                // (after a complete pass: what the one before wrote is there)
                let all: Vec<Id> = l.iter().flat_map(|&p| self.views[p].held.keys().copied()).collect::<Set>().into_iter().collect();
                if all.iter().any(|c| !self.views[p].held.contains_key(c)) { self.hear(p, &all); moved = true; }
                moved |= self.says(p);
            }
            self.check();
            if !moved { break; }
        }
        self.check_ends(l);
        self.check_keys(l);
        self.check_lost(l);
        self.check_ended(l);
        self.check_kept(l);
        self.check_spoken(l);
    }
    /// Nothing is asked about what somebody behind its author, who is here, knows to be that actor's, whatever role this has.
    fn check_spoken(&mut self, l: &[Person]) {
        let mut bad = vec![];
        for &p in l { for t in 0..self.w.mint.len() {
            let (w, v) = (&self.w, &self.views[p]);
            let (now, free) = (v.now(), v.now().free(w, v, t));
            for (&c, asks) in &now.things[t].asks {
                let f = w.commits[c].author;
                // (nor where it has no new key of that level, as somebody in may keep these to themselves; or the actor's keys are forked)
                if asks.is_empty() || w.is_content(c) || !free.nodes.contains_key(&Node::Own(c)) || self.signs_by(p, t, Role::None, w.commits[c].level, Some(f)).is_none() || w.ends(f, &v.ids(), &|l| l).0.len() > 1 { continue; }
                if now.role(t) == Role::None && !v.left.get(&t).is_some_and(|l| l.contains(&c)) { continue; }
                if asks.iter().all(|&s| self.had(p, c, s)) && !asks.iter().all(|&s| free.said(w, c, s)) { bad.push(format!("spoken: {c} is asked about on {t}, which {p} knows to be {f}'s")); }
            }
        } }
        for x in bad { self.fault(x); }
    }
    /// (Asked as the vision has it, whatever rules are left out.)
    fn had(&self, p: Person, c: Id, x: Id) -> bool {
        let (v, now) = (&self.views[p], self.views[p].now());
        v.held[&c] < v.held[&x] && (v.came(c) <= self.w.commits[x].ts || self.w.commits[x].by == p) || self.w.is_in(c, &now.things, &now.sides, &now.mine) == Some(true)
    }
    /// What somebody still in had in time of the honest counts, at all who have no fork to show for it.
    pub fn check_kept(&mut self, l: &[Person]) {
        let mut bad = vec![];
        for &p in l { for c in self.views[p].ids() {
            let (w, com, now) = (&self.w, &self.w.commits[c], self.views[p].now());
            let t = com.on;
            if w.is_next(c) || self.bad.contains(&com.by) || !matches!(com.kind, Kind::Text | Kind::Lower(..)) { continue; }
            let r = &now.things[t];
            if now.pending.contains(&t) || now.role(t) < w.need(c) || !r.asks.get(&c).is_some_and(|l| !l.is_empty() && l.iter().all(|&s| self.had(p, c, s))) || !r.counts(c) { continue; }
            for &q in l { if !self.views[q].now().pending.contains(&t) && !self.counts(q, c) && w.entries(&self.views[q], t).is_empty() { bad.push(format!("kept: {c}, had in time by {p}, does not count at {q}")); } }
        } }
        for x in bad { self.fault(x); }
    }
}

// ---- To look at by hand ----
impl Game {
    pub fn dump(&self) {
        println!("mint {:?} behind {:?} bad {:?}", self.w.mint, self.w.behind, self.bad);
        for (i, c) in self.w.commits.iter().enumerate() {
            let keys: Vec<String> = c.keys.iter().map(|&k| if k == FIRST { "first".into() } else { k.to_string() }).collect();
            println!("{i}: on {} as {} ({}) by {} at {} {:?} roles {:?} content {:?} against {:?} path {} seals {:?}", c.on, c.author, keys.join(","), c.by, c.ts, c.kind, c.roles, c.content, c.against, c.path.len(), c.seals.iter().map(|s| (s.of, s.set, s.role, s.to, s.ends.iter().map(|&e| if e == FIRST { 0 } else { e }).collect::<Vec<_>>())).collect::<Vec<_>>());
        }
        for p in 0..self.views.len() {
            let v = &self.views[p];
            if v.held.is_empty() { continue; }
            println!("{p}: held {:?} waits {:?} since {:?} out {:?} aside {:?} {:?}", v.held, v.waits, v.since, v.out, v.aside, v.now());
            for t in 0..self.w.mint.len() {
                let r = &v.now().things[t];
                println!("   thing {t}: roles {:?} counts {:?}", (0..self.w.behind.len()).filter(|&a| r.role(a) > Role::None).map(|a| (a, r.role(a))).collect::<Vec<_>>(), v.held.keys().filter(|&&c| r.counts(c)).collect::<Vec<_>>());
                for e in self.w.entries(v, t) { println!("      {:?} kept {:?} out {:?} open {:?}", e.fork, e.kept, e.out, e.open); }
            }
        }
        for f in &self.faults { println!("FAULT {f}"); }
    }
}
