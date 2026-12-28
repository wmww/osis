//! A key's seals against what the roster asks now (spec/keys.md §4-§6). One comparison gives both
//! duties: a seal that is asked for and absent is added (`missing`), and where adding cannot mend the
//! key, the thing is rotated (`due`).

use crate::held::{ThingKeys, World, leads_back};
use crate::Readers;
use osis_base::{Actor, CommitId, KeyId, Tid};
use std::collections::BTreeSet;

/// A thing's roster, as keys read it.
#[derive(Clone, Copy)]
pub struct Roster<'a> {
    pub thing: &'a Tid,
    pub readers: &'a Readers,
    /// Whether the author of a role commit that made a key reads the thing: it holds the key, whomever
/// it sealed it to. Asked of each commit that makes the key count.
    pub author_reads: &'a dyn Fn(&CommitId) -> bool,
}

/// How a key is sealed to an actor (spec/keys.md §6 Seal).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sealing {
    /// Sealed to these keys of it: every current one of a thing, none named for any other actor.
    To(BTreeSet<KeyId>),
    /// Its current keys lead back to a key of the thing that is not current.
    LeftOut,
    /// The key's floor is below the actor's.
    Floor,
    /// The node holds no current key of it.
    Unknown,
}

/// A seal to write: key `key` of the thing, to `actor`, sealed to `to`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Seal {
    pub key: KeyId,
    pub actor: Actor,
    pub to: BTreeSet<KeyId>,
}

/// Why adding seals cannot bring a key to what the roster asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// It has no current key.
    NoKey,
    /// A seal there is not asked for: its actor does not read the thing, or a key it is sealed to is
    /// not current.
    NotAsked(Actor),
    /// The key's author does not read the thing.
    Author,
    /// The key's floor forbids a reading actor's seal.
    Floor(Actor),
    /// The judging writer does not open the key.
    Locked,
}

/// How a key of thing `x` whose floor is `at` is sealed to `actor`, of floor `floor`, `old` being the
/// keys of `x` that are not current once it is. The one rule for every seal, whoever writes it.
fn sealing(world: &World, x: &Tid, at: u64, actor: &Actor, floor: u64, old: &dyn Fn(&KeyId) -> bool) -> Sealing {
    if at < floor {
        return Sealing::Floor;
    }
    let m = match actor {
        Actor::Thing(t) if *t != Tid::PUBLIC => t,
        _ => return Sealing::To(BTreeSet::new()),
    };
    let current = world.get(m).map(|m| m.current()).unwrap_or_default();
    if current.is_empty() {
        Sealing::Unknown
    } else if leads_back(world, m, x, old) {
        Sealing::LeftOut
    } else {
        Sealing::To(current)
    }
}

/// `sealing` at key `k` of `x`, as a grant or re-seal seals; none where nothing held tells its floor.
pub fn seal_at(world: &World, x: &Tid, k: &KeyId, actor: &Actor, floor: u64) -> Option<Sealing> {
    let keys = world.get(x)?;
    let current = keys.current();
    Some(sealing(world, x, keys.floor(k)?, actor, keys.within(floor), &|k| !current.contains(k)))
}

/// Whether a seal is one the roster asks for (spec/keys.md §4 Asked), `actor` reading the thing. A key of the actor's
/// with no record held is not current: who sealed honestly named the commit of it, which is held then.
fn asked(world: &World, roster: &Roster, actor: &Actor, to: &BTreeSet<KeyId>) -> bool {
    let m = actor.thing().and_then(|m| world.get(&m));
    let current = m.map(|m| m.current()).unwrap_or_default();
    roster.readers.contains_key(actor) && to.is_subset(&current)
}

/// Why a rotation of a thing of a sealed key is due at a node (spec/keys.md §4 Due), `opens` the keys it opens
/// where it writes the thing.
/// It reads the current keys alone: what was written under the others is out already.
pub fn due(world: &World, roster: &Roster, opens: Option<&dyn Fn(&KeyId) -> bool>) -> Option<Why> {
    let none = ThingKeys::default();
    let keys = world.get(roster.thing).map_or(&none, |k| k);
    let current = keys.current();
    if current.is_empty() {
        return Some(Why::NoKey);
    }
    for (k, r) in keys.records.iter().filter(|(k, _)| current.contains(k)) {
        for (actor, to) in keys.seals.get(k).into_iter().flatten() {
            if !asked(world, roster, actor, to) {
                return Some(Why::NotAsked(*actor));
            }
        }
        if !r.commits.iter().all(roster.author_reads) {
            return Some(Why::Author);
        }
        if let Some((a, _)) = roster.readers.iter().find(|(_, floor)| r.floor < keys.within(**floor)) {
            return Some(Why::Floor(*a));
        }
        // Invariant: any one key, not the last: things above seal to every current key of an actor, so one
        // its members do not open keeps them out of all of it.
        if opens.is_some_and(|opens| !opens(k)) {
            return Some(Why::Locked);
        }
    }
    None
}

/// The seals the roster asks for that are absent and may be added, at each tip `opens` says the node
/// holds (spec/keys.md §6 Re-seal).
pub fn missing(world: &World, roster: &Roster, opens: impl Fn(&KeyId) -> bool) -> Vec<Seal> {
    let Some(keys) = world.get(roster.thing) else { return Vec::new() };
    let mut out = Vec::new();
    for k in keys.tips().into_iter().filter(opens) {
        for (actor, floor) in roster.readers {
            if keys.sealed(&k, actor) {
                continue;
            }
            if let Some(Sealing::To(to)) = seal_at(world, roster.thing, &k, actor, *floor) {
                out.push(Seal { key: k, actor: *actor, to });
            }
        }
    }
    out
}

/// A rotation before any secret is drawn: what its record says and whom it is sealed to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub n: u64,
    pub floor: u64,
    /// The current keys, which the commit's header names.
    pub supersedes: BTreeSet<KeyId>,
    pub seals: Vec<(Actor, BTreeSet<KeyId>)>,
}

/// A rotation of `x` to `readers` (spec/keys.md §5); `anew`: for a grant without history, whose key's
/// floor is its own `n`.
pub fn plan(world: &World, x: &Tid, readers: &Readers, anew: bool) -> Plan {
    let none = ThingKeys::default();
    let keys = world.get(x).map_or(&none, |k| k);
    let supersedes = keys.current();
    let n = keys.records.iter().filter(|(k, _)| supersedes.contains(k)).map(|(_, r)| r.n).max().unwrap_or(0).saturating_add(1);
    // every key held of x is superseded, so any of them is old
    let sealed = |a: &Actor| match sealing(world, x, u64::MAX, a, 0, &|_| true) {
        Sealing::To(to) => Some((*a, to)),
        _ => None,
    };
    let seals: Vec<_> = readers.keys().filter_map(sealed).collect();
    // Invariant: of one left out too, or the key is due again for it as soon as it is made
    let floor = if anew { n } else { readers.values().copied().max().unwrap_or(0) };
    Plan { n, floor: floor.min(n), supersedes, seals }
}
