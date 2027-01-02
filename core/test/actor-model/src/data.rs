//! A thing's data keys, as far as forks touch them: what is written under one that an act of another side made. And whom a blind store serves.
use crate::*;

impl World {
    /// Whether a node opens the data key that role commit `k` made, or a thing's first.
    pub fn opens_data(&self, v: &View, t: Thing, k: Option<Id>) -> bool {
        k.is_none() && v.now().mine.contains_key(&self.mint[t]) || v.held.keys().map(|&c| &self.commits[c]).any(|c| c.on == t && c.tells.iter().any(|x| x.0 == k && v.now().mine.contains_key(&x.1)))
    }
    /// The key that a node writes under: of those made by what stands here, the newest that it opens.
    pub fn data_key(&self, v: &View, t: Thing) -> Option<Id> {
        let r = &v.now().things[t];
        v.held.keys().copied().filter(|&c| self.commits[c].on == t && self.commits[c].tells.iter().any(|x| x.0 == Some(c)) && r.up(Node::Takes(c)) && self.opens_data(v, t, Some(c))).max_by_key(|&c| self.key(c))
    }
    /// Whether a node shows a piece of content: it counts, by who wrote it, and the node opens it.
    pub fn shows(&self, v: &View, c: Id) -> bool {
        let (t, k) = (self.commits[c].on, self.commits[c].under);
        let r = &v.now().things[t];
        // (planted: one under a key that an act of another side made waits)
        let waits = !self.on(Rule::Under) && k.is_some_and(|k| !r.up(Node::Takes(k)) && self.on_some_side(v, t, &|r| r.up(Node::Takes(k))));
        r.counts(c) && self.opens_data(v, t, k) && !waits
    }
    /// The keys under which something counts here that the node opens, and who of those that read here has not been told.
    pub fn untold(&self, v: &View, t: Thing) -> Vec<(Option<Id>, Actor)> {
        let r = &v.now().things[t];
        let under: std::collections::BTreeSet<Option<Id>> = v.held.keys().copied().filter(|&c| self.commits[c].on == t && self.is_content(c) && r.counts(c)).map(|c| self.commits[c].under).filter(|&k| self.opens_data(v, t, k)).collect();
        let told = |k, a| k == None && a == self.mint[t] || v.held.keys().any(|&c| self.commits[c].on == t && self.commits[c].tells.contains(&(k, a)));
        under.into_iter().flat_map(|k| r.held_by().filter(|&a| r.role(a) >= Role::Read && !told(k, a)).map(move |a| (k, a)).collect::<Vec<_>>()).collect()
    }
    /// Whom a blind store serves a thing to: who has a role on some side; or, where its owner has chosen one, on that.
    pub fn serves(&self, v: &View, t: Thing, a: Actor, chosen: bool) -> bool {
        let is = |r: &Reading| r.role(a) >= Role::Sync;
        if chosen { is(&v.now().things[t]) } else { self.on_some_side(v, t, &is) }
    }
}
