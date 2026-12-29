//! A key's seals against what the grants ask now (spec/keys.md §4-§6). One comparison gives both
//! duties: a seal that is asked for and absent is added (`missing`), and where adding cannot mend the
//! key, the thing is rotated (`due`).

use crate::Readers;
use crate::actors::{Actors, Stands, stand};
use crate::held::{SealedTo, ThingKeys};
use osis_base::{ActorId, ActorKeyId, CommitId, KeyId, Role};
use std::collections::BTreeSet;

/// A thing's grants, as keys read them.
#[derive(Clone, Copy)]
pub struct Grants<'a> {
    pub readers: &'a Readers,
    /// Whether who made a role commit still reads the thing, its author by the grants and by keys that are current: it holds
    /// the key, whomever it sealed it to. Asked of each commit that makes the key count.
    pub rotator_reads: &'a dyn Fn(&CommitId) -> bool,
}

/// How a key is sealed to an actor (spec/keys.md §6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sealing {
    /// Sealed to these keys of it, every current one for read; none for the public.
    To(BTreeSet<ActorKeyId>),
    /// The key's floor is below the actor's.
    Floor,
    /// It has no valid current key the node knows: closed, or its key unit not held.
    Unknown,
}

/// A seal to write: key `key` of the thing, to `actor`, sealed to `to`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Seal {
    pub key: KeyId,
    pub actor: ActorId,
    pub to: BTreeSet<ActorKeyId>,
}

/// Why adding seals cannot bring a key to what the grants ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It has no current key.
    NoKey,
    /// A seal there is not asked for: its actor does not read the thing, or a key it is sealed to was replaced.
    NotAsked(ActorId),
    /// Who made the key does not read the thing.
    Rotator,
    /// The key's floor forbids a reading actor's seal.
    Floor(ActorId),
    /// The judging writer does not open the key.
    Locked,
    /// Nothing else, but a key that a seal to this actor is sealed to is none the node knows: its succession may be on the
    /// way, so this makes a rotation due only after a complete pass of the actor's key unit.
    Unknown(ActorId),
}

/// How a key whose floor is `at` is sealed to `actor`, of floor `floor`. The one rule for every seal, whoever writes it.
fn sealing(actors: &Actors, at: u64, actor: &ActorId, floor: u64) -> Sealing {
    if at < floor {
        return Sealing::Floor;
    }
    if actor.is_public() {
        return Sealing::To(BTreeSet::new());
    }
    match actors.get(actor).map(|a| a.sealed_to(Role::Read)) {
        Some(to) if !to.is_empty() => Sealing::To(to),
        _ => Sealing::Unknown,
    }
}

/// `sealing` at key `k`, as a grant or re-seal seals; none where nothing held tells its floor.
pub fn seal_at(keys: &ThingKeys, actors: &Actors, k: &KeyId, actor: &ActorId, floor: u64) -> Option<Sealing> {
    Some(sealing(actors, keys.floor(k)?, actor, keys.within(floor)))
}

/// Why a rotation of a thing of a sealed key is due at a node (spec/keys.md §4 Due), `opens` the keys it opens
/// where it writes the thing.
/// It reads the current keys alone: what was written under the others is out already.
pub fn due(keys: &ThingKeys, grants: &Grants, actors: &Actors, opens: Option<&dyn Fn(&KeyId) -> bool>) -> Option<Why> {
    let current = keys.current();
    if current.is_empty() {
        return Some(Why::NoKey);
    }
    let mut unknown = None;
    for (k, r) in keys.records.iter().filter(|(k, _)| current.contains(k)) {
        for (actor, to) in keys.seals.get(k).into_iter().flatten() {
            let stands = stand(actors, actor, Role::Read, to);
            if !grants.readers.contains_key(actor) || stands == Stands::Replaced {
                return Some(Why::NotAsked(*actor));
            }
            if stands == Stands::Unknown {
                unknown = Some(Why::Unknown(*actor));
            }
        }
        if !r.commits.iter().all(grants.rotator_reads) {
            return Some(Why::Rotator);
        }
        if let Some((a, _)) = grants.readers.iter().find(|(_, floor)| r.floor < keys.within(**floor)) {
            return Some(Why::Floor(*a));
        }
        if opens.is_some_and(|opens| !opens(k)) {
            return Some(Why::Locked);
        }
    }
    unknown
}

/// The seals the grants ask for that are absent and may be added, at each tip `opens` says the node
/// holds (spec/keys.md §6 Re-seal).
pub fn missing(keys: &ThingKeys, readers: &Readers, actors: &Actors, opens: impl Fn(&KeyId) -> bool) -> Vec<Seal> {
    let absent = |k: &KeyId, a: &ActorId| !keys.sealed(k, a);
    readers.iter().flat_map(|(a, floor)| at_tips(keys, actors, a, *floor, |k| opens(k) && absent(k, a))).collect()
}

/// The seals a grant of read or above gives `actor`, of floor `floor`, at each tip that `opens` says its author holds
/// (spec/keys.md §6).
pub fn granted(keys: &ThingKeys, actors: &Actors, actor: &ActorId, floor: u64, opens: impl Fn(&KeyId) -> bool) -> Vec<Seal> {
    at_tips(keys, actors, actor, floor, opens)
}

fn at_tips(keys: &ThingKeys, actors: &Actors, actor: &ActorId, floor: u64, which: impl Fn(&KeyId) -> bool) -> Vec<Seal> {
    let seal = |k: KeyId| match seal_at(keys, actors, &k, actor, floor)? {
        Sealing::To(to) => Some(Seal { key: k, actor: *actor, to }),
        _ => None,
    };
    keys.tips().into_iter().filter(which).filter_map(seal).collect()
}

/// A rotation before any secret is drawn: what its record says and whom it is sealed to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub n: u64,
    pub floor: u64,
    /// The current keys, which the commit's header names.
    pub supersedes: BTreeSet<KeyId>,
    pub seals: Vec<SealedTo>,
}

/// A rotation to `readers` (spec/keys.md §5); `anew`: for a grant without history, whose key's
/// floor is its own `n`.
pub fn plan(keys: &ThingKeys, readers: &Readers, actors: &Actors, anew: bool) -> Plan {
    let supersedes = keys.current();
    let n = keys.records.iter().filter(|(k, _)| supersedes.contains(k)).map(|(_, r)| r.n).max().unwrap_or(0).saturating_add(1);
    let sealed = |a: &ActorId| match sealing(actors, u64::MAX, a, 0) {
        Sealing::To(to) => Some((*a, to)),
        _ => None,
    };
    let seals = readers.keys().filter_map(sealed).collect();
    // Invariant: of one it cannot be sealed to yet too, or the key is due again for it as soon as it is
    let floor = if anew { n } else { readers.values().copied().max().unwrap_or(0) };
    Plan { n, floor: floor.min(n), supersedes, seals }
}
