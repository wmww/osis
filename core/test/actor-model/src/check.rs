//! What must hold after every step, asked from above: here it is known who wrote what, and who can open what.
use crate::*;
use std::collections::{BTreeMap, BTreeSet};

impl Game {
    pub fn honest(&self) -> Vec<Person> { (0..self.views.len()).filter(|p| !self.bad.contains(p)).collect() }
    fn fault(&mut self, s: String) { if !self.faults.contains(&s) { self.faults.push(s); } }
    /// After each step: all that needs no rest.
    pub fn check(&mut self) { self.check_alike(); self.check_out(); self.check_grounds(); }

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
        for k in sa.keeps.keys().chain(sb.keeps.keys()) { if !named(k.0, k.1) { match sb.keeps.get(k) { Some(&x) => mix.keeps.insert(*k, x), None => mix.keeps.remove(k) }; } }
        let on = |n: &Node| shown.iter().any(|e| matches!(&e.fork, Fork::Roles(l) if l.contains(n)));
        mix.trust = sa.trust.iter().filter(|n| on(n)).chain(sb.trust.iter().filter(|n| !on(n))).copied().collect();
        let r = w.read(t, &a.ids(), &mix, &|_| false);
        let diff: Vec<Id> = held(a).into_iter().filter(|&c| r.counts(c) != ra.counts(c)).collect();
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
            let need = if matches!(com.kind, Kind::Give(..) | Kind::Lower(..)) { Role::Admin } else { Role::Write };
            // put out of its author by an honest change of keys
            let by_keys = now.sides[t].ends[&com.author].1.iter().copied().find(|&s| s < c && !self.bad.contains(&self.w.commits[s].by) && self.w.replaces(s, c) && {
                let ring = self.w.ring(com.by, 0..self.w.commits.len());
                !self.w.opens(&ring, com.author, s, com.level)
            });
            // or its author put out of the thing
            let by_role = self.views[p].ids().into_iter().find(|&x| x < c && !self.bad.contains(&self.w.commits[x].by) && matches!(self.w.commits[x].kind, Kind::Lower(a, l) if a == com.author && l < need) && self.w.commits[x].on == t && r.up(Node::Takes(x))
                && !self.views[p].ids().iter().any(|&g| g > x && matches!(self.w.commits[g].kind, Kind::Give(a, _) if a == com.author) && r.counts(g)));
            // (by those behind the author who read who is in, where there are any)
            let by_keys = by_keys.filter(|s| { let f = com.author; let b = self.w.behind[f].unwrap(); let l: Vec<Person> = self.honest().into_iter().filter(|&x| self.views[x].held.contains_key(s) && self.views[x].now().mine.contains_key(&f) && !self.views[x].now().pending.contains(&b)).collect(); !l.is_empty() && l.iter().all(|&x| self.may_be(x, com.by).get(&f).is_none_or(|&l| l < com.level)) });
            let by_role = by_role.filter(|_| !self.w.leaves(c));
            let Some(x) = by_keys.or(by_role) else { continue };
            let helped = r.nodes.keys().any(|&n| matches!(n, Node::Says(v, d) if d == c && r.up(n) && self.bad.contains(&self.w.commits[v].by)));
            let shown = self.w.entries(&self.views[p], t).iter().any(|e| e.kept.contains(&c) || e.fork == Fork::Keys(com.author) || matches!(e.fork, Fork::Roles(_)));
            if !helped && !shown { bad.push(format!("out: {c} counts at {p}, which goes by {x}, unshown")); }
        } }
        for x in bad { self.fault(x); }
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

    // ---- Keys ----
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
    /// The last commit of `p` seals nothing to anybody out by its own reading.
    pub fn check_seals(&mut self, p: Person) {
        let c = self.w.commits.len() - 1;
        if self.w.commits[c].seals.is_empty() || self.w.commits[c].by != p { return; }
        for q in 0..self.views.len() {
            if q == p { continue; }
            let may = self.may_be(p, q);
            let ring = self.w.ring(q, 0..c);
            let seals = self.w.commits[c].seals.clone();
            for s in seals { if may.get(&s.of).is_none_or(|&l| l < Role::Read) && s.ends.iter().any(|&e| self.w.opens(&ring, s.to, e, Role::Read)) { self.fault(format!("seal: {c} by {p} seals {}'s keys to {}, which {q} opens, who is out there", s.of, s.to)); } }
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
            for e in ends { for &q in &gone {
                // (as far as these know: who was let in by one since gone is none that they put out)
                let has = |x: Person, p: Person, l: Role| self.w.opens(&self.w.ring(x, self.views[p].held.keys().copied()), f, e, l);
                if behind.iter().any(|&p| self.views[p].now().mine[&f] >= Role::Write && has(p, p, Role::Write) && has(q, p, Role::Read)) { bad.push(format!("end: {e} of {f} stays open to {q}")); }
            } }
        }
        for x in bad { self.fault(x); }
    }

    // ---- Rest ----
    /// These people tell each other all they hold until nobody has more to say.
    pub fn rest(&mut self, l: &[Person]) {
        for n in 0.. {
            if n == 8 { self.fault("rest: never".into()); return; }
            let all: Vec<Id> = l.iter().flat_map(|&p| self.views[p].held.keys().copied()).collect::<Set>().into_iter().collect();
            let mut moved = false;
            for &p in l {
                if all.iter().any(|c| !self.views[p].held.contains_key(c)) { self.hear(p, &all); moved = true; }
                moved |= self.says(p);
            }
            self.check();
            if !moved { break; }
        }
        self.check_ends(l);
        self.check_kept(l);
    }
    /// What somebody still in had in time of the honest counts, at all who have no fork to show for it.
    pub fn check_kept(&mut self, l: &[Person]) {
        let mut bad = vec![];
        for &p in l { for c in self.views[p].ids() {
            let (w, com, now) = (&self.w, &self.w.commits[c], self.views[p].now());
            let t = com.on;
            if w.is_next(c) || self.bad.contains(&com.by) || !matches!(com.kind, Kind::Text | Kind::Lower(..)) { continue; }
            let r = &now.things[t];
            if now.pending.contains(&t) || now.role(t) < w.need(c) || !r.asks.get(&c).is_some_and(|l| !l.is_empty() && l.iter().all(|&s| self.may_say(p, c, s))) || !r.counts(c) { continue; }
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
            println!("{i}: on {} as {} ({}) by {} at {} {:?} roles {:?} content {:?} against {:?} path {} seals {:?}", c.on, c.author, keys.join(","), c.by, c.ts, c.kind, c.roles, c.content, c.against, c.path.len(), c.seals.iter().map(|s| (s.of, s.set, s.role, s.to)).collect::<Vec<_>>());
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
