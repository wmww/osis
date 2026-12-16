//! Secrets the engine holds (spec/keys.md §4, §9): epochs made by its own rotations (a thing
//! minted with its key among them: the node thing, its secrets nobody's but this store's) or
//! opened from `secrets.0`, kept in the store per thing; derived epochs, from the mint admin's;
//! a held link key's, from its seed; dedup secrets from creation records, and the `Secrets`
//! osis-commit asks for when building a commit.

use super::Core;
use osis_base::CommitId;
use crate::error::{Error, Result};
use osis_base::{CreationRecord, RecordLink, RecordChain, Role, Tid, Value};
use osis_crypto::{Epoch, Secret32, dedup_secret};
use osis_keys::{ThingEpochs, Alts, Name, Opener, Own, Provenance, ROLES, Unchecked};
use osis_schema::RawKey;
use osis_schema::core_types::{HistoryKey, Secrets};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use osis_base::memo::Memo;

crate::engine::group::derived! {
shared
/// Each thing's epochs as held.
pub(crate) struct Views {
    /// `Core::epochs` per thing.
    epochs_of: Memo<Tid, Option<Arc<osis_keys::ThingEpochs>>> = "epochs",
    /// `State::taken_roots` per thing.
    taken_roots_of: Memo<Tid, Arc<std::collections::BTreeSet<(Tid, osis_crypto::Epoch)>>> = "epochs: taken roots",
    /// `State::keyset_view` per thing.
    keyset_views: Memo<Tid, Arc<osis_keys::ThingEpochs>> = "epochs: keyset view",
    /// The holders of each thing sealed below their role for keys, with the cap
    /// (`rotation::members::seal_caps`).
    pub(crate) seal_caps: Memo<Tid, Arc<std::collections::BTreeMap<Tid, Option<osis_base::Role>>>> = "seal caps",
}
}

impl Core {

    /// The epochs of `tid`'s mint admin, which its derived epochs derive from (spec/keys.md §3
    /// Derived epochs); none for a thing minted with a key.
    pub(crate) fn base_epochs(&self, tid: &Tid) -> Option<Arc<ThingEpochs>> {
        self.epochs(&self.mint_admin(tid)?)
    }

    /// Opens what `secrets.0` of `thing` holds for this node or for things it holds secrets of
    /// (spec/keys.md §4 Boxes), `secrets` read as `read` says. Returns whether anything changed.
    /// `alts`: the live entries of history keys holding several (each tried).
    pub(crate) fn ingest_secrets(&mut self, thing: &Tid, secrets: &Secrets, read: SecretsRead<'_>, alts: &Alts) -> bool {
        self.ingest_noting_full(thing, secrets, read, alts).0
    }

    /// `ingest_secrets`, with the reading-only caps that refused a new epoch (a pending read's).
    pub(crate) fn ingest_noting_full(&mut self, thing: &Tid, secrets: &Secrets, read: SecretsRead<'_>, alts: &Alts) -> (bool, Vec<(Role, osis_keys::Cap)>) {
        let whole = matches!(read, SecretsRead::State);
        let (epochs, untaken, full) = self.ingest_view(thing, secrets, read, alts);
        self.note_untaken(thing, untaken, whole);
        let Some(epochs) = epochs else { return (false, full) };
        self.note_learned(thing, &epochs);
        self.ix.secrets.insert(*thing, epochs);
        (true, full)
    }

    /// Reading `thing`'s `secrets.0` gave `roles` otherwise than the node holds them, which its
    /// roles kept as they were (`ingest_view`): listed for `flows::retake`. `whole`: the state
    /// was read whole, so these are all it keeps out (none once the state goes).
    fn note_untaken(&mut self, thing: &Tid, roles: BTreeSet<Role>, whole: bool) {
        let was = self.ix.untaken.get(thing).cloned();
        let mut now = if whole { BTreeSet::new() } else { was.clone().unwrap_or_default() };
        now.extend(roles);
        if was.as_ref() == Some(&now) || was.is_none() && now.is_empty() {
            return;
        }
        match now.is_empty() {
            true => self.ix.untaken.remove(thing),
            false => self.ix.untaken.insert(*thing, now),
        };
    }

    /// Notes in `Work::learned` the epochs whose secret `thing`'s record comes to hold as `new`:
    /// for reading, or checked. O(`new`'s epochs), as the compare that found it changed.
    pub(crate) fn note_learned(&mut self, thing: &Tid, new: &ThingEpochs) {
        let before = self.ix.secrets.get(thing);
        let mut learned = Vec::new();
        for r in ROLES {
            let was = before.map(|b| b.role(r));
            for (e, _) in new.role(r).epochs() {
                let held = |re: Option<&osis_keys::RoleEpochs>| (re.and_then(|x| x.reading_secret(e)).is_some(), re.and_then(|x| x.secret(e)).is_some());
                let ((reading, checked), (had_reading, had_checked)) = (held(Some(new.role(r))), held(was));
                if reading && !had_reading || checked && !had_checked {
                    learned.push((r, *e));
                }
            }
        }
        if !learned.is_empty() {
            self.work.learned.entry(*thing).or_default().extend(learned);
        }
    }

    /// Sets on `e` the authors of its reading-only sources (and `also`) whose chain is not held
    /// here: they share one author budget (a claimed grant earns nothing: its `roles.0` part is
    /// as unverified as the boxes), judged by what is held now, whatever was when each source came.
    pub(crate) fn set_chainless(&self, e: &mut ThingEpochs, also: Option<Tid>) {
        let mut authors = e.source_authors();
        authors.extend(also);
        e.set_chainless(authors.into_iter().filter(|a| self.created(a).is_none()).collect());
    }

    /// Whether the reading-only budget has no room for `thing`, which holds nothing yet.
    pub(crate) fn reading_full(&self, thing: &Tid) -> bool {
        self.ix.secrets.get(thing).is_none_or(|e| !e.holds_any()) && self.ix.secrets.iter().filter(|(t, e)| *t != thing && Self::reading_only(e)).count() >= MAX_READING_THINGS
    }

    /// How many more things the reading-only budget takes.
    pub(crate) fn reading_room(&self) -> usize {
        MAX_READING_THINGS.saturating_sub(self.ix.secrets.values().filter(|e| Self::reading_only(e)).count())
    }

    /// Held through pending commits' reading-only secrets alone (what the budget bounds; one
    /// held while the node's role is undecided came from applied boxes).
    fn reading_only(e: &ThingEpochs) -> bool {
        ROLES.iter().all(|r| e.role(*r).held().next().is_none()) && ROLES.iter().any(|r| e.role(*r).epochs().any(|(_, i)| i.secret.is_some() && !i.reading.is_empty()))
    }

    /// What `ingest_secrets` would make of `thing`'s epochs, when it changes them, and the roles
    /// `rotation::may_take_role` kept as they were where the state says otherwise.
    pub(crate) fn ingest_view(&self, thing: &Tid, secrets: &Secrets, read: SecretsRead<'_>, alts: &Alts) -> (Option<ThingEpochs>, std::collections::BTreeSet<Role>, Vec<(Role, osis_keys::Cap)>) {
        let before = self.ix.secrets.get(thing);
        let unchecked = match read {
            SecretsRead::Pending(u) => Some(u),
            SecretsRead::State | SecretsRead::Keys(_) => None,
        };
        // a bounded number of things held through reading-only secrets alone
        if unchecked.is_some() && self.reading_full(thing) {
            return (None, Default::default(), Vec::new());
        }
        // an epoch whose history key the read stands for names and lists only what its live
        // entries there say once opened under its held secret (`open_histories` sets that below),
        // whether or not the node's roles give the role now
        let covers = |r: Role, e: &Epoch| match read {
            SecretsRead::State => true,
            SecretsRead::Keys(ks) => ks.contains(&osis_keys::aspects::history_key(r, e)),
            SecretsRead::Pending(_) => false,
        };
        let clear_covered = |re: &mut osis_keys::RoleEpochs, r: Role| {
            let covered: Vec<Epoch> = re.epochs().map(|(e, _)| *e).filter(|e| covers(r, e)).collect();
            for e in &covered {
                re.clear_history(e);
            }
        };
        let mut epochs = before.cloned().unwrap_or_default();
        // read whole, what the node computes while its role is undecided is computed afresh
        let whole = matches!(read, SecretsRead::State);
        if whole {
            epochs.drop_undecided();
        }
        for r in ROLES {
            clear_covered(epochs.role_mut(r), r);
        }
        let base = self.base_epochs(thing);
        if let Some(u) = unchecked {
            self.set_chainless(&mut epochs, Some(u.author));
        }
        // only a holder with a box here opens anything: not O(things known) per ingest
        let holders: std::collections::BTreeSet<Tid> = secrets.boxes.keys().chain(secrets.readers.keys()).map(|k| k.holder.0).filter(|t| t != thing).collect();
        // the public's boxes are open: every node reads them, holding nothing (spec/keys.md §4
        // Boxes), as far as `may_take_role` below lets the public's role give them
        // a holder opens by its view: a mint admin's derived epochs open the symmetric boxes
        // sealed at them (spec/keys.md §12 Seal), with no secrets of its own held
        let open = Arc::new(ThingEpochs::default());
        let openers: Vec<(Tid, Arc<ThingEpochs>)> = holders.iter().filter_map(|t| Some((*t, if t.is_public() { open.clone() } else { self.epochs(t)? }))).collect();
        // a held link key opens by its seed's secrets, held nowhere else
        let links: Vec<(Tid, ThingEpochs)> = holders.iter().filter_map(|t| Some((*t, self.link_key_epochs(t)?))).collect();
        for (m, e) in openers.iter().map(|(m, e)| (m, &**e)).chain(links.iter().map(|(m, e)| (m, e))) {
            let _ = osis_keys::ingest_with(thing, secrets, alts, &Opener { holder: *m, epochs: e }, &mut epochs, unchecked);
        }
        // with no box to open (a thing minted with a key: its secrets this store's alone), the
        // secrets held open its history boxes
        if openers.is_empty() && links.is_empty() {
            let _ = osis_keys::ingest_held(thing, secrets, alts, &mut epochs, unchecked);
        }
        // a node holds no secret of a thing it cannot read (spec/keys.md §15 Lost access): an applied
        // box gives a role's secrets only where the node's roles give them now
        // (`may_take_role`: reading, every role's; only sync, the sync secret), whatever the box
        // (a forgotten part rejoining, a late rotation, a holder's chain); a pending one's
        // are a grant's still to be judged, read until it is (`keys::forget_unchecked`). The role
        // keeps the secrets it held, and is read again once the node's roles give it
        // (`flows::retake`) wherever the state says otherwise: a box may apply before the grant
        // that makes it ours, or after the lowering to sync it survives. What its epochs' history
        // says is still the state's (cleared as above, opened from the secrets kept), as a
        // rebuild reads it: a held epoch's history may change meanwhile (an entry stripped,
        // another opened), and a record started again from derived epochs carries their base's.
        // Invariant: a history entry gives only earlier epochs of its own role, each naming its
        // epoch (osis-crypto refuses a later one), so what the history of a secret held before
        // this ingest gives is taken whatever the node's roles: a holder of that secret was given
        // every earlier epoch and roles secret its history lists.
        // Opened from those alone: a secret this ingest gave and the role does not keep (a box
        // concurrent with the node's removal) opens nothing, else a removed node takes the epochs
        // it was never boxed. A node that lost the role's secrets holds none to open from.
        // A box this node's own claim reached gives its secret also here, while it holds no grant
        // on `thing` of its holders (`rotation::claimed`): that secret opens the history too.
        // While the node's role on `thing` is undecided (spec/keys.md §15 Undecided), what its roles
        // do not give is held for reading only (`EpochInfo::undecided`): it opens role entries so a
        // pass can judge them, and proves opens; once a pass judged, it goes.
        let mut untaken = std::collections::BTreeSet::new();
        if unchecked.is_none() {
            let undecided = crate::rotation::undecided(self, thing);
            let claimed = crate::rotation::claimed::gives(self, thing);
            for r in ROLES.into_iter().filter(|r| !crate::rotation::may_take_role(self, thing, *r)) {
                let mut held = ThingEpochs::default();
                *held.role_mut(r) = before.map(|b| b.role(r).clone()).unwrap_or_default();
                if whole {
                    held.role_mut(r).drop_undecided();
                }
                clear_covered(held.role_mut(r), r);
                for (_, e) in claimed.into_iter().flatten().filter(|(q, _)| *q == r) {
                    if let Some(s) = epochs.role(r).get(e).and_then(|i| i.checked()) {
                        held.role_mut(r).set_secret(*e, s.clone());
                    }
                }
                let _ = osis_keys::open_histories(thing, secrets, alts, &mut held, None);
                let mut kept = std::mem::take(held.role_mut(r));
                if undecided {
                    for (e, i) in epochs.role(r).epochs() {
                        if let Some(x) = &i.secret {
                            kept.set_undecided_secret(*e, x.clone());
                        } else if let Some(x) = &i.roles {
                            kept.set_undecided_roles(*e, x.clone());
                        }
                    }
                }
                // listed only where an epoch whose secret either holds differs (epochs observed
                // without one are no access, and listing them would list every thing the node
                // cannot read); a secret a pending read gave for reading only is not held, and
                // goes once that commit is judged, so it counts as absent
                let new = epochs.role(r);
                if new.epochs().chain(kept.epochs()).any(|(e, _)| (new.secret(e).is_some() || kept.secret(e).is_some()) && new.get(e) != kept.get(e)) {
                    untaken.insert(r);
                }
                *epochs.role_mut(r) = kept;
            }
            if !undecided {
                epochs.drop_undecided();
            }
        }
        // a frozen epoch's history box is at a derived epoch: opened, in a scratch view, by the
        // derived secret (spec/keys.md §3 Derived epochs); the record keeps what it says (names,
        // listed epochs, floor), never the derived secret, which the view derives. A pending
        // commit's entries count for nothing here (spec/keys.md §9 Reading-only secrets), and
        // read alone they would overwrite what the state's say. Only an epoch whose history key
        // the read stands for (cleared above, so what it holds now is what its live entries say):
        // another's view entry is the record's own merged with what derivation adds, and written
        // back it would grow the record on every partial read and shrink again on a whole one
        if let (Some(b), None) = (&base, unchecked) {
            let mut scratch = epochs.clone();
            scratch.add_derived(b, thing, |_| false, |_| true);
            let _ = osis_keys::open_histories(thing, secrets, alts, &mut scratch, unchecked);
            for r in ROLES {
                for (e, i) in scratch.role(r).epochs() {
                    if i.derived.is_some() && covers(r, e) && epochs.role(r).get(e).is_some_and(|x| !x.rotations.is_empty()) && !i.names.is_empty() {
                        let into = epochs.role_mut(r).observe(*e);
                        into.names = i.names.clone();
                        into.supersedes = i.supersedes.clone();
                        into.floor = i.floor;
                    }
                }
            }
        }
        let full = epochs.take_full();
        epochs.set_chainless(Default::default());
        // a record already kept (its rotations noted) keeps what a frozen epoch's history box
        // says though no secret of it is held here: a holder through the mint admin derives them all
        let keep = epochs.holds_any() || before.is_some();
        ((keep && Some(&epochs) != before).then_some(epochs), untaken, full)
    }

    /// `ingest_secrets` over the entries of `thing`'s `secrets.0` state `st` that a change touched:
    /// the boxes keyed `boxes` and history boxes keyed `history` (key values), then the history
    /// box of every epoch with a secret held, repeatedly, as `open_histories` would reach them
    /// over the whole state. Boxes outside `boxes` were opened when they joined (an opener's new
    /// secrets reopen the boxes keyed to it, `flows::reopen_from`). O(touched entries +
    /// held epochs), not O(boxes). Returns whether anything new was learned.
    pub(crate) fn ingest_keyed(&mut self, thing: &Tid, st: &osis_crdt::Fragment, boxes: &[Value], history: &[Value]) -> bool {
        use osis_crdt::PathSeg;
        let mut s = Secrets::default();
        let mut alts = Alts::default();
        let read_box = |field: u64, k: &Value| st.at(&[PathSeg::Field(field), PathSeg::Key(k.clone())]).filter(osis_crdt::Fragment::present).and_then(|f| f.read()).and_then(|v| typed_as::<osis_schema::core_types::SecretBox>(&v, "box"));
        for k in boxes {
            let Some(bk) = typed_as::<osis_schema::core_types::BoxKey>(k, "box_key") else { continue };
            if let Some(b) = read_box(0, k) {
                s.boxes.insert(bk.clone(), b);
            }
            // a key's reader boxes, each tried (spec/keys.md §4 Reader boxes)
            if let Some(b) = read_box(crate::flows::READERS, k) {
                s.readers.insert(bk.clone(), b);
            }
            let live: Vec<osis_schema::core_types::SecretBox> = field_map(st, crate::flows::READERS).map(|m| m.live(k)).unwrap_or_default().into_iter().filter_map(|(_, f)| f.read().and_then(|v| typed_as(&v, "box"))).collect();
            if live.len() > 1 {
                alts.readers.insert(bk, live);
            }
        }
        let mut tried: std::collections::BTreeSet<osis_schema::core_types::HistoryKey> = std::collections::BTreeSet::new();
        let mut add = |s: &mut Secrets, alts: &mut Alts, k: &Value| -> bool {
            let Some(hk) = typed_as::<osis_schema::core_types::HistoryKey>(k, "history_key") else { return false };
            if !tried.insert(hk.clone()) {
                return false;
            }
            let Some(m) = field_map(st, 1) else { return false };
            let live: Vec<Vec<u8>> = m.live(k).into_iter().filter_map(|(_, f)| match f.read() {
                Some(Value::Bytes(b)) => Some(b),
                _ => None,
            }).collect();
            let Some(Value::Bytes(main)) = st.at(&[PathSeg::Field(1), PathSeg::Key(k.clone())]).filter(osis_crdt::Fragment::present).and_then(|f| f.read()) else { return false };
            if live.len() > 1 {
                alts.history.insert(hk.clone(), live);
            }
            s.history.insert(hk, main);
            true
        };
        for k in history {
            add(&mut s, &mut alts, k);
        }
        // the touched keys, each read whole (an absent one has no live entry now)
        let whole: std::collections::BTreeSet<HistoryKey> = history.iter().filter_map(|k| typed_as::<HistoryKey>(k, "history_key")).collect();
        // learned: the held epochs changed over the whole read (a step may undo an earlier one's
        // reading, so per-step changes do not say)
        let before = self.ix.secrets.get(thing).cloned();
        // the epochs a held secret opens, derived ones included (a frozen epoch's history box is
        // at a derived epoch, opened by the derived secret: its mint admin's epochs, learned
        // later, reach it here); each key added is read whole as a touched one
        let base = self.base_epochs(thing);
        loop {
            let read: std::collections::BTreeSet<HistoryKey> = whole.iter().cloned().chain(s.history.keys().cloned()).collect();
            self.ingest_secrets(thing, &s, SecretsRead::Keys(&read), &alts);
            let Some(e) = self.ix.secrets.get(thing) else { break };
            let mut view = e.clone();
            if let Some(b) = &base {
                view.add_derived(b, thing, |_| false, |_| true);
            }
            let candidates: Vec<Value> = ROLES
                .iter()
                .flat_map(|r| view.role(*r).epochs().filter(|(_, i)| i.secret.is_some()).map(|(ep, _)| osis_schema::Codec::to_value(&osis_keys::aspects::history_key(*r, ep))).collect::<Vec<_>>())
                .collect();
            let mut more = false;
            for k in &candidates {
                more |= add(&mut s, &mut alts, k);
            }
            if !more {
                break;
            }
        }
        self.ix.secrets.get(thing) != before.as_ref()
    }

}

impl crate::engine::State {
    /// The creation record of `tid`.
    pub fn created(&self, tid: &Tid) -> Option<&CreationRecord> {
        self.ix.held.created(tid)
    }

    pub(crate) fn dedup(&self, tid: &Tid) -> Option<Secret32> {
        self.created(tid).map(|r| dedup_secret(r.nonce()))
    }

    /// The steps up `tid`'s record chain through the held records (`osis_base::record_chain`).
    pub(crate) fn record_chain(&self, tid: &Tid) -> RecordChain<impl FnMut(&Tid) -> Option<RecordLink> + '_> {
        osis_base::record_chain(*tid, |t| self.created(t).map(CreationRecord::record_link))
    }

    /// The epochs this node holds of `tid` (spec/keys.md §9 Established and current): its record (opened boxes and history,
    /// its own rotations; a held link key's from its seed) with the epochs derived from its mint
    /// admin's (Derived epochs), established as what this node holds says. A function of what is
    /// held now (`memo`): nothing about establishment is stored or invalidated.
    ///
    /// One hop per memo entry: a held record's thing views its own inputs over its mint admin's
    /// memoized epochs, so a change reruns the things under what moved, one view each. Held
    /// records cannot loop (a record hashes to its tid). A thing whose record is not held takes
    /// the mint admin a found chain names, to pick the secrets tried on what arrives of it
    /// (spec/sync-opens.md §4 Wanted): those hints are a peer's word and may loop, so the unheld
    /// run up to the first held record is viewed in one run, cut at a repeat or past
    /// `MAX_CHAIN_DEPTH` (a found chain's bound on the wire), over that record's epochs unless
    /// its chain comes back through the hints.
    pub(crate) fn epochs(&self, tid: &Tid) -> Option<Arc<ThingEpochs>> {
        // the held run up to the first answer kept, computed from the top down: each computes
        // over a kept answer, so no computation nests more than one hop deep
        if self.key_views.epochs_of.held(tid).is_none() {
            let mut cold = Vec::new();
            let mut at = osis_base::memo::unrecorded(|| self.created(tid).and_then(CreationRecord::mint_admin));
            while let Some(m) = at.filter(|m| self.key_views.epochs_of.held(m).is_none()) {
                cold.push(m);
                at = osis_base::memo::unrecorded(|| self.created(&m).and_then(CreationRecord::mint_admin));
            }
            for m in cold.iter().rev() {
                self.key_views.epochs_of.get(m, || self.epochs_hop(m));
            }
        }
        self.key_views.epochs_of.get(tid, || self.epochs_hop(tid))
    }

    /// `epochs` computed: `tid`'s view over its mint admin's epochs (`epochs`); for a thing whose
    /// record is not held, the found run's views from its first held record down.
    fn epochs_hop(&self, tid: &Tid) -> Option<Arc<ThingEpochs>> {
        if let Some(c) = self.created(tid) {
            let base = c.mint_admin().and_then(|m| self.epochs(&m));
            return self.view_epochs(tid, base.as_deref()).map(Arc::new);
        }
        let up = |t: &Tid| match self.created(t) {
            Some(c) => c.mint_admin(),
            None => self.found.above(t),
        };
        let mut run = vec![*tid];
        let mut top = None;
        while let Some(m) = run.last().and_then(up) {
            if self.created(&m).is_some() {
                top = Some(m);
                break;
            }
            if run.contains(&m) || run.len() > osis_base::format::MAX_CHAIN_DEPTH {
                break;
            }
            run.push(m);
        }
        // a held record above whose chain comes back (through more hints) derives nothing here:
        // its epochs would read these
        let mut seen: std::collections::BTreeSet<Tid> = run.iter().copied().collect();
        let mut at = top;
        while let Some(m) = at {
            if !seen.insert(m) {
                top = None;
                break;
            }
            at = up(&m);
        }
        let mut base = top.and_then(|m| self.epochs(&m));
        for t in run.iter().rev() {
            base = self.view_epochs(t, base.as_deref()).map(Arc::new);
        }
        base
    }

    fn view_epochs(&self, tid: &Tid, base: Option<&ThingEpochs>) -> Option<ThingEpochs> {
        // counted: tests read how many views a change reruns
        osis_base::costs::count("epochs: view", 1);
        let record = self.link_key_epochs(tid).or_else(|| self.ix.secrets.get(tid).cloned());
        if record.is_none() && base.is_none() {
            return None;
        }
        Some(self.settle_view(tid, record.unwrap_or_default(), base))
    }

    /// The view of `tid`, a thing up a write's derivation list that this node holds no view of
    /// (none of its secrets: its rotation commits reach it as certificates of the thing below),
    /// over its held keysets alone, judged as any view (`settle_view`), kept while what it read
    /// stands (`keyset_views`).
    pub(crate) fn keyset_view(&self, tid: &Tid) -> Arc<ThingEpochs> {
        self.key_views.keyset_views.get(tid, || {
            // scale checks: judged once per change of what it reads
            osis_base::costs::count("epochs: keyset view judged", 1);
            let mut e = ThingEpochs::default();
            for (r, k, _) in self.keysets_noted(tid) {
                e.role_mut(r).observe(k);
            }
            Arc::new(self.settle_view(tid, e, None))
        })
    }

    /// `apply::taken_roots` of `tid` over the held views (`epochs`), kept while what it read
    /// stands (`taken_roots_of`): a write's epoch judged by a lookup, not a walk of every epoch.
    pub(crate) fn taken_roots(&self, tid: &Tid) -> Arc<std::collections::BTreeSet<(Tid, osis_crypto::Epoch)>> {
        self.key_views.taken_roots_of.get(tid, || Arc::new(crate::apply::taken_roots(&|x| self.epochs(x), &|x| self.created(x).and_then(|r| r.mint_admin()), tid)))
    }

    /// `e`, the epochs of `tid` this node holds a record of, judged: derived from `base` (the
    /// mint admin's), boxed, listed, waiting, established, taken in, floored.
    fn settle_view(&self, tid: &Tid, mut e: ThingEpochs, base: Option<&ThingEpochs>) -> ThingEpochs {
        // each role derived or boxed (spec/keys.md §3 Derived and boxed roles): a derived one's
        // epochs follow the mint admin's at every node; a boxed one's are its own (its derived
        // epochs not current but where frozen, a frozen keyset counting in each commit giving a
        // holder other than the mint admin the role)
        let lapsed = |r: Role| !self.record_grant_gives(tid, r) && !self.record_grant_leaving(tid, r);
        if let Some(b) = base {
            e.add_derived(b, tid, lapsed, |r| crate::rotation::may_derive(self, tid, r));
        }
        let boxed: BTreeMap<Role, BTreeSet<CommitId>> = ROLES.into_iter().filter_map(|r| Some((r, crate::rotation::role_boxed(self, tid, r)?))).collect();
        e.settle_boxed(|r| boxed.contains_key(&r), |r, c| boxed.get(&r).is_some_and(|by| by.contains(c)));
        // what each held keyset lists, its commit's parts held or not
        for (r, k, v) in self.keysets_noted(tid) {
            e.role_mut(r).set_listed(&k, v.lists.clone());
        }
        // an epoch whose keyset is not taken in here establishes nothing yet
        crate::rotation::members::set_waiting(self, tid, &mut e);
        e.establish(&self.names_held(tid));
        // with no epoch of the mint admin held, frozen epochs are superseded alike
        e.settle_derived();
        e.settle_taken();
        crate::rotation::floors::set(self, tid, &mut e);
        e
    }

    /// The epochs of held link key `t`, from its seed (spec/crypto.md §3).
    pub(crate) fn link_key_epochs(&self, t: &Tid) -> Option<ThingEpochs> {
        self.link_keys.get(t).and_then(|k| k.link_epochs())
    }

    /// Whether `tid`'s record grant stands at `r` or above (spec/keys.md §9 Established and
    /// current: else its derived epochs of `r` are not current). The mint admin destroyed or
    /// un-made, it stands nowhere (Holders, Destroyed; §1 Actors).
    pub(crate) fn record_grant_gives(&self, tid: &Tid, r: Role) -> bool {
        let Some(m) = self.mint_admin(tid) else { return false };
        !self.destroyed(&m) && !self.unmade(&m) && self.grant_holders(tid).iter().any(|(h, role)| *h == m && *role >= r)
    }

    /// Whether `tid`'s record grant was lowered below `r` by an own self-removal sync waits on
    /// (`waits::held::wait_if_own`), this node not one that may rotate `r` of `tid`: its derived
    /// epochs of `r` stay current here until that commit is out (spec/keys.md §15 Own
    /// self-removal), so the node logs that very commit under them and keeps its units open.
    /// Invariant (convergence): a removal of the record grant, which no rotation carries, reaches
    /// the holders through the mint admin, who learn from it alone that they hold the thing no
    /// more. Who writes it: the self-removal is the node's own (made here, signed as an own thing,
    /// or of a thing its own things administer); a removed node forges none of these.
    pub(crate) fn record_grant_leaving(&self, tid: &Tid, r: Role) -> bool {
        let Some(m) = self.mint_admin(tid) else { return false };
        !crate::rotation::may_rotate(self, &self.tid(), tid).contains(&r) && crate::rotation::own_leave_waits(self, tid, &m)
    }

    /// What this node holds for judging the names of `thing`'s epochs (spec/keys.md §6 Names).
    pub(crate) fn names_held(&self, thing: &Tid) -> NamesHeld<'_> {
        NamesHeld { core: self, thing: *thing, logs: std::cell::OnceCell::new() }
    }
}

/// What a `secrets.0` read handed to `Core::ingest_secrets` stands for.
#[derive(Clone, Copy)]
pub(crate) enum SecretsRead<'a> {
    /// The applied valid state, whole: what each epoch's history box says is read from it anew.
    State,
    /// Entries of the applied valid state, each history key it holds with every live entry;
    /// what these keys say is read anew (one it lacks has no live entry), others are left.
    Keys(&'a std::collections::BTreeSet<HistoryKey>),
    /// A pending commit's boxes: what they open is kept for reading only (spec/keys.md §9 Established and current).
    Pending(Unchecked),
}

/// The names a node holds (spec/keys.md §6 Names) for epochs of `thing`: applied commits, and the
/// roles the authors of its rotation commits hold now.
pub(crate) struct NamesHeld<'c> {
    core: &'c crate::engine::State,
    thing: Tid,
    /// Each holder's grant on the thing as this node holds it, read once (`departures::grant_logs`).
    logs: std::cell::OnceCell<std::collections::BTreeMap<Tid, osis_keys::GrantLog>>,
}

impl NamesHeld<'_> {
    /// Whether `who` holds `r` on the thing now, for keys (`rotation::members::role_for_keys`:
    /// every `until` disregarded, through holders with key access).
    fn holder(&self, who: &Tid, r: Role) -> bool {
        crate::rotation::members::role_for_keys(self.core, self.core.timelines(), who, &self.thing) >= Some(r)
    }

    /// Commit `c` is applied here with what its grant writes end: no reset of it names an entry
    /// whose creation is not held (spec/permissions.md §2.1; such a commit applies none of its grant
    /// writes, `apply::validity`). Invariant: a met name is a departure this node holds whole,
    /// so it never boxes a holder an epoch's rotator saw depart into that epoch: a finalize held
    /// without the write it ends removes nobody here, yet its rotation would count.
    fn resolved(&self, c: &CommitId) -> bool {
        !self.core.ix.unresolved.contains(c)
    }

    /// Some grant write of commit `c` on `holder`'s grant on the thing applies here.
    fn applies(&self, c: &CommitId, holder: &Tid) -> bool {
        let Some(tl) = self.core.timelines().get(&self.thing) else { return false };
        tl.role_commit(c).is_some_and(|mc| {
            mc.ops.iter().enumerate().any(|(i, op)| op.target == self.thing && op.holder == osis_base::Holder::Thing(*holder) && tl.is_applied(&osis_perm::WriteId(*c, i as u32)))
        })
    }

    /// The held grant writes on the thing of the commit at `key` (on `holder`'s grant, or on any)
    /// all fit here (`GrantWrite::fits`: apply, or would over some grant before them; only
    /// their author's authority is judged), and there is one.
    fn fits(&self, key: &osis_keys::Key, holder: Option<&Tid>) -> bool {
        let logs = self.logs.get_or_init(|| self.core.timelines().on(&self.thing).map(|on| crate::rotation::departures::grant_logs(self.core, &on, &self.thing)).unwrap_or_default());
        let mut ws = logs.iter().filter(|(m, _)| holder.is_none_or(|h| h == *m)).flat_map(|(_, l)| l.writes.iter()).filter(|w| w.key == *key).peekable();
        ws.peek().is_some() && ws.all(|w| w.fits)
    }
}

impl osis_keys::Held for NamesHeld<'_> {
    /// Applied: the commit held with its `roles.0` part on the thing, if it has one (a copy of
    /// some of it, a certificate copy or another unit's parts, may lack the write), and
    /// `resolved`; then judged as its rotator judged it: an applied name only while its write
    /// on its holder's grant fits here (`GrantWrite::fits`: applies, or would over some grant
    /// before it: a finalize of a grant renewed since is met), a void name only while that
    /// write applies nothing here.
    ///
    /// Invariant: a node using the epoch judges each named write as its rotator did, so it
    /// never holds a holder above what the rotator held it at on the word of a write judged
    /// otherwise (a re-seal included): the rotator's names hold every write they pin, but not
    /// what voided one, or what voided the write voiding a lowering (a lowering of its author
    /// on a holder it wrote through, an audit).
    fn met(&self, n: &Name) -> bool {
        let applied = self.core.ix.commits.get(&n.key.commit).is_some_and(|m| {
            m.header.aspect_index(&self.thing, "roles.0").is_none_or(|ai| !m.missing(ai))
        });
        applied && self.resolved(&n.key.commit) && if n.void { !self.applies(&n.key.commit, &n.holder) } else { self.fits(&n.key, Some(&n.holder)) }
    }
    /// The author of held commit `c` holds `r` on the thing now, for keys (`holder`).
    ///
    /// Invariant: what covers a departure is its rotator's word, and a rotator's word counts
    /// only while it holds the role (spec/keys.md §10, covers). A rotator lowered below `r`
    /// after rotating has a departure of its own that its epochs of `r` do not name (directly,
    /// or as the rotator of a current epoch when its role ran through a holder,
    /// `rotation::departures`), so `r` is due for rotation anyway: this costs honest flows
    /// nothing. A leaver's rotation (backdated,
    /// or in its self-removal) and its entries at others' epochs cover nothing, and an entry
    /// nobody's keyset commits to is nobody's.
    fn holds(&self, node: &Tid, r: Role) -> bool {
        self.holder(node, r)
    }
    /// A held valid keyset of `e` (`Indexes::keysets`, from valid `keys.0` bodies, rotation
    /// commits and snapshots alike) publishes `digest` by an author holding `r` now.
    fn publishes(&self, r: Role, e: &Epoch, digest: &osis_keys::NamesDigest) -> bool {
        self.core.ix.keysets.get(&(self.thing, r, *e)).is_some_and(|k| k.names.iter().any(|(d, author)| d == digest && self.holder(author, r)))
    }
    /// The role commit by `own`'s `ts` and author among the held `roles.0` deltas of the thing,
    /// resolved, its grant writes on the thing each fitting here (`NamesHeld::fits`, as for
    /// an applied name): an entry naming its own rotation commit is met only beside that commit's
    /// grant writes, so a snapshot keying the epoch establishes it only once they are held. The mark
    /// is predictable by its author, which forges nothing by it: coverage never reads it.
    fn departed(&self, own: &Own) -> bool {
        let Ok(roles) = osis_base::Ak::new("roles.0") else { return false };
        let Some(set) = self.core.ix.by_aspect.get(&(self.thing, roles)) else { return false };
        let ts = osis_base::Ts::from_u64(own.ts).unwrap_or_default();
        set.range((ts, CommitId([0; 32]))..=(ts, CommitId([0xff; 32]))).any(|(_, c)| {
            self.core.ix.commits.get(c).is_some_and(|m| m.view.author == own.author && m.view.kind.is_role() && m.header.blind == own.blind) && self.resolved(c) && self.fits(&osis_keys::Key { ts: own.ts, node: own.author, commit: *c }, None)
        })
    }
    fn marks(&self, own: &Own, key: &osis_keys::Key) -> bool {
        self.core.ix.commits.get(&key.commit).is_some_and(|m| own.is_of(key, &m.header.blind))
    }
}

/// What a commit build asks for (osis-commit `Secrets`).
pub struct CommitSecrets<'c> {
    pub core: &'c Core,
    /// Creation records of things the commit creates.
    pub created: &'c crate::engine::write::Creates,
    /// What a role commit gives of each thing's sync epochs (`write::role_epoch`).
    pub gives: Option<&'c BTreeMap<Tid, crate::engine::write::Gives>>,
}

/// Whether this node waits for a `retention^.0` setting on `t` while it holds none valid: a held
/// header lists a valid part there not received yet (a record that came as a certificate with its
/// creating commit as a header only), and no complete pass of `t`'s units begun after this
/// node started waiting ended without it (`waits::missing`). What it writes is written under the
/// setting (expiry, a fire's keep, a removal's `retain`, spec/history.md §3 The setting, Waiting
/// for it), so it waits for it rather than judge the setting absent, until such a pass.
pub(crate) fn awaits_setting(core: &crate::engine::State, t: &Tid) -> bool {
    crate::waits::missing::waiting(core, t) && crate::apply::validity::settings(core, t).is_empty()
}

/// `role` on `t` as this node can use it now (spec/history.md §3 The setting): a write or admin
/// role counts as read while this node waits for `t`'s setting ([`awaits_setting`]), as it
/// writes nothing on `t` before. The one rule for every local call
/// that needs a role (a content write, a grant, a removal, a link, `Osis::role_on`), so each
/// fails `Permission` alike meanwhile; never for judging a received commit.
pub(crate) fn usable_role(st: &crate::engine::State, t: &Tid, role: Option<Role>) -> Option<Role> {
    match role {
        Some(r) if r >= Role::Write && awaits_setting(st, t) => Some(Role::Read),
        r => r,
    }
}

/// `who`'s role on `t` now (`Core::role_now`) as this node can use it ([`usable_role`]).
pub(crate) fn usable_role_now(st: &crate::engine::State, who: &Tid, t: &Tid) -> Option<Role> {
    usable_role(st, t, st.role_now(who, t))
}

impl crate::Engine {
    /// [`usable_role`]: `role` on `t` as this node can use it now.
    pub fn usable_role(&self, t: &Tid, role: Option<Role>) -> Option<Role> {
        self.judged(|st| usable_role(st, t, role))
    }
}

/// Secrets for a commit a test builds by hand (`Engine::hand_secrets`): each given thing's
/// dedup secret.
#[doc(hidden)]
#[derive(Clone, Default)]
pub struct HandSecrets {
    dedup: BTreeMap<Tid, Secret32>,
    /// The epoch the engine would write each given thing under (`write::write_epoch`).
    epochs: BTreeMap<Tid, osis_commit::WriteEpoch>,
    /// The dedup secret of a thing given no record (its part sent header only).
    pub unknown: Option<Secret32>,
}

impl osis_commit::Secrets for HandSecrets {
    fn dedup(&self, tid: &Tid) -> Option<Secret32> {
        self.dedup.get(tid).or(self.unknown.as_ref()).cloned()
    }
    /// The engine's own for a given thing it holds epochs of, else epoch zero (named by no secret).
    fn write_epoch(&self, tid: &Tid) -> Option<osis_commit::WriteEpoch> {
        Some(self.epochs.get(tid).cloned().unwrap_or(osis_commit::WriteEpoch { epoch: osis_crypto::Epoch::ZERO, chain: Vec::new() }))
    }
    /// The epoch zero (named by no secret): a hand-built role commit is never logged by its writer.
    fn role_epoch(&self, _: &Tid) -> Option<osis_commit::WriteEpoch> {
        Some(osis_commit::WriteEpoch { epoch: osis_crypto::Epoch::ZERO, chain: Vec::new() })
    }
}

impl crate::Engine {
    /// [`HandSecrets`] for the things of `records`.
    #[doc(hidden)]
    pub fn hand_secrets(&self, records: &[CreationRecord]) -> HandSecrets {
        let none = crate::engine::write::Creates::new();
        let epochs = records.iter().filter_map(|r| Some((r.tid(), crate::engine::write::write_epoch(&self.core, &none, &r.tid())?))).collect();
        HandSecrets { dedup: records.iter().map(|r| (r.tid(), dedup_secret(r.nonce()))).collect(), epochs, unknown: None }
    }
}

impl osis_commit::Secrets for CommitSecrets<'_> {
    fn dedup(&self, tid: &Tid) -> Option<Secret32> {
        self.core.dedup(tid).or_else(|| self.created.get(tid).map(|r| dedup_secret(r.nonce())))
    }
    fn write_epoch(&self, tid: &Tid) -> Option<osis_commit::WriteEpoch> {
        crate::engine::write::write_epoch(self.core, self.created, tid)
    }
    fn role_epoch(&self, tid: &Tid) -> Option<osis_commit::WriteEpoch> {
        crate::engine::write::role_epoch(self.core, self.created, tid, self.gives.and_then(|g| g.get(tid)))
    }
}

// ---- local encoding of held epochs (local records `k/` + thing)

/// Persisted: what establishment is computed from (rotation commits, snapshot, names) and the
/// directly set `Fixed` provenance; `Rotated` and `Derived` are never stored (`Core::epochs`).
pub(crate) fn encode_epochs(a: &ThingEpochs) -> Vec<u8> {
    let sources = |s: &std::collections::BTreeSet<Unchecked>| Value::List(s.iter().map(|u| Value::List(vec![Value::Bytes(u.author.as_bytes().to_vec()), Value::Bytes(u.commit.0.to_vec())])).collect());
    let roles = ROLES
        .iter()
        .map(|r| {
            Value::List(
                a.role(*r)
                    .epochs()
                    .map(|(e, i)| {
                        let fixed = i.established == Some(Provenance::Fixed);
                        Value::List(vec![
                            e.to_wire(),
                            Value::List(i.rotations.iter().map(|(c, l)| encode_listed(c, l)).collect()),
                            Value::List(i.snapshots.iter().map(|c| Value::Bytes(c.0.to_vec())).collect()),
                            Value::List(i.names.iter().map(osis_keys::Names::to_value).collect()),
                            Value::Bool(fixed),
                            Value::List(i.supersedes.iter().map(Epoch::to_wire).collect()),
                            Value::List(i.secret.iter().map(|s| Value::Bytes(s.expose().to_vec())).collect()),
                            sources(&i.reading),
                            Value::List(i.floor.iter().map(|f| Value::Int(i64::try_from(*f).unwrap_or(i64::MAX))).collect()),
                            Value::List(i.roles.iter().map(|s| Value::Bytes(s.expose().to_vec())).collect()),
                            sources(&i.roles_reading),
                            Value::Bool(i.undecided),
                        ])
                    })
                    .collect(),
            )
        })
        .collect();
    osis_base::encode(&Value::List(roles))
}

/// A rotation commit of an epoch and what its keyset lists, as `encode_epochs` keeps it.
fn encode_listed(c: &CommitId, l: &osis_keys::Listed) -> Value {
    let frozen = l.frozen.iter().map(Epoch::to_wire).collect();
    Value::List(vec![Value::Bytes(c.0.to_vec()), Value::List(l.epochs.iter().map(Epoch::to_wire).collect()), Value::List(frozen)])
}

/// Most things this node holds through reading-only secrets alone (local policy: pending
/// commits naming made-up things cannot grow it without bound).
pub(crate) const MAX_READING_THINGS: usize = 64;

/// The live entries of keys holding several in a `secrets.0` state (`osis_keys::Alts`): history
/// keys put by different writers, reader box keys put by different holders. Readers try each, so
/// a newer entry does not hide the genuine one.
pub(crate) fn secrets_alts_of(f: &osis_crdt::Fragment) -> Alts {
    let mut out = Alts::default();
    if let Some(m) = field_map(f, 1) {
        for (k, v) in live_by_key(m, |v| match v {
            Value::Bytes(b) => Some(b),
            _ => None,
        }) {
            if let Ok(k) = <osis_schema::core_types::HistoryKey as osis_schema::Codec>::from_value(&k) {
                out.history.insert(k, v);
            }
        }
    }
    if let Some(m) = field_map(f, crate::flows::READERS) {
        for (k, v) in live_by_key(m, |v| typed_as::<osis_schema::core_types::SecretBox>(&v, "box")) {
            if let Some(k) = typed_as::<osis_schema::core_types::BoxKey>(&k, "box_key") {
                out.readers.insert(k, v);
            }
        }
    }
    out
}

/// Per key of map `m` holding several live entries, what `read` makes of each.
fn live_by_key<T>(m: &osis_crdt::Map, read: impl Fn(Value) -> Option<T>) -> Vec<(Value, Vec<T>)> {
    let mut by_key: std::collections::BTreeMap<Value, Vec<T>> = std::collections::BTreeMap::new();
    for (_, _, k, frag) in m.entries() {
        if let (Some(k), Some(v)) = (k, frag.and_then(osis_crdt::Fragment::read).and_then(&read)) {
            by_key.entry(k.clone()).or_default().push(v);
        }
    }
    by_key.into_iter().filter(|(_, v)| v.len() > 1).collect()
}

/// Field `id`'s map of a `secrets.0` state.
pub(crate) fn field_map(f: &osis_crdt::Fragment, id: u64) -> Option<&osis_crdt::Map> {
    use osis_crdt::{Encoding, Fragment, SlotRef};
    let Some(SlotRef::Frag(Fragment::Struct(st))) = f.slot(Encoding::Struct) else { return None };
    match st.field(id)?.slot(Encoding::Map)? {
        SlotRef::Frag(Fragment::Map(m)) => Some(m),
        _ => None,
    }
}

/// A core-schema value typed as the named type.
pub(crate) fn typed_as<T: osis_schema::Codec>(v: &Value, name: &str) -> Option<T> {
    let v = osis_schema::typed_read(osis_schema::core_schema(), v, &osis_schema::Type::Named(name.into(), Vec::new())).ok()?;
    T::from_value(&v).ok()
}

/// The keys of the box and history-box entries a `secrets.0` delta (or snapshot) writes; `None`
/// when it writes the value, a field or a map whole (a reset): then every entry may change.
pub(crate) fn touched_keys(delta: &osis_crdt::Fragment) -> Option<(Vec<Value>, Vec<Value>)> {
    use osis_crdt::{Encoding, Fragment, SlotRef};
    if !delta.is_plain_struct() {
        return None;
    }
    let Some(SlotRef::Frag(Fragment::Struct(st))) = delta.slot(Encoding::Struct) else { return None };
    let mut out = (Vec::new(), Vec::new());
    for id in [0, 1, crate::flows::READERS] {
        let keys = if id == 1 { &mut out.1 } else { &mut out.0 };
        let Some(f) = st.field(id) else { continue };
        let Some(SlotRef::Frag(Fragment::Map(m))) = f.slot(Encoding::Map) else { return None };
        if f.has_reset() {
            return None;
        }
        keys.extend(m.entries().filter_map(|(_, _, k, _)| k.cloned()));
    }
    Some(out)
}

pub(crate) fn decode_epochs(b: &[u8]) -> Result<ThingEpochs> {
    let bad = || Error::Corrupt("epochs");
    let lim = osis_base::Limits::new(16, b.len());
    let Value::List(roles) = osis_base::decode(b, &lim).map_err(|_| bad())? else { return Err(bad()) };
    let commit = |c: &[u8]| c.try_into().map(CommitId).map_err(|_| bad());
    let mut a = ThingEpochs::default();
    for (r, items) in ROLES.iter().zip(roles) {
        let Value::List(items) = items else { return Err(bad()) };
        for it in items {
            let Value::List(f) = it else { return Err(bad()) };
            let [e, Value::List(rotations), Value::List(snapshots), Value::List(names), Value::Bool(fixed), Value::List(sup), Value::List(sec), Value::List(reading), Value::List(floor), Value::List(roles), Value::List(roles_reading), Value::Bool(undecided)] = f.as_slice() else { return Err(bad()) };
            let e = Epoch::from_wire(e).map_err(|_| bad())?;
            let info = a.role_mut(*r).observe(e);
            for x in rotations {
                let Value::List(x) = x else { return Err(bad()) };
                let [Value::Bytes(c), Value::List(list), Value::List(frozen)] = x.as_slice() else { return Err(bad()) };
                let c = commit(c)?;
                let listed = osis_keys::Listed {
                    epochs: list.iter().map(|s| Epoch::from_wire(s).map_err(|_| bad())).collect::<Result<_>>()?,
                    frozen: match frozen.as_slice() {
                        [] => None,
                        [e] => Some(Epoch::from_wire(e).map_err(|_| bad())?),
                        _ => return Err(bad()),
                    },
                };
                info.rotations.insert(c, listed);
            }
            for c in snapshots {
                let Value::Bytes(c) = c else { return Err(bad()) };
                info.snapshots.insert(commit(c)?);
            }
            for n in names {
                info.names.insert(osis_keys::Names::from_value(n).ok_or_else(bad)?);
            }
            info.established = fixed.then_some(Provenance::Fixed);
            for s in sup {
                info.supersedes.insert(Epoch::from_wire(s).map_err(|_| bad())?);
            }
            let secret = |v: &Value| match v {
                Value::Bytes(s) => Ok(Secret32::from_bytes(s.as_slice().try_into().map_err(|_| bad())?)),
                _ => Err(bad()),
            };
            if let [s] = sec.as_slice() {
                info.secret = Some(secret(s)?.into());
            }
            if let [f] = floor.as_slice() {
                info.floor = Some(f.as_uint().ok_or_else(bad)?);
            }
            if let [s] = roles.as_slice() {
                info.roles = Some(secret(s)?);
            }
            let source = |c: &Value| -> Result<Unchecked> {
                let Value::List(c) = c else { return Err(bad()) };
                let [Value::Bytes(author), Value::Bytes(id)] = c.as_slice() else { return Err(bad()) };
                let author = Tid::from_bytes(author.as_slice().try_into().map_err(|_| bad())?);
                Ok(Unchecked { author, commit: commit(id)? })
            };
            info.reading = reading.iter().map(source).collect::<Result<_>>()?;
            info.roles_reading = roles_reading.iter().map(source).collect::<Result<_>>()?;
            info.undecided = *undecided;
            if (!info.reading.is_empty() && info.secret.is_none()) || (!info.roles_reading.is_empty() && info.roles.is_none()) || (info.undecided && info.secret.is_none() && info.roles.is_none()) {
                return Err(bad());
            }
        }
    }
    Ok(a)
}

/// The typed `secrets.0` of a state value, if it reads as one. A map field never written (a
/// rotation that boxed nobody, a grant that carried no history box) reads as empty: the node
/// otherwise lost every box and history box of the thing.
pub(crate) fn secrets_value(v: &Value) -> Option<Secrets> {
    let mut v = v.clone();
    if let Value::Map(m) = &mut v {
        // boxes, history, readers (`flows::READERS`)
        for f in [0, 1, 2] {
            if !m.contains_key(&Value::Int(f)) {
                m.insert(Value::Int(f), Value::Map(Default::default()));
            }
        }
    }
    osis_schema::core_types::SECRETS.decode(&v).ok()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    // spec/keys.md §9 Established and current: a secret learned only from a pending or invalid commit stays reading-only
    // across a restart (the mark is persisted with the epochs, never re-inferred); what
    // establishment is computed from round-trips.
    #[test]
    fn reading_only_mark_persists() {
        let mut a = ThingEpochs::default();
        let (e1, e2) = (Epoch::new(1, [1; 32]).unwrap(), Epoch::new(2, [2; 32]).unwrap());
        a.read.set_secret(e1, Secret32::from_bytes([1; 32]));
        a.read.set_established(e1, Provenance::Fixed);
        let from = |n: u8| Unchecked { author: Tid::from_bytes([n; 15]), commit: osis_base::CommitId([n; 32]) };
        a.read.set_reading_secret(e2, Secret32::from_bytes([2; 32]), from(1));
        a.read.set_reading_secret(e2, Secret32::from_bytes([2; 32]), from(2));
        a.read.set_rotation(e2, osis_base::CommitId([9; 32]), std::collections::BTreeSet::from([Epoch::new(1, [3; 32]).unwrap()]));
        let k = |n: u8| osis_keys::Key { ts: u64::from(n), node: Tid::from_bytes([n; 15]), commit: osis_base::CommitId([n; 32]) };
        a.read.set_snapshot(e2, osis_base::CommitId([8; 32]));
        a.read.set_history(e2, [osis_keys::Names { list: [Name::void(k(5), Tid::from_bytes([6; 15]))].into(), departs: Some(Own { ts: 7, author: Tid::from_bytes([7; 15]), blind: [0; 16] }) }].into(), [Epoch::new(1, [4; 32]).unwrap()], None);
        let b = decode_epochs(&encode_epochs(&a)).unwrap();
        assert_eq!(b, a);
        assert!(b.read.is_reading_only(&e2) && b.read.secret(&e2).is_none());
        assert_eq!(b.read.newest_held().map(|x| x.0), Some(e1));
    }

    // spec/keys.md §9 Established and current (Established: some live entry opened under its secret; Supersedes: what
    // its history box lists): a whole read of the state leaves an epoch only what its live
    // entries say under its held secret. A record seeded with names and a list (a derived view)
    // at an epoch whose key the state holds but whose secret is not held keeps neither.
    #[test]
    fn whole_read_keeps_only_what_live_entries_say() {
        let mut lp = crate::local_peer::LocalPeer::fresh(1, osis_base::Time(1_700_000_000_000));
        // a thing the node reads (its mint admin): boxes give it secrets (`rotation::may_take_role`)
        let e = &mut lp.peers[0].engine;
        let mut m = crate::Mutation::new();
        let me = e.tid();
        let thing = e.new_thing(&mut m, me);
        m.set(thing, &osis_base::Ak::new("x:a.0").unwrap(), &osis_base::Value::Int(1)).unwrap();
        e.commit(m).unwrap().unwrap();
        let (held, unheld) = (Epoch::new(1, [1; 32]).unwrap(), Epoch::new(2, [2; 32]).unwrap());
        let mut seed = ThingEpochs::default();
        seed.read.set_secret(held, Secret32::from_bytes([1; 32]));
        let n = osis_keys::Names { list: [Name::applied(osis_keys::Key { ts: 1, node: thing, commit: osis_base::CommitId([1; 32]) }, thing)].into(), departs: None };
        seed.read.set_history(unheld, [n].into(), [held], None);
        lp.peers[0].engine.checks.poked = true;
        let core = &mut lp.peers[0].engine.core;
        core.ix.secrets.insert(thing, seed);
        let mut secrets = Secrets::default();
        secrets.history.insert(osis_keys::aspects::history_key(Role::Read, &unheld), vec![0; 48]);
        let got = core.ingest_view(&thing, &secrets, SecretsRead::State, &Alts::default()).0.unwrap();
        let i = got.read.get(&unheld).unwrap();
        assert!(i.names.is_empty() && i.supersedes.is_empty(), "{i:?}");
    }

    // spec/keys.md §7 History: every live entry of a history key with several (puts by different
    // writers) is offered to readers, not only their merged read.
    #[test]
    fn secrets_alts_of_lists_live_entries() {
        use osis_crdt::{DeltaBuilder, Op, PathOp, PathSeg, Source, Writer};
        use osis_schema::Codec;
        let schema = osis_schema::core_schema();
        let view = schema.view("secrets.0").unwrap();
        let k = osis_schema::core_types::HistoryKey { role: Role::Read, epoch: osis_keys::aspects::to_schema(&Epoch::new(1, [1; 32]).unwrap()) };
        let mut st = osis_crdt::Fragment::default();
        for (n, b) in [(1u8, 0x11u8), (2, 0x22)] {
            let ts = osis_base::Ts::make(osis_base::Time(u64::from(n) * 1000), 0).unwrap();
            let mut builder = DeltaBuilder::new(&st, Writer::new(ts, Source::session(osis_crdt::Session { node: Tid::from_bytes([n; 15]), nonce: [0; osis_crdt::SESSION_NONCE_LEN] }), 1));
            builder.apply(&PathOp { path: vec![PathSeg::Field(1), PathSeg::Key(k.to_value())], op: Op::Put(Value::Bytes(vec![b; 8])) }, &view).unwrap();
            st.join(builder.finish().unwrap().0);
        }
        let alts = secrets_alts_of(&st);
        let mut got = alts.history.get(&k).cloned().unwrap();
        got.sort();
        assert_eq!(got, vec![vec![0x11; 8], vec![0x22; 8]]);
    }
}
