//! Which keys count in a node's reading where things' keys are sealed to each other's (spec/keys.md
//! §1 Counts), read over every thing at once from what each held role commit says.

use crate::held::{Record, ThingKeys, World};
use osis_base::{Actor, CommitId, KeyId, Tid};
use osis_schema::core_types::{BoxKey, Keys};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What one role commit says of its thing's keys, its part on them valid and every end it rests on
/// standing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// The keys its header supersedes: kept however much of its parts is gone.
    pub supersedes: Vec<KeyId>,
    pub records: BTreeMap<KeyId, Record>,
    /// Each box: its key, its actor and, for a thing actor, the keys of it that it is sealed to.
    pub boxes: Vec<(KeyId, Actor, BTreeSet<KeyId>)>,
    /// Per key, the keys whose secrets its history entry holds.
    pub carries: BTreeMap<KeyId, BTreeSet<KeyId>>,
}

impl Said {
    /// Role commit `commit`'s, by its header and its parts as held: `keys`, and the boxes of
    /// `secrets.0`, which alone show those to key actors and the public.
    pub fn of<'b>(commit: CommitId, supersedes: &[KeyId], keys: &Keys, boxes: impl IntoIterator<Item = &'b BoxKey>) -> Said {
        let record = |r: &osis_schema::core_types::KeyRecord| Record { n: r.n, floor: r.floor, kem: r.kem.clone(), commit };
        let plain = boxes.into_iter().filter(|b| b.actor.thing().is_none_or(|t| t.is_public()));
        Said {
            supersedes: supersedes.to_vec(),
            records: keys.records.iter().map(|(id, r)| (*id, record(r))).collect(),
            boxes: keys.sealed_to.iter().filter(|b| !b.1.is_empty()).map(|(b, to)| (b.key, b.actor, to.clone())).chain(plain.map(|b| (b.key, b.actor, BTreeSet::new()))).collect(),
            carries: keys.carries.clone(),
        }
    }
}

/// What is held of one thing's keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Heard {
    pub said: Vec<Said>,
    /// The keys a held record shows that count for nothing by their own commit: its part invalid, its
    /// `n` out of bounds, an end it rests on fallen, or an actor it marks closed not closed.
    pub void: BTreeSet<KeyId>,
}

impl Heard {
    /// The things whose keys its boxes are sealed to.
    pub fn sealed_things(&self) -> impl Iterator<Item = Tid> {
        self.said.iter().flat_map(|s| &s.boxes).filter(|b| !b.2.is_empty()).filter_map(|b| b.1.thing())
    }
}

/// Every thing's keys as what counts leaves them. `heard` holds every thing a box is sealed to a key of;
/// a key no record is held of counts.
///
/// Invariant: a key sealed to one that does not count counts for nothing, at any height, so each side
/// of a fork has its own keys of all the forked actor reads; and only its own commit's boxes say so, so
/// no later writer unmakes a key. Read as the least set that does not count, so keys sealed to each
/// other in a ring, which only a writer of both can make, need no order.
pub fn world(heard: &BTreeMap<Tid, Arc<Heard>>) -> World {
    let mut void: BTreeSet<(Tid, KeyId)> = heard.iter().flat_map(|(t, h)| h.void.iter().map(|k| (*t, *k))).collect();
    // per key sealed to, the keys made in a commit with a box sealed to it
    let mut above: BTreeMap<(Tid, KeyId), BTreeSet<(Tid, KeyId)>> = BTreeMap::new();
    for (t, h) in heard {
        for s in h.said.iter().filter(|s| !s.records.is_empty()) {
            for (m, k) in s.boxes.iter().filter_map(|b| b.1.thing().map(|m| (m, &b.2))).flat_map(|(m, to)| to.iter().map(move |k| (m, *k))) {
                above.entry((m, k)).or_default().extend(s.records.keys().map(|k| (*t, *k)));
            }
        }
    }
    let mut go: Vec<(Tid, KeyId)> = void.iter().copied().collect();
    while let Some(k) = go.pop() {
        for a in above.get(&k).into_iter().flatten() {
            if void.insert(*a) {
                go.push(*a);
            }
        }
    }
    let read = |t: &Tid, h: &Heard| {
        let mut out = ThingKeys::default();
        for s in &h.said {
            out.add(s, |k| !void.contains(&(*t, *k)), |m, k| !void.contains(&(*m, *k)));
        }
        out
    };
    heard.iter().map(|(t, h)| (*t, Arc::new(read(t, h)))).collect()
}
