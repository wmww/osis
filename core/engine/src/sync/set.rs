//! The sync set and what a reader of S acts with (spec/sync-store.md §3, spec/sync-opens.md §4):
//! the node closure filtered by the secrets held, the recorded path and the keys held per step;
//! and this node's caps.

use crate::sync::Unit;
use super::{Caps, Holding, UnitHead, ReadCredentials, SyncSet, ThingCaps, ThingSync};
use crate::engine::Engine;
use crate::error::Result;
use osis_base::{CommitId, Role, Tid};
use osis_crypto::{Epoch, Secret32, SigningSecret};
use osis_schema::core_types as ct;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What decides an epoch's superseding entries (`Engine::superseding`): the rotations superseding it and
/// the certificate epochs whose blobs are its superseding entries.
#[derive(Default)]
struct Superseding {
    rotations: BTreeSet<CommitId>,
    certs: BTreeSet<Epoch>,
}

/// What superseding reads of a thing's read and sync epochs in one reading: per epoch, whether it
/// is established, its rotation commits and the epochs it supersedes.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Lineage {
    read: BTreeMap<Epoch, EpochLine>,
    sync: BTreeMap<Epoch, EpochLine>,
}

#[derive(Clone, Debug, PartialEq)]
struct EpochLine {
    established: bool,
    rotations: BTreeSet<CommitId>,
    superseded: BTreeSet<Epoch>,
}

impl Lineage {
    pub(crate) fn of(ep: &osis_keys::ThingEpochs) -> Lineage {
        let lines = |r: Role| ep.role(r).epochs().map(|(e, i)| (*e, EpochLine { established: i.established.is_some(), rotations: i.rotations.keys().copied().collect(), superseded: i.superseded_epochs() })).collect();
        Lineage { read: lines(Role::Read), sync: lines(Role::Sync) }
    }

    fn role(&self, r: Role) -> &BTreeMap<Epoch, EpochLine> {
        if r == Role::Read { &self.read } else { &self.sync }
    }

    /// Adds to `out` what decides the superseding entries of epoch `e` of `role` in this reading.
    fn superseding(&self, role: Role, e: &Epoch, out: &mut Superseding) {
        let rotations: BTreeSet<CommitId> = self.role(role).values().filter(|i| i.established && i.superseded.contains(e)).flat_map(|i| i.rotations.iter().copied()).collect();
        if rotations.is_empty() {
            return;
        }
        let mut certs: BTreeSet<Epoch> = self.sync.values().filter(|i| i.rotations.iter().any(|c| rotations.contains(c))).flat_map(|i| i.superseded.iter().copied()).collect();
        let mut stack: Vec<Epoch> = certs.iter().copied().collect();
        while let Some(x) = stack.pop() {
            for y in self.sync.get(&x).map(|i| i.superseded.clone()).unwrap_or_default() {
                if certs.insert(y) {
                    stack.push(y);
                }
            }
        }
        out.rotations.extend(rotations);
        out.certs.extend(certs);
    }
}

impl Engine {
    /// The things the sync set is judged over: the node closure (spec/sync-set.md §2) walked
    /// through no thing sourced at another node (§4, `Closure::synced`), with the links being
    /// redeemed. A memo of
    /// the whole, for a listing: per thing `in_sync_things`, entering `things_entered`.
    pub fn sync_things(&mut self) -> Result<Arc<BTreeSet<Tid>>> {
        osis_base::memo::Memo::get_in(self, |e| &e.core.sync_things, &(), |e| {
            let mut out: BTreeSet<Tid> = e.core.ix.closure.synced_things().copied().collect();
            osis_base::costs::count("sync: things walked", out.len() as u64);
            let fl = &e.core.followed_links;
            out.extend(fl.all().keys().chain(fl.targets().keys()).filter(|k| crate::per_unit::heads::followable(&e.core, k)).copied());
            out.extend(e.core.found.by.keys().copied());
            Ok(Arc::new(out))
        })
    }

    /// `sync_things`'s answer for `t` alone: reads only `t`'s rows.
    pub fn in_sync_things(&mut self, t: &Tid) -> Result<bool> {
        let cl = &self.core.ix.closure;
        Ok(crate::per_unit::heads::followable(&self.core, t) || cl.synced(t))
    }

    /// The things that may have entered `sync_things` since `f`'s last read (its first: every
    /// one): each that entered the sync set's walk since, and each link followed since (a link
    /// stays followable from its follow until K is made as no link's, so one followed before
    /// that left enters again only by being followed again). Leaving needs no feed:
    /// `in_sync_things` moves.
    pub(crate) fn things_entered(&mut self, f: &mut super::ThingsFeed) -> Result<Vec<Tid>> {
        let Some(at) = f.0.as_mut() else {
            let ix = &self.core.ix;
            f.0 = Some(super::Entered { held: ix.closure.synced_feed(), links: self.core.followed_links.followed_feed(), found: self.core.found.by.feed() });
            return Ok(self.sync_things()?.iter().copied().collect());
        };
        let mut out = at.held.added();
        for l in &mut at.links {
            out.extend(l.added());
        }
        out.extend(at.found.added());
        osis_base::costs::count("sync: things entered", out.len() as u64);
        Ok(out)
    }

    /// Sets the sync units the handle reads and writes at another node (spec/sync-set.md §4):
    /// `elsewhere`, of which those also in `moving_back` (moving back, catching up) sync here; the
    /// others `sync_things` walks no path through, the node root aside: it is never away. A
    /// client of this node reads nothing of any of them (`readable_by`). Between transactions.
    pub fn set_sourced(&mut self, elsewhere: BTreeSet<Tid>, moving_back: &BTreeSet<Tid>) -> Result<()> {
        let away: BTreeSet<Tid> = elsewhere.difference(moving_back).filter(|g| Some(**g) != self.core.node_root).copied().collect();
        self.core.ix.closure.set_away(self.core.node_root, away)?;
        self.core.sourced_elsewhere = elsewhere;
        Ok(())
    }

    /// The things that may have come to be wanted since each feed's last read (spec/sync-set.md
    /// §2: a strong's target or a roster holder whose record is not held; spec/links.md §5 Redeeming a locator: a locator's
    /// target); `wants` tells which still are.
    pub fn wanted_feed(&self) -> [osis_base::memo::Feed<Tid>; 2] {
        [self.core.ix.closure.unknown_feed(), self.core.followed_links.locator_feed()]
    }

    /// Every thing a held vertex's strong or roster awaits the record of, and every locator's
    /// target (`wants` tells which still are).
    pub fn wanted_all(&self) -> Vec<Tid> {
        let mut out = self.core.ix.closure.unknown_keys();
        out.extend(self.core.followed_links.locator_targets().copied());
        out
    }

    /// Whether this node wants `t` (spec/sync-opens.md §4 Wanted): a strong in the node closure
    /// reaches it or a held or followed thing's roster names it at sync or above, and its record
    /// is not held; or it is a locator's target being redeemed, wanted until the locator reaches
    /// it and the node closure holds it (spec/sync-set.md §4). Reads `t`'s rows.
    pub fn wants(&mut self, t: &Tid) -> bool {
        (self.core.ix.closure.awaits_record(t) && self.core.created(t).is_none()) || self.core.followed_links.is_locator_target(t)
    }

    /// Sets wanted thing `t` found by a peer naming `chain` (spec/sync-opens.md §4 Wanted; none:
    /// found no more): `t` is synced in the stub class and the chain's things followed as stubs
    /// until its record arrives and the walk holds it by its role. Between transactions.
    pub fn set_found(&mut self, t: Tid, chain: Option<Vec<Tid>>) {
        // a chain left is kept no more for a locator (`retention::needed::Root::Located`)
        for x in self.core.found.chains().get(&t).cloned().unwrap_or_default() {
            self.core.note_lost(x);
        }
        self.core.found.set(t, chain);
    }

    /// `t`'s record chain up to its first sharing point, its mint admin first (none where `t` is
    /// one, or its record is not held): what a Found names (spec/wire.md §11.2).
    pub fn chain_to_point(&mut self, t: &Tid) -> Vec<Tid> {
        let mut out = Vec::new();
        if self.core.sharing_point(t) {
            return out;
        }
        let mut at = self.core.mint_admin(t);
        while let Some(m) = at {
            if out.contains(&m) || m == *t {
                break;
            }
            out.push(m);
            if self.core.sharing_point(&m) {
                break;
            }
            at = self.core.mint_admin(&m);
        }
        out
    }

    /// Sets whether this node holds `t`'s kept unit while it reads `t` (spec/sync-set.md §2 Kept
    /// units at readers: while some peer record holds it shared with a store source). Between
    /// transactions.
    pub fn set_kept_at_readers(&mut self, t: Tid, on: bool) {
        if on {
            self.core.kept_at_readers.insert(t);
            self.core.kept_scopes.fx.want(t);
        } else if self.core.kept_at_readers.remove(&t) {
            let was = self.core.kept_scopes.fx.current(&t);
            self.core.kept_scopes.fx.unwant(&t);
            for x in was.iter().flat_map(|w| w.iter()) {
                self.core.kept_scopes.set(*x, t, false);
            }
        }
    }

    /// Brings `KeptScopes::over` up to date: each kept unit at readers whose scope moved
    /// (`sync_unit`) adds and drops the things it gained and lost, so a scope growing by `k`
    /// things costs the bodies of those `k` things' commits, not every commit held.
    pub(crate) fn follow_kept_scopes(&mut self) -> Result<()> {
        for k in self.core.kept_scopes.fx.due() {
            let mut fx = std::mem::replace(&mut self.core.kept_scopes.fx, osis_base::memo::Effects::new("sync: kept scopes"));
            let r = fx.try_settle(&k, || self.sync_unit(&k));
            self.core.kept_scopes.fx = fx;
            let Some((was, now)) = r? else { continue };
            let was = was.unwrap_or_default();
            for x in was.difference(&now) {
                self.core.kept_scopes.set(*x, k, false);
            }
            for x in now.difference(&was) {
                self.core.kept_scopes.set(*x, k, true);
            }
        }
        Ok(())
    }

    /// The kept units at readers whose scope holds `g` (spec/sync-set.md §2 Units: a commit on `g`
    /// goes under each): a read of `g`'s row alone.
    pub(crate) fn kept_over(&mut self, g: &Tid) -> Vec<Unit> {
        self.core.kept_scopes.over.get(g).into_iter().flatten().map(|k| Unit::kept(*k)).collect()
    }

    /// The things `set_kept_at_readers` set.
    pub fn kept_at_readers(&self) -> Vec<Tid> {
        self.core.kept_at_readers.iter().copied().collect()
    }

    /// Whether sync unit `g` syncs here (spec/sync-set.md §4): the sync set's walk reaches it and
    /// it is synced under a unit of its own. Reads only `g`'s rows.
    pub fn syncs_here(&mut self, g: &Tid) -> Result<bool> {
        Ok(self.in_sync_things(g)? && matches!(self.thing_sync(g)?, ThingSync::Read(ids) | ThingSync::Unread(ids) if !ids.is_empty()))
    }

    /// spec/sync-set.md §4 (Moving back): history is complete here for sync unit `g` and each
    /// thing of it the sync set holds (spec/sync-status.md §3): each unit of the sync set
    /// carrying one of them, read here, has a complete pass noted. True when none does. A memo
    /// per sync unit.
    pub fn caught_up(&mut self, g: &Tid) -> Result<bool> {
        osis_base::memo::Memo::get_in(self, |e| &e.core.caught_up, g, |e| e.caught_up_fresh(g))
    }

    fn caught_up_fresh(&mut self, g: &Tid) -> Result<bool> {
        let mut ids = self.carrying_now(g, true)?;
        for x in self.sync_unit(g)?.iter() {
            if self.in_sync_things(x)? {
                ids.extend(self.carrying_now(x, true)?);
            }
        }
        for s in ids {
            // history is the content's: a unit held as a stub carries none of it here
            if self.sync_holder(&s)? == Some(Holding::Read) && !self.core.ix.passes.contains_key(&s) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// How this node syncs thing `t` of `sync_things` (spec/sync-set.md §2 Sync set): its thing
    /// unit while it is held read or followed as a stub, or followed by a link, with its kept
    /// unit while read and sync's records found it (Kept units at readers); its kept unit while
    /// it is kept unread, with its thing unit as a stub (Stubs). A thing that left the node closure and is not released is synced as it
    /// was when it left: its units wait to stop by the release's timing and are judged and logged
    /// into until then (spec/sync-set.md §3 Release, Stopping), so an own write on it made as it
    /// left is served first. Reads `t`'s place in the node closure.
    pub(crate) fn thing_sync_now(&mut self, t: &Tid) -> Result<ThingSync> {
        use crate::sync::units::Class;
        let cl = &self.core.ix.closure;
        Ok(match cl.left_at(t).or_else(|| cl.class(t)) {
            Some(Class::Read) if self.core.kept_at_readers.contains(t) => ThingSync::Read(vec![Unit::thing(*t), Unit::kept(*t)]),
            Some(Class::Read | Class::Stub) => ThingSync::Read(vec![Unit::thing(*t)]),
            Some(Class::Kept) => ThingSync::Unread(vec![Unit::kept(*t), Unit::thing(*t)]),
            None if crate::per_unit::heads::followable(&self.core, t) => ThingSync::Read(vec![Unit::thing(*t)]),
            None => ThingSync::Unsyncable,
        })
    }

    /// The units thing `t` of `sync_things` is synced under, each with how it is held
    /// (spec/sync.md §3): its thing unit read, or as a stub where it is held as a stub or kept
    /// unread (its role entries alone); its kept unit kept unread.
    pub(crate) fn thing_holdings(&mut self, t: &Tid) -> Result<Vec<(Unit, Holding)>> {
        // a thing followed outside the node closure (a link's K, a locator's target) is held
        // read only once a read secret of it is held, else as a stub; one followed for a wanted
        // thing a peer found, as a stub until its record arrives (spec/sync-set.md §2)
        let found = self.core.found.by.contains_key(t) && self.core.created(t).is_none();
        let outside = self.core.ix.closure.class(t).is_none() && (found || !self.core.epochs(t).is_some_and(|e| e.role(Role::Read).holds_any()));
        let read = if self.core.ix.closure.stub_only(t) || outside { Holding::Stub } else { Holding::Read };
        Ok(match self.thing_sync(t)? {
            ThingSync::Read(ids) => ids.into_iter().map(|s| (s, read)).collect(),
            ThingSync::Unread(ids) => ids.into_iter().map(|s| (s, if s.is_kept() { Holding::Unread } else { Holding::Stub })).collect(),
            ThingSync::Unsyncable => Vec::new(),
        })
    }

    /// The sync set, whole (`sync_things` and `thing_holdings` of each).
    pub(crate) fn sync_set_now(&mut self) -> Result<Arc<SyncSet>> {
        let mut set = SyncSet::default();
        let things = self.sync_things()?;
        osis_base::costs::count("sync: set folded", things.len() as u64);
        for t in things.iter() {
            if self.thing_sync(t)? == ThingSync::Unsyncable {
                set.unsyncable.insert(*t);
            }
            set.ids.extend(self.thing_holdings(t)?);
        }
        Ok(Arc::new(set))
    }

    /// What a reader of `s` opens and acts with: per thing whose read secrets open `s`
    /// (`opening_thing`, each one judged), its head, the keys held there and the sync secrets
    /// held. `None` when `s` is no unit this node reads.
    pub(crate) fn read_credentials_now(&mut self, s: &Unit) -> Result<Option<Arc<ReadCredentials>>> {
        let opening = self.opening_thing(s)?;
        let thing = opening.or(self.unit_thing(s)?);
        if thing.is_none() {
            return Ok(None);
        }
        let mut c = ReadCredentials::default();
        if let Some(t) = opening
            && let Some(o) = self.unit_head(&t)?
        {
            self.credentials_of(&mut c, &t, &o)?;
        }
        // claim keys at the step keys of its head and the heard one, of each sync epoch no held
        // secret opens by proof
        let held: BTreeSet<[u8; 32]> = c.held.iter().map(|h| h.sync_pk).collect();
        let mut at: Vec<(Option<[u8; 32]>, [u8; 32])> = Vec::new();
        for h in c.head.iter() {
            for e in h.sync.iter().filter(|e| !e.sync.is_some_and(|k| held.contains(&k.to_bytes()))) {
                at.extend(e.step_keys.iter().map(|k| (e.sync.map(|x| x.to_bytes()), *k)));
            }
        }
        at.sort();
        at.dedup();
        // the heard heads' last: held for a connection's life, never across a restart
        let mut heard: Vec<(Option<[u8; 32]>, [u8; 32])> = Vec::new();
        for (k, ss) in self.core.heard.get(&s.tid).iter().flat_map(|hs| hs.iter()).flat_map(|h| h.sync.iter()) {
            if !held.contains(&k.to_bytes()) {
                heard.extend(ss.iter().map(|x| (Some(k.to_bytes()), *x)).filter(|x| at.binary_search(x).is_err()));
            }
        }
        heard.sort();
        heard.dedup();
        if !at.is_empty() || !heard.is_empty() {
            let claimants = self.claimants(thing);
            let asked: Vec<(Option<[u8; 32]>, [u8; 32])> = at.iter().chain(heard.iter()).copied().collect();
            let steps: Vec<[u8; 32]> = asked.iter().map(|x| x.1).collect();
            for (i, ((sync, _), keys)) in asked.iter().zip(claimants.claim_keys(&mut self.core.claim_keys, s, &steps)).enumerate() {
                if i == at.len() {
                    c.heard_from = c.claim_keys.len();
                }
                c.claim_keys.extend(keys.into_iter().map(|(_, x)| (*sync, x)));
            }
        }
        if heard.is_empty() {
            c.heard_from = c.claim_keys.len();
        }
        // holding no secret of S's thing and no head claim keys, only claims at a head it is yet
        // to hear may open S: where it is to read it (reached as a stub, or its record not held)
        let to_read = thing.is_some_and(|t| self.core.created(&t).is_none() || self.core.ix.closure.reached_stub(&t));
        if to_read && at.is_empty() && c.held.is_empty() && c.read.is_empty() {
            c.claimants = Some(self.claimants(thing).digest());
        }
        Ok(Some(Arc::new(c)))
    }

    /// The claim keys a node keeping `s` unread tests at `head`, where none of its sync secrets
    /// derives a head sync key (spec/sync-opens.md §4 Admissible, tests): of each holder it
    /// reaches S's thing through (`claimants`), the public's among them, at each head step key.
    pub fn unread_claim_keys(&mut self, s: &Unit, head: &osis_blob::Head) -> Result<Vec<SigningSecret>> {
        let thing = self.unit_thing(s)?;
        let claimants = self.claimants(thing);
        let steps: Vec<[u8; 32]> = head.step_keys().copied().collect();
        Ok(claimants.claim_keys(&mut self.core.claim_keys, s, &steps).into_iter().flatten().map(|(_, x)| x).collect())
    }

    /// The holders whose claims this node tries on `s`'s thing `thing` (spec/sync-opens.md §4
    /// Admissible, tests): every thing whose read or sync keysets it holds (its own things, those
    /// boxed to it, its link keys), whichever roster names them: a holder
    /// chain to a thing is learned only from the thing's roster at its head, which a node trying
    /// claims does not hold. And the public where it redeems a locator or the public holds a role
    /// there (at any step), or where it holds `s` without reading it (at its head). Brute force:
    /// claims are tried only while no held secret opens the head (`read_credentials_now`), and a
    /// node holds the keysets of the few things it holds roles through.
    pub(crate) fn claimants(&mut self, thing: Option<Tid>) -> super::Claimants {
        let me = self.core.tid();
        let mut keys: Vec<osis_crypto::RoleSecret> = Vec::new();
        let mut public = false;
        let mut public_at_head = false;
        let mut by: BTreeSet<Tid> = BTreeSet::new();
        for t in thing.iter() {
            public_at_head |= self.kept_unread(t) || self.core.ix.closure.stub_only(t) || self.core.found.by.contains_key(t);
            public |= self.core.key_holders(t).iter().any(|(m, _)| m.is_public());
            match self.core.followed_links.link_of(t) {
                Some(None) => public = true,
                Some(Some(l)) => {
                    keys.extend(l.link_read().cloned());
                    by.extend(l.link_read().map(|_| *t));
                }
                None => {}
            }
        }
        // only a holder is boxed, so claimed (spec/sync-store.md §3 Claims), and only an actor
        // holds (spec/keys.md §1 Actors): a thing whose epochs derive from its mint admin's
        // is none, however many the node is mint admin of
        let mut holders: BTreeSet<Tid> = BTreeSet::from([me]);
        holders.extend(self.core.ix.secrets.keys_held().copied());
        holders.extend(self.core.ix.actors.iter().filter(|(_, a)| **a).map(|(t, _)| *t));
        holders.extend(self.core.link_keys.keys().copied());
        // a claim is sealed to the keyset its box of its role is to: a read claim to a read
        // keyset, a sync claim to a sync keyset (spec/sync-store.md §3 Claims)
        for m in holders {
            if m.is_public() || self.core.destroyed(&m) || self.core.unmade(&m) {
                continue;
            }
            let Some(e) = self.core.epochs(&m) else { continue };
            for (_, x) in e.role(Role::Read).held_newest_first().into_iter().chain(e.role(Role::Sync).held_newest_first()) {
                if !keys.iter().any(|y| y.kem().public() == x.kem().public()) {
                    keys.push(x.clone());
                    by.insert(m);
                }
            }
        }
        super::Claimants { keys, by, public, public_at_head }
    }

    /// The write key this node stamps entries of `s` with: its head's, held established
    /// (`read_credentials`' keys).
    pub fn stamp_key(&mut self, s: &Unit) -> Result<Option<SigningSecret>> {
        Ok(self.read_credentials(s)?.and_then(|c| c.keys.write.clone()))
    }

    /// Adds what thing `t` of `s` (owning it as `o`) opens and acts with to `c`.
    fn credentials_of(&mut self, c: &mut ReadCredentials, t: &Tid, o: &UnitHead) -> Result<()> {
        c.head = Some(o.head.clone());
        c.keys = self.head_keys(t, &o.head)?;
        if let Some(e) = self.core.epochs(t) {
            // each held sync secret's key and proof derived once (a curve multiplication)
            for (epoch, x) in e.role(Role::Sync).held_newest_first() {
                let seed = osis_crypto::role_key_seed(osis_crypto::RoleKey::Sync, x);
                let sync = SigningSecret::from_seed(&seed);
                c.held.push(super::HeldSync { epoch, sync_pk: sync.verifying_key().to_bytes(), proof: osis_crypto::kdf::sync_proof(&seed), deposit: osis_crypto::role_key(osis_crypto::RoleKey::Deposit, x), sync });
            }
            let read = e.role(Role::Read);
            let current = read.current();
            for (epoch, x) in read.held_newest_first() {
                c.read.push(super::HeldRead { epoch, proof: osis_crypto::kdf::read_proof(x.secret()), current: current.contains(&epoch) });
            }
        }
        Ok(())
    }

    /// A digest of where what gives on the things of `s`'s scope last moved (`Core::roles_moved`):
    /// one moving owes the marks of `s`'s entries refused past their bringer's budget
    /// (spec/sync-store.md §5 Peer budget), since whether a role commit gives moves only with
    /// that. A read of each stamp: a settle reading it is due when one moves.
    pub fn role_moves(&mut self, s: &Unit) -> Result<u64> {
        let scope = self.scope(s)?;
        let mut bytes = Vec::with_capacity(scope.len() * 8);
        for t in scope.iter() {
            self.core.role_moves.read(t);
            bytes.extend_from_slice(&self.core.role_moves.stamp(t).to_be_bytes());
        }
        Ok(u64::from_be_bytes(osis_base::hash::hash(&bytes)[..8].try_into().unwrap_or_default()))
    }

    /// The read secrets of each thing opening `s` at its current epochs (history-less floors),
    /// else its newest held: what orders the wraps of `s`'s entries (`osis_blob::wrap_order`).
    pub fn current_read_secrets(&mut self, s: &Unit) -> Result<Vec<Secret32>> {
        let mut out = Vec::new();
        if let Some(t) = self.opening_thing(s)?
            && let Some(e) = self.core.epochs(&t)
        {
            let read = e.role(Role::Read);
            let current: Vec<Secret32> = read.current().into_iter().filter_map(|ep| Some(read.secret(&ep)?.secret().clone())).collect();
            match current.is_empty() {
                true => out.extend(read.held_newest_first().into_iter().take(1).map(|(_, s)| s.secret().clone())),
                false => out.extend(current),
            }
        }
        Ok(out)
    }

    /// The held epoch of `s`'s thing a credential names (spec/sync-opens.md §6: an outdated open
    /// serves its epoch's superseding entries): the sync epoch whose sync key is `sync`, else the read
    /// epoch whose read proof is `read`, of the secrets held here, at a reader and a node keeping
    /// `s` unread alike. None where no held secret gives it.
    pub fn credential_epoch(&mut self, s: &Unit, sync: Option<&[u8; 32]>, read: Option<&[u8; 32]>) -> Result<Option<(Role, Epoch)>> {
        let Some(t) = self.unit_thing(s)? else { return Ok(None) };
        if let Some(k) = sync {
            // kept unread, its sync secrets are held apart (`Core::unread`)
            let unread = self.core.unread(&t);
            let held = self.core.epochs(&t).map(|ep| ep.role(Role::Sync).held_newest_first().into_iter().map(|(e, x)| (e, x.secret().clone())).collect::<Vec<_>>()).unwrap_or_default();
            for (e, x) in held.iter().map(|(e, x)| (e, x)).chain(unread.secrets.iter()) {
                if SigningSecret::from_seed(&osis_crypto::role_key_seed(osis_crypto::RoleKey::Sync, x)).verifying_key().to_bytes() == *k {
                    return Ok(Some((Role::Sync, *e)));
                }
            }
        }
        let Some(ep) = self.core.epochs(&t) else { return Ok(None) };
        if let Some(m) = read {
            for (e, x) in ep.role(Role::Read).held_newest_first() {
                if osis_crypto::kdf::read_proof(x.secret()) == *m {
                    return Ok(Some((Role::Read, e)));
                }
            }
        }
        Ok(None)
    }

    /// What decides the superseding entries of epoch `e` of `role` of `s`'s thing (spec/sync-opens.md
    /// §6), judged from what is held now: the held rotation commits whose established epoch of
    /// `role` supersedes `e`, and the sync epochs they supersede, directly or through earlier
    /// rotations (the certificate epochs whose blobs are superseding entries of `e`); kept unread
    /// under a fight, on any side of it (`Engine::store_sides`, spec/sync-store.md §3 By every
    /// side). None where no rotation supersedes `e`. O(the thing's epochs, per side).
    fn superseding(&mut self, s: &Unit, role: Role, e: &Epoch) -> Result<Option<(Tid, Superseding)>> {
        let Some(t) = self.unit_thing(s)? else { return Ok(None) };
        let mut out = Superseding::default();
        if let Some(ep) = self.core.epochs(&t) {
            Lineage::of(&ep).superseding(role, e, &mut out);
        }
        for l in self.store_sides()?.lineages(&t) {
            l.superseding(role, e, &mut out);
        }
        Ok((!out.rotations.is_empty()).then_some((t, out)))
    }

    /// Whether held blob `b` under `s` is an superseding entry of epoch `e` of `role` of `s`'s thing
    /// (spec/sync-opens.md §6), judged by what it is now and never by when it came (`superseding`): a
    /// blob of a held rotation commit superseding `e`, or a certificate blob (a body of a
    /// certificate commit, a record blob) whose certificate epoch is a sync epoch such a rotation
    /// supersedes. Each is wrapped under an epoch a holder of `e` holds (spec/crypto.md §4 Who
    /// wraps under what). O(the thing's epochs).
    pub fn supersedes_epoch(&mut self, s: &Unit, role: Role, e: &Epoch, b: &osis_base::BlobId) -> Result<bool> {
        let Some((t, x)) = self.superseding(s, role, e)? else { return Ok(false) };
        let commit = self.blob_commit(b);
        if commit.is_some_and(|c| x.rotations.contains(&c)) {
            return Ok(true);
        }
        if let Some(c) = commit
            && self.cert_epochs(&t)?.commits.get(&c).is_some_and(|r| x.certs.contains(r))
        {
            return Ok(true);
        }
        Ok(self.cert_blobs(s).get(b).is_some_and(|y| y.under.is_some_and(|u| x.certs.contains(&u))))
    }

    /// What decides the superseding entries of epoch `e` of `role` of `s`'s thing (`superseding`), as a
    /// digest: it moves when what an open outdated there is served may grow, never as entries are
    /// logged: the rotations, the certificate epochs, and the commits whose certificate epoch is
    /// one of them (a readable excerpt, `readable_excerpt`, is logged once its commit and the commit
    /// giving its epoch are held, after a close as well as before). O(the thing's epochs and
    /// its certified commits).
    pub fn superseding_mark(&mut self, s: &Unit, role: Role, e: &Epoch) -> Result<[u8; 32]> {
        let mut h = osis_base::hash::Hasher::new();
        if let Some((t, x)) = self.superseding(s, role, e)? {
            for c in &x.rotations {
                h.update(b"r").update(&c.0);
            }
            for y in &x.certs {
                h.update(b"c").update(&y.n().to_le_bytes()).update(y.nonce());
            }
            for (c, _) in self.cert_epochs(&t)?.commits.iter().filter(|(_, y)| x.certs.contains(y)) {
                h.update(b"e").update(&c.0);
            }
        }
        Ok(h.finalize())
    }

    /// What every superseding mark of `s`'s thing reads (`superseding_mark` at each epoch of read and
    /// sync), as a digest: an open's superseding mark moves only where this does. Every epoch, not
    /// only established ones: the sync epochs a rotation supersedes are read whether or not
    /// established; and each commit whose certificate epoch is a superseded sync epoch. O(the
    /// thing's epochs and its certified commits).
    pub fn superseding_marks(&mut self, s: &Unit) -> Result<[u8; 32]> {
        let mut h = osis_base::hash::Hasher::new();
        if let Some(t) = self.unit_thing(s)?
            && let Some(ep) = self.core.epochs(&t)
        {
            let superseded: BTreeSet<Epoch> = ep.role(Role::Sync).epochs().flat_map(|(_, i)| i.superseded_epochs()).collect();
            for (c, y) in self.cert_epochs(&t)?.commits.iter().filter(|(_, y)| superseded.contains(y)) {
                h.update(b"e").update(&c.0).update(&y.n().to_le_bytes()).update(y.nonce());
            }
            for role in [Role::Read, Role::Sync] {
                for (e, i) in ep.role(role).epochs() {
                    h.update(&[role as u8, u8::from(i.established.is_some())]).update(&e.n().to_le_bytes()).update(e.nonce());
                    for c in i.rotations.keys() {
                        h.update(b"r").update(&c.0);
                    }
                    for y in i.superseded_epochs() {
                        h.update(b"s").update(&y.n().to_le_bytes()).update(y.nonce());
                    }
                }
            }
        }
        // kept unread under a fight: every side's epochs (`superseding`)
        if let Some(t) = self.unit_thing(s)? {
            for l in self.store_sides()?.lineages(&t) {
                for role in [Role::Read, Role::Sync] {
                    for (e, i) in l.role(role) {
                        h.update(&[role as u8, u8::from(i.established)]).update(&e.n().to_le_bytes()).update(e.nonce());
                        for c in &i.rotations {
                            h.update(b"r").update(&c.0);
                        }
                        for y in &i.superseded {
                            h.update(b"s").update(&y.n().to_le_bytes()).update(y.nonce());
                        }
                    }
                }
            }
        }
        Ok(h.finalize())
    }

    /// `s`'s established head where `s`'s thing is read here or by the read secrets of it still
    /// held (`opening_thing`: a unit sync still syncs after it left the sync set). A rule reading
    /// the thing's keys at its head acts on it alone.
    pub(crate) fn read_head(&mut self, s: &Unit) -> Result<Option<UnitHead>> {
        let Some(t) = self.opening_thing(s)? else { return Ok(None) };
        Ok(self.unit_head(&t)?.filter(|o| o.established))
    }

    /// How this node holds `s`, where `s`'s thing (`unit_thing`) lists it (`thing_sync`): the
    /// sync set's entry for `s`.
    pub fn sync_holder(&mut self, s: &Unit) -> Result<Option<Holding>> {
        let Some(t) = self.unit_thing(s)? else { return Ok(None) };
        Ok(self.thing_holdings(&t)?.into_iter().find(|(x, _)| x == s).map(|(_, h)| h))
    }

    /// The held sync secrets of kept-unread `s`'s thing, by epoch: those its boxes give and
    /// those held from the node's own reading (a node lowered to sync keeps its sync secrets,
    /// `rotation::lost`) (spec/sync.md §3 Kept units, Held sync secrets).
    pub fn kept_sync_secrets(&mut self, s: &Unit) -> Vec<(osis_crypto::Epoch, osis_crypto::Secret32)> {
        let Ok(thing) = self.unit_thing(s) else { return Vec::new() };
        let mut out = Vec::new();
        if let Some(t) = thing {
            if let Some(e) = self.core.epochs(&t) {
                out.extend(e.role(osis_base::Role::Sync).held_newest_first().into_iter().map(|(ep, x)| (ep, x.secret().clone())));
            }
            // those held kept unread (`per_unit::unread`), judged by the caller against the steps
            // registered with this node
            out.extend(self.core.unread(&t).secrets.iter().rev().map(|(e, x)| (*e, x.clone())));
        }
        out.sort_by_key(|x| std::cmp::Reverse(x.0));
        out.dedup_by(|a, b| a.0 == b.0);
        out
    }

    /// `s`'s thing, where it has units here (`unit_head`).
    pub fn unit_thing(&mut self, s: &Unit) -> Result<Option<Tid>> {
        Ok(self.unit_head(&s.tid)?.map(|_| s.tid))
    }

    /// The thing holding this node's settings (spec/sync-set.md §1): the one its node root's
    /// `settings^.0` names, written only by this node, while its node thing holds a grant of
    /// write or admin on it (acts for it).
    pub fn settings_thing(&mut self) -> Result<Option<Tid>> {
        let Some(t) = self.settings_named()? else { return Ok(None) };
        Ok(self.core.grant_now(&t, &self.core.tid()).is_some_and(|e| e.role >= Role::Write).then_some(t))
    }

    /// The thing this node's root's `settings^.0` names, whatever this node holds of it: where a
    /// node paired to an account keeps its settings before it enters it (notes/accounts.md).
    pub fn settings_named(&mut self) -> Result<Option<Tid>> {
        let Some(root) = self.core.node_root else { return Ok(None) };
        Ok(self.get_typed(&root, &ct::SETTINGS)?.map(|w| w.0))
    }

    /// This node's caps: its node thing's entry in the `caps^.0` of the thing holding its
    /// settings (spec/data-model.md §9, spec/sync-set.md §1; absent: the defaults, an empty
    /// policy). That thing's admins write the entry; what it may set is storage limits alone.
    pub fn caps(&mut self) -> Result<Arc<Caps>> {
        let Some(s) = self.settings_thing()? else { return Ok(Arc::default()) };
        let me = osis_schema::Codec::to_value(&osis_base::Weak(self.core.tid()));
        let c = match self.get_at(&s, &ct::CAPS.name(), &[osis_crdt::PathSeg::Key(me)])? {
            Some(v) => <ct::Caps as osis_schema::Codec>::from_value(&v).unwrap_or_default(),
            None => ct::Caps::default(),
        };
        Ok(Arc::new(Caps { policy: c.policy, things: c.things.into_iter().map(|(t, x)| (t.0, ThingCaps { entries: x.entries, bytes: x.bytes })).collect() }))
    }
}
