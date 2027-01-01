//! An actor's keys as a node goes by them (spec/actors.md §2, §3): which are current at each level, and how any
//! other stands. Which successions count and which it goes by is osis-perm's.

use osis_base::{ActorId, ActingKey, ActingKeyId, Role};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// How a key stands at a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stands {
    Current,
    /// Of no end.
    Replaced,
    /// Of an end the node does not come to, on the other side of a fork of the actor's keys.
    Astray,
    /// Of no succession held.
    Unknown,
}

/// The keys of one actor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActorView {
    public: BTreeMap<ActingKeyId, ActingKey>,
    current: [BTreeSet<ActingKeyId>; 3],
    astray: [BTreeSet<ActingKeyId>; 3],
    /// Those that are or were for read alone.
    for_read: BTreeSet<ActingKeyId>,
    /// Those of the current ones nothing can be sealed to (spec/crypto.md §1).
    invalid: BTreeSet<ActingKeyId>,
    /// The greatest level each stood for in the set it came with.
    levels: BTreeMap<ActingKeyId, Role>,
    /// The keys first given with each.
    beside: BTreeMap<ActingKeyId, BTreeSet<ActingKeyId>>,
}

/// What a node knows of the actors a judgement names.
pub type Actors = BTreeMap<ActorId, Arc<ActorView>>;

/// The levels, greatest first, as `ActorView`'s arrays have them.
pub const LEVELS: [Role; 3] = [Role::Admin, Role::Write, Role::Read];

fn at(level: Role) -> usize {
    match level {
        Role::Admin => 0,
        Role::Write => 1,
        Role::Read | Role::Sync => 2,
    }
}

/// A set of keys, or a pair for write and read, and how it stands at each level, as osis-perm has it.
#[derive(Clone, Debug)]
pub struct SetStands {
    /// By level; no admin key in a pair.
    pub keys: [Option<ActingKeyId>; 3],
    pub stands: [Stands; 3],
}

impl ActorView {
    /// Of an actor of these `sets`, `public` telling all keys it has or had.
    pub fn of(public: BTreeMap<ActingKeyId, ActingKey>, sets: &[SetStands]) -> ActorView {
        let mut out = ActorView { public, ..ActorView::default() };
        for s in sets {
            // (but one given again)
            let all: BTreeSet<ActingKeyId> = s.keys.iter().flatten().filter(|k| !out.levels.contains_key(k)).copied().collect();
            for (l, k) in LEVELS.iter().zip(s.keys).filter_map(|(l, k)| Some((l, k?))) {
                out.levels.entry(k).or_insert(*l);
            }
            for (l, (k, stands)) in s.keys.iter().zip(s.stands).enumerate().filter_map(|(l, (k, s))| Some((l, ((*k)?, s)))) {
                if l == 2 && !s.keys.iter().take(2).any(|w| *w == Some(k)) {
                    out.for_read.insert(k);
                }
                let to = match stands {
                    Stands::Current => &mut out.current,
                    Stands::Astray => &mut out.astray,
                    Stands::Replaced | Stands::Unknown => continue,
                };
                to.get_mut(l).into_iter().for_each(|s| s.extend([k]));
            }
            for k in all.iter().filter(|_| all.len() > 1) {
                out.beside.entry(*k).or_default().extend(all.iter().filter(|x| *x != k));
            }
        }
        let valid = |k: &ActingKeyId| out.public.get(k).is_some_and(|k| osis_crypto::KemPublicKey::from_slice(k.kem()).is_ok());
        out.invalid = out.current.iter().flatten().collect::<BTreeSet<_>>().into_iter().filter(|k| !valid(k)).copied().collect();
        out
    }

    /// Its current keys at `level`: one, more while rivals the node goes by stand apart, none once it is closed.
    pub fn current(&self, level: Role) -> &BTreeSet<ActingKeyId> {
        let [a, w, r] = &self.current;
        [a, w, r].into_iter().nth(at(level)).unwrap_or(r)
    }
    /// Those of them that something is sealed to: the valid ones.
    /// Invariant: an actor that gives itself a key nothing can be sealed to stops no rotation of what it reads.
    pub fn sealed_to(&self, level: Role) -> BTreeSet<ActingKeyId> {
        self.current(level).difference(&self.invalid).copied().collect()
    }
    /// The greatest level a key stood for in the set it came with.
    pub fn level(&self, key: &ActingKeyId) -> Option<Role> {
        self.levels.get(key).copied()
    }
    /// Those of ends it does not come to.
    pub fn astray(&self, level: Role) -> &BTreeSet<ActingKeyId> {
        let [a, w, r] = &self.astray;
        [a, w, r].into_iter().nth(at(level)).unwrap_or(r)
    }
    pub fn stands(&self, level: Role, key: &ActingKeyId) -> Stands {
        if self.current(level).contains(key) {
            Stands::Current
        } else if self.astray(level).contains(key) {
            Stands::Astray
        } else if self.public.contains_key(key) {
            Stands::Replaced
        } else {
            Stands::Unknown
        }
    }
    /// Whether it was replaced at every level it was of.
    pub fn old(&self, key: &ActingKeyId) -> bool {
        self.public.contains_key(key) && !self.current.iter().chain(&self.astray).any(|s| s.contains(key))
    }
    /// Whether `other`, another key, was first given with `key`.
    pub fn with(&self, key: &ActingKeyId, other: &ActingKeyId) -> bool {
        self.beside.get(key).is_some_and(|s| s.contains(other))
    }
    /// Whether it is or was a key for read alone.
    pub fn for_read(&self, key: &ActingKeyId) -> bool {
        self.for_read.contains(key)
    }
    /// The public halves of a key it has or had.
    pub fn key(&self, key: &ActingKeyId) -> Option<&ActingKey> {
        self.public.get(key)
    }
}

/// How the keys `to` of `actor` stand at `level`, the worst of them: `Unknown` last. An actor nothing is held of is unknown.
pub(crate) fn stand(actors: &Actors, actor: &ActorId, level: Role, to: &BTreeSet<ActingKeyId>) -> Stands {
    let one = |k| actors.get(actor).map_or(Stands::Unknown, |a| a.stands(level, k));
    let all: BTreeSet<Stands> = to.iter().map(one).collect();
    [Stands::Astray, Stands::Replaced, Stands::Unknown].into_iter().find(|s| all.contains(s)).unwrap_or(Stands::Current)
}
