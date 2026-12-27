//! Which keys count in a node's reading where things' keys are sealed to each other's (spec/keys.md
//! §1 Counts), read over every thing at once from what each held role commit says.

use crate::{Counts, Found};
use crate::held::{Record, ThingKeys, World};
use osis_base::{Actor, CommitId, KeyId, Tid};
use osis_schema::core_types::{BoxKey, Keys};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A box as its part names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoxOf {
    pub key: KeyId,
    pub actor: Actor,
    /// For a thing actor, the keys of it that it is sealed to.
    pub to: BTreeSet<KeyId>,
    /// The node opened it and it did not give its key: read as not there.
    pub untrue: bool,
}

/// What one role commit says of its thing's keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// Whether it counts by itself, the keys its boxes are sealed to aside: `No` where its part is invalid, its `n`
    /// out of bounds, an end it rests on fallen or an actor it marks closed not closed.
    pub own: Counts,
    /// The keys its header supersedes: kept however much of its parts is gone.
    pub supersedes: Vec<KeyId>,
    /// Its `secrets.0` went here as spent: whom its keys are boxed to is not known any more.
    pub gone: bool,
    pub records: BTreeMap<KeyId, Record>,
    pub boxes: Vec<BoxOf>,
    /// Per key, the keys whose secrets its history entry holds.
    pub carries: BTreeMap<KeyId, BTreeSet<KeyId>>,
    /// What of it the node found false: read as not there.
    pub untrue: Found,
}

impl Said {
    /// Role commit `commit`'s, by its header and its parts as held: `keys`, and the boxes of
    /// `secrets.0`, which alone show those to key actors and the public.
    pub fn of(own: Counts, commit: CommitId, supersedes: &[KeyId], keys: &Keys, boxes: &BTreeSet<BoxKey>, untrue: Found) -> Said {
        let record = |r: &osis_schema::core_types::KeyRecord| Record { n: r.n, floor: r.floor, derived: r.base.is_some(), kem: r.kem.clone(), commits: [commit].into() };
        // a box to a thing actor is there by what it is sealed to (a closed mark is none), any other by its bytes
        let sealed = keys.sealed_to.iter().filter(|(_, to)| !to.is_empty()).map(|(b, to)| (b, to.clone()));
        let others = boxes.iter().filter(|b| !keys.sealed_to.contains_key(b)).map(|b| (b, BTreeSet::new()));
        Said {
            own,
            supersedes: supersedes.to_vec(),
            gone: false,
            records: keys.records.iter().map(|(id, r)| (*id, record(r))).collect(),
            boxes: sealed.chain(others).map(|(b, to)| BoxOf { key: b.key, actor: b.actor, to, untrue: untrue.boxes.get(b) == Some(&false) }).collect(),
            carries: keys.carries.clone(),
            untrue,
        }
    }
}

/// What is held of one thing's keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Heard {
    pub said: Vec<Said>,
}

impl Heard {
    /// The things whose keys its boxes are sealed to.
    pub fn sealed_things(&self) -> impl Iterator<Item = Tid> {
        self.said.iter().flat_map(|s| &s.boxes).filter(|b| !b.to.is_empty()).filter_map(|b| b.actor.thing())
    }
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
    // how each commit stands: as it does by itself, until a key a box of its own key is sealed to does not count
    let mut said: BTreeMap<Tid, Vec<Counts>> = heard.iter().map(|(t, h)| (*t, h.said.iter().map(|s| s.own).collect())).collect();
    let key = |said: &BTreeMap<Tid, Vec<Counts>>, t: &Tid, k: &KeyId| {
        let by = heard.get(t).into_iter().flat_map(|h| h.said.iter().zip(&said[t])).filter(|(s, _)| s.records.contains_key(k)).map(|x| *x.1);
        by.max().unwrap_or(Counts::Yes)
    };
    loop {
        let mut next = said.clone();
        for (t, h) in heard {
            for (i, s) in h.said.iter().enumerate().filter(|(_, s)| !s.records.is_empty() && s.own == Counts::Yes) {
                let to = s.boxes.iter().filter_map(|b| b.actor.thing().map(|m| (m, &b.to))).flat_map(|(m, to)| to.iter().map(move |k| (m, *k)));
                // frozen before failed: what cannot be judged yet is kept
                let to: BTreeSet<Counts> = to.map(|(m, k)| key(&said, &m, &k)).collect();
                if let Some(x) = next.get_mut(t).and_then(|v| v.get_mut(i)) {
                    *x = [Counts::Frozen, Counts::No].into_iter().find(|x| to.contains(x)).unwrap_or(Counts::Yes);
                }
            }
        }
        if next == said {
            break;
        }
        said = next;
    }
    let read = |t: &Tid, h: &Heard| {
        let mut out = ThingKeys::default();
        for (s, counts) in h.said.iter().zip(said.get(t).into_iter().flatten()) {
            out.add(s, *counts, |t, k| key(&said, t, k));
        }
        for k in h.said.iter().flat_map(|s| s.records.keys()) {
            out.told(k, key(&said, t, k));
        }
        out
    };
    heard.iter().map(|(t, h)| (*t, Arc::new(read(t, h)))).collect()
}
