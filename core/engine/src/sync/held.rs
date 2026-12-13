//! What waits for sync's word (spec/sync-status.md §1-§3): self-removals whose lost secrets drop
//! once sync is done waiting for the removal (spec/keys.md §15 Lost access), and complete passes:
//! the units some rule waits on a pass of (`passes_wanted`), and the last pass noted per sync
//! ID, which the re-seal and history-add triggers and history completeness read.
//!
//! Passes and role arrivals are ordered by one count, the pass place (`Core::place`): a role
//! commit applied from elsewhere takes the next place, and so does each pass begun
//! (`Engine::begin_pass`). A pass counts for what arrived at place `n` only when it began at a
//! place above `n` (spec/keys.md §14 Complete pass: a Pull sent before a commit arrived
//! ends no pass after it), whatever the clock reads.
//!
//! A rule that waits for a pass after its cause (the lost-access drop, a link's finalization) waits for one begun after the place this node first judged the cause at
//! (`Cause`), not after the newest role arrival: role commits arriving faster than a pass ends
//! never hold it off. The place is kept while the cause holds and forgotten once it does not.

use crate::sync::Unit;
use super::ThingSync;
use crate::engine::{Engine, Tx};
use crate::error::{Error, Result};
use osis_base::{CommitId, Tid};
use std::collections::BTreeMap;
use osis_store::Shred;
use std::collections::BTreeSet;
use std::sync::Arc;

/// `hw/` + commit ID: a self-removal sync waits on.
pub(crate) const WAITING: &[u8] = b"hw/";
/// `cp/` + unit: the place the last complete pass of it noted began at (u64 BE).
const PASSES: &[u8] = b"cp/";
/// `ra/` + thing: the place the newest role commit on it applied from elsewhere arrived at (u64
/// BE).
const ARRIVALS: &[u8] = b"ra/";

/// `jc/` + cause: the place this node first judged it at (u64 BE).
const CAUSES: &[u8] = b"jc/";

/// A cause a rule waits a complete pass after (spec/keys.md §15 Lost access, spec/links.md §4 Finalized).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cause {
    /// Read access to the thing lost by every path (`lost_due`).
    Lost(Tid),
    /// A link of link's thing K owed its finalization (`link_finalize_due`).
    Finalize(Tid),
}

impl Cause {
    pub(crate) fn key(&self) -> Vec<u8> {
        match self {
            Cause::Lost(a) => [CAUSES, b"l", a.as_bytes()].concat(),
            Cause::Finalize(k) => [CAUSES, b"f", k.as_bytes()].concat(),
        }
    }

    fn from_key(k: &[u8]) -> Option<Cause> {
        let tid = |b: &[u8]| Some(Tid::from_bytes(b.try_into().ok()?));
        match k.split_first()? {
            (b'l', a) => Some(Cause::Lost(tid(a)?)),
            (b'f', k) => Some(Cause::Finalize(tid(k)?)),
            _ => None,
        }
    }
}

/// The role aspects whose commits from elsewhere a complete pass must follow.
const ROLE_ASPECTS: [&str; 3] = ["roles.0", "secrets.0", "keys.0"];

/// Loads the waiting self-removals, the complete passes noted, the role arrivals and the causes
/// judged (an open or reload); the pass place goes on from the highest stored.
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    let ids = tx.scan_keys(WAITING, "held elsewhere wait", CommitId)?;
    tx.core.ix.held_wait.extend(ids);
    let bad = || Error::Corrupt("complete pass");
    let place = |v: &[u8]| v.try_into().map(u64::from_be_bytes).map_err(|_| bad());
    let rows = tx.scan_rows(PASSES, |k, v| Ok((Unit::from_bytes(k).ok_or_else(bad)?, place(v.get(..).ok_or_else(bad)?)?)))?;
    let arrivals = tx.scan_rows(ARRIVALS, |k, v| Ok((Tid::from_bytes(k.get(..).ok_or_else(bad)?.try_into().map_err(|_| bad())?), place(v.get(..).ok_or_else(bad)?)?)))?;
    let causes = tx.scan_rows(CAUSES, |k, v| Ok((Cause::from_key(k).ok_or_else(bad)?, place(v.get(..).ok_or_else(bad)?)?)))?;
    let top = rows.iter().map(|x| x.1).chain(arrivals.iter().map(|x| x.1)).chain(causes.iter().map(|x| x.1)).max().unwrap_or(0);
    tx.core.place = tx.core.place.max(top);
    tx.core.ix.passes.extend(rows);
    tx.core.ix.role_arrivals.extend(arrivals);
    tx.core.ix.cause_at.extend(causes);
    Ok(())
}

/// A role commit with header `h`, applied from elsewhere in this transaction (or late parts of it), arrived:
/// each thing whose `roles.0`, `secrets.0` or `keys.0` it writes, each thing whose re-seal
/// trigger names a holder whose `keys.0` it writes (its keysets are what Seal boxes that holder
/// at: a holder left out is re-sealed once one exists, spec/keys.md §12 Seal; a holder's
/// routine re-key makes no pass of the things it is named on due), its record held, gets the
/// next pass place (a part on a thing whose record is not held is on nothing here).
pub(crate) fn note_arrival(tx: &mut Tx<'_>, h: &osis_commit::Header) -> Result<()> {
    let held = |tx: &Tx<'_>, t: &Tid| tx.core.created(t).is_some();
    let mut things: BTreeSet<Tid> = h.aspects.iter().filter(|a| ROLE_ASPECTS.contains(&a.ak.as_str()) && held(tx, &a.tid)).map(|a| a.tid).collect();
    let keyed: BTreeSet<Tid> = h.aspects.iter().filter(|a| a.ak.as_str() == "keys.0").map(|a| a.tid).collect();
    for m in keyed {
        // the things `m` holds a role on that may box it: those a grant write names it on, and
        // those minted with it that hold boxes (`flows::holds_boxes`); one holding none boxes its
        // mint admin nothing (its epochs derive from the mint admin's, which are never boxed to
        // it): its trigger never names `m`. So things minted with `m` and shared with nobody
        // cost nothing here.
        let below = tx.core.ix.boxes_below.get(&m).into_iter().flatten().filter(|x| tx.core.mint_admin(x) == Some(m));
        let mut on: BTreeSet<Tid> = tx.core.ix.held.granted_on(&m).chain(below).copied().collect();
        osis_base::costs::count("held: things judged for a holder's keys", on.len() as u64);
        on.retain(|x| held(tx, x) && crate::sync::units::plain_admin(tx.core, x).is_none());
        #[cfg(debug_assertions)]
        {
            let all: BTreeSet<Tid> = tx.core.ix.held.named_on(&m).copied().filter(|x| held(tx, x) && crate::sync::units::plain_admin(tx.core, x).is_none() && !on.contains(x)).collect();
            for x in all {
                debug_assert!(!crate::rotation::reseal_candidates(tx, &x)?.iter().any(|(h, _)| *h == m), "{x}'s trigger names {m}, which is named on it by its record alone and holds no boxes");
            }
        }
        for a in on {
            if crate::rotation::reseal_candidates(tx, &a)?.iter().any(|(h, _)| *h == m) {
                things.insert(a);
            }
        }
    }
    if things.is_empty() {
        return Ok(());
    }
    tx.core.place += 1;
    let at = tx.core.place;
    for a in things {
        tx.txn.put_local(&[ARRIVALS, a.as_bytes()].concat(), &at.to_be_bytes(), Shred::No)?;
        tx.core.ix.role_arrivals.insert(a, at);
        undecided_moved(tx, &a)?;
    }
    Ok(())
}

/// Whether the node's role on `a` is undecided (`rotation::undecided`) may have moved (a role
/// arrival, a complete pass, a pass forgotten): what it holds for reading only meanwhile is what
/// the whole `secrets.0` state gives (spec/keys.md §15 Undecided), so it is read whole where that
/// may change: some such secret is held, or its boxes give what its roles keep out
/// (`Indexes::untaken`). O(things whose undecided-ness moved), each read whole only then.
pub(crate) fn undecided_moved(tx: &mut Tx<'_>, a: &Tid) -> Result<()> {
    if tx.core.ix.untaken.contains_key(a) || tx.core.ix.secrets.get(a).is_some_and(|e| e.holds_undecided()) {
        crate::flows::observe_secrets(tx, a)?;
    }
    Ok(())
}

/// Thing `a`'s secrets go (a loss, a destruction, `a` forgotten): its role arrival, its
/// causes, its timed-loss record and its per-thing rows (`Core::unfollow_thing_rows`) go with
/// them, so nothing left names it.
pub(crate) fn forget_thing(tx: &mut Tx<'_>, a: &Tid) -> Result<()> {
    crate::rotation::forget_timed(tx, a)?;
    crate::rotation::claimed::forget(tx, a)?;
    tx.core.unfollow_thing_rows(a);
    crate::sync::ground::forget_thing(tx, a)?;
    if tx.core.ix.role_arrivals.remove(a).is_some() {
        tx.txn.remove_local(&[ARRIVALS, a.as_bytes()].concat(), Shred::No)?;
    }
    let c = Cause::Lost(*a);
    if tx.core.ix.cause_at.remove(&c).is_some() {
        tx.txn.remove_local(&c.key(), Shred::No)?;
    }
    Ok(())
}

/// Role commit `c`, applied in this transaction with grant writes on `rosters`, waits for sync
/// (held elsewhere, or no peer to take it) when it is an own self-removal
/// (`rotation::own_self_removal`): at every node of the account alike, the one that made it and
/// the siblings that apply it (spec/keys.md §15 Lost access: whichever node of the account
/// made it). The secrets it lost stay meanwhile: the node must still seal it under the units
/// it leaves.
pub(crate) fn wait_if_own(tx: &mut Tx<'_>, c: &CommitId, rosters: &BTreeSet<Tid>) -> Result<()> {
    if rosters.is_empty() || tx.core.ix.held_wait.contains(c) || !crate::rotation::own_self_removal(tx.core, c, rosters) {
        return Ok(());
    }
    tx.core.ix.held_wait.insert(*c);
    tx.txn.put_local(&[WAITING, &c.0].concat(), &[], Shred::No)?;
    Ok(())
}

impl Engine {
    /// The self-removals sync waits on (spec/sync-status.md §2).
    pub fn waiting_removals(&self) -> Arc<BTreeSet<CommitId>> {
        Arc::new(self.core.ix.held_wait.iter().copied().collect())
    }

    /// Whether an own self-removal sync waits on has a body under `s` (`own_commits`): a unit
    /// leaving the sync set stops only once none does (spec/sync-set.md §3 Release), so the
    /// removal still reaches the peers it waits for there.
    pub fn removal_waits_under(&mut self, s: &Unit) -> Result<bool> {
        let own = self.own_commits(s)?;
        Ok(own.iter().any(|c| self.core.ix.held_wait.contains(c)))
    }

    /// Whether a peer that proved node thing `peer` counts toward own commit `c` being held
    /// elsewhere (spec/sync-status.md §2): where `c` is a self-removal this node waits on, only
    /// if `peer` holds a role, by this node's reading (the leave applied), on every thing `c`
    /// removes a holder from; a peer proving nothing never does. Any other commit: every peer.
    pub fn counts_for_leave(&self, c: &CommitId, peer: Option<&Tid>) -> bool {
        if !self.core.ix.held_wait.contains(c) {
            return true;
        }
        let Some(peer) = peer else { return false };
        let Some(rc) = self.core.timelines().role_commit(c) else { return true };
        rc.ops.iter().all(|op| self.core.role_now(peer, &op.target).is_some())
    }

    /// Sync is done waiting for `c` (held elsewhere, or no peer to wait for where it goes): each
    /// thing lost with no own self-removal behind it still waiting drops (`lost_leaving`, per
    /// thing: one that cannot be placed holds back nothing else; spec/keys.md §15 Lost
    /// access). The drop goes first: a crash before `c` leaves the wait finds it waiting, and
    /// sync tells it done again.
    pub fn removal_done(&mut self, c: &CommitId) -> Result<()> {
        if !self.core.ix.held_wait.contains(c) {
            return Ok(());
        }
        let leaving = self.lost_leaving()?;
        let wait = &self.core.ix.held_wait;
        let ready: Vec<Tid> = leaving.things.iter().filter(|(_, cs)| cs.iter().all(|x| x == c || !wait.contains(x))).map(|(a, _)| *a).collect();
        if !ready.is_empty() {
            self.forget_lost(crate::rotation::LostScope::Only(&ready))?;
        }
        let c = *c;
        self.run(|tx| {
            if tx.core.ix.held_wait.remove(&c) {
                tx.txn.remove_local(&[WAITING, &c.0].concat(), Shred::No)?;
            }
            Ok(())
        })
    }

    /// A complete pass of `s` begun at place `began` ended (spec/sync-status.md §1): kept
    /// durably, the last one alone per unit, while this node reads `s` (`forget_read`).
    pub(crate) fn note_complete_pass_now(&mut self, s: &Unit, began: u64) -> Result<()> {
        if self.core.ix.passes.get(s).is_some_and(|b| *b >= began) || !self.reads_now(s)? {
            return Ok(());
        }
        let s = *s;
        self.run(|tx| {
            tx.txn.put_local(&[PASSES, &s.to_bytes()[..]].concat(), &began.to_be_bytes(), Shred::No)?;
            tx.core.ix.passes.insert(s, began);
            if !s.is_kept() {
                undecided_moved(tx, &s.tid)?;
            }
            Ok(())
        })
    }

    /// This node opens `s` by a read secret (its sync set holds it read or as a stub): a complete
    /// pass of it is noted, of role entries alone where it is held as a stub (spec/sync-set.md §2).
    fn reads_now(&mut self, s: &Unit) -> Result<bool> {
        Ok(self.sync_held(s)?.is_some_and(|h| h.opens()))
    }

    /// `s` is read here no more: its passes go with it, so a unit read again wants a pass of
    /// its own (history read since it left is not here), and so do the certificate blobs sealed
    /// under it (`certblobs`: read logs them again if it reads `s` again).
    pub fn forget_read(&mut self, s: &Unit) -> Result<()> {
        self.core.own_commits.unfollow(s);
        self.core.pass_wanted.unfollow(s);
        self.core.read_things.unfollow(s);
        // a node keeping `s` in a blind store holds its certificate blobs as a reader does (it opens its
        // role entries): they go once `s` is synced no more
        let certs = super::certblobs::any(&self.core, s) && self.sync_holder(s)?.is_none();
        if !self.core.ix.passes.contains_key(s) && !certs {
            return Ok(());
        }
        let s = *s;
        self.run(|tx| {
            tx.txn.remove_local(&[PASSES, &s.to_bytes()[..]].concat(), Shred::No)?;
            tx.core.ix.passes.remove(&s);
            if !s.is_kept() {
                undecided_moved(tx, &s.tid)?;
            }
            if certs {
                super::certblobs::forget(tx, &s)?;
            }
            Ok(())
        })
    }

    /// What `forget_read` drops, of each unit not read here (one left while the node was
    /// down): `Engine::forget_unread`.
    pub fn forget_unread(&mut self) -> Result<()> {
        let gone: BTreeSet<Unit> = self.core.ix.passes.keys().chain(self.core.ix.cert_blobs.keys().map(|k| &k.0)).copied().collect();
        for s in gone {
            if !self.reads_now(&s)? {
                self.forget_read(&s)?;
            }
        }
        Ok(())
    }

    /// The units some rule waits on a complete pass of (`pass_wanted` of each read one), whole:
    /// for tests and listing; status follows each unit it reads.
    pub fn passes_wanted(&mut self) -> Result<Arc<BTreeMap<Unit, u64>>> {
        self.follow_rows()?;
        let read: Vec<Unit> = self.core.sync_rows.held.iter().filter(|(_, h)| h.opens()).map(|(s, _)| *s).collect();
        let mut out = BTreeMap::new();
        for s in read {
            if let Some(since) = self.pass_wanted(&s)? {
                out.insert(s, since);
            }
        }
        Ok(Arc::new(out))
    }

    /// The place a complete pass of `s` must begin after, while some rule waits on one; `None`
    /// once its last complete pass began after it, or when `s` is not read here. Kept per sync
    /// ID from its first ask (`Core::pass_wanted`, a `memo::Cutoff` refreshed by `follow`;
    /// `forget_read` lets it go), derived at an open as before it, so a restart wants what it
    /// wanted:
    /// - spec/keys.md §14 Complete pass: the newest role commit applied here from elsewhere
    ///   on S's thing;
    /// - spec/keys.md §15 Lost access: the loss of S's thing, from when it was judged
    ///   (`Cause::Lost`);
    /// - spec/history.md §3 Waiting for the setting: every read unit carrying a thing whose setting this
    ///   node waits for, from where the wait began (the setting wait is its ask in `sync::missing`);
    /// - spec/sync-status.md §3 History complete: one pass of every unit read here.
    pub fn pass_wanted(&mut self, s: &Unit) -> Result<Option<u64>> {
        self.follow_rows()?;
        osis_base::memo::Cutoff::get_in(self, |e| &e.core.pass_wanted, s, |e, s| e.pass_wanted_fresh(s))
    }

    pub(crate) fn pass_wanted_fresh(&mut self, s: &Unit) -> Result<Option<u64>> {
        if !self.core.sync_rows.held.get(s).is_some_and(|h| h.opens()) {
            return Ok(None);
        }
        // after the newest role commit on S's thing from elsewhere: what the
        // re-seal trigger waits on (`complete_pass`); after the loss of its thing was judged:
        // what the lost-access drop waits on (`lost_passed`); a stranded report's re-seal ask
        // (spec/keys.md §14 Re-seal, spec/sync-status.md §4 Stranded) left unmet: tried again at a pass's end; an open ask on a missing part on S's thing (`sync::missing`); a link of S's thing owed its finalization
        // (`link_finalize_due`)
        let a = s.tid;
        let since = [crate::sync::missing::wanted_since(&self.core, &a), self.role_arrival(&a), self.cause_place(&Cause::Lost(a)), self.cause_place(&Cause::Finalize(a)), self.asked_at(&a)].into_iter().flatten().fold(0, u64::max);
        Ok(self.core.ix.passes.get(s).is_none_or(|b| *b <= since).then_some(since))
    }

    /// The place the newest role commit on `thing` (`roles.0`, `secrets.0`, `keys.0`) applied
    /// here from elsewhere arrived at (spec/keys.md §14 Re-seal: a Pull sent before it ends no pass
    /// after it).
    pub(crate) fn role_arrival(&self, thing: &Tid) -> Option<u64> {
        self.core.role_arrival(thing)
    }

    /// The place this node first judged `c` at, while it holds.
    pub(crate) fn cause_place(&self, c: &Cause) -> Option<u64> {
        self.core.ix.cause_at.get(c).copied()
    }

    /// `c` holds here (`holds`): the place it was first judged at, noted now (the place now) if
    /// it was not; or it holds no more, and its place is forgotten (a later cause is judged
    /// afresh). Kept durably: a restart waits for what it waited for.
    pub(crate) fn judge_cause(&mut self, c: Cause, holds: bool) -> Result<u64> {
        match (self.cause_place(&c), holds) {
            (Some(at), true) => Ok(at),
            (None, false) => Ok(0),
            (_, true) => {
                let at = self.core.place;
                self.run(|tx| {
                    tx.txn.put_local(&c.key(), &at.to_be_bytes(), Shred::No)?;
                    tx.core.ix.cause_at.insert(c, at);
                    Ok(at)
                })
            }
            (Some(_), false) => self.run(|tx| {
                tx.txn.remove_local(&c.key(), Shred::No)?;
                tx.core.ix.cause_at.remove(&c);
                Ok(0)
            }),
        }
    }

    /// At an open: forgets each cause whose subject went while the node was down or before its
    /// follower judged it again (a loss of a thing no longer held, a finalization of a link whose
    /// seed went): rows `jc/` stay bounded by what is held.
    pub(crate) fn forget_gone_causes(&mut self) -> Result<()> {
        let links = self.held_links()?;
        let gone: Vec<Cause> = self.core.ix.cause_at.keys().filter(|c| match c {
            Cause::Lost(a) => !self.core.ix.secrets.contains_key(a),
            Cause::Finalize(k) => !links.iter().any(|h| h.k == *k),
        }).copied().collect();
        for c in gone {
            self.judge_cause(c, false)?;
        }
        Ok(())
    }

    /// `State::passed_after`.
    pub(crate) fn passed_after<'a>(&self, ids: impl Iterator<Item = &'a Unit>, since: u64) -> bool {
        self.core.passed_after(ids, since)
    }

    /// Begins a complete pass: the next pass place, which the pass is noted with
    /// (`note_complete_pass_now`) and leaving compares with.
    pub(crate) fn begin_pass_now(&mut self) -> u64 {
        self.core.place += 1;
        self.core.place
    }

    fn asked_at(&self, thing: &Tid) -> Option<u64> {
        self.core.asked_at(thing)
    }

    /// spec/sync-status.md §3 History complete for `thing`: a complete pass of every unit
    /// carrying it (its own and those of the sync units holding it, read here) noted.
    pub fn history_complete(&mut self, thing: &Tid) -> Result<bool> {
        let ids = self.carrying_now(thing, true)?;
        Ok(!ids.is_empty() && ids.iter().all(|s| self.core.ix.passes.contains_key(s)))
    }

    /// The units carrying `thing` here: its thing unit read here (`read`), or its unit read or
    /// kept in a blind store.
    pub(crate) fn carrying_now(&mut self, thing: &Tid, read: bool) -> Result<BTreeSet<Unit>> {
        Ok(match self.thing_sync(thing)? {
            ThingSync::Read(v) => v.into_iter().collect(),
            ThingSync::Unread(v) if !read => v.into_iter().collect(),
            _ => BTreeSet::new(),
        })
    }
}

impl crate::engine::State {
    /// The place the newest role commit on `thing` applied here from elsewhere arrived at
    /// (`Engine::role_arrival`).
    pub(crate) fn role_arrival(&self, thing: &Tid) -> Option<u64> {
        self.ix.role_arrivals.get(thing).copied()
    }

    /// The pass place the newest re-seal ask on `thing` from a stranded report was taken at
    /// (`sync::stranded`).
    pub(crate) fn asked_at(&self, thing: &Tid) -> Option<u64> {
        self.ix.reseal_asks.iter().filter(|((a, _), k)| a == thing && !k.met).map(|(_, k)| k.at).max()
    }

    /// Whether a complete pass of each of `ids` noted here began after pass place `since` (one
    /// begun at it is not after it): the one comparison every rule waiting on a pass makes.
    pub(crate) fn passed_after<'a>(&self, mut ids: impl Iterator<Item = &'a Unit>, since: u64) -> bool {
        ids.all(|s| self.ix.passes.get(s).is_some_and(|b| *b > since))
    }

    /// Whether each unit of `thing` read here had a complete pass begun after place `since`;
    /// false for a thing with no unit read here.
    pub(crate) fn thing_passed_after(&self, thing: &Tid, since: u64) -> bool {
        let ThingSync::Read(ids) = self.thing_sync(thing) else { return false };
        !ids.is_empty() && self.passed_after(ids.iter(), since)
    }

    /// Whether each unit of `thing` read here had a complete pass begun after the newest role
    /// commit on it applied from elsewhere (spec/keys.md §14 Complete pass: the re-seal
    /// trigger waits for one). False for a thing with no unit read here.
    pub(crate) fn complete_pass(&self, thing: &Tid) -> bool {
        self.thing_passed_after(thing, self.role_arrival(thing).max(self.asked_at(thing)).unwrap_or(0))
    }
}
