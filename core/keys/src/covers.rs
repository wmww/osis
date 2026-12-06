//! Departures from a thing and the covers rule (spec/crypto.md §4), rotations due (a current epoch that
//! does not cover), re-seal triggers (spec/permissions.md §3). A departure is
//! from the thing itself: what departs inside a holder reaches the thing only as that
//! holder's new keyset (`members`).

use crate::aspects::box_key;
use crate::epoch::{ActorEpochs, ROLES};
use crate::open::has_box;
use crate::names::{Held, Key, Name, Names};
use osis_base::{Role, Tid};
use osis_crypto::Epoch;
use osis_schema::core_types::Secrets;
use std::collections::BTreeSet;

/// A departure from a thing A (spec/crypto.md §4): `holder` left roles `from` up to `upto` of A.
/// `grant`: its grant on A as this node holds it, when that grant shows the departure; `None` for
/// a box holder or rotator the grant does not show departed, which no epoch covers.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Departure {
    pub holder: Tid,
    pub from: Role,
    pub upto: Role,
    pub grant: Option<GrantLog>,
}

/// A holder's grant on a thing as a node holds it (spec/crypto.md §4, Grant writes): its grant
/// for keys before the first held write (`start`: the record grant, else none) and the held
/// writes on it, their commits resolved, in key order.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GrantLog {
    pub start: Option<Role>,
    pub writes: Vec<GrantWrite>,
}

/// One held write on a holder's grant: its commit's key, the role it gives for keys (none for a
/// removal or a retain value), whether it applies here; `takes`: it applies here, or would over
/// the grant the newest write before it that applies here and gives more set (the start when
/// none does: a second finalize of a grant another write removed first); `stands`: it
/// applies here, or would over the start or the grant some applied write before it set (only
/// the grant it meets differs: a finalize of a grant renewed since; how a named write is met,
/// `Held::met`); `counts`: it applies nothing here and its author held write on the thing just
/// before its point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GrantWrite {
    pub key: Key,
    pub role: Option<Role>,
    pub applied: bool,
    pub takes: bool,
    pub stands: bool,
    pub counts: bool,
}

impl GrantLog {
    /// The holder's grant for keys now: the role the newest applied write gives, else `start`.
    pub fn now(&self) -> Option<Role> {
        self.writes.iter().rev().find(|w| w.applied).map_or(self.start, |w| w.role)
    }

    /// The most the grant gave its holder: `start`, and each write that applies or counts.
    pub fn most(&self) -> Option<Role> {
        self.writes.iter().filter(|w| w.applied || w.counts).map(|w| w.role).fold(self.start, Option::max)
    }

    /// The names a rotation writes of this grant (spec/crypto.md §4, Names): each applied write
    /// lowering the holder (giving less than the grant gave just before it), and each write that
    /// applies nothing, counts and gives a role, void.
    pub fn names(&self, holder: Tid) -> impl Iterator<Item = Name> + '_ {
        let mut had = self.start;
        self.writes.iter().filter_map(move |w| {
            if w.applied {
                let lowered = w.role < had;
                had = w.role;
                lowered.then_some(Name::applied(w.key, holder))
            } else {
                (w.counts && w.role.is_some()).then_some(Name::void(w.key, holder))
            }
        })
    }

    /// The tail for role `r` (spec/crypto.md §4, Covers): the writes after the newest applied
    /// one giving `r` or more (all of them when none does), and whether one does or `start` gives
    /// `r` (so a tail write must take the holder below `r`).
    fn tail(&self, r: Role) -> (&[GrantWrite], bool) {
        match self.writes.iter().rposition(|w| w.applied && w.role >= Some(r)) {
            Some(i) => (self.writes.get(i + 1..).unwrap_or_default(), true),
            None => (&self.writes, self.start >= Some(r)),
        }
    }
}

impl Departure {
    /// Holder `holder` of A removed or lowered below `from`, up to admin; no grant shows it.
    pub fn holder(holder: Tid, from: Role) -> Departure {
        Departure { holder, from, upto: Role::Admin, grant: None }
    }

    /// The same departure, shown by `grant`.
    pub fn grant(self, grant: GrantLog) -> Departure {
        Departure { grant: Some(grant), ..self }
    }

    /// The same departure concerning roles up to `upto` only.
    pub fn upto(self, upto: Role) -> Departure {
        Departure { upto, ..self }
    }

    /// Whether it concerns role `r`.
    pub fn concerns(&self, r: Role) -> bool {
        self.from <= r && r <= self.upto
    }

    /// The departure a grant change makes: `old` and `new` are the holder's roles before and
    /// after (none = no grant).
    pub fn of_change(holder: Tid, old: Option<Role>, new: Option<Role>) -> Option<Departure> {
        let from = match new {
            None => Role::Sync,
            Some(Role::Sync) => Role::Read,
            Some(Role::Read) => Role::Write,
            Some(Role::Write) => Role::Admin,
            Some(Role::Admin) => return None,
        };
        old.filter(|o| *o >= from).map(|o| Departure::holder(holder, from).upto(o))
    }

    /// The newest write an epoch of `r` covering it names (spec/crypto.md §4, Covers): the latest
    /// of the earliest tail write that may take the holder below `r` and every tail write giving
    /// `r` or more that counts; `None` when no grant shows it or none is needed. An epoch whose
    /// rotator held nothing ordered after it covers nothing.
    pub fn newest_needed(&self, r: Role) -> Option<Key> {
        self.needed(r).into_iter().max()
    }

    /// Every write an epoch of `r` covering it names (spec/crypto.md §4, Covers): the earliest
    /// tail write that may take the holder below `r`, when one is needed, and every tail write
    /// giving `r` or more that counts; empty when no grant shows it.
    pub fn needed(&self, r: Role) -> Vec<Key> {
        let Some(grant) = &self.grant else { return Vec::new() };
        let (tail, held) = grant.tail(r);
        let below = tail.iter().find(|w| w.role < Some(r) && w.takes).filter(|_| held).map(|w| w.key);
        tail.iter().filter(|w| w.role >= Some(r) && w.counts).map(|w| w.key).chain(below).collect()
    }
}

/// Whether names `n` of an epoch pin `d`'s holder below `r` (spec/crypto.md §4, Covers): over
/// the tail of its grant for `r`, every write giving `r` or more that counts is named void, and,
/// unless the grant held the holder below `r` before the tail, a tail write taking it below `r`
/// (`GrantWrite::takes`) is named applied, or is the rotation commit's own (its departs mark, by
/// the commit's `ts`, author and `blind`), that author holding `r` under `held`.
///
/// Invariant: a node where the names are met, the rotator included, holds the holder at `r` or
/// more on nothing this node holds: it holds the write taking the holder below `r`, which
/// applies there over whatever the tail leaves before it (or is invalid there for something
/// this node has not received), and judges void every later write this node holds that would
/// raise it back (a void name is met only where its write applies nothing). A write that does
/// not count (its author held less than write at its point) is not pinned, so a reader's writes
/// force no rotation, and a party lowered to reader whose void re-grant boxed the holder keeps
/// that epoch until something else rotates the role (issues/keys-strict-model-leaks.md, A lowered
/// admin's void re-grant).
pub fn pins(n: &Names, r: Role, d: &Departure, held: &dyn Held) -> bool {
    let Some(grant) = &d.grant else { return false };
    let (tail, held_r) = grant.tail(r);
    let named = |w: &GrantWrite| n.list.contains(&Name::applied(w.key, d.holder)) || (n.departs.is_some_and(|o| held.marks(&o, &w.key)) && held.holds(&w.key.node, r));
    let below = !held_r || tail.iter().any(|w| w.role < Some(r) && w.takes && named(w));
    below && tail.iter().filter(|w| w.role >= Some(r) && w.counts).all(|w| n.list.contains(&Name::void(w.key, d.holder)))
}

/// The covers rule (spec/crypto.md §4): epoch `e` of role `r` of `thing` covers `d` when `d`
/// does not concern `r`, or a history entry of `e` (of its salt rotation's own epoch, for a
/// derived one: `RoleEpochs::covering_epoch`) bound to a held valid keyset of `e` by an
/// author holding `r`, its names met (`EpochInfo::covering_names`), pins `d`'s holder below `r`
/// (`pins`). Boxes decide nothing: an epoch is relied on only for what its rotator held.
///
/// Invariant: what covers a departure is unforgeable by the departed party. A history entry
/// counts only as the keyset body (a rotation commit's, or a compaction snapshot's) that
/// publishes its names' digest, and only while that body's author, and for the entry's own
/// departure its rotation commit's signer, holds the role: a leaver holding the secret can write
/// entries, backdate a rotation naming its own self-removal, or rotate in the self-removal
/// itself, and each is its own (so it must hold the role, which it does not), or nobody's (an
/// entry no keyset commits to). A rotator that is no leaver naming a departure it holds while
/// boxing the departed party covers it all the same: such a rotator could hand it the secret
/// anyway, so an epoch keeps a departed party out only as far as its rotator does.
pub fn covers(epochs: &ActorEpochs, r: Role, e: &Epoch, d: &Departure, held: &dyn Held) -> bool {
    let at = epochs.role(r).covering_epoch(e);
    !d.concerns(r) || epochs.role(r).get(&at).is_some_and(|i| i.covering_names(r, &at, held).any(|n| pins(n, r, d, held)))
}

/// The known departures epoch `e` of role `r` does not cover.
pub fn uncovered<'a>(epochs: &ActorEpochs, r: Role, e: &Epoch, departures: &'a [Departure], held: &dyn Held) -> Vec<&'a Departure> {
    departures.iter().filter(|d| !covers(epochs, r, e, d, held)).collect()
}

/// A current holder as a re-sealer sees it: its role on the thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Holder {
    pub holder: Tid,
    pub role: Role,
}

/// Re-seal trigger (spec/permissions.md §3): holders lacking a box at a current epoch of a role
/// they hold, with the roles to re-seal (`box_holder`). The caller decides after a sync pass of
/// the thing's units that fetched everything, and only for roles it may rotate.
pub fn reseal_needed(thing: &Tid, secrets: &Secrets, epochs: &ActorEpochs, holders: &[Holder]) -> Vec<(Tid, BTreeSet<Role>)> {
    let mut out = Vec::new();
    for m in holders {
        let roles: BTreeSet<Role> = ROLES.into_iter().filter(|r| *r <= m.role).filter(|r| !reseal_missing(thing, secrets, epochs, &m.holder, *r).is_empty()).collect();
        if !roles.is_empty() {
            out.push((m.holder, roles));
        }
    }
    out
}

/// The current epochs of `r` of `thing` at which the re-seal trigger finds `holder` without a box
/// (`reseal_needed`): an ignored box is none (`has_box`), and a derived epoch none (a re-seal
/// boxes nobody there, spec/crypto.md §4 Derived epochs).
pub fn reseal_missing(thing: &Tid, secrets: &Secrets, epochs: &ActorEpochs, holder: &Tid, r: Role) -> Vec<Epoch> {
    epochs.role(r).current().into_iter().filter(|e| boxed_to(epochs, r, e) && !has_box(thing, secrets, &box_key(*holder, r, e))).collect()
}

/// Whether a holder is boxed epoch `e` of `r` by a grant, re-seal or rotation: a derived epoch
/// (only a derived role has one, spec/crypto.md §4 Derived and boxed roles) is boxed to nobody,
/// every holder deriving it; the grant freezing it boxes it apart (`produce::freeze`).
pub fn boxed_to(epochs: &ActorEpochs, r: Role, e: &Epoch) -> bool {
    !epochs.role(r).get(e).is_some_and(crate::EpochInfo::is_derived)
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec/crypto.md §4: a departure is a removal or a lowering below r; it concerns the roles it left.
    #[test]
    fn departures() {
        let m = Tid::from_bytes([1; 15]);
        assert_eq!(Departure::of_change(m, Some(Role::Admin), Some(Role::Read)), Some(Departure::holder(m, Role::Write)));
        assert_eq!(Departure::of_change(m, Some(Role::Read), None), Some(Departure::holder(m, Role::Sync).upto(Role::Read)), "a reader leaves sync too");
        assert_eq!(Departure::of_change(m, Some(Role::Read), Some(Role::Sync)), Some(Departure::holder(m, Role::Read).upto(Role::Read)));
        assert_eq!(Departure::of_change(m, Some(Role::Sync), None), Some(Departure::holder(m, Role::Sync).upto(Role::Sync)));
        assert_eq!(Departure::of_change(m, Some(Role::Read), Some(Role::Write)), None);
        assert_eq!(Departure::of_change(m, None, None), None);
        let concerns = |d: Departure| ROLES.into_iter().filter(|r| d.concerns(*r)).collect::<Vec<_>>();
        assert_eq!(concerns(Departure::holder(m, Role::Write)), [Role::Write, Role::Admin]);
        assert_eq!(concerns(Departure::holder(m, Role::Read).upto(Role::Write)), [Role::Read, Role::Write]);
    }

    // spec/crypto.md §4 (Covers): a departs mark names its rotation commit's own write taking the
    // holder below r only while that commit's signer holds r, so a leaver rotating in its own
    // self-removal pins nothing by its mark. (In the engine the rotator rule, `departures`, also
    // leaves the leaver's epoch uncovered while current; this is the covers rule alone.)
    #[test]
    fn a_departs_mark_pins_only_while_its_signer_holds_the_role() {
        struct Signer(bool);
        impl Held for Signer {
            fn met(&self, _: &Name) -> bool {
                true
            }
            fn holds(&self, _: &Tid, _: Role) -> bool {
                self.0
            }
            fn departed(&self, _: &crate::names::Own) -> bool {
                true
            }
            fn marks(&self, o: &crate::names::Own, k: &Key) -> bool {
                o.ts == k.ts && o.author == k.node
            }
            fn publishes(&self, _: Role, _: &Epoch, _: &crate::names::NamesDigest) -> bool {
                true
            }
        }
        let w = Tid::from_bytes([1; 15]);
        let key = Key { ts: 5, node: w, commit: osis_base::CommitId([7; 32]) };
        let removal = GrantWrite { key, role: None, applied: true, takes: true, stands: true, counts: false };
        let d = Departure::holder(w, Role::Sync).upto(Role::Write).grant(GrantLog { start: Some(Role::Write), writes: vec![removal] });
        let n = Names { departs: Some(crate::names::Own { ts: 5, author: w, blind: [0; 16] }), ..Names::default() };
        assert!(pins(&n, Role::Read, &d, &Signer(true)), "its signer holding read: pinned");
        assert!(!pins(&n, Role::Read, &d, &Signer(false)), "its signer gone: nothing");
    }
}
