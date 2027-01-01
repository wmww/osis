//! Honest nodes that act and owe, and a hostile one.
use crate::*;

/// A node: whom it acts as on T.
#[derive(Clone, Debug)]
pub struct Person { pub actor: Actor, pub v: View, /// The key sets it holds the secrets of.
    pub secrets: Set }
#[derive(Clone, Debug)]
pub struct Play {
    pub w: World,
    pub at: u64,
    pub people: Vec<Person>,
    /// Who signed each commit, by person, and the persons that an actor's latest honest keys are for.
    pub by: Vec<usize>,
    pub out: BTreeSet<usize>,
}
impl Play {
    pub fn add(&mut self, p: usize, set: Id, ts: u64, kind: Kind) -> Id { self.sign(p, self.people[p].actor, set, ts, kind) }
    pub fn sign(&mut self, p: usize, author: Actor, set: Id, ts: u64, kind: Kind) -> Id {
        self.w.commits.push(Commit { author, set, ts, kind });
        self.by.push(p);
        self.w.commits.len() - 1
    }
    /// The set a node signs with: an end it goes by and holds.
    pub fn set(&self, p: usize) -> Option<Id> {
        let x = &self.people[p];
        self.w.ends(x.actor, &x.v).0.into_iter().find(|s| x.secrets.contains(s))
    }
    pub fn my_role(&self, p: usize) -> Role { let x = &self.people[p]; self.w.role(&x.v, &self.w.read(&x.v), x.actor) }
    pub fn hear(&mut self, p: usize, ids: &[Id]) {
        let a = self.people[p].actor;
        self.people[p].v.out = (0..self.w.commits.len()).filter(|&c| self.w.commits[c].author == a && matches!(self.w.commits[c].kind, Kind::Next(_)) && self.out.contains(&self.by[c])).collect();
        self.w.hear(&mut self.people[p].v, self.at, ids);
    }

    /// Whether node `p` may speak for `c`: it came before each change that asks, by that one's date and its coming; or who wrote it is behind
    /// the node's own actor and in.
    fn may_say(&self, p: usize, c: Id) -> bool {
        let (v, com) = (&self.people[p].v, &self.w.commits[c]);
        if com.author == self.people[p].actor && !self.out.contains(&self.by[c]) { return true; }
        let way = self.w.ends(com.author, v).1;
        v.counted.contains(&c) && v.held.iter().all(|(&x, &at)| {
            let asks = match &self.w.commits[x].kind {
                Kind::Next(_) => way.contains(&x) && self.w.commits[x].author == com.author && !self.w.line(com.set).contains(&x),
                Kind::Lower(a, _, _) => *a == com.author && x != c && self.w.commits[x].ts >= com.ts,
                _ => false,
            };
            !asks || v.held[&c] < at && (self.w.off.dates || v.held[&c] <= self.w.commits[x].ts)
        })
    }
    /// What a list or an answer that ends what `a` signed with sets that `gone` holds names: what counts of it. An answer names no vouch of the
    /// actor's own, but again what those kept.
    pub fn keeps(&self, p: usize, a: Actor, answer: bool, gone: &dyn Fn(Id) -> bool) -> Set {
        let v = &self.people[p].v;
        let r = self.w.read(v);
        let vouch = |c: Id| matches!(self.w.commits[c].kind, Kind::Vouch(..));
        let counts = |c: Id| !matches!(self.w.commits[c].kind, Kind::Next(_)) && r.up(Node::Counts(c));
        let of: Set = v.held.keys().copied().filter(|&c| self.w.commits[c].author == a && gone(self.w.commits[c].set) && counts(c)).collect();
        let kept = of.iter().filter(|&&x| answer && vouch(x) && self.may_say(p, x)).flat_map(|&x| self.w.names(x).unwrap().iter().copied()).filter(|&c| v.held.contains_key(&c) && counts(c) && !(vouch(c) && self.w.commits[c].author == a));
        of.iter().copied().filter(|&c| self.may_say(p, c) && !(answer && vouch(c))).chain(kept).collect()
    }
    /// What node `p` has to say now, one commit at a time.
    pub fn owes(&mut self, p: usize) -> Option<Id> {
        let (x, role) = (self.people[p].clone(), self.my_role(p));
        // who made the latest of several ends of people who are in joins them
        let ends: Set = self.w.ends(x.actor, &View { keys: Set::new(), ..x.v.clone() }).0.into_iter().filter(|s| *s == FIRST || !x.v.out.contains(s)).collect();
        if ends.len() > 1 && self.by[*ends.last().unwrap()] == p && ends.iter().all(|s| x.secrets.contains(s)) {
            let n = self.add(p, *ends.last().unwrap(), self.at, Kind::Next(ends));
            for j in 0..self.people.len() { if self.people[j].actor == x.actor && !self.out.contains(&j) { self.people[j].secrets.insert(n); } }
            return Some(n);
        }
        let set = self.set(p)?;
        if role < Role::Write || !self.w.read(&x.v).open().is_empty() { return None; }
        let r = self.w.read(&x.v);
        // an answer where there is none
        for a in self.w.actors() {
            // (who is out of T: the lowering's list has said it)
            if self.w.role(&x.v, &r, a) == Role::None { continue; }
            let (ends, _) = self.w.ends(a, &x.v);
            for &s in ends.iter().filter(|&&s| s != FIRST) {
                let acts = role == Role::Admin;
                if a != x.actor && !(acts && self.w.off.anyone) { continue; }
                let answered = x.v.held.keys().any(|&v| matches!(self.w.commits[v].kind, Kind::Vouch(_, Some(z)) if z == s) && r.up(Node::Ends(v, acts)));
                if answered || self.w.off.idle && !x.v.held.keys().any(|&c| self.w.commits[c].author == a && !matches!(self.w.commits[c].kind, Kind::Next(_)) && self.w.commits[c].set != s) { continue; }
                let names = self.keeps(p, a, true, &|z| z != s);
                let k = Kind::Vouch(names, Some(s));
                if let Some(c) = self.tries(p, set, k, &r) { return Some(c); }
            }
        }
        // what fell that it had, or that its own actor's people wrote
        let lost: Vec<Id> = x.v.held.keys().copied().filter(|&c| !matches!(self.w.commits[c].kind, Kind::Next(_) | Kind::Vouch(..)) && !r.up(Node::Counts(c)) && role >= self.w.need(c) && self.may_say(p, c)).collect();
        for c in lost {
            let n = self.w.commits.len();
            if let Some(i) = self.tries(p, set, Kind::Vouch([c].into(), None), &r) {
                if self.w.read(&self.with(p, i)).up(Node::Counts(c)) { return Some(i); }
                self.w.commits.truncate(n);
                self.by.truncate(n);
            }
        }
        None
    }
    fn with(&self, p: usize, i: Id) -> View { let mut v = self.people[p].v.clone(); self.w.hear(&mut v, self.at, &[i]); v }
    /// Adds a commit unless it would take what counts, open a fork or fall.
    fn tries(&mut self, p: usize, set: Id, k: Kind, was: &Read) -> Option<Id> {
        let i = self.add(p, set, self.at, k);
        let r = self.w.read(&self.with(p, i));
        let ok = r.open().len() <= was.open().len() && r.decided().len() <= was.decided().len() && r.up(Node::Counts(i));
        if !ok { self.w.commits.pop(); self.by.pop(); }
        ok.then_some(i)
    }
    /// All of `ps` tell each other all they hold, and say what they owe, until nobody has more to say. Whether that ends.
    pub fn settle(&mut self, ps: &[usize]) -> bool {
        for n in 0..10 {
            if std::env::var_os("TRACE").is_some() { println!("round {n}, {} commits", self.w.commits.len()); }
            if self.w.commits.len() > 70 { return false; }
            self.at += 1;
            let all: Vec<Id> = ps.iter().flat_map(|&p| self.people[p].v.held.keys().copied()).collect::<Set>().into_iter().collect();
            let mut moved = false;
            for &p in ps {
                if all.iter().any(|c| !self.people[p].v.held.contains_key(c)) { self.hear(p, &all); moved = true; }
                moved |= self.says(p);
            }
            if !moved { return true; }
        }
        false
    }
    pub fn says(&mut self, p: usize) -> bool {
        let mut any = false;
        for _ in 0..8 {
            self.at += 1;
            let Some(i) = self.owes(p) else { break };
            self.hear(p, &[i]);
            any = true;
        }
        any
    }
}
