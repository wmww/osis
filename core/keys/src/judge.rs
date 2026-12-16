//! A key's boxes against what the roster asks now (spec/keys.md §4-§6). One comparison gives both
//! duties: a box that is asked for and absent is added (`missing`), and where adding cannot mend the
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
    /// The applied writes that took an actor below read that does not read now.
    pub ended: &'a [(Actor, CommitId)],
    /// Whether the basis of the first commit reaches the second (spec/commits.md §2).
    pub reaches: &'a dyn Fn(&CommitId, &CommitId) -> bool,
}

/// The judging node, where it writes the thing.
#[derive(Clone, Copy)]
pub struct Me<'a> {
    /// The thing's actors it reads the thing through.
    pub through: &'a BTreeSet<Actor>,
    pub opens: &'a dyn Fn(&KeyId) -> bool,
}

/// How an actor is boxed at a key (spec/keys.md §6 Seal).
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

/// A box to write: key `key` of the thing, to `actor`, sealed to `to`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Seal {
    pub key: KeyId,
    pub actor: Actor,
    pub to: BTreeSet<KeyId>,
}

/// Why adding boxes cannot bring a key to what the roster asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// A boxed thing has no current key.
    NoKey,
    /// A box there is not asked for: its actor does not read the thing, or a key it is sealed to is
    /// not current.
    NotAsked(Actor),
    /// An actor that no longer reads was ended by a write the key's writer did not hold.
    Unknowing(Actor, CommitId),
    /// The key's floor forbids a reading actor's box.
    Floor(Actor),
    /// The judging writer does not open the key.
    Locked,
}

/// How `actor`, of floor `floor`, is boxed at a key of thing `x` whose floor is `at`, `old` being the
/// keys of `x` that are not current once it is. The one rule for every box, whoever writes it.
fn sealing(world: &World, x: &Tid, at: u64, actor: &Actor, floor: u64, old: &dyn Fn(&KeyId) -> bool) -> Sealing {
    if at < floor {
        return Sealing::Floor;
    }
    let m = match actor {
        Actor::Thing(t) if *t != Tid::PUBLIC => t,
        _ => return Sealing::To(BTreeSet::new()),
    };
    let current = world.get(m).map(ThingKeys::current).unwrap_or_default();
    if current.is_empty() {
        Sealing::Unknown
    } else if leads_back(world, m, x, old) {
        Sealing::LeftOut
    } else {
        Sealing::To(current)
    }
}

/// `sealing` at a held key `k` of `x`, as a grant or re-seal boxes; none where its record is not held.
pub fn seal_at(world: &World, x: &Tid, k: &KeyId, actor: &Actor, floor: u64) -> Option<Sealing> {
    let keys = world.get(x)?;
    let current = keys.current();
    Some(sealing(world, x, keys.records.get(k)?.floor, actor, floor, &|k| !current.contains(k)))
}

/// Whether a box is one the roster asks for (spec/keys.md §4 Asked), `actor` reading the thing.
fn asked(world: &World, roster: &Roster, actor: &Actor, to: &BTreeSet<KeyId>) -> bool {
    let m = actor.thing().and_then(|m| world.get(&m));
    roster.readers.contains_key(actor) && (to.is_empty() || m.is_some_and(|m| to.is_subset(&m.current())))
}

/// Why a rotation of a boxed thing is due at a node (spec/keys.md §4 Due), `me` where it writes it.
/// It reads the current keys alone: what was written under the others is out already.
pub fn due(world: &World, roster: &Roster, me: Option<Me>) -> Option<Why> {
    let none = ThingKeys::default();
    let keys = world.get(roster.thing).unwrap_or(&none);
    let current = keys.current();
    if current.is_empty() {
        return Some(Why::NoKey);
    }
    for (k, r) in keys.records.iter().filter(|(k, _)| current.contains(k)) {
        for (actor, to) in keys.boxes.get(k).into_iter().flatten() {
            if !asked(world, roster, actor, to) {
                return Some(Why::NotAsked(*actor));
            }
        }
        // what left no box to see: a key its own writer still holds, or one a box was never shown of
        if let Some((a, c)) = roster.ended.iter().find(|(_, c)| !(roster.reaches)(&r.commit, c)) {
            return Some(Why::Unknowing(*a, *c));
        }
        if let Some((a, _)) = roster.readers.iter().find(|(_, floor)| r.floor < **floor) {
            return Some(Why::Floor(*a));
        }
        if let Some(me) = me.filter(|me| !(me.opens)(k)) {
            // Invariant: a writer whose actor is left out waits for it to be boxed. Rotating instead, two
            // writers that reach a thing only through a thing it reads replace each other's keys for ever.
            let left_out = |a: &Actor| seal_at(world, roster.thing, k, a, 0) == Some(Sealing::LeftOut);
            if !me.through.iter().any(left_out) {
                return Some(Why::Locked);
            }
        }
    }
    None
}

/// The boxes the roster asks for that are absent and may be added, at each tip `opens` says the node
/// holds (spec/keys.md §6 Re-seal).
pub fn missing(world: &World, roster: &Roster, opens: impl Fn(&KeyId) -> bool) -> Vec<Seal> {
    let Some(keys) = world.get(roster.thing) else { return Vec::new() };
    let mut out = Vec::new();
    for k in keys.tips().into_iter().filter(opens) {
        let boxes = keys.boxes.get(&k);
        for (actor, floor) in roster.readers {
            if boxes.is_some_and(|b| b.iter().any(|(a, _)| a == actor)) {
                continue;
            }
            if let Some(Sealing::To(to)) = seal_at(world, roster.thing, &k, actor, *floor) {
                out.push(Seal { key: k, actor: *actor, to });
            }
        }
    }
    out
}

/// A rotation before any secret is drawn: what its record says and whom it boxes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub n: u64,
    pub floor: u64,
    pub supersedes: BTreeSet<KeyId>,
    pub boxes: Vec<(Actor, BTreeSet<KeyId>)>,
}

/// A rotation of `x` to `readers` (spec/keys.md §5); `anew`: for a grant without history, whose key's
/// floor is its own `n`.
pub fn plan(world: &World, x: &Tid, readers: &Readers, anew: bool) -> Plan {
    let none = ThingKeys::default();
    let keys = world.get(x).unwrap_or(&none);
    let n = keys.records.values().map(|r| r.n).max().unwrap_or(0).saturating_add(1).min(i64::MAX.unsigned_abs());
    // every key held of x is superseded, so any of them is old
    let sealed = |a: &Actor| match sealing(world, x, u64::MAX, a, 0, &|_| true) {
        Sealing::To(to) => Some((*a, to)),
        _ => None,
    };
    let boxes: Vec<_> = readers.keys().filter_map(sealed).collect();
    let floor = if anew { n } else { boxes.iter().filter_map(|(a, _)| readers.get(a)).copied().max().unwrap_or(0) };
    Plan { n, floor: floor.min(n), supersedes: keys.known(), boxes }
}
