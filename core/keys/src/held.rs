//! What a node holds of things' keys, read from the role commits it holds whose keys count (`basis`,
//! `counts`; spec/keys.md §4, §6, §9). All of it is in the clear, so blind stores judge it alike.

use osis_base::{Actor, CommitId, KeyId, Tid};
use crate::Counts;
use crate::counts::Said;
use osis_schema::core_types::KemKey;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A held key record that counts (spec/keys.md §1, §4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub n: u64,
    pub floor: u64,
    /// Whether it is a derived key's (spec/keys.md §2 Freezing).
    pub derived: bool,
    /// The key's public half, which other things' keys are boxed with.
    pub kem: KemKey,
    /// The role commits holding it that make it count: a copy in one that does not takes nothing from it.
    pub commits: BTreeSet<CommitId>,
}

/// One thing's keys at a node.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThingKeys {
    /// Every key a held commit's header supersedes: kept for good, so a key is known to be old by it
    /// however few records are left. And each that counts again once its boxes went as spent (spec/keys.md §9).
    pub superseded: BTreeSet<KeyId>,
    pub records: BTreeMap<KeyId, Record>,
    /// Per key, each box that is there: its actor and, for a thing actor, the keys of it that it is sealed to.
    pub boxes: BTreeMap<KeyId, BTreeSet<Box>>,
    /// Per key, the earlier ones whose secrets its history entries that are there hold.
    pub carries: BTreeMap<KeyId, BTreeSet<KeyId>>,
    /// The keys with a held record that neither count nor fail (spec/keys.md §1 Frozen).
    pub frozen: BTreeSet<KeyId>,
    /// Those with a held record that do not count, with it.
    pub failed: BTreeMap<KeyId, Record>,
    /// The role commits whose record of a key does not make it count, each with whether the key is a derived one's.
    pub failing: BTreeMap<CommitId, bool>,
    /// Per key, the boxes its own commit or a valid part names that are not there: at a key that does not count, or
    /// sealed to one.
    pub unsound: BTreeMap<KeyId, BTreeSet<Box>>,
    /// Of the failed keys, those a held section names; at a node that does not read the thing, and so sees no
    /// section's key, all of them.
    pub named: BTreeSet<KeyId>,
    /// Of `named`, those a history may not carry for a key not heard of alone (spec/keys.md §7).
    pub barred: BTreeSet<KeyId>,
}

/// A box: its actor and, for a thing actor, the keys of it that it is sealed to.
pub type Box = (Actor, BTreeSet<KeyId>);

/// What a node holds of every thing whose keys a judgement may reach.
pub type World = BTreeMap<Tid, Arc<ThingKeys>>;

impl ThingKeys {
    /// Takes in what a role commit says, `counts`: how the keys it records stand by it; `key`: how one of another
    /// thing does. Commits only add, so any order gives the same.
    pub fn add(&mut self, said: &Said, counts: Counts, key: impl Fn(&Tid, &KeyId) -> Counts) {
        if counts == Counts::Yes {
            self.superseded.extend(&said.supersedes);
            // Invariant: nobody writes under a key whom it is boxed to is not known of
            if said.gone {
                self.superseded.extend(said.records.keys());
            }
            for (k, r) in said.records.iter().filter(|_| !said.gone) {
                self.records.entry(*k).or_insert_with(|| r.clone()).commits.extend(&r.commits);
            }
        }
        let valid = said.own == Counts::Yes;
        for b in said.boxes.iter().filter(|b| !b.untrue && (valid || said.records.contains_key(&b.key))) {
            let there = valid && b.actor.thing().is_none_or(|m| b.to.iter().all(|k| key(&m, k) == Counts::Yes));
            let of = if there { &mut self.boxes } else { &mut self.unsound };
            of.entry(b.key).or_default().insert((b.actor, b.to.clone()));
        }
        for (k, c) in said.carries.iter().filter(|_| valid) {
            self.carries.entry(*k).or_default().extend(c.iter().filter(|c| !said.untrue.lacks(k, c)));
        }
        if counts != Counts::Yes {
            self.failed.extend(said.records.iter().map(|(k, r)| (*k, r.clone())));
            self.failing.extend(said.records.values().flat_map(|r| r.commits.iter().map(|c| (*c, r.derived))));
        }
    }

    /// Key `k` of a held record stands so by its best commit.
    pub(crate) fn told(&mut self, k: &KeyId, stands: Counts) {
        if stands != Counts::No {
            self.failed.remove(k);
        }
        if stands == Counts::Frozen {
            self.frozen.insert(*k);
        }
    }

    /// The keys nothing supersedes; a derived one, as long as the thing has no other.
    /// Invariant: so a rotation made beside the recording of a derived key leaves one current key.
    pub fn current(&self) -> BTreeSet<KeyId> {
        let own = self.records.values().any(|r| !r.derived);
        self.records.iter().filter(|(k, r)| !self.superseded.contains(k) && !(own && r.derived)).map(|x| *x.0).collect()
    }

    /// The key written under: the current one of the greatest `n`, ties to the lowest ID.
    pub fn newest(&self) -> Option<KeyId> {
        self.current().into_iter().filter_map(|k| Some((self.records.get(&k)?.n, std::cmp::Reverse(k)))).max().map(|(_, k)| k.0)
    }

    /// `floor` as the thing's keys bear it (spec/keys.md §8): no more than the greatest `n` of a current one.
    /// Invariant: a grant's floor is its writer's word, and a rotation reaches any it can; so a floor above
    /// every key, a false one or one from a key that does not count, asks for one rotation, not for ever.
    pub(crate) fn within(&self, floor: u64) -> u64 {
        floor.min(self.current().iter().filter_map(|k| self.records.get(k)).map(|r| r.n).max().unwrap_or(floor))
    }

    /// Every key known of, its record still held or not, the derived ones before the first record too.
    pub fn known(&self) -> BTreeSet<KeyId> {
        self.records.keys().chain(&self.superseded).chain(self.carries.values().flatten()).copied().collect()
    }

    pub fn carries(&self, k: &KeyId, earlier: &KeyId) -> bool {
        self.carries.get(k).is_some_and(|c| c.contains(earlier))
    }

    /// The keys actors are boxed at, for what was written under them to stay in reach (spec/keys.md §9): the current
    /// ones, each superseded one no tip above it carries, and each that fell which only a key not heard of keeps
    /// out of a history.
    pub fn tips(&self) -> BTreeSet<KeyId> {
        let mut tips = self.current();
        let fell = |k: &&KeyId| self.barred.contains(*k);
        for of in [self.down(self.records.iter()), self.down(self.failed.iter().filter(|x| fell(&x.0)))] {
            for k in of {
                if !tips.iter().any(|t| self.carries(t, &k)) {
                    tips.insert(k);
                }
            }
        }
        tips
    }

    /// Keys by `n` descending, ties to the greater ID.
    fn down<'a>(&self, of: impl Iterator<Item = (&'a KeyId, &'a Record)>) -> Vec<KeyId> {
        let mut down: Vec<(u64, KeyId)> = of.map(|(k, r)| (r.n, *k)).collect();
        down.sort_unstable_by(|a, b| b.cmp(a));
        down.into_iter().map(|x| x.1).collect()
    }

    /// Whether `actor` has its box at tip `k` (spec/keys.md §9). Invariant: at one that is not current any box counts,
    /// also one that is not there: what it is sealed to may be held back with a removal, and a second box would hand the
    /// key to whom it removed.
    pub fn boxed(&self, k: &KeyId, actor: &Actor) -> bool {
        let has = |of: &BTreeMap<KeyId, BTreeSet<Box>>| of.get(k).is_some_and(|b| b.iter().any(|(a, _)| a == actor));
        has(&self.boxes) || !self.current().contains(k) && has(&self.unsound)
    }

    /// The keys of its own that are unspent whatever others are sealed to: the tips, the frozen ones, and those that
    /// fell with something written under them that no tip carries.
    fn kept(&self) -> BTreeSet<KeyId> {
        let mut out = self.tips();
        let fell: Vec<KeyId> = self.named.iter().filter(|k| !out.iter().any(|t| self.carries(t, k))).copied().collect();
        out.extend(fell);
        out.extend(&self.frozen);
        out
    }

    /// A key's floor (spec/keys.md §8): its record's, else the greatest of a key that carries it.
    pub fn floor(&self, k: &KeyId) -> Option<u64> {
        let own = self.records.get(k).or_else(|| self.failed.get(k)).map(|r| r.floor);
        own.or_else(|| self.records.iter().filter(|(c, _)| self.carries(c, k)).map(|(_, r)| r.floor).max())
    }
}

/// Whether the current keys of thing `m` lead back to a key of `x` in `old` (spec/keys.md §6): by steps
/// from a key to the keys its boxes are sealed to. Whoever opens such a key opens `m`'s.
pub fn leads_back(world: &World, m: &Tid, x: &Tid, old: impl Fn(&KeyId) -> bool) -> bool {
    let mut seen: BTreeSet<(Tid, KeyId)> = BTreeSet::new();
    let mut go: Vec<(Tid, KeyId)> = world.get(m).into_iter().flat_map(|t| t.current()).map(|k| (*m, k)).collect();
    while let Some((t, k)) = go.pop() {
        if t == *x && old(&k) {
            return true;
        }
        if !seen.insert((t, k)) {
            continue;
        }
        for (actor, to) in world.get(&t).and_then(|t| t.boxes.get(&k)).into_iter().flatten() {
            if let Actor::Thing(a) = actor {
                go.extend(to.iter().map(|k| (*a, *k)));
            }
        }
    }
    false
}

/// What is kept of keys (spec/keys.md §9): the tips and what may yet be needed of the others, and every key a box at an
/// unspent key is sealed to. All else a later key carries or nothing needs, so a thing's keys grow with its rotations
/// alone.
pub fn unspent(world: &World) -> BTreeMap<Tid, BTreeSet<KeyId>> {
    let mut out: BTreeMap<Tid, BTreeSet<KeyId>> = BTreeMap::new();
    let mut go: Vec<(Tid, KeyId)> = world.iter().flat_map(|(t, k)| k.kept().into_iter().map(|k| (*t, k))).collect();
    while let Some((t, k)) = go.pop() {
        if !out.entry(t).or_default().insert(k) {
            continue;
        }
        for (actor, to) in world.get(&t).into_iter().flat_map(|t| [&t.boxes, &t.unsound]).filter_map(|b| b.get(&k)).flatten() {
            if let Actor::Thing(a) = actor {
                go.extend(to.iter().filter(|k| world.get(a).is_some_and(|w| w.records.contains_key(k) || w.failed.contains_key(k))).map(|k| (*a, *k)));
            }
        }
    }
    out
}
