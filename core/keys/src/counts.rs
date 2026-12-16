//! Which keys count in a node's reading where things' keys are sealed to each other's (spec/keys.md
//! §1 Counts), read over every thing at once from what each held role commit says.

use crate::Found;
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
    /// What of it the node found false: read as not there.
    pub untrue: Found,
}

impl Said {
    /// Role commit `commit`'s, by its header and its parts as held: `keys`, and the boxes of
    /// `secrets.0`, which alone show those to key actors and the public.
    pub fn of<'b>(commit: CommitId, supersedes: &[KeyId], keys: &Keys, boxes: impl IntoIterator<Item = &'b BoxKey>) -> Said {
        let record = |r: &osis_schema::core_types::KeyRecord| Record { n: r.n, floor: r.floor, kem: r.kem.clone(), commits: [commit].into() };
        let plain = boxes.into_iter().filter(|b| b.actor.thing().is_none_or(|t| t.is_public()));
        Said {
            supersedes: supersedes.to_vec(),
            records: keys.records.iter().map(|(id, r)| (*id, record(r))).collect(),
            boxes: keys.sealed_to.iter().filter(|b| !b.1.is_empty()).map(|(b, to)| (b.key, b.actor, to.clone())).chain(plain.map(|b| (b.key, b.actor, BTreeSet::new()))).collect(),
            carries: keys.carries.clone(),
            untrue: Found::default(),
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
    /// Those whose commit is frozen.
    pub frozen: BTreeSet<KeyId>,
}

impl Heard {
    /// The things whose keys its boxes are sealed to.
    pub fn sealed_things(&self) -> impl Iterator<Item = Tid> {
        self.said.iter().flat_map(|s| &s.boxes).filter(|b| !b.2.is_empty()).filter_map(|b| b.1.thing())
    }
}

/// How a commit's keys stand, or a key by its best commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stands {
    No,
    Frozen,
    Yes,
}

/// Every thing's keys as what counts leaves them. `heard` holds every thing a box is sealed to a key of;
/// a key no record is held of counts.
///
/// Invariant: a key is as good as its best commit: anyone can sign a record again, so a commit that does
/// not make it count takes nothing from one that does.
/// Invariant: a key sealed to a frozen one is frozen, at any height: whoever opens the one opens the other, so
/// it is handed on no sooner.
/// Invariant: a key sealed to one that does not count counts for nothing, at any height, so each side
/// of a fork has its own keys of all the forked actor reads; and only its own commit's boxes say so, so
/// no later writer unmakes a key. Read as the least set that does not count, so keys sealed to each
/// other in a ring, which only a writer of both can make, need no order.
pub fn world(heard: &BTreeMap<Tid, Arc<Heard>>) -> World {
    // how each commit that writes a record stands: all of them, until a key one is sealed to does not
    let mut said: BTreeMap<Tid, Vec<Stands>> = heard.iter().map(|(t, h)| (*t, vec![Stands::Yes; h.said.len()])).collect();
    let key = |said: &BTreeMap<Tid, Vec<Stands>>, t: &Tid, k: &KeyId| {
        let Some(h) = heard.get(t) else { return Stands::Yes };
        let by = h.said.iter().zip(&said[t]).filter(|(s, _)| s.records.contains_key(k)).map(|x| *x.1).max();
        let alone = if h.frozen.contains(k) { Stands::Frozen } else if h.void.contains(k) || by.is_some() { Stands::No } else { Stands::Yes };
        by.map_or(alone, |by| by.max(alone))
    };
    loop {
        let mut next = said.clone();
        for (t, h) in heard {
            for (i, s) in h.said.iter().enumerate().filter(|(_, s)| !s.records.is_empty()) {
                let to = s.boxes.iter().filter_map(|b| b.1.thing().map(|m| (m, &b.2))).flat_map(|(m, to)| to.iter().map(move |k| (m, *k)));
                // frozen before failed: what cannot be judged yet is kept
                let to: BTreeSet<Stands> = to.map(|(m, k)| key(&said, &m, &k)).collect();
                if let Some(x) = next.get_mut(t).and_then(|v| v.get_mut(i)) {
                    *x = [Stands::Frozen, Stands::No].into_iter().find(|x| to.contains(x)).unwrap_or(Stands::Yes);
                }
            }
        }
        if next == said {
            break;
        }
        said = next;
    }
    let counts = |t: &Tid, k: &KeyId| key(&said, t, k) == Stands::Yes;
    let read = |t: &Tid, h: &Heard| {
        let shown = h.said.iter().flat_map(|s| s.records.keys()).chain(&h.frozen);
        let mut out = ThingKeys { frozen: shown.filter(|k| key(&said, t, k) == Stands::Frozen).copied().collect(), ..ThingKeys::default() };
        for (s, stands) in h.said.iter().zip(said.get(t).into_iter().flatten()) {
            out.add(s, *stands == Stands::Yes, counts);
        }
        out
    };
    heard.iter().map(|(t, h)| (*t, Arc::new(read(t, h)))).collect()
}
