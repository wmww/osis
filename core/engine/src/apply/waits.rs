//! What brings back what waits (spec/commits.md §4): the one parking place of pending commits and
//! of the waiting parts of applied ones (`Wake`, `Indexes::pend_on`), the records their parts
//! await, loose records, and the reading-only budget's refusals.

use osis_base::memo::Effects;
use super::Reason;
use crate::engine::Core;
use osis_base::{BlobId, CommitId, CreationRecord, Role, Tid};
use std::collections::{BTreeMap, BTreeSet};

/// What a pending commit awaits: its one parking place, keyed by the missing thing
/// (`Indexes::pend_on`, notes/sync-facade.md Pending). An arrival examines only the commits
/// parked under what it brought (`wake`), never every pending commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Wake {
    /// Examined once after an open (`Reason::Unexamined`, `Parked`: an upgrade may read it).
    Open,
    /// A record not known here (`atomic::learn_record`).
    Record(Tid),
    /// A thing entering the node closure (`Reason::Outside`): its content parts may apply
    /// (`atomic::wake_entered`, in the transaction it enters).
    Enters(Tid),
    /// The role inputs held moving (a grant write, a record, a rotation): a reach or an epoch.
    Moved,
    /// The wall clock reaching this time (a `ts` ahead, `Reason::Drift`).
    At(u64),
    /// What is gone on this thing changing (a purge request, an expiry): what reaches a
    /// stored copy writing on it (`retention::pending_drops`).
    Thing(Tid),
}

/// Where pending commit `id` waiting for `r` parks (`h`: its header, where it decoded): what it
/// awaits, its expiry, and the things it writes on (a purge or expiry changing what is gone
/// there reaches its stored copy, `retention::pending_drops`).
pub(crate) fn wakes_of(core: &Core, id: &CommitId, r: &Reason, h: Option<&osis_commit::Header>) -> Vec<Wake> {
    let mut out = match r {
        Reason::Parked | Reason::Unexamined | Reason::Fault => vec![Wake::Open],
        Reason::MissingChain(_) | Reason::UnknownCreated(_) => Vec::new(),
        Reason::Outside(t) => vec![Wake::Enters(*t)],
        // followed by what its waiting reads (`Waits::epochs_due`)
        Reason::Epoch(..) => Vec::new(),
        Reason::Drift => match h {
            Some(h) => vec![Wake::At(super::parked_until(h.ts))],
            None => vec![Wake::Moved],
        },
        // keyed by the blobs its walks lack (`walks::Walks`)
        Reason::WaitBlobs => Vec::new(),
    };
    // every record a part of it awaits (`parts_await`), whatever its first reason: any arriving
    // may let a part apply; one held: a reach, which role commits bring (whichever part `t` names)
    let first = match r {
        Reason::MissingChain(t) | Reason::UnknownCreated(t) => Some(*t),
        _ => None,
    };
    let recs: BTreeSet<Tid> = first.into_iter().chain(core.waits.records_of(id).iter().copied()).collect();
    let (held, unknown): (Vec<Tid>, Vec<Tid>) = recs.into_iter().partition(|x| core.created(x).is_some());
    out.extend(unknown.into_iter().map(Wake::Record));
    if !held.is_empty() {
        out.push(Wake::Moved);
    }
    // every thing a content part of it waits to see enter the node closure
    out.extend(core.waits.entries_of(id).iter().map(|t| Wake::Enters(*t)));
    if let Some(h) = h {
        // an expiry already passed was run (`expire_stored`): no wake, or the clock is due for good
        if let Some(t) = h.expires.filter(|t| *t > core.now().0) {
            out.push(Wake::At(t));
        }
        out.extend(h.aspects.iter().map(|a| Wake::Thing(a.tid)));
    }
    out.sort();
    out.dedup();
    out
}

/// Commit `id` pends for `r` (`None`: no more), parked under what it awaits (`wakes_of`). The one
/// door to `Indexes::pending`, so `pend_on` follows it in every transaction and rollback.
pub(crate) fn set_pending(core: &mut Core, id: &CommitId, r: Option<(Reason, Option<&osis_commit::Header>)>) {
    let wakes = r.as_ref().map(|(r, h)| wakes_of(core, id, r, *h)).unwrap_or_default();
    // pending no more: the blob waits of its pending copy go at the transaction's end, unless
    // it pends again in it (`walks::settle`)
    if r.is_none() {
        core.walks.unpended(id);
    }
    if core.ix.pend_keys.get(id).map(|w| w.as_slice()) != Some(wakes.as_slice()) {
        for w in core.ix.pend_keys.get(id).cloned().unwrap_or_default().iter() {
            core.ix.pend_on.remove(w, id);
            // held for itself while awaited (`retention::needed::Root::Awaited`): judged again
            if let Wake::Enters(t) = w
                && !wakes.contains(w)
            {
                core.note_lost(*t);
            }
        }
        for w in &wakes {
            core.ix.pend_on.insert(*w, *id);
            match w {
                Wake::Record(t) => {
                    core.waits.loose.want(t);
                    // judged once the pass ends: a record nothing needs is not awaited (`retention::needed`)
                    core.note_pass_due(*t);
                }
                // judged once the pass ends: what no synced unit carries goes (`needed::uncarried`)
                Wake::Enters(t) => core.note_pass_due(*t),
                // a tick is due then (`Engine::next_timer`)
                Wake::At(t) => core.timer_floor = core.timer_floor.min(*t),
                _ => {}
            }
        }
        match wakes.is_empty() {
            true => core.ix.pend_keys.remove(id),
            false => core.ix.pend_keys.insert(*id, std::sync::Arc::new(wakes)),
        };
    }
    // what it needs while it pends (`retention::needed`): its signers, as a held commit's, and the
    // thing whose record or chain it awaits; those of one leaving unapplied are judged again
    // where it leaves (`pending_left`)
    let awaits = match &r {
        Some((Reason::MissingChain(t) | Reason::UnknownCreated(t), _)) => Some(*t),
        _ => None,
    };
    let needs: Vec<Tid> = match &r {
        Some((_, Some(h))) => {
            // its purge author is a member of its path
            let mut v = vec![h.signer, h.purge_author()];
            v.extend(awaits);
            v.sort();
            v.dedup();
            v
        }
        // pending still, its header not read this time: as it was
        Some((_, None)) => core.ix.pend_needs.get(id).map(|v| v.to_vec()).unwrap_or_default(),
        None => Vec::new(),
    };
    if core.ix.pend_needs.get(id).map(|w| w.as_slice()) != Some(needs.as_slice()) {
        for k in core.ix.pend_needs.get(id).cloned().unwrap_or_default().iter() {
            core.ix.pend_by.remove(k, id);
        }
        for k in &needs {
            core.ix.pend_by.insert(*k, *id);
        }
        match needs.is_empty() {
            true => core.ix.pend_needs.remove(id),
            false => core.ix.pend_needs.insert(*id, std::sync::Arc::new(needs)),
        };
    }
    match r {
        Some((r, _)) => {
            if core.ix.pending.get(id) != Some(&r) {
                core.ix.pending.insert(*id, r);
            }
        }
        None => {
            crate::apply::keys::note_awaits(core, id, Vec::new());
            if core.ix.pending.remove(id).is_some() {
                // its carriers go with it unless it pends again in this transaction (`carriers::settle`)
                core.carriers_due.insert(*id);
                if core.ix.commits.contains_key(id) {
                    core.waits.unpended.wrote_added(id, true, true);
                }
            }
        }
    }
}

/// Pending commit `id` leaves unapplied (its last carrier gone, its things forgotten): a need of
/// what it needed goes, so each is judged again (`retention::needed`). Call before it unpends.
pub(crate) fn pending_left(core: &mut Core, id: &CommitId) {
    let signers = core.ix.pend_needs.get(id).cloned().unwrap_or_default();
    for k in signers.iter() {
        core.note_lost(*k);
    }
}

/// Whether something here awaits a part of whose thing waits for what it needs there: its record
/// or its entry into the node closure (`retention::needed::Root::Awaited`).
pub(crate) fn awaited(core: &Core, t: &Tid) -> bool {
    core.ix.pend_on.contains_key(&Wake::Record(*t)) || core.ix.pend_on.contains_key(&Wake::Enters(*t))
}

/// Whether something here awaits record `t` (spec/commits.md §4 Records): a pending commit, a
/// waiting part of one, a held strong to it (`Closure::awaits_record`), or a locator being
/// redeemed naming it as its target (`Engine::follow_locator`): what names a loose record, so it
/// is learned.
pub(crate) fn awaits_record(core: &Core, t: &Tid) -> bool {
    core.ix.pend_on.contains_key(&Wake::Record(*t)) || core.waits.on_record.contains_key(t) || core.ix.closure.awaits_record(t) || core.followed_links.is_locator_target(t)
}

/// The first time a pending commit's `ts` comes within reach (`Wake::At`).
pub(crate) fn next_at(core: &Core) -> Option<u64> {
    core.ix.pend_on.range(Wake::At(0)..=Wake::At(u64::MAX)).next().and_then(|(w, _)| match w {
        Wake::At(t) => Some(*t),
        _ => None,
    })
}

/// Records known here only from record blobs no awaiting commit named yet (spec/commits.md §4
/// Pending storage): each kept only while a store entry of a blob carrying it is (its carrier,
/// charged to the peer that brought it), learned for good once something here awaits it
/// (`Engine::promote_loose`). In memory: a start opens the carriers again (store `Follow`).
#[derive(Clone, Default)]
pub(crate) struct Loose {
    recs: BTreeMap<Tid, (CreationRecord, BTreeSet<BlobId>)>,
    by_blob: BTreeMap<BlobId, BTreeSet<Tid>>,
    /// Records an awaiting commit or slot named while loose: learned at the next `reexamine`.
    due: BTreeSet<Tid>,
}

impl Loose {
    /// `r`, carried by `b`, awaited by nothing here yet.
    pub fn keep(&mut self, b: BlobId, r: CreationRecord) {
        let t = r.tid();
        self.recs.entry(t).or_insert_with(|| (r, BTreeSet::new())).1.insert(b);
        self.by_blob.entry(b).or_default().insert(t);
    }

    /// Something here awaits `t`: learned if loose.
    pub fn want(&mut self, t: &Tid) {
        if self.recs.contains_key(t) {
            self.due.insert(*t);
        }
    }

    pub fn get(&self, t: &Tid) -> Option<&CreationRecord> {
        self.recs.get(t).map(|x| &x.0)
    }

    /// Whether a loose record was named awaited since `take_due`.
    pub fn has_due(&self) -> bool {
        !self.due.is_empty()
    }

    /// The loose records named awaited since the last call.
    pub fn take_due(&mut self) -> BTreeSet<Tid> {
        std::mem::take(&mut self.due)
    }

    /// `t` is learned (or known): loose no more. The blobs it left carrying nothing.
    pub fn learned(&mut self, t: &Tid) -> Vec<BlobId> {
        let mut out = Vec::new();
        for b in self.recs.remove(t).map(|x| x.1).unwrap_or_default() {
            if let Some(s) = self.by_blob.get_mut(&b) {
                s.remove(t);
                if s.is_empty() {
                    self.by_blob.remove(&b);
                    out.push(b);
                }
            }
        }
        out
    }

    /// Whether `b` carries a loose record.
    pub fn carries(&self, b: &BlobId) -> bool {
        self.by_blob.contains_key(b)
    }

    /// No entry carries `b` any more: the records only it carried go.
    pub fn forget(&mut self, b: &BlobId) {
        for t in self.by_blob.remove(b).unwrap_or_default() {
            if let Some(x) = self.recs.get_mut(&t) {
                x.1.remove(b);
                if x.1.is_empty() {
                    self.recs.remove(&t);
                    self.due.remove(&t);
                }
            }
        }
    }

    /// Loose records held (scale checks).
    pub fn len(&self) -> usize {
        self.recs.len()
    }
}

/// Headers of unjudgeable commits remembered in memory (`Waits`): a page of a very large backlog is
/// the most a peer's input can keep; a restart loses them all and fetches again.
const MAX_REMEMBERED: usize = 4096;

/// Pending commits whose boxes a reading-only cap refused (spec/keys.md §9 Established and current), each under the caps
/// that refused it: as a cap's room frees, that many of its commits are read again in commit-id
/// order (`wake`), the order the open's sweep reads every pending commit in (`flows::reopen_all`),
/// so the live node reads what an open of its store does. In memory: the open's sweep notes
/// them again.
/// A cap of a thing's role (`osis_keys::Cap`).
type RoleCap = (Tid, Role, osis_keys::Cap);

#[derive(Clone, Default)]
struct Refused {
    /// Under the cap on things held through reading-only secrets alone (`Core::reading_full`).
    reading_cap: BTreeSet<CommitId>,
    /// Under a thing's role caps.
    caps: BTreeMap<Tid, BTreeMap<(Role, osis_keys::Cap), BTreeSet<CommitId>>>,
    /// Each commit under a role cap: its signer and the caps.
    of: BTreeMap<CommitId, (Tid, BTreeSet<RoleCap>)>,
    /// The commits under an author cap by signer, moved from the chainless authors' budget to its
    /// own as its chain comes (`rekey`).
    signed: BTreeMap<Tid, BTreeSet<CommitId>>,
}

impl Refused {
    fn note(&mut self, c: CommitId, signer: Tid, thing: Tid, r: Role, cap: osis_keys::Cap) {
        self.caps.entry(thing).or_default().entry((r, cap)).or_default().insert(c);
        self.of.entry(c).or_insert_with(|| (signer, BTreeSet::new())).1.insert((thing, r, cap));
        if matches!(cap, osis_keys::Cap::Author(_)) {
            self.signed.entry(signer).or_default().insert(c);
        }
    }

    fn forget(&mut self, c: &CommitId) {
        self.reading_cap.remove(c);
        let Some((signer, caps)) = self.of.remove(c) else { return };
        for (a, r, cap) in caps {
            self.unlist(&a, r, cap, c);
        }
        if let Some(s) = self.signed.get_mut(&signer) {
            s.remove(c);
            if s.is_empty() {
                self.signed.remove(&signer);
            }
        }
    }

    fn unlist(&mut self, a: &Tid, r: Role, cap: osis_keys::Cap, c: &CommitId) {
        let Some(m) = self.caps.get_mut(a) else { return };
        if let Some(l) = m.get_mut(&(r, cap)) {
            l.remove(c);
            if l.is_empty() {
                m.remove(&(r, cap));
            }
        }
        if m.is_empty() {
            self.caps.remove(a);
        }
    }

    /// Signer `t`'s commits under author caps moved to the budget its chain gives now (`chained`):
    /// the things whose caps they are under. O(those commits).
    fn rekey(&mut self, t: &Tid, chained: bool) -> BTreeSet<Tid> {
        let now = osis_keys::Cap::Author(chained.then_some(*t));
        let mut things = BTreeSet::new();
        for c in self.signed.get(t).cloned().unwrap_or_default() {
            let Some((_, caps)) = self.of.get(&c).cloned() else { continue };
            for (a, r, cap) in caps {
                if matches!(cap, osis_keys::Cap::Author(_)) && cap != now {
                    self.unlist(&a, r, cap, &c);
                    self.caps.entry(a).or_default().entry((r, now)).or_default().insert(c);
                    if let Some((_, s)) = self.of.get_mut(&c) {
                        s.remove(&(a, r, cap));
                        s.insert((a, r, now));
                    }
                }
                things.insert(a);
            }
        }
        things
    }

    /// Per cap of `thing`, its first `room` commits in commit-id order, each forgotten here (a
    /// read again notes where it is refused then).
    fn take_room(&mut self, thing: &Tid, room: impl Fn(Role, osis_keys::Cap) -> usize) -> BTreeSet<CommitId> {
        let ids: BTreeSet<CommitId> = self.caps.get(thing).into_iter().flatten().flat_map(|((r, cap), l)| l.iter().take(room(*r, *cap))).copied().collect();
        for c in &ids {
            self.forget(c);
        }
        ids
    }
}

/// The reading-only caps' refused commits, and what reading-only secrets were read from: not
/// an index, and rebuilt at load (`load_reading`).
#[derive(Clone, Default)]
pub(crate) struct Waits {
    /// Commits read again by `reexamine` so far (scale checks).
    pub examined: u64,
    /// Commits whose boxes a reading-only cap refused (`box_refused`, `cap_refused`).
    refused: Refused,
    /// Commits reading-only secrets came from, with their signers.
    reading: BTreeMap<CommitId, Tid>,
    /// `reading` by signer: a source author whose chain comes moves the author budgets.
    reading_signed: BTreeMap<Tid, BTreeSet<CommitId>>,
    /// Things whose caps freed room the last `wake` read again: looked at again at the next, in
    /// case what it read took less than the room.
    reread_caps: BTreeSet<Tid>,
    /// The refused commits `wake` found room for, to read again (`keys::read_refused`).
    pub reread_due: BTreeSet<CommitId>,
    /// Pending commits, and applied ones with parts waiting, by the records their parts await
    /// (every part's, not only the one their reason names: any arriving may let a part apply); in
    /// memory (a restart fetches them again), noted at each examination that pends them.
    on_record: BTreeMap<Tid, BTreeSet<CommitId>>,
    records_of: BTreeMap<CommitId, Vec<Tid>>,
    /// Pending commits, and applied ones with parts waiting, by the things outside the node
    /// closure their content parts wait to see enter (`Reason::Outside`), noted as `records_of`.
    entries_of: BTreeMap<CommitId, Vec<Tid>>,
    /// Pending commits, and applied ones with parts waiting, by the write epochs their parts
    /// wait for (`Reason::Epoch`, whatever their first reason), each epoch's waiting followed by
    /// what it reads (`epochs_due`): an epoch is taken in by whatever route its inputs move.
    epoch_of: BTreeMap<CommitId, BTreeSet<(Tid, osis_crypto::Epoch)>>,
    on_epoch: BTreeMap<(Tid, osis_crypto::Epoch), BTreeSet<CommitId>>,
    epoch_follow: EpochFollow,
    /// Applied commits by the write epochs their headers name (`atomic::index_commit`, left by
    /// `unindex`), each epoch's waiting followed by what it reads (`named_due`): a held part
    /// waits again once its epoch does (`atomic::wait_again`).
    on_named: BTreeMap<(Tid, osis_crypto::Epoch), BTreeSet<CommitId>>,
    named_follow: EpochFollow,
    /// Records from record blobs nothing awaits yet (`Loose`).
    pub loose: Loose,
    /// Stamps a carrier of loose records whose every record was learned (`Engine::loose_feed`).
    pub carried: osis_base::memo::Stamps,
    /// Stamps a held commit whose waiting parts all joined or went: it pends no more
    /// (`Engine::unpended_feed`). Not put back by a rollback: a reader judges each again.
    pub unpended: osis_base::memo::Stamps,
    /// The next `reexamine` wakes `Wake::Open` (an open loaded the pending commits).
    pub open_due: bool,
    /// Things whose gone lists or purge requests moved since the last `wake`: `Wake::Thing`.
    pub lists_moved: BTreeSet<Tid>,
    /// Pending commits a thing entering the node closure woke in a transaction taking one unit
    /// alone (`Core::alone`, `apply::wake_entered`): the next `wake` names them, each its own
    /// unit. A superset is harmless (`wake` keeps those pending).
    pub entered_due: BTreeSet<CommitId>,
    /// Tests: the next `wake` examines every pending commit, as a full scan (`Engine::lost_wakes`).
    pub every_due: bool,
    /// Things whose applied boxes gave secrets the node's roles did not give then
    /// (`rotation::may_take_role`), with the roles kept out: taken again once they do
    /// (`flows::retake`). In memory: the open's `reopen_all` refuses and lists
    /// them again.
    untaken: BTreeMap<Tid, BTreeSet<Role>>,
    /// Entries `retaken` took off `untaken` in the transaction running: a rollback lists them
    /// again (`Core::rollback_to`; the secrets they gave are rolled back), a commit forgets them.
    retaking: Vec<(Tid, BTreeSet<Role>)>,
    /// Each `untaken` entry's `may_take_role`, followed by what it read (`untaken_due`), so a
    /// call judges only the entries whose inputs moved.
    untaken_follow: UntakenFollow,
}

/// `Waits::untaken_follow`.
#[derive(Clone)]
struct UntakenFollow(Effects<(Tid, Role), bool>);

impl Default for UntakenFollow {
    fn default() -> Self {
        UntakenFollow(Effects::new("retake: judged"))
    }
}

/// `Waits::epoch_follow`.
#[derive(Clone)]
struct EpochFollow(Effects<(Tid, osis_crypto::Epoch), bool>);

impl Default for EpochFollow {
    fn default() -> Self {
        EpochFollow(Effects::new("write epoch: waits"))
    }
}

impl Waits {
    /// A commit's boxes had no room in the reading-only budget (`read_pending_boxes`).
    pub fn box_refused(&mut self, id: CommitId) {
        self.refused.reading_cap.insert(id);
    }

    /// Cap `cap` of `thing`'s role `r` refused a new epoch from `from` (`read_pending_boxes`).
    pub fn cap_refused(&mut self, from: osis_keys::Unchecked, thing: Tid, r: Role, cap: osis_keys::Cap) {
        self.refused.note(from.commit, from.author, thing, r, cap);
    }

    /// Reading-only secrets came from `from`.
    pub fn read_from(&mut self, from: osis_keys::Unchecked) {
        self.reading.insert(from.commit, from.author);
        self.reading_signed.entry(from.author).or_default().insert(from.commit);
    }

    /// Whether `id` gave reading-only secrets (`keys::forget_unchecked`).
    pub fn read_any(&self, id: &CommitId) -> bool {
        self.reading.contains_key(id)
    }

    /// Parts of pending `id` wait for `reasons` (and nothing else noted before): the records
    /// they await, and the things whose entry into the node closure they await.
    pub fn parts_await<'a>(&mut self, id: CommitId, reasons: impl Iterator<Item = &'a Reason>) {
        self.unawaits(&id);
        let mut records = BTreeSet::new();
        let mut entries = BTreeSet::new();
        for r in reasons {
            match r {
                Reason::MissingChain(t) | Reason::UnknownCreated(t) => drop(records.insert(*t)),
                Reason::Outside(t) => drop(entries.insert(*t)),
                Reason::Epoch(t, e) => {
                    self.epoch_of.entry(id).or_default().insert((*t, *e));
                    self.on_epoch.entry((*t, *e)).or_default().insert(id);
                    self.epoch_follow.0.want((*t, *e));
                }
                _ => {}
            }
        }
        if records.is_empty() && entries.is_empty() {
            return;
        }
        self.make_room(&id);
        for t in &records {
            self.on_record.entry(*t).or_default().insert(id);
            self.loose.want(t);
        }
        if !records.is_empty() {
            self.records_of.insert(id, records.into_iter().collect());
        }
        if !entries.is_empty() {
            self.entries_of.insert(id, entries.into_iter().collect());
        }
    }

    /// Remembered commits stay under `MAX_REMEMBERED`, the headers of commits given directly (a peer,
    /// a Stranded message's holder keys) having no entry to go with: past it the smallest ID is forgotten (it waits on no
    /// wake; a restart forgets them all alike).
    fn make_room(&mut self, id: &CommitId) {
        while !self.records_of.contains_key(id) && !self.entries_of.contains_key(id) && self.records_of.len().max(self.entries_of.len()) >= MAX_REMEMBERED {
            let Some(first) = self.records_of.keys().chain(self.entries_of.keys()).min().copied() else { return };
            self.unawaits(&first);
        }
    }

    /// `id` applied, or its last entry left.
    pub fn unawaits(&mut self, id: &CommitId) {
        self.entries_of.remove(id);
        for k in self.epoch_of.remove(id).into_iter().flatten() {
            if let Some(s) = self.on_epoch.get_mut(&k) {
                s.remove(id);
                if s.is_empty() {
                    self.on_epoch.remove(&k);
                    self.epoch_follow.0.unwant(&k);
                }
            }
        }
        for t in self.records_of.remove(id).into_iter().flatten() {
            if let Some(s) = self.on_record.get_mut(&t) {
                s.remove(id);
                if s.is_empty() {
                    self.on_record.remove(&t);
                }
            }
        }
    }

    /// The records the parts of `id` await (`parts_await`).
    pub fn records_of(&self, id: &CommitId) -> &[Tid] {
        self.records_of.get(id).map_or(&[], |v| v.as_slice())
    }

    /// The things whose entry into the node closure the parts of `id` await (`parts_await`).
    pub fn entries_of(&self, id: &CommitId) -> &[Tid] {
        self.entries_of.get(id).map_or(&[], |v| v.as_slice())
    }

    /// Applied commit `id` names write epochs `keys` (`atomic::index_commit`).
    pub fn note_named(&mut self, id: CommitId, keys: impl Iterator<Item = (Tid, osis_crypto::Epoch)>) {
        for k in keys {
            self.on_named.entry(k).or_default().insert(id);
            self.named_follow.0.want(k);
        }
    }

    /// The applied commits by write epoch named (`Engine::check_index`).
    #[cfg(debug_assertions)]
    pub fn named(&self) -> &BTreeMap<(Tid, osis_crypto::Epoch), BTreeSet<CommitId>> {
        &self.on_named
    }

    /// Commit `id`, naming write epochs `keys`, is no longer applied (`apply::unindex`).
    pub fn forget_named(&mut self, id: &CommitId, keys: impl Iterator<Item = (Tid, osis_crypto::Epoch)>) {
        for k in keys {
            if let Some(s) = self.on_named.get_mut(&k) {
                s.remove(id);
                if s.is_empty() {
                    self.on_named.remove(&k);
                    self.named_follow.0.unwant(&k);
                }
            }
        }
    }

    /// Of the applied commits naming a write epoch (`note_named`), those naming one `waits` now
    /// judges waiting, of the epochs newly followed or whose inputs moved.
    pub fn named_due(&mut self, waits: impl Fn(&Tid, &osis_crypto::Epoch) -> bool) -> Vec<CommitId> {
        let mut out = Vec::new();
        for k in self.named_follow.0.due() {
            let Some(ids) = self.on_named.get(&k) else { continue };
            let now = match self.named_follow.0.settle(&k, || waits(&k.0, &k.1)) {
                Some((_, now)) => now,
                None => self.named_follow.0.current(&k).unwrap_or(false),
            };
            if now {
                out.extend(ids.iter().copied());
            }
        }
        out
    }

    /// The commits a part of which waits for a write epoch now taken in (`parts_await`): of the
    /// epochs followed, those newly followed or whose inputs moved, judged by `waits`.
    pub fn epochs_due(&mut self, waits: impl Fn(&Tid, &osis_crypto::Epoch) -> bool) -> Vec<CommitId> {
        let mut out = Vec::new();
        for k in self.epoch_follow.0.due() {
            let Some(ids) = self.on_epoch.get(&k) else {
                self.epoch_follow.0.unwant(&k);
                continue;
            };
            let now = match self.epoch_follow.0.settle(&k, || waits(&k.0, &k.1)) {
                Some((_, now)) => now,
                None => self.epoch_follow.0.current(&k).unwrap_or(true),
            };
            if !now {
                out.extend(ids.iter().copied());
            }
        }
        out
    }



    /// Reading `thing`'s `secrets.0` gave `roles` otherwise than the node holds them, which its
    /// roles kept as they were (`Core::ingest_view`); `whole`: the state was read whole, so these
    /// are all it keeps out (none once the state goes).
    pub fn untaken(&mut self, thing: Tid, roles: BTreeSet<Role>, whole: bool) {
        if whole && let Some(rs) = self.untaken.remove(&thing) {
            for r in rs {
                self.untaken_follow.0.unwant(&(thing, r));
            }
        }
        for r in &roles {
            self.untaken_follow.0.want((thing, *r));
        }
        if !roles.is_empty() {
            self.untaken.entry(thing).or_default().extend(roles);
        }
    }

    /// How many things are listed (`Engine::retake_listed`).
    pub fn untaken_len(&self) -> usize {
        self.untaken.len()
    }

    /// The untaken things where `may` allows a role kept out: of the entries judged afresh, those
    /// listed since or whose judgement's reads moved (`may` reads only stamped state).
    pub fn untaken_due(&mut self, may: impl Fn(&Tid, Role) -> bool) -> Vec<Tid> {
        let mut out = BTreeSet::new();
        for (a, r) in self.untaken_follow.0.due() {
            if !self.untaken.get(&a).is_some_and(|rs| rs.contains(&r)) {
                self.untaken_follow.0.unwant(&(a, r));
                continue;
            }
            let now = match self.untaken_follow.0.settle(&(a, r), || may(&a, r)) {
                Some((_, now)) => now,
                None => self.untaken_follow.0.current(&(a, r)).unwrap_or(false),
            };
            if now {
                out.insert(a);
            }
        }
        out.into_iter().collect()
    }

    /// `thing`, taken off the untaken list (opened again).
    pub fn retaken(&mut self, thing: &Tid) {
        if let Some(rs) = self.untaken.remove(thing) {
            for r in &rs {
                self.untaken_follow.0.unwant(&(*thing, *r));
            }
            self.retaking.push((*thing, rs));
        }
    }

    /// The transaction committed: what `retaken` took stays taken.
    pub fn retake_committed(&mut self) {
        self.retaking.clear();
    }

    /// The transaction (or a step of it) rolled back: what `retaken` took is listed again (a
    /// superset is harmless: `flows::retake` judges each entry again).
    pub fn retake_rolled_back(&mut self) {
        for (a, rs) in self.retaking.drain(..) {
            for r in &rs {
                self.untaken_follow.0.want((a, *r));
            }
            self.untaken.entry(a).or_default().extend(rs);
        }
    }


    /// `id`'s reading-only secrets went, or it no longer awaits.
    pub fn forgot(&mut self, id: &CommitId) {
        if let Some(t) = self.reading.remove(id)
            && let Some(s) = self.reading_signed.get_mut(&t)
        {
            s.remove(id);
            if s.is_empty() {
                self.reading_signed.remove(&t);
            }
        }
        self.refused.forget(id);
    }
}

/// Names what the budget, new records and other arrivals free: the refused boxes to read again, and the pending
/// commits to examine again, those parked under what arrived (`Wake`). The start of
/// `Engine::reexamine`: costs what arrived and the commits parked under it.
pub(crate) fn wake(core: &mut Core) -> BTreeSet<CommitId> {
    let records = core.ix.held.take_records();
    let moved = core.ix.held.take_moved();
    // learned, by whatever path: loose no more; a carrier left carrying nothing gives something held
    for t in &records {
        for b in core.waits.loose.learned(t) {
            core.waits.carried.wrote_added(&b, true, true);
        }
    }
    let reread = refused_with_room(core, &records);
    let mut out = BTreeSet::new();
    // the pending commits parked under what arrived (`Wake`)
    let pend_on = &core.ix.pend_on;
    let mut keys: Vec<Wake> = records.iter().map(|t| Wake::Record(*t)).collect();
    if !moved.is_empty() || !records.is_empty() {
        keys.push(Wake::Moved);
    }
    if std::mem::take(&mut core.waits.open_due) {
        keys.push(Wake::Open);
    }
    keys.extend(std::mem::take(&mut core.waits.lists_moved).into_iter().map(Wake::Thing));
    let now = core.now().0;
    keys.extend(pend_on.range(Wake::At(0)..=Wake::At(now)).map(|(w, _)| *w));
    if std::mem::take(&mut core.waits.every_due) {
        out.extend(core.ix.pending.keys().copied());
    }
    // the commits whose write epoch was taken in, by whatever route (`Waits::epochs_due`)
    let mut waits = std::mem::take(&mut core.waits);
    out.extend(waits.epochs_due(|t, e| super::named_waits(core, t, e)));
    core.waits = waits;
    out.append(&mut core.waits.entered_due);
    for w in &keys {
        out.extend(pend_on.get(w).into_iter().flatten().copied());
    }
    out.retain(|c| core.ix.pending.contains_key(c));
    core.waits.reread_due.extend(reread);
    out
}

/// The refused commits the reading-only caps have room for now: per cap, its first in commit-id
/// order, as many as its room (`Refused`). A cap's room frees as its thing's epochs change (a
/// source applying, dropped or forgotten, an epoch checked, the thing's secrets lost) or as a
/// source author's chain comes (`records`): only those things' caps are looked at, so the work is
/// the room freed, never the commits refused. A record going frees no room (its author's sources
/// join the chainless authors' budget), and retention keeps a signer's record while a pending
/// commit it signed writes on a held thing (`retention::needed`), so nothing listed is left under
/// a budget gone; were it, that budget's room reads as unused and takes it to be listed again.
fn refused_with_room(core: &mut Core, records: &[Tid]) -> BTreeSet<CommitId> {
    let room = core.reading_room();
    let mut reread: BTreeSet<CommitId> = std::iter::from_fn(|| core.waits.refused.reading_cap.pop_first()).take(room).collect();
    let mut things = core.ix.secrets.take_written();
    things.extend(std::mem::take(&mut core.waits.reread_caps));
    for t in records {
        // a source author's chain moves its sources from the chainless authors' budget to its
        // own: the room it frees in the former is wherever that one refused
        if core.waits.reading_signed.contains_key(t) {
            things.extend(core.waits.refused.caps.iter().filter(|(_, m)| m.keys().any(|(_, c)| *c == osis_keys::Cap::Author(None))).map(|(a, _)| *a));
        }
        let chained = core.created(t).is_some();
        things.extend(core.waits.refused.rekey(t, chained));
    }
    for a in things {
        if !core.waits.refused.caps.contains_key(&a) {
            continue;
        }
        let mut e = core.ix.secrets.get(&a).cloned().unwrap_or_default();
        core.set_chainless(&mut e, None);
        let mut ids = core.waits.refused.take_room(&a, |r, cap| e.role(r).room(cap));
        if !ids.is_empty() {
            core.waits.reread_caps.insert(a);
        }
        reread.append(&mut ids);
    }
    reread
}

/// The commits reading-only secrets came from, after a load.
pub(crate) fn load_reading(core: &mut Core) {
    let from: BTreeSet<osis_keys::Unchecked> = core.ix.secrets.values().flat_map(|e| osis_keys::ROLES.iter().flat_map(|r| e.role(*r).epochs().flat_map(|(_, i)| i.sources().copied()).collect::<Vec<_>>()).collect::<Vec<_>>()).collect();
    for u in from {
        core.waits.read_from(u);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec/keys.md §9 (Reading-only secrets): a commit an author budget refused is listed under
    // the budget its signer has now: the chainless authors' while no chain of it is held, its own
    // once one is, and back once it goes; a cap gives its room to its lowest commits first.
    #[test]
    fn refusals_follow_the_signers_chain() {
        use osis_keys::Cap;
        let (a, x) = (Tid::from_bytes([1; 15]), Tid::from_bytes([2; 15]));
        let (c, d) = (CommitId([3; 32]), CommitId([4; 32]));
        let mut r = Refused::default();
        r.note(d, x, a, Role::Read, Cap::Author(None));
        r.note(c, x, a, Role::Read, Cap::Author(None));
        let only = |want: Cap| move |_: Role, cap: Cap| usize::from(cap == want);
        assert_eq!(r.rekey(&x, true), [a].into());
        assert!(r.clone().take_room(&a, only(Cap::Author(None))).is_empty());
        r.rekey(&x, false);
        assert_eq!(r.take_room(&a, only(Cap::Author(None))), [c].into(), "the lowest first");
        r.rekey(&x, true);
        assert_eq!(r.take_room(&a, only(Cap::Author(Some(x)))), [d].into());
        assert!(r.caps.is_empty() && r.of.is_empty() && r.signed.is_empty());
    }

    // spec/sync.md §2 Bounded input, no unbounded storage from peer input, spec/commits.md §4: what is remembered of unjudgeable
    // headers stays under its bound however many come.
    #[test]
    fn remembered_headers_are_bounded() {
        let mut w = Waits::default();
        for i in 0..MAX_REMEMBERED + 10 {
            let mut c = [0u8; 32];
            c[..8].copy_from_slice(&(i as u64).to_be_bytes());
            w.parts_await(CommitId(c), [Reason::UnknownCreated(Tid::from_bytes([2; 15]))].iter());
        }
        assert!(w.records_of.len() <= MAX_REMEMBERED);
        assert_eq!(w.on_record[&Tid::from_bytes([2; 15])].len(), w.records_of.len(), "the index follows");
    }
}
