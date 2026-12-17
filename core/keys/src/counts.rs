//! Which keys count in a node's reading where things' keys are sealed to each other's (spec/keys.md
//! §1 Counts), read over every thing at once from what each held role commit says.

use crate::{Found, Names};
use crate::held::{Record, ThingKeys, World};
use osis_base::{Actor, CommitId, KeyId, Tid};
use osis_schema::core_types::{BoxKey, Keys};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A box as its name reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoxOf {
    pub key: KeyId,
    pub actor: Actor,
    /// For a thing actor, the keys of it that it is sealed to.
    pub to: BTreeSet<KeyId>,
    /// The node opened it and it did not give its key: read as not there.
    pub untrue: bool,
}

/// What one role commit says of its thing's keys, its part on them valid and every end it rests on
/// standing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// The keys its header supersedes: kept however much of its parts is gone.
    pub supersedes: Vec<KeyId>,
    pub records: BTreeMap<KeyId, Record>,
    /// The boxes the secrets held name.
    pub boxes: Vec<BoxOf>,
    /// The keys it has a box or closed mark at that none names.
    pub unnamed: BTreeSet<KeyId>,
    /// Per key, the keys whose secrets its history entry holds.
    pub carries: BTreeMap<KeyId, BTreeSet<KeyId>>,
    /// What of it the node found false: read as not there.
    pub untrue: Found,
}

impl Said {
    /// Role commit `commit`'s, by its header and its parts as held: `keys`, and the boxes of
    /// `secrets.0`, which alone show those to key actors and the public; `names` whom they are for.
    pub fn of(commit: CommitId, supersedes: &[KeyId], keys: &Keys, boxes: &BTreeSet<BoxKey>, names: &Names, untrue: Found) -> Said {
        let record = |r: &osis_schema::core_types::KeyRecord| Record { n: r.n, floor: r.floor, derived: r.base.is_some(), kem: r.kem.clone(), commits: [commit].into() };
        // a box to a thing actor is there by what it is sealed to, any other by its bytes
        let there = |b: &BoxKey, a: &Actor| keys.sealed_to.get(b).map_or(boxes.contains(b) && a.thing().is_none_or(|t| t.is_public()), |to| !to.is_empty());
        let unnamed = keys.sealed_to.keys().chain(boxes).filter(|b| names.get(b).is_none()).map(|b| b.key).collect();
        Said {
            supersedes: supersedes.to_vec(),
            records: keys.records.iter().map(|(id, r)| (*id, record(r))).collect(),
            boxes: names.iter().filter(|(b, a, _)| there(b, a)).map(|(b, a, to)| BoxOf { key: b.key, actor: *a, to: to.clone(), untrue: untrue.boxes.get(b) == Some(&false) }).collect(),
            unnamed,
            carries: keys.carries.clone(),
            untrue,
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
        self.said.iter().flat_map(|s| &s.boxes).filter(|b| !b.to.is_empty()).filter_map(|b| b.actor.thing())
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
                let to = s.boxes.iter().filter_map(|b| b.actor.thing().map(|m| (m, &b.to))).flat_map(|(m, to)| to.iter().map(move |k| (m, *k)));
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
        let shown = |stands: Stands| h.said.iter().flat_map(|s| s.records.keys()).chain(&h.frozen).chain(&h.void).filter(|k| key(&said, t, k) == stands).copied().collect();
        let mut out = ThingKeys { frozen: shown(Stands::Frozen), failed: shown(Stands::No), ..ThingKeys::default() };
        for (s, stands) in h.said.iter().zip(said.get(t).into_iter().flatten()) {
            out.add(s, *stands == Stands::Yes, counts);
        }
        out
    };
    heard.iter().map(|(t, h)| (*t, Arc::new(read(t, h)))).collect()
}
