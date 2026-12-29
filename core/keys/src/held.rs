//! What a node holds of one thing's keys, read from the role commits it holds (spec/keys.md §4, §9, §14). All of it is in
//! the clear, so blind stores judge it alike.

use crate::actors::{Actors, Stands, stand};
use crate::{Counts, Found};
use osis_base::{ActorId, ActorKeyId, CommitId, KeyId, Role};
use osis_schema::core_types::{KeyRecord, Keys, SealId};
use std::collections::{BTreeMap, BTreeSet};

/// A held key record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub n: u64,
    pub floor: u64,
    /// Whether it is a derived key's (spec/keys.md §2 Freezing).
    pub derived: bool,
    /// The role commits holding it that make it count: a copy in one that does not takes nothing from it.
    pub commits: BTreeSet<CommitId>,
}

/// A seal: its actor and the keys of it that it is sealed to, none for the public.
pub type SealedTo = (ActorId, BTreeSet<ActorKeyId>);

/// A seal as its part names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealOf {
    pub key: KeyId,
    pub to: SealedTo,
    /// The node opened it and it did not give its key: read as not there.
    pub untrue: bool,
}

/// What one role commit says of its thing's keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// Whether what it writes counts, the keys it is sealed to aside: `No` where its part is invalid, its `n` out of bounds
    /// or an end it rests on fallen.
    pub own: Counts,
    /// The keys its header supersedes: kept however much of its parts is gone.
    pub supersedes: Vec<KeyId>,
    /// Its `secrets.0` went here as spent: whom its keys are sealed to is not known any more.
    pub gone: bool,
    pub records: BTreeMap<KeyId, Record>,
    pub seals: Vec<SealOf>,
    /// Per key, the keys whose secrets its history entry holds.
    pub carries: BTreeMap<KeyId, BTreeSet<KeyId>>,
    /// What of it the node found false: read as not there.
    pub untrue: Found,
}

impl Said {
    /// Role commit `commit`'s, by its header and its parts as held: `keys`, and the seals of `secrets.0`, which alone show
    /// those to the public.
    pub fn of(own: Counts, commit: CommitId, supersedes: &[KeyId], keys: &Keys, seals: &BTreeSet<SealId>, untrue: Found) -> Said {
        let record = |r: &KeyRecord| Record { n: r.n, floor: r.floor, derived: r.base.is_some(), commits: [commit].into() };
        let named = keys.sealed_to.iter().map(|(b, to)| (b, to.clone()));
        let others = seals.iter().filter(|b| !keys.sealed_to.contains_key(b)).map(|b| (b, BTreeSet::new()));
        Said {
            own,
            supersedes: supersedes.to_vec(),
            gone: false,
            records: keys.records.iter().map(|(id, r)| (*id, record(r))).collect(),
            seals: named.chain(others).map(|(b, to)| SealOf { key: b.key, to: (b.actor.0, to), untrue: untrue.seals.get(b) == Some(&false) }).collect(),
            carries: keys.carries.clone(),
            untrue,
        }
    }
}

/// One thing's keys at a node.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThingKeys {
    /// Every key a held commit's header supersedes: kept for good, so a key is known to be old by it
    /// however few records are left. And each that counts again once its seals went as spent (spec/keys.md §9).
    pub superseded: BTreeSet<KeyId>,
    /// Of the keys that count.
    pub records: BTreeMap<KeyId, Record>,
    /// Per key, each seal that is there.
    pub seals: BTreeMap<KeyId, BTreeSet<SealedTo>>,
    /// Per key, the earlier ones whose secrets its history entries that are there hold.
    pub carries: BTreeMap<KeyId, BTreeSet<KeyId>>,
    /// The keys with a held record that neither count nor fail (spec/keys.md §14 Frozen).
    pub frozen: BTreeSet<KeyId>,
    /// Those with a held record that do not count, with it.
    pub failed: BTreeMap<KeyId, Record>,
    /// Of the failed keys, those that fail for a seal to a key of an actor that is of a rival the node does not go by: no
    /// history here holds them, and what is written under them waits.
    pub astray: BTreeSet<KeyId>,
    /// The role commits whose record of a key does not make it count, each with whether the key is a derived one's.
    pub failing: BTreeMap<CommitId, bool>,
    /// Of the failed keys, those a held section names; at a node that does not read the thing, and so sees no
    /// section's key, all of them.
    pub named: BTreeSet<KeyId>,
}

impl ThingKeys {
    /// What role commits `said` say, `actors` the keys of whom they seal to. Any order gives the same.
    ///
    /// Invariant: a key is as good as its best commit: anyone can sign a record again, so a commit that does
    /// not make it count takes nothing from one that does.
    /// Invariant: a key whose own commit seals it to a rival's keys the node does not go by counts for nothing here, so
    /// where an actor's keys are forked each side has its own key of what it reads, and rotates none for the other's. Only
    /// its own commit's seals say so, so no later writer unmakes a key.
    pub fn of<'a>(said: impl IntoIterator<Item = &'a Said>, actors: &Actors) -> ThingKeys {
        let mut out = ThingKeys::default();
        let stands = |b: &SealOf| stand(actors, &b.to.0, Role::Read, &b.to.1);
        for s in said {
            let astray = s.seals.iter().any(|b| s.records.contains_key(&b.key) && stands(b) == Stands::Astray);
            match if astray && s.own == Counts::Yes { Counts::No } else { s.own } {
                Counts::Yes => {
                    out.superseded.extend(&s.supersedes);
                    // Invariant: nobody writes under a key whom it is sealed to is not known of
                    if s.gone {
                        out.superseded.extend(s.records.keys());
                    }
                    for (k, r) in s.records.iter().filter(|_| !s.gone) {
                        out.records.entry(*k).or_insert_with(|| r.clone()).commits.extend(&r.commits);
                    }
                }
                other => {
                    let to = if other == Counts::Frozen { &mut out.frozen } else { &mut out.astray };
                    to.extend(s.records.keys().filter(|_| astray || other == Counts::Frozen));
                    out.failed.extend(s.records.iter().map(|(k, r)| (*k, r.clone())));
                    out.failing.extend(s.records.values().flat_map(|r| r.commits.iter().map(|c| (*c, r.derived))));
                }
            }
            if s.own != Counts::Yes {
                continue;
            }
            for b in s.seals.iter().filter(|b| !b.untrue && stands(b) != Stands::Astray) {
                out.seals.entry(b.key).or_default().insert(b.to.clone());
            }
            for (k, c) in &s.carries {
                out.carries.entry(*k).or_default().extend(c.iter().filter(|c| !s.untrue.lacks(k, c)));
            }
        }
        let counts: BTreeSet<KeyId> = out.records.keys().copied().collect();
        out.frozen.retain(|k| !counts.contains(k));
        out.failed.retain(|k, _| !counts.contains(k) && !out.frozen.contains(k));
        out.astray.retain(|k| out.failed.contains_key(k));
        out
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

    /// Whether the node holds a record of `k`, that counts or not, or a word of a later key on it: else it knows `k` by
    /// seals and entries alone.
    pub fn heard_of(&self, k: &KeyId) -> bool {
        self.records.contains_key(k) || self.failed.contains_key(k) || self.frozen.contains(k) || self.superseded.contains(k) || self.carries.values().any(|c| c.contains(k))
    }

    pub fn carries(&self, k: &KeyId, earlier: &KeyId) -> bool {
        self.carries.get(k).is_some_and(|c| c.contains(earlier))
    }

    /// The keys sealed to actors, for what was written under them to stay in reach (spec/keys.md §9): the current
    /// ones, and each superseded one no tip above it carries.
    pub fn tips(&self) -> BTreeSet<KeyId> {
        let mut tips = self.current();
        // by `n` descending, ties to the greater ID
        let mut down: Vec<(u64, KeyId)> = self.records.iter().map(|(k, r)| (r.n, *k)).collect();
        down.sort_unstable_by(|a, b| b.cmp(a));
        for (_, k) in down {
            if !tips.iter().any(|t| self.carries(t, &k)) {
                tips.insert(k);
            }
        }
        tips
    }

    /// Whether `actor` has its seal at tip `k` (spec/keys.md §9). At one that is not current that is a seal to any keys of
    /// it: whoever has its later ones has the seeds of its earlier.
    pub fn sealed(&self, k: &KeyId, actor: &ActorId) -> bool {
        self.seals.get(k).is_some_and(|b| b.iter().any(|(a, _)| a == actor))
    }

    /// What is kept (spec/keys.md §9): the tips, the frozen keys, and those that fell with something written under them
    /// that no tip carries. All else a later key carries or nothing needs, so a thing's keys grow with its rotations alone.
    pub fn unspent(&self) -> BTreeSet<KeyId> {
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
