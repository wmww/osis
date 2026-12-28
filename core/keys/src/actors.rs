//! An actor's keys as a node goes by them (spec/actors.md §2, §3): which are current at each level, and how any
//! other stands. Which successions count and which it goes by is osis-perm's.

use osis_base::{ActorKey, ActorKeyId, CommitId, KeySet, Role, Tid};
use osis_schema::core_types::Gives;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A held succession that counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Succeeded {
    pub id: CommitId,
    /// The keys its commit is signed with: it replaces the sets they are of.
    pub by: Vec<ActorKeyId>,
    pub gives: Gives,
}

/// How a key stands at a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stands {
    Current,
    /// What the node goes by came after it.
    Replaced,
    /// Of a rival the node does not go by, on the other side of a fork of the actor's keys.
    Astray,
    /// Of no succession held.
    Unknown,
}

/// The keys of one actor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActorView {
    public: BTreeMap<ActorKeyId, ActorKey>,
    current: [BTreeSet<ActorKeyId>; 3],
    astray: [BTreeSet<ActorKeyId>; 3],
    /// Those that are or were for read alone.
    for_read: BTreeSet<ActorKeyId>,
}

/// What a node knows of the actors a judgement names.
pub type Actors = BTreeMap<Tid, Arc<ActorView>>;

/// The levels, greatest first, as `ActorView`'s arrays have them.
pub const LEVELS: [Role; 3] = [Role::Admin, Role::Write, Role::Read];

fn at(level: Role) -> usize {
    match level {
        Role::Admin => 0,
        Role::Write => 1,
        Role::Read | Role::Sync => 2,
    }
}

/// The first set, a whole one, or a pair for write and read.
struct Set {
    /// By level; no admin key in a pair.
    keys: [Option<ActorKeyId>; 3],
    /// The sets its succession replaces.
    after: BTreeSet<usize>,
    went: bool,
}

impl ActorView {
    /// Of an actor of first keys `first`, `goes_by` telling the successions the node goes by. One signed with a key of
    /// no set given is left out.
    pub fn of(first: &KeySet, successions: &[Succeeded], goes_by: impl Fn(&CommitId) -> bool) -> ActorView {
        let mut public = BTreeMap::new();
        let mut whole = |s: &KeySet| {
            public.extend(s.keys().map(|(_, k)| (k.id(), k.clone())));
            LEVELS.map(|l| Some(s.at(l).id()))
        };
        let mut sets = vec![Set { keys: whole(first), after: BTreeSet::new(), went: true }];
        // the levels each succession gone by replaces, by set
        let mut replaced: [BTreeSet<usize>; 3] = Default::default();
        let mut left: Vec<&Succeeded> = successions.iter().collect();
        loop {
            let before = left.len();
            left.retain(|s| {
                let level = at(if matches!(s.gives, Gives::Lower { .. }) { Role::Write } else { Role::Admin });
                let of = |k: &ActorKeyId| (0..sets.len()).filter(|i| sets.get(*i).and_then(|x| x.keys.get(level)).is_some_and(|x| x.as_ref() == Some(k))).collect::<BTreeSet<usize>>();
                let of: Vec<BTreeSet<usize>> = s.by.iter().map(of).collect();
                if of.iter().any(BTreeSet::is_empty) {
                    return true;
                }
                let mut after: BTreeSet<usize> = of.into_iter().flatten().collect();
                // a whole one replaces also each pair that came of what it replaces
                if level == 0 {
                    for (i, x) in sets.iter().enumerate() {
                        if x.keys.first() == Some(&None) && x.after.iter().any(|a| after.contains(a)) {
                            after.insert(i);
                        }
                    }
                }
                let went = goes_by(&s.id);
                let keys = match &s.gives {
                    Gives::Whole(k) => Some(whole(k)),
                    Gives::Lower { write, read } => {
                        let k = whole(&KeySet { admin: write.clone(), write: None, read: read.clone() });
                        let [_, w, r] = k;
                        Some([None, w, r])
                    }
                    Gives::Nothing => None,
                };
                if went {
                    replaced.iter_mut().skip(level).for_each(|r| r.extend(&after));
                }
                sets.push(Set { keys: keys.unwrap_or_default(), after, went });
                false
            });
            if left.len() == before {
                break;
            }
        }
        // what a set the node has come to, or one replaced by what it goes by, came of is behind it
        let mut past: BTreeSet<usize> = replaced.iter().flatten().copied().collect();
        for (i, x) in sets.iter().enumerate().rev() {
            if x.went || past.contains(&i) {
                past.extend(&x.after);
            }
        }
        let mut out = ActorView { public, ..ActorView::default() };
        for (l, replaced) in replaced.iter().enumerate() {
            for (i, x) in sets.iter().enumerate() {
                let Some(k) = x.keys.get(l).copied().flatten() else { continue };
                if l == 2 && !x.keys.iter().take(2).any(|w| *w == Some(k)) {
                    out.for_read.insert(k);
                }
                let to = match (x.went, replaced.contains(&i)) {
                    (true, false) => &mut out.current,
                    (false, false) if !past.contains(&i) => &mut out.astray,
                    _ => continue,
                };
                to.get_mut(l).into_iter().for_each(|s| s.extend([k]));
            }
        }
        out
    }

    /// Its current keys at `level`: one, more while rivals the node goes by stand apart, none once it is closed.
    pub fn current(&self, level: Role) -> &BTreeSet<ActorKeyId> {
        let [a, w, r] = &self.current;
        [a, w, r].into_iter().nth(at(level)).unwrap_or(r)
    }
    /// Those of rivals it does not go by.
    pub fn astray(&self, level: Role) -> &BTreeSet<ActorKeyId> {
        let [a, w, r] = &self.astray;
        [a, w, r].into_iter().nth(at(level)).unwrap_or(r)
    }
    pub fn stands(&self, level: Role, key: &ActorKeyId) -> Stands {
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
    pub fn old(&self, key: &ActorKeyId) -> bool {
        self.public.contains_key(key) && !self.current.iter().chain(&self.astray).any(|s| s.contains(key))
    }
    /// Whether it is or was a key for read alone.
    pub fn for_read(&self, key: &ActorKeyId) -> bool {
        self.for_read.contains(key)
    }
    /// The public halves of a key it has or had.
    pub fn key(&self, key: &ActorKeyId) -> Option<&ActorKey> {
        self.public.get(key)
    }
}

/// How the keys `to` of `actor` stand at `level`, the worst of them: `Unknown` last. An actor nothing is held of is unknown.
pub(crate) fn stand(actors: &Actors, actor: &Tid, level: Role, to: &BTreeSet<ActorKeyId>) -> Stands {
    let one = |k| actors.get(actor).map_or(Stands::Unknown, |a| a.stands(level, k));
    let all: BTreeSet<Stands> = to.iter().map(one).collect();
    [Stands::Astray, Stands::Replaced, Stands::Unknown].into_iter().find(|s| all.contains(s)).unwrap_or(Stands::Current)
}
