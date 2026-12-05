//! Secrets the engine holds (spec/crypto.md §3–§4): epochs made by its own rotations (a thing
//! minted with its key among them: the node thing, its secrets nobody's but this store's) or
//! opened from `secrets.0`, kept in the store per thing; derived epochs, from the mint admin's;
//! a held link key's, from its seed; dedup secrets from creation records,
//! delete keys (spec/crypto.md §7), and the `Secrets` osis-commit asks for when building a
//! commit.

use super::Core;
use osis_base::CommitId;
use crate::error::{Error, Result};
use osis_base::{ChainStep, CreationRecord, RecordLink, RecordChain, Role, Tid, Value};
use osis_crypto::{DeleteSecret, Epoch, Secret32, VerifyingKey, dedup_secret};
use osis_keys::{ActorEpochs, HistoryAlts, Name, Opener, Own, Provenance, ROLES, Unchecked};
use osis_schema::RawKey;
use osis_schema::core_types::{HistoryKey, Secrets};
use std::collections::BTreeMap;
use std::sync::Arc;

impl Core {
    /// The steps up `tid`'s record chain through the held records (`osis_base::record_chain`).
    pub(crate) fn record_chain(&self, tid: &Tid) -> RecordChain<impl FnMut(&Tid) -> Option<RecordLink> + '_> {
        osis_base::record_chain(*tid, |t| self.created(t).map(CreationRecord::record_link))
    }

    /// The creation record of `tid`.
    pub fn created(&self, tid: &Tid) -> Option<&CreationRecord> {
        self.ix.held.created(tid)
    }

    pub(crate) fn dedup(&self, tid: &Tid) -> Option<Secret32> {
        self.created(tid).map(|r| dedup_secret(r.nonce()))
    }

    /// The epochs this node holds of `tid` (spec/crypto.md §4): its record (opened boxes and history,
    /// its own rotations; a held link key's from its seed) with the epochs derived from its mint
    /// admin's (Derived epochs), established as what this node holds says. A function of what is
    /// held now (`memo`): nothing about establishment is stored or invalidated.
    pub(crate) fn epochs(&self, tid: &Tid) -> Option<Arc<ActorEpochs>> {
        self.epochs_of.get(tid, || {
            // up the record chain, then each view from the top down in this one run: a memo read
            // per hop would run every hop's view again at each checked hit (debug builds)
            let mut chain = vec![*tid];
            // a thing whose record is not held: the mint admin a found chain names, to pick the
            // secrets tried on what arrives of it (spec/sync-opens.md §4 Wanted)
            let up = |t: &Tid| match self.created(t) {
                Some(c) => c.mint_admin(),
                None => self.found.above(t),
            };
            while let Some(m) = chain.last().and_then(up) {
                if chain.contains(&m) || chain.len() > osis_base::format::MAX_CHAIN_DEPTH {
                    break;
                }
                chain.push(m);
            }
            let mut base: Option<Arc<ActorEpochs>> = None;
            for t in chain.iter().rev() {
                base = self.view_epochs(t, base.as_deref()).map(Arc::new);
            }
            base
        })
    }

    fn view_epochs(&self, tid: &Tid, base: Option<&ActorEpochs>) -> Option<ActorEpochs> {
        let record = self.link_key_epochs(tid).or_else(|| self.ix.secrets.get(tid).cloned());
        // the mint admin's epochs `keys.0` names stand for those whose secrets are not held
        // (spec/crypto.md §4 Re-box)
        let named = self.ix.named.get(tid).filter(|_| self.mint_admin(tid).is_some()).map(|n| ActorEpochs::named_base(base, n));
        let base = match &named {
            Some(b) => b.as_ref(),
            None => base,
        };
        if record.is_none() && base.is_none() {
            return None;
        }
        let mut e = record.unwrap_or_default();
        if let Some(b) = base {
            e.add_derived(b, tid, |r| !self.record_grant_gives(tid, r));
        }
        e.establish(&self.names_held(tid));
        if let Some(b) = base {
            e.settle_derived(b);
        }
        crate::rotation::floors::set(self, tid, &mut e);
        crate::rotation::members::set_foreign(self, tid, &mut e);
        Some(e)
    }

    /// The epochs of `tid`'s mint admin, which its derived epochs derive from (spec/crypto.md §4
    /// Derived epochs); none for a thing minted with a key.
    pub(crate) fn base_epochs(&self, tid: &Tid) -> Option<Arc<ActorEpochs>> {
        self.epochs(&self.mint_admin(tid)?)
    }

    /// Whether `tid`'s record grant stands at `r` or above (spec/crypto.md §4 Established and
    /// current: else its derived epochs of `r` are not current). The mint admin destroyed, it
    /// stands nowhere (Holders, Destroyed).
    pub(crate) fn record_grant_gives(&self, tid: &Tid, r: Role) -> bool {
        let Some(m) = self.mint_admin(tid) else { return false };
        !self.destroyed(&m) && self.grant_holders(tid).iter().any(|(h, role)| *h == m && *role >= r)
    }

    /// The epochs of held link key `t`, from its seed (spec/crypto.md §3).
    pub(crate) fn link_key_epochs(&self, t: &Tid) -> Option<ActorEpochs> {
        self.link_keys.get(t).and_then(|k| k.link_epochs())
    }

    /// What this node holds for judging the names of `actor`'s epochs (spec/crypto.md §4).
    pub(crate) fn names_held(&self, actor: &Tid) -> NamesHeld<'_> {
        NamesHeld { core: self, actor: *actor, logs: std::cell::OnceCell::new() }
    }

    /// The delete base of `tid` (spec/crypto.md §7), interim (notes/dependence-proposal.md Build
    /// order 2a: steps go, and with them the base): the nearest thing up its record chain, itself
    /// first, whose newest current admin and write keysets place the delete keys listed (a derived
    /// epoch's keyset places none: its keys are additive, spec/crypto.md §4); one minted with a key
    /// at the latest.
    pub(crate) fn delete_base(&self, tid: &Tid) -> Option<DeleteBase> {
        for step in self.record_chain(tid) {
            let cur = step.thing()?;
            if matches!(step, ChainStep::Key(_)) || self.listed_keys(&cur).iter().all(Option::is_some) {
                return Some(DeleteBase(cur, self.link_key_epochs(&cur).map(Arc::new).or_else(|| self.epochs(&cur))));
            }
        }
        None
    }

    /// The delete secrets this node may hold along the record chain of `tid`, itself first: a
    /// delete key a header lists for `tid` is one of them (content written under derived
    /// epochs stays under the base's keys it was written with).
    pub(crate) fn delete_chain(&self, tid: &Tid) -> Vec<ActorEpochs> {
        let mut out = Vec::new();
        for step in self.record_chain(tid) {
            let Some(cur) = step.thing() else { break };
            if let Some(e) = self.link_key_epochs(&cur).or_else(|| self.ix.secrets.get(&cur).cloned()) {
                out.push(e);
            }
        }
        out
    }

    /// The delete secret of `level` matching a header's delete key `key` (spec/crypto.md §7),
    /// tried over every held epoch along the chains: `thing` the chain of the delta's thing,
    /// `author` that of the actor above its author node.
    pub(crate) fn delete_secret(level: u8, key: &[u8; 32], thing: &[ActorEpochs], author: &[ActorEpochs]) -> Option<DeleteSecret> {
        let chain = if level == osis_base::format::DELETE_AUTHOR { author } else { thing };
        chain.iter().find_map(|e| osis_keys::delete_candidates(level, e, Some(e)).into_iter().map(|(_, s)| DeleteSecret::at_level(level, s)).find(|d| d.verifying_key().to_bytes() == *key))
    }

    /// Opens what `secrets.0` of `actor` holds for this node or for actors it holds secrets of
    /// (spec/crypto.md §4), `secrets` read as `read` says. Returns whether anything changed.
    /// `alts`: the live entries of history keys holding several (each tried).
    pub(crate) fn ingest_secrets(&mut self, actor: &Tid, secrets: &Secrets, read: SecretsRead<'_>, alts: &HistoryAlts) -> bool {
        self.ingest_noting_full(actor, secrets, read, alts).0
    }

    /// `ingest_secrets`, with the reading-only caps that refused a new epoch (a pending read's).
    pub(crate) fn ingest_noting_full(&mut self, actor: &Tid, secrets: &Secrets, read: SecretsRead<'_>, alts: &HistoryAlts) -> (bool, Vec<(Role, osis_keys::Cap)>) {
        let whole = matches!(read, SecretsRead::State);
        let (epochs, untaken, full) = self.ingest_view(actor, secrets, read, alts);
        self.waits.untaken(*actor, untaken, whole);
        let Some(epochs) = epochs else { return (false, full) };
        self.ix.secrets.insert(*actor, epochs);
        (true, full)
    }

    /// Sets on `e` the authors of its reading-only sources (and `also`) whose chain is not held
    /// here: they share one author budget (a claimed grant earns nothing: its `roles.0` part is
    /// as unverified as the boxes), judged by what is held now, whatever was when each source came.
    pub(crate) fn set_chainless(&self, e: &mut ActorEpochs, also: Option<Tid>) {
        let mut authors = e.source_authors();
        authors.extend(also);
        e.set_chainless(authors.into_iter().filter(|a| self.created(a).is_none()).collect());
    }

    /// Whether the reading-only budget has no room for `actor`, which holds nothing yet.
    pub(crate) fn reading_full(&self, actor: &Tid) -> bool {
        self.ix.secrets.get(actor).is_none_or(|e| !e.holds_any()) && self.ix.secrets.iter().filter(|(t, e)| *t != actor && Self::reading_only(e)).count() >= MAX_READING_ACTORS
    }

    /// How many more actors the reading-only budget takes.
    pub(crate) fn reading_room(&self) -> usize {
        MAX_READING_ACTORS.saturating_sub(self.ix.secrets.values().filter(|e| Self::reading_only(e)).count())
    }

    fn reading_only(e: &ActorEpochs) -> bool {
        ROLES.iter().all(|r| e.role(*r).held().next().is_none()) && e.holds_any()
    }

    /// What `ingest_secrets` would make of `actor`'s epochs, when it changes them, and the roles
    /// `rotation::may_take_role` kept as they were where the state says otherwise.
    pub(crate) fn ingest_view(&self, actor: &Tid, secrets: &Secrets, read: SecretsRead<'_>, alts: &HistoryAlts) -> (Option<ActorEpochs>, std::collections::BTreeSet<Role>, Vec<(Role, osis_keys::Cap)>) {
        let before = self.ix.secrets.get(actor).cloned();
        let unchecked = match read {
            SecretsRead::Pending(u) => Some(u),
            SecretsRead::State | SecretsRead::Keys(_) => None,
        };
        // a bounded number of actors held through reading-only secrets alone
        if unchecked.is_some() && self.reading_full(actor) {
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
        let mut epochs = before.clone().unwrap_or_default();
        for r in ROLES {
            clear_covered(epochs.role_mut(r), r);
        }
        let base = self.base_epochs(actor);
        if let Some(u) = unchecked {
            self.set_chainless(&mut epochs, Some(u.author));
        }
        // only a holder with a box here opens anything: not O(actors known) per ingest
        let holders: std::collections::BTreeSet<Tid> = secrets.boxes.keys().map(|k| k.holder.0).filter(|t| t != actor).collect();
        // the public's boxes are open: every node reads them, holding nothing (spec/crypto.md §4
        // Boxes), as far as `may_take_role` below lets the public's role give them
        // a holder opens by its view: a mint admin's derived epochs open the symmetric boxes
        // sealed at them (spec/crypto.md §4 Seal), with no secrets of its own held
        let open = Arc::new(ActorEpochs::default());
        let openers: Vec<(Tid, Arc<ActorEpochs>)> = holders.iter().filter_map(|t| Some((*t, if t.is_public() { open.clone() } else { self.epochs(t)? }))).collect();
        // a held link key opens by its seed's secrets, held nowhere else
        let links: Vec<(Tid, ActorEpochs)> = holders.iter().filter_map(|t| Some((*t, self.link_key_epochs(t)?))).collect();
        for (m, e) in openers.iter().map(|(m, e)| (m, &**e)).chain(links.iter().map(|(m, e)| (m, e))) {
            let _ = osis_keys::ingest_with(actor, secrets, alts, &Opener { holder: *m, epochs: e }, &mut epochs, unchecked);
        }
        // with no box to open (a thing minted with a key: its secrets this store's alone), the
        // secrets held open its history boxes
        if openers.is_empty() && links.is_empty() {
            let _ = osis_keys::ingest_held(actor, secrets, alts, &mut epochs, unchecked);
        }
        // a node holds no secret of an actor it cannot read (spec/permissions.md §3): an applied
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
        let mut untaken = std::collections::BTreeSet::new();
        if unchecked.is_none() {
            for r in ROLES.into_iter().filter(|r| !crate::rotation::may_take_role(self, actor, *r)) {
                let mut held = ActorEpochs::default();
                *held.role_mut(r) = before.as_ref().map(|b| b.role(r).clone()).unwrap_or_default();
                clear_covered(held.role_mut(r), r);
                let _ = osis_keys::open_histories(actor, secrets, alts, &mut held, None);
                let kept = std::mem::take(held.role_mut(r));
                // listed only where an epoch whose secret either holds differs (epochs observed
                // without one are no access, and listing them would list every actor the node
                // cannot read); a secret a pending read gave for reading only is not held, and
                // goes once that commit is judged, so it counts as absent
                let new = epochs.role(r);
                if new.epochs().chain(kept.epochs()).any(|(e, _)| (new.secret(e).is_some() || kept.secret(e).is_some()) && new.get(e) != kept.get(e)) {
                    untaken.insert(r);
                }
                *epochs.role_mut(r) = kept;
            }
        }
        // a salt rotation's history box is at a derived epoch: opened, in a scratch view, by the
        // derived secret (spec/crypto.md §4 Derived epochs); the record keeps what it says (names,
        // listed epochs, floor), never the derived secret, which the view derives. A pending
        // commit's entries count for nothing here (spec/crypto.md §4 Reading-only secrets), and
        // read alone they would overwrite what the state's say. Only an epoch whose history key
        // the read stands for (cleared above, so what it holds now is what its live entries say):
        // another's view entry is the record's own merged with what derivation adds, and written
        // back it would grow the record on every partial read and shrink again on a whole one
        if let (Some(b), None) = (&base, unchecked) {
            let mut scratch = epochs.clone();
            scratch.add_derived(b, actor, |_| false);
            let _ = osis_keys::open_histories(actor, secrets, alts, &mut scratch, unchecked);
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
        // a record already kept (its rotations noted) keeps what a salt rotation's history box
        // says though no secret of it is held here: a holder through the mint admin derives them all
        let keep = epochs.holds_any() || before.is_some();
        ((keep && Some(&epochs) != before.as_ref()).then_some(epochs), untaken, full)
    }

    /// `ingest_secrets` over the entries of `actor`'s `secrets.0` state `st` that a change touched:
    /// the boxes keyed `boxes` and history boxes keyed `history` (key values), then the history
    /// box of every epoch with a secret held, repeatedly, as `open_histories` would reach them
    /// over the whole state. Boxes outside `boxes` were opened when they joined (an opener's new
    /// secrets reopen the boxes keyed to it, `flows::reopen_dependents`). O(touched entries +
    /// held epochs), not O(boxes). Returns whether anything new was learned.
    pub(crate) fn ingest_keyed(&mut self, actor: &Tid, st: &osis_crdt::Fragment, boxes: &[Value], history: &[Value]) -> bool {
        use osis_crdt::PathSeg;
        let mut s = Secrets::default();
        for k in boxes {
            let v = st.at(&[PathSeg::Field(0), PathSeg::Key(k.clone())]).filter(osis_crdt::Fragment::present).and_then(|f| f.read());
            if let (Some(bk), Some(b)) = (typed_as::<osis_schema::core_types::BoxKey>(k, "box_key"), v.and_then(|v| typed_as::<osis_schema::core_types::SecretBox>(&v, "box"))) {
                s.boxes.insert(bk, b);
            }
        }
        let mut alts = HistoryAlts::new();
        let mut tried: std::collections::BTreeSet<osis_schema::core_types::HistoryKey> = std::collections::BTreeSet::new();
        let mut add = |s: &mut Secrets, alts: &mut HistoryAlts, k: &Value| -> bool {
            let Some(hk) = typed_as::<osis_schema::core_types::HistoryKey>(k, "history_key") else { return false };
            if !tried.insert(hk.clone()) {
                return false;
            }
            let Some(m) = history_map(st) else { return false };
            let live: Vec<Vec<u8>> = m.live(k).into_iter().filter_map(|(_, f)| match f.read() {
                Some(Value::Bytes(b)) => Some(b),
                _ => None,
            }).collect();
            let Some(Value::Bytes(main)) = st.at(&[PathSeg::Field(1), PathSeg::Key(k.clone())]).filter(osis_crdt::Fragment::present).and_then(|f| f.read()) else { return false };
            if live.len() > 1 {
                alts.insert(hk.clone(), live);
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
        let before = self.ix.secrets.get(actor).cloned();
        // the epochs a held secret opens, derived ones included (a salt rotation's history box is
        // at a derived epoch, opened by the derived secret: its mint admin's epochs, learned
        // later, reach it here); each key added is read whole as a touched one
        let base = self.base_epochs(actor);
        loop {
            let read: std::collections::BTreeSet<HistoryKey> = whole.iter().cloned().chain(s.history.keys().cloned()).collect();
            self.ingest_secrets(actor, &s, SecretsRead::Keys(&read), &alts);
            let Some(e) = self.ix.secrets.get(actor) else { break };
            let mut view = e.clone();
            if let Some(b) = &base {
                view.add_derived(b, actor, |_| false);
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
        self.ix.secrets.get(actor) != before.as_ref()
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
    /// A pending commit's boxes: what they open is kept for reading only (spec/crypto.md §4).
    Pending(Unchecked),
}

/// The names a node holds (spec/crypto.md §4) for epochs of `actor`: applied commits, and the
/// roles the authors of its rotation commits hold now.
pub(crate) struct NamesHeld<'c> {
    core: &'c Core,
    actor: Tid,
    /// Each holder's grant on the actor as this node holds it, read once (`departures::grant_logs`).
    logs: std::cell::OnceCell<std::collections::BTreeMap<Tid, osis_keys::GrantLog>>,
}

impl NamesHeld<'_> {
    /// Whether `who` holds `r` on the actor now, for keys (`rotation::members::role_for_keys`:
    /// every `until` disregarded, through holders with key access).
    fn holder(&self, who: &Tid, r: Role) -> bool {
        crate::rotation::members::role_for_keys(self.core, who, &self.actor) >= Some(r)
    }

    /// Commit `c` is applied here with what its grant writes end: no reset of it names an entry
    /// whose creation is not held (spec/permissions.md §2; such a commit applies none of its grant
    /// writes, `apply::validity`). Invariant: a met name is a departure this node holds whole,
    /// so it never boxes a holder an epoch's rotator saw depart into that epoch: a finalize held
    /// without the write it ends removes nobody here, yet its rotation would count.
    fn resolved(&self, c: &CommitId) -> bool {
        !self.core.ix.unresolved.contains(c)
    }

    /// Some grant write of commit `c` on `holder`'s grant on the actor applies here.
    fn applies(&self, c: &CommitId, holder: &Tid) -> bool {
        let Some(tl) = self.core.timelines().get(&self.actor) else { return false };
        tl.role_commit(c).is_some_and(|mc| {
            mc.ops.iter().enumerate().any(|(i, op)| op.target == self.actor && op.holder == osis_base::Holder::Thing(*holder) && tl.is_applied(&osis_perm::WriteId(*c, i as u32)))
        })
    }

    /// The held grant writes on the actor of the commit at `key` (on `holder`'s grant, or on any)
    /// all stand here (`GrantWrite::stands`: apply, or would over some grant before them; only
    /// their author's authority is judged), and there is one.
    fn stands(&self, key: &osis_keys::Key, holder: Option<&Tid>) -> bool {
        let logs = self.logs.get_or_init(|| self.core.timelines().on(&self.actor).map(|on| crate::rotation::departures::grant_logs(self.core, &on, &self.actor)).unwrap_or_default());
        let mut ws = logs.iter().filter(|(m, _)| holder.is_none_or(|h| h == *m)).flat_map(|(_, l)| l.writes.iter()).filter(|w| w.key == *key).peekable();
        ws.peek().is_some() && ws.all(|w| w.stands)
    }
}

impl osis_keys::Held for NamesHeld<'_> {
    /// Applied: the commit held with its `roles.0` part on the actor, if it has one (a copy of
    /// some of it, a certificate copy or another unit's parts, may lack the write), and
    /// `resolved`; then judged as its rotator judged it: an applied name only while its write
    /// on its holder's grant stands here (`GrantWrite::stands`: applies, or would over some grant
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
            m.header.aspect_index(&self.actor, "roles.0").is_none_or(|ai| !m.missing(ai))
        });
        applied && self.resolved(&n.key.commit) && if n.void { !self.applies(&n.key.commit, &n.holder) } else { self.stands(&n.key, Some(&n.holder)) }
    }
    /// The author of held commit `c` holds `r` on the actor now, for keys (`holder`).
    ///
    /// Invariant: what covers a departure is its rotator's word, and a rotator's word counts
    /// only while it holds the role (spec/crypto.md §4, covers). A rotator lowered below `r`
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
    /// commits and compaction snapshots alike) publishes `digest` by an author holding `r` now.
    fn publishes(&self, r: Role, e: &Epoch, digest: &osis_keys::NamesDigest) -> bool {
        self.core.ix.keysets.get(&(self.actor, r, *e)).is_some_and(|k| k.names.iter().any(|(d, author)| d == digest && self.holder(author, r)))
    }
    /// The role commit by `own`'s `ts` and author among the held `roles.0` deltas of the actor,
    /// resolved, its grant writes on the actor each standing here (`NamesHeld::stands`, as for
    /// an applied name): an entry naming its own rotation commit is met only beside that commit's
    /// grant writes, so a snapshot keying the epoch establishes it only once they are held. The mark
    /// is predictable by its author, which forges nothing by it: coverage never reads it.
    fn departed(&self, own: &Own) -> bool {
        let Ok(roles) = osis_base::Ak::new("roles.0") else { return false };
        let Some(set) = self.core.ix.by_aspect.get(&(self.actor, roles)) else { return false };
        let ts = osis_base::Ts::from_u64(own.ts).unwrap_or_default();
        set.range((ts, CommitId([0; 32]))..=(ts, CommitId([0xff; 32]))).any(|(_, c)| {
            self.core.ix.commits.get(c).is_some_and(|m| m.view.signer == own.author && m.view.kind.is_role() && m.header.blind == own.blind) && self.resolved(c) && self.stands(&osis_keys::Key { ts: own.ts, node: own.author, commit: *c }, None)
        })
    }
    fn marks(&self, own: &Own, key: &osis_keys::Key) -> bool {
        self.core.ix.commits.get(&key.commit).is_some_and(|m| own.is_of(key, &m.header.blind))
    }
}

/// The delete base of a thing (spec/crypto.md §7, interim), with its epochs when held.
pub(crate) struct DeleteBase(pub(crate) Tid, pub(crate) Option<Arc<ActorEpochs>>);

/// What a commit build asks for (osis-commit `Secrets`).
pub struct CommitSecrets<'c> {
    pub core: &'c Core,
    /// The commit's purge author.
    pub purge_author: Tid,
    /// Creation records of things the commit creates.
    pub created: &'c crate::engine::write::Creates,
    /// The first epochs of things the commit mints with a key, its rotation from none
    /// (`Mutation::minted`).
    pub minted: &'c crate::engine::write::Minted,
    /// The delete keys found for things outside the commit, by the thing and role: the things a
    /// commit writes mostly share a delete base, and the node's state does not move while one
    /// commit's framings are made.
    pub keys: &'c KeyCache,
}

/// [`CommitSecrets::keys`].
pub(crate) type KeyCache = std::cell::RefCell<BTreeMap<(Tid, Role), Option<VerifyingKey>>>;

/// Where the delete base of `tid` is found ([`Core::delete_base`]): a thing `created` in this
/// commit has no keysets yet, so it uses that of the next thing up its record chain: one minted with a
/// key here, at the epochs its minting gives it (`Ok`), or the first thing outside the commit
/// (`Err`).
fn base_of(created: &crate::engine::write::Creates, minted: &crate::engine::write::Minted, tid: &Tid) -> Option<std::result::Result<DeleteBase, Tid>> {
    match osis_base::record_chain(*tid, |t| created.get(t).map(CreationRecord::record_link)).end() {
        ChainStep::Key(k) => Some(Ok(DeleteBase(k, minted.get(&k).cloned().map(Arc::new)))),
        ChainStep::Unknown(t) => Some(Err(t)),
        ChainStep::Up { .. } | ChainStep::TooDeep => None,
    }
}

/// Whether a content write on `tid` can list its admin and write delete keys (`CommitSecrets`):
/// what every write on it needs, whatever its purge-by.
pub(crate) fn holds_listed_keys(core: &Core, created: &crate::engine::write::Creates, minted: &crate::engine::write::Minted, keys: &KeyCache, tid: &Tid) -> bool {
    let s = CommitSecrets::own(core, created, minted, keys);
    osis_commit::Secrets::admin_key(&s, tid).is_some() && osis_commit::Secrets::write_key(&s, tid).is_some()
}

/// The level-3 delete key a certificate blob of `t`'s unit commits to (spec/crypto.md §7):
/// what a header lists at that level for `t` (`CommitSecrets::key`).
pub(crate) fn writer_delete_key_in(tx: &mut crate::engine::Tx<'_>, t: &Tid) -> Result<Option<VerifyingKey>> {
    let (created, minted) = Default::default();
    Ok(osis_commit::Secrets::write_key(&CommitSecrets::own(tx.core, &created, &minted, &KeyCache::default()), t))
}

/// Whether this node waits for a `retention^.0` setting on `t` while it holds none valid: a held
/// header lists a valid part there not received yet (a record that came as a certificate with its
/// creating commit as a header only), and no complete pass of `t`'s units begun after this
/// node started waiting ended without it (`sync::setting`). What it writes is written under the
/// setting (expiry, a fire's keep, a removal's `retain`, spec/commits.md §5 The setting, Waiting
/// for it), so it waits for it rather than judge the setting absent, until such a pass.
pub(crate) fn awaits_setting(core: &Core, t: &Tid) -> bool {
    crate::sync::setting::waiting(core, t) && crate::apply::validity::settings(core, t).is_empty()
}

/// `role` on `t` as this node can use it now (spec/commits.md §5 The setting): a write or admin
/// role counts as read while this node waits for `t`'s setting ([`awaits_setting`]), as it
/// writes nothing on `t` before. The one rule for every local call
/// that needs a role (a content write, a grant, a removal, a link, `Osis::role_on`), so each
/// fails `Permission` alike meanwhile; never for judging a received commit.
pub(crate) fn usable_role(tx: &mut crate::engine::Tx<'_>, t: &Tid, role: Option<Role>) -> Result<Option<Role>> {
    Ok(match role {
        Some(r) if r >= Role::Write && awaits_setting(tx.core, t) => Some(Role::Read),
        r => r,
    })
}

/// `who`'s role on `t` now (`Core::role_now`) as this node can use it ([`usable_role`]).
pub(crate) fn usable_role_now(tx: &mut crate::engine::Tx<'_>, who: &Tid, t: &Tid) -> Result<Option<Role>> {
    let role = tx.core.role_now(who, t);
    usable_role(tx, t, role)
}

impl crate::Engine {
    /// [`usable_role`]: `role` on `t` as this node can use it now.
    pub fn usable_role(&mut self, t: &Tid, role: Option<Role>) -> Result<Option<Role>> {
        let t = *t;
        self.run(|tx| usable_role(tx, &t, role))
    }
}

/// Secrets for a commit a test builds by hand (`Engine::hand_secrets`): each given thing's
/// dedup secret, and the delete keys the engine asked lists for it, so a reader checking them
/// (spec/crypto.md §7 Checked keys) judges the commit by what the test is about. Made-up keys
/// where that engine can list none (it records no step of the thing's base) and at level 2,
/// which no reader checks.
#[doc(hidden)]
#[derive(Clone, Default)]
pub struct HandSecrets {
    dedup: BTreeMap<Tid, Secret32>,
    keys: BTreeMap<(Tid, Role), VerifyingKey>,
    /// The dedup secret of a thing given no record (its part sent header only).
    pub unknown: Option<Secret32>,
    /// The level-2 key listed: a node's own (`None`: made up).
    pub purge_author: Option<VerifyingKey>,
}

impl HandSecrets {
    /// With no listed key: every level made up (a forger's own keys).
    pub fn all_made_up(mut self) -> Self {
        self.keys.clear();
        self
    }

    fn made_up(n: u8) -> VerifyingKey {
        DeleteSecret::write(&Secret32::from_bytes([n; 32])).verifying_key()
    }
}

impl osis_commit::Secrets for HandSecrets {
    fn dedup(&self, tid: &Tid) -> Option<Secret32> {
        self.dedup.get(tid).or(self.unknown.as_ref()).cloned()
    }
    fn admin_key(&self, tid: &Tid) -> Option<VerifyingKey> {
        Some(self.keys.get(&(*tid, Role::Admin)).copied().unwrap_or_else(|| Self::made_up(3)))
    }
    fn purge_author_key(&self) -> Option<VerifyingKey> {
        Some(self.purge_author.unwrap_or_else(|| Self::made_up(1)))
    }
    fn write_key(&self, tid: &Tid) -> Option<VerifyingKey> {
        Some(self.keys.get(&(*tid, Role::Write)).copied().unwrap_or_else(|| Self::made_up(2)))
    }
}

impl crate::Engine {
    /// [`HandSecrets`] for the things of `records`, their delete keys as this engine lists them
    /// (ask the node that minted the thing: a forging peer often holds no keyset of its base). A record this
    /// engine does not hold counts as created by the commit.
    #[doc(hidden)]
    pub fn hand_secrets(&self, records: &[CreationRecord]) -> HandSecrets {
        let created: crate::engine::write::Creates = records.iter().filter(|r| self.core.created(&r.tid()).is_none()).map(|r| (r.tid(), r.clone())).collect();
        let cache = KeyCache::default();
        let minted = Default::default();
        let s = CommitSecrets::own(&self.core, &created, &minted, &cache);
        let mut out = HandSecrets::default();
        for r in records {
            let t = r.tid();
            out.dedup.insert(t, dedup_secret(r.nonce()));
            for role in [Role::Admin, Role::Write] {
                if let Some(k) = s.key(&t, role) {
                    out.keys.insert((t, role), k);
                }
            }
        }
        out
    }
}

impl osis_commit::Secrets for CommitSecrets<'_> {
    fn dedup(&self, tid: &Tid) -> Option<Secret32> {
        self.core.dedup(tid).or_else(|| self.created.get(tid).map(|r| dedup_secret(r.nonce())))
    }
    fn admin_key(&self, tid: &Tid) -> Option<VerifyingKey> {
        self.key(tid, Role::Admin)
    }
    fn purge_author_key(&self) -> Option<VerifyingKey> {
        // from a secret this node holds, never a published key (a node cannot write as a purge
        // author it does not hold write on)
        let DeleteBase(_, e) = self.core.delete_base(&self.purge_author)?;
        newest_delete_key(&*e?, Role::Write)
    }
    fn write_key(&self, tid: &Tid) -> Option<VerifyingKey> {
        self.key(tid, Role::Write)
    }
}

impl<'c> CommitSecrets<'c> {
    /// A build as this node writes.
    fn own(core: &'c Core, created: &'c crate::engine::write::Creates, minted: &'c crate::engine::write::Minted, keys: &'c KeyCache) -> Self {
        CommitSecrets { core, purge_author: core.tid(), created, minted, keys }
    }

    /// The delete key of role `r` of `tid`'s delete base (spec/crypto.md §7 Header list): the key
    /// of its newest current epoch of that role whose keyset bears one (`Core::listed_keys`); a
    /// base this commit mints with a key, its first epochs' keys, which the commit places.
    /// `None`: none known here, and nothing is written under it.
    ///
    /// Invariant: every key listed for a base outside the commit is one a held keyset bears, its
    /// body held valid before the commit (spec/crypto.md §7 Checked keys). No held secret is read
    /// for it: a key a held secret derives may be one no keyset here bears.
    fn key(&self, tid: &Tid, r: Role) -> Option<VerifyingKey> {
        match base_of(self.created, self.minted, tid)? {
            Ok(DeleteBase(_, e)) => e.and_then(|e| newest_delete_key(&e, r)),
            Err(t) => *self.keys.borrow_mut().entry((t, r)).or_insert_with(|| {
                let DeleteBase(b, _) = self.core.delete_base(&t)?;
                let [delete, write] = self.core.listed_keys(&b);
                if r == Role::Admin { delete } else { write }
            }),
        }
    }
}

/// The delete key of the newest held secret of role `r` (spec/crypto.md §7): its step key, an
/// admin secret's delete key, a write secret's write key.
fn newest_delete_key(e: &ActorEpochs, r: Role) -> Option<VerifyingKey> {
    e.role(r).newest_held().map(|(_, s)| if r == Role::Admin { DeleteSecret::admin(s) } else { DeleteSecret::write(s) }.verifying_key())
}

// ---- local encoding of held epochs (local records `k/` + actor)

/// Persisted: what establishment is computed from (rotation commits, snapshot, names) and the
/// directly set `Fixed` provenance; `Rotated` and `Derived` are never stored (`Core::epochs`).
pub(crate) fn encode_epochs(a: &ActorEpochs) -> Vec<u8> {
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
    let salt = l.salt.map(|s| vec![Value::Bytes(s.salt.to_vec()), Value::Int(i64::try_from(s.offset).unwrap_or(i64::MAX))]).unwrap_or_default();
    Value::List(vec![Value::Bytes(c.0.to_vec()), Value::List(l.epochs.iter().map(Epoch::to_wire).collect()), Value::List(l.salts.iter().map(|s| Value::Bytes(s.to_vec())).collect()), Value::List(salt)])
}

/// Most actors this node holds through reading-only secrets alone (local policy: pending
/// commits naming made-up actors cannot grow it without bound).
pub(crate) const MAX_READING_ACTORS: usize = 64;

/// The live entries of history keys holding several in a `secrets.0` state (puts of one key by
/// different writers): readers try each, so a newer entry does not hide the genuine box.
pub(crate) fn history_alts(f: &osis_crdt::Fragment) -> HistoryAlts {
    let mut out = HistoryAlts::new();
    let Some(m) = history_map(f) else { return out };
    let mut by_key: std::collections::BTreeMap<Value, Vec<Vec<u8>>> = std::collections::BTreeMap::new();
    for (_, _, k, frag) in m.entries() {
        if let (Some(k), Some(Value::Bytes(b))) = (k, frag.and_then(osis_crdt::Fragment::read)) {
            by_key.entry(k.clone()).or_default().push(b);
        }
    }
    for (k, v) in by_key {
        if v.len() > 1
            && let Ok(k) = <osis_schema::core_types::HistoryKey as osis_schema::Codec>::from_value(&k)
        {
            out.insert(k, v);
        }
    }
    out
}

/// The history-box map of a `secrets.0` state.
fn history_map(f: &osis_crdt::Fragment) -> Option<&osis_crdt::Map> {
    use osis_crdt::{Encoding, Fragment, SlotRef};
    let Some(SlotRef::Frag(Fragment::Struct(st))) = f.slot(Encoding::Struct) else { return None };
    match st.field(1)?.slot(Encoding::Map)? {
        SlotRef::Frag(Fragment::Map(m)) => Some(m),
        _ => None,
    }
}

/// A core-schema value typed as the named type.
fn typed_as<T: osis_schema::Codec>(v: &Value, name: &str) -> Option<T> {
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
    for (id, keys) in [(0, &mut out.0), (1, &mut out.1)] {
        let Some(f) = st.field(id) else { continue };
        let Some(SlotRef::Frag(Fragment::Map(m))) = f.slot(Encoding::Map) else { return None };
        if f.has_reset() {
            return None;
        }
        keys.extend(m.entries().filter_map(|(_, _, k, _)| k.cloned()));
    }
    Some(out)
}

pub(crate) fn decode_epochs(b: &[u8]) -> Result<ActorEpochs> {
    let bad = || Error::Corrupt("epochs");
    let lim = osis_base::Limits::new(16, b.len());
    let Value::List(roles) = osis_base::decode(b, &lim).map_err(|_| bad())? else { return Err(bad()) };
    let commit = |c: &[u8]| c.try_into().map(CommitId).map_err(|_| bad());
    let mut a = ActorEpochs::default();
    for (r, items) in ROLES.iter().zip(roles) {
        let Value::List(items) = items else { return Err(bad()) };
        for it in items {
            let Value::List(f) = it else { return Err(bad()) };
            let [e, Value::List(rotations), Value::List(snapshots), Value::List(names), Value::Bool(fixed), Value::List(sup), Value::List(sec), Value::List(reading), Value::List(floor), Value::List(roles), Value::List(roles_reading)] = f.as_slice() else { return Err(bad()) };
            let e = Epoch::from_wire(e).map_err(|_| bad())?;
            let info = a.role_mut(*r).observe(e);
            for x in rotations {
                let Value::List(x) = x else { return Err(bad()) };
                let [Value::Bytes(c), Value::List(list), Value::List(salts), salt] = x.as_slice() else { return Err(bad()) };
                let c = commit(c)?;
                let salt16 = |v: &Value| match v {
                    Value::Bytes(b) => <[u8; 16]>::try_from(b.as_slice()).map_err(|_| bad()),
                    _ => Err(bad()),
                };
                let listed = osis_keys::Listed {
                    epochs: list.iter().map(|s| Epoch::from_wire(s).map_err(|_| bad())).collect::<Result<_>>()?,
                    salts: salts.iter().map(salt16).collect::<Result<_>>()?,
                    salt: match salt {
                        Value::List(v) if v.is_empty() => None,
                        Value::List(v) => match v.as_slice() {
                            [s, Value::Int(o)] => Some(osis_keys::Salt { salt: salt16(s)?, offset: u64::try_from(*o).map_err(|_| bad())? }),
                            _ => return Err(bad()),
                        },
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
            if (!info.reading.is_empty() && info.secret.is_none()) || (!info.roles_reading.is_empty() && info.roles.is_none()) {
                return Err(bad());
            }
        }
    }
    Ok(a)
}

/// The typed `secrets.0` of a state value, if it reads as one. A map field never written (a
/// rotation that boxed nobody, a grant that carried no history box) reads as empty: the node
/// otherwise lost every box and history box of the actor.
pub(crate) fn secrets_value(v: &Value) -> Option<Secrets> {
    let mut v = v.clone();
    if let Value::Map(m) = &mut v {
        for f in [0, 1] {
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

    // spec/crypto.md §4: a secret learned only from a pending or invalid commit stays reading-only
    // across a restart (the mark is persisted with the epochs, never re-inferred); what
    // establishment is computed from round-trips.
    #[test]
    fn reading_only_mark_persists() {
        let mut a = ActorEpochs::default();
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

    // spec/crypto.md §4 (Established: some live entry opened under its secret; Supersedes: what
    // its history box lists): a whole read of the state leaves an epoch only what its live
    // entries say under its held secret. A record seeded with names and a list (a derived view)
    // at an epoch whose key the state holds but whose secret is not held keeps neither.
    #[test]
    fn whole_read_keeps_only_what_live_entries_say() {
        let mut lp = crate::local_peer::LocalPeer::fresh(1, osis_base::Time(1_700_000_000_000));
        // a thing the node reads (its mint admin): boxes give it secrets (`rotation::may_take`)
        let e = &mut lp.peers[0].engine;
        let mut m = crate::Mutation::new();
        let me = e.tid();
        let actor = e.new_thing(&mut m, me);
        m.set(actor, &osis_base::Ak::new("x:a.0").unwrap(), &osis_base::Value::Int(1)).unwrap();
        e.commit(m).unwrap().unwrap();
        let (held, unheld) = (Epoch::new(1, [1; 32]).unwrap(), Epoch::new(2, [2; 32]).unwrap());
        let mut seed = ActorEpochs::default();
        seed.read.set_secret(held, Secret32::from_bytes([1; 32]));
        let n = osis_keys::Names { list: [Name::applied(osis_keys::Key { ts: 1, node: actor, commit: osis_base::CommitId([1; 32]) }, actor)].into(), departs: None };
        seed.read.set_history(unheld, [n].into(), [held], None);
        lp.peers[0].engine.index_poked = true;
        let core = &mut lp.peers[0].engine.core;
        core.ix.secrets.insert(actor, seed);
        let mut secrets = Secrets::default();
        secrets.history.insert(osis_keys::aspects::history_key(Role::Read, &unheld), vec![0; 48]);
        let got = core.ingest_view(&actor, &secrets, SecretsRead::State, &HistoryAlts::new()).0.unwrap();
        let i = got.read.get(&unheld).unwrap();
        assert!(i.names.is_empty() && i.supersedes.is_empty(), "{i:?}");
    }

    // spec/crypto.md §4: every live entry of a history key with several (puts by different
    // writers) is offered to readers, not only their merged read.
    #[test]
    fn history_alts_lists_live_entries() {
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
        let alts = history_alts(&st);
        let mut got = alts.get(&k).cloned().unwrap();
        got.sort();
        assert_eq!(got, vec![vec![0x11; 8], vec![0x22; 8]]);
    }
}
