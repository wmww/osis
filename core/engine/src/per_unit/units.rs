//! What a unit carries of a commit, and its blobs made and opened (spec/sync-judgement.md §1, §2;
//! spec/sync-store.md §2 Wraps; spec/keys.md §10).
//!
//! - `State::carried`: the entries of a commit under a unit, a function of what is held: content bodies, one
//!   per time their deltas end; a role commit whole under its own thing's units and the kept units with it in
//!   scope. Records (`osis_commit::Record`) go beside: a thing's and an actor's, successions and what they tell.
//! - `Engine::seal_entry`: such an entry as a fresh blob with its wrap. Content goes under each thing's newest
//!   current key and only where this node may encrypt by it; a section that may not be made goes as it came
//!   in a held blob, or not at all.
//! - `Engine::open_entry`: an entry's blob opened and taken.

use super::bodies::note_blob;
use crate::{Ingested, Lack};
use crate::engine::facts::Fact;
use crate::engine::maps::JMap;
use crate::engine::{Engine, Hold, State};
use crate::error::{Error, Result};
use crate::sync::{BlobOf, BlobSeal, Holding, PartSet, Unit, Wrap};
use osis_base::{BlobId, Classified, CommitId, ErrorClass, KeyId, SuccessionId, Tid, Time};
use osis_commit::{Record, RecordId, CommitBlob, Envelope, Section};
use osis_crypto::{BlobKey, NodeRng, Secret32};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// One entry of a commit under a unit.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Entry {
    pub commit: CommitId,
    /// Its prefix expiry: when its deltas end.
    pub ends: Option<Time>,
    pub parts: PartSet,
    pub form: Form,
}

/// How an entry's blob is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Form {
    /// The commit's one blob of what ends then, each thing's parts under its key: the same under every unit.
    Shared,
    /// The commit's one blob of its header and, where it carries a purge request, its `purge.0` parts, no other: what
    /// readers granted without history are given of it too (spec/keys.md §10 Passing on).
    Header,
    /// This unit's alone, its parts under the blob key.
    Copy,
    /// A role entry: what every node holding the unit reads, its key in the clear.
    Role,
    /// Another thing's role parts in a kept unit, for its readers by the roles secret.
    Certificate,
}

/// Per record blob opened or sealed here, the record it holds.
pub struct RecordBlobs(());

impl Fact for RecordBlobs {
    const PREFIX: &'static [u8] = b"rb/";
    type Map = JMap<BlobId, RecordId>;
    type By = ();
}

/// A blob made for a unit.
#[derive(Clone, Debug)]
pub struct Made {
    pub id: BlobId,
    pub bytes: Vec<u8>,
    pub wrap: Wrap,
}

/// The key each part in `sections`, none opened here, is under.
fn shut_under<'a>(sections: impl IntoIterator<Item = &'a Section>) -> BTreeMap<usize, KeyId> {
    sections.into_iter().filter_map(|s| Some((s, s.under?))).flat_map(|(s, k)| s.ais.iter().map(move |ai| (*ai, k))).collect()
}

/// The thing of role commit `h`, if it is one.
fn role_of(h: &osis_commit::Header) -> Option<Tid> {
    h.aspects.first().map(|a| a.tid).filter(|_| h.kind.is_role())
}

/// One blob under each unit it goes under.
pub type Sent = Vec<(Unit, Made)>;

/// What taking an entry's blob did.
#[derive(Debug)]
pub enum Opened {
    Commit(CommitId, Ingested),
    /// A record: whether it was new and something here awaits it. One nothing awaits is kept loose until something does or the blob
    /// goes (`Engine::record_blob_gone`).
    Record(bool),
    /// A succession, or what one tells, that cannot be judged before this comes: as never received.
    Refused(Lack),
    /// A relay-only commit: whether it was new here, so passed on.
    Relayed(bool),
    /// No key held opens it.
    Shut,
    /// It opened and is bad: its sender is to blame.
    Bad,
}

/// What names an entry among a commit's under a unit, whatever blob holds it: its commit, when its deltas
/// end, and whether it is the header, with the purge request it carries, alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BodyId {
    pub commit: CommitId,
    pub ends: Option<Time>,
    pub header: bool,
}

impl BodyId {
    /// `c`'s body of its deltas ending at `ends`.
    pub fn of(commit: CommitId, ends: Option<Time>) -> BodyId {
        BodyId { commit, ends, header: false }
    }
    /// `c`'s header alone, which never ends.
    pub fn header(commit: CommitId) -> BodyId {
        BodyId { commit, ends: None, header: true }
    }
    /// The least ID of the commit's.
    pub fn first(commit: CommitId) -> BodyId {
        BodyId::of(commit, None)
    }
}

impl Entry {
    pub fn id(&self) -> BodyId {
        BodyId { commit: self.commit, ends: self.ends, header: self.form == Form::Header }
    }
    /// Its blob is one section under the blob key, holding what this entry holds and no more.
    pub fn copy(&self) -> bool {
        !matches!(self.form, Form::Shared | Form::Header)
    }
    /// It is of a role commit, its header alone too: whoever holds the unit needs it, whatever covers its commit.
    pub fn judges(&self) -> bool {
        matches!(self.form, Form::Role | Form::Certificate)
    }
}

/// A commit's entries under one unit, in order of their IDs: one or two, so no map.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bodies(Box<[Entry]>);

impl Bodies {
    pub fn get(&self, id: &BodyId) -> Option<&Entry> {
        self.0.iter().find(|e| e.id() == *id)
    }
    pub fn iter(&self) -> impl Iterator<Item = &Entry> {
        self.0.iter()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<Vec<Entry>> for Bodies {
    fn from(mut v: Vec<Entry>) -> Bodies {
        v.sort_by_key(Entry::id);
        Bodies(v.into())
    }
}

impl State {
    /// The entries commit `c` has under `u`, whose things are `things` (`Covers`; its own alone for a unit
    /// that is no kept unit), for a node holding `u` as `h`: those its record gives, a lasting header aside. A
    /// content entry names the parts it is of, held here or not; a role commit's, those held.
    pub(crate) fn carried(&self, u: &Unit, h: Holding, things: &BTreeSet<Tid>, c: &CommitId) -> Vec<Entry> {
        let Some(m) = self.ix.commits.get(c) else { return Vec::new() };
        let entry = |ends, parts, form| Entry { commit: *c, ends, parts, form };
        if m.view.kind.is_role() {
            let Some(t) = m.view.aspects.first().map(|a| a.tid) else { return Vec::new() };
            let whole = || (0..m.parts()).filter(|ai| m.holds(*ai)).collect();
            // one of another thing of the scope goes whole too, as its seals are how the unit's readers open it
            let form = if Some(t) == u.tid() { Form::Role } else { Form::Certificate };
            return if things.contains(&t) { vec![entry(None, whole(), form)] } else { Vec::new() };
        }
        let mut out = Vec::new();
        if h != Holding::Read {
            return out;
        }
        let (mut by, mut request): (BTreeMap<Option<Time>, PartSet>, PartSet) = (BTreeMap::new(), PartSet::new());
        for (ai, a) in m.view.aspects.iter().enumerate() {
            if things.contains(&a.tid) && matches!(m.hold(ai), Some(Hold::Body | Hold::Missing(_) | Hold::Dropped(_))) {
                match a.ak.as_str() == osis_commit::retention::PURGE {
                    true => request.insert(ai),
                    false => by.entry(m.header.ends(ai).map(Time)).or_default().insert(ai),
                };
            }
        }
        if !request.is_empty() {
            out.push(entry(None, request, Form::Header));
        }
        for (ends, parts) in by {
            // a destroyed thing's seals are gone: the unit's readers open none of its sections
            let shut = parts.iter().filter_map(|ai| m.view.aspects.get(*ai)).any(|a| Some(a.tid) != u.tid() && self.destroyed(&a.tid));
            out.push(entry(ends, parts, if shut { Form::Copy } else { Form::Shared }));
        }
        out
    }

    /// The secrets an entry under `u` is tried with (spec/wire.md §5 Wrap): its thing's keys, the newest
    /// first, each with its roles secret, then the roles secrets held alone; each with its key.
    pub(super) fn unit_secrets(&self, u: &Unit) -> Vec<(Secret32, Option<KeyId>)> {
        let Some(t) = &u.tid() else { return Vec::new() };
        let mut keys = self.data_keys_of(t);
        let held = self.thing_keys(t);
        keys.sort_by_key(|(id, _)| std::cmp::Reverse(held.records.get(id).map(|r| r.n)));
        let alone = self.roles_secrets(t).into_iter().map(|s| (s, None));
        keys.iter().flat_map(|(id, k)| [(k.secret().clone(), Some(*id)), (k.roles_secret(), None)]).chain(alone).collect()
    }

    /// The key part `ai` of `c` on `t` goes under afresh, where this node may encrypt it so.
    pub(super) fn sealing_key(&self, c: &CommitId, ais: &[usize], t: &Tid) -> Option<(Secret32, Option<KeyId>)> {
        let m = self.ix.commits.get(c)?;
        let (id, k) = self.write_key(t).filter(|_| self.may_encrypt(t))?;
        let floor = self.key_floor(t, &id);
        let passes = |ai: &usize| m.view.aspects.get(*ai).is_some_and(|a| self.passes_on(c, *ai, t, a.ak.as_str(), floor));
        ais.iter().all(passes).then(|| (k.secret().clone(), Some(id)))
    }
}

impl Engine {
    /// The entries commit `c` has under `u` as held here: what another node sharing `u` is given of it.
    pub fn unit_entries(&mut self, u: &Unit, c: &CommitId) -> Result<Vec<Entry>> {
        let all = self.bodies_as(u, Holding::Read, c)?;
        let Some(m) = self.core.ix.commits.get(c) else { return Ok(Vec::new()) };
        let held = |e: &Entry| Entry { parts: e.parts.iter().copied().filter(|ai| m.holds(*ai)).collect(), ..e.clone() };
        Ok(all.iter().map(|e| (e, held(e))).filter(|(e, h)| e.parts.is_empty() || !h.parts.is_empty() || e.judges()).map(|x| x.1).collect())
    }

    /// The entries commit `c` has under `u` at a node holding `u` as `h` (`State::carried`), and the header of
    /// one lasting on a thing of the unit that no body of it stays for (spec/history.md §8).
    pub(crate) fn bodies_as(&mut self, u: &Unit, h: Holding, c: &CommitId) -> Result<Bodies> {
        let things = self.things_of(u)?;
        let mut out = self.judged(|st| st.carried(u, h, &things, c));
        let m = self.core.ix.commits.get(c).filter(|m| h == Holding::Read && !m.view.kind.is_role());
        // a body all of whose parts dropped is an entry still, for what holds it to go by, and stays nowhere
        let stays = |m: &crate::engine::Meta, e: &Entry| e.form == Form::Header || e.ends.is_none() && e.parts.iter().any(|ai| !m.is_dropped(*ai));
        if m.is_some_and(|m| !out.iter().any(|e| stays(m, e)) && crate::retention::lasting(&self.core, m, &|t| things.contains(t))) {
            out.push(Entry { commit: *c, ends: None, parts: PartSet::new(), form: Form::Header });
        }
        Ok(out.into())
    }

    /// The things whose commits `u` carries: all it covers for a kept unit, its own for another.
    pub(crate) fn things_of(&mut self, u: &Unit) -> Result<BTreeSet<Tid>> {
        Ok(match u {
            Unit::Kept(t) => self.covers(t)?.things.clone(),
            Unit::Thing(t) => BTreeSet::from([*t]),
            Unit::Keys(_) => BTreeSet::new(),
        })
    }

    /// The records `u` carries beside its commits: in the clear its own thing's, or its actor's whole key unit; and, of a kept unit,
    /// sealed, those of the other things and actors its certificates are on.
    pub fn unit_records(&mut self, u: &Unit) -> Result<(Vec<RecordId>, Vec<RecordId>)> {
        let cover = if let Unit::Kept(t) = u { self.covers(t)? } else { Default::default() };
        Ok(self.judged(|st| {
            let thing = |t: &Tid| st.created(t).map(|_| RecordId::Thing(*t));
            let others = cover.things.iter().filter(|t| Some(**t) != u.tid()).filter_map(thing);
            let sealed = others.chain(cover.actors.iter().flat_map(|f| st.key_unit(f))).collect();
            let own = u.actor().map(|f| st.key_unit(&f)).unwrap_or_default();
            (u.tid().iter().filter_map(thing).chain(own).collect(), sealed)
        }))
    }

    /// Held record `r`'s blob under `u`, in the clear where `open`. Every node making it by the same key of `u`'s thing
    /// makes the same bytes (spec/wire.md §3 Record blob), so nodes that log it at once log one entry; `fresh`: under a
    /// random key, where that one is deleted. A sealed one is a function of a secret no blind store holds, or one
    /// that knows a thing's record could tell it is there. None where it is not held, or this node may not encrypt under `u`'s
    /// thing.
    pub fn seal_record(&mut self, u: &Unit, r: &RecordId, open: bool, fresh: bool, rng: &mut dyn NodeRng) -> Result<Option<Made>> {
        let secret = match open {
            true => Secret32::from_bytes([0; 32]),
            false => match u.tid().and_then(|t| self.judged(|st| st.write_key(&t))) {
                Some((_, k)) => k.roles_secret(),
                None => return Ok(None),
            },
        };
        let Some(plain) = self.read(|tx| crate::actors::record(tx, r))?.map(|r| r.encode()) else { return Ok(None) };
        let (key, salt) = match fresh {
            true => (BlobKey::fresh(rng), osis_blob::Prefix::random_salt(rng)),
            false => BlobKey::of_record(&secret, &plain),
        };
        let (key, bytes) = osis_blob::frame_under(key, &osis_blob::Prefix::new(salt, None)?, &plain)?;
        let id = osis_blob::blob_id(&bytes);
        let form = if open { Form::Role } else { Form::Certificate };
        let Some(wrap) = self.wrap(u, form, &id, &key, 0)? else { return Ok(None) };
        self.note_record(&id, *r)?;
        if let RecordId::Told(s) = r {
            self.note_told(s, &id)?;
        }
        Ok(Some(Made { id, bytes, wrap }))
    }

    /// Entry `e` of `u` as a fresh blob, `held` the sections of held blobs of its commit, which go as they
    /// came where this node may not make one afresh (spec/keys.md §10 Passing on). None where a part of it
    /// can go neither way, or no wrap may be made.
    pub fn seal_entry(&mut self, u: &Unit, e: &Entry, held: &[Section], rng: &mut dyn NodeRng) -> Result<Option<Made>> {
        self.seal_with(u, e, held, Vec::new(), rng)
    }

    /// `seal_entry` with `more`, parts of the commit its record holds no body of.
    pub(super) fn seal_with(&mut self, u: &Unit, e: &Entry, held: &[Section], more: Vec<osis_commit::Part>, rng: &mut dyn NodeRng) -> Result<Option<Made>> {
        let c = e.commit;
        let Some(blob) = self.read(|tx| tx.get_commit(&c))? else { return Ok(None) };
        let Some(h) = self.header(&c) else { return Ok(None) };
        let mut blob = (*blob).clone();
        blob.parts.extend(more);
        blob.parts.sort_by_key(|p| p.ai);
        blob.parts.dedup_by_key(|p| p.ai);
        // a shared blob takes every part held of its body
        let shared = !e.copy() && !e.parts.is_empty();
        blob.parts.retain(|p| e.parts.contains(&p.ai) || shared && h.ends(p.ai).map(Time) == e.ends && osis_commit::carries_request(&h, &[p.ai]) == (e.form == Form::Header));
        let key = BlobKey::fresh(rng);
        let (env, sections) = if e.parts.is_empty() {
            (osis_commit::seal_header_only(&blob), Vec::new())
        } else if shared {
            let thing = |ai: usize| h.aspects.get(ai).map(|a| a.tid);
            let st = &self.core.st;
            osis_commit::seal_commit_keyed(&blob, thing, |t, ais| st.sealing_key(&c, ais, t.as_ref()?), held, rng)?
        } else {
            osis_commit::seal_commit_keyed(&blob, |_| (), |(), _| Some((key.secret().clone(), None)), &[], rng)?
        };
        let ais: BTreeSet<usize> = env.ais().into_iter().collect();
        if !e.parts.is_subset(&ais) {
            return Ok(None);
        }
        // every content part on the unit's thing it holds comes to whoever its wrap opens for
        let order = super::fetch_order(&h);
        let salt = osis_blob::Prefix::random_salt(rng);
        let class = osis_blob::Class::of_marker(h.ephemeral);
        let prefix = osis_blob::Prefix::new(salt, osis_commit::blob_end(&h, &env.ais())?.map(Time))?.with_class(class);
        let (key, bytes) = osis_blob::frame_under(key, &prefix, &env.encode())?;
        let id = osis_blob::blob_id(&bytes);
        if !e.judges() && !self.passes_to(u, e) {
            return Ok(None);
        }
        let Some(wrap) = self.wrap(u, e.form, &id, &key, order)? else { return Ok(None) };
        let kept: Vec<&Section> = env.sections.iter().filter(|s| !s.ais.iter().any(|ai| blob.part(*ai).is_some())).collect();
        let (sealed, shut) = (kept.iter().map(|s| s.digest()).collect(), shut_under(kept));
        let things = e.parts.iter().filter_map(|ai| h.aspects.get(*ai)).map(|a| a.tid).collect();
        let role = role_of(&h);
        let seal = Some(Arc::new(BlobSeal { len: bytes.len() as u64, key, sections }));
        let row = BlobOf { commit: c, memory: h.ephemeral.is_some(), parts: blob.parts.iter().map(|p| p.ai).filter(|ai| ais.contains(ai)).collect(), sealed, shut, copy: e.copy(), ends: e.ends, request: osis_commit::carries_request(&h, &env.ais()), unchecked: false, salt, ais, things, role, seal };
        self.run(|tx| note_blob(tx, &id, row))?;
        Ok(Some(Made { id, bytes, wrap }))
    }

    /// Whether `u`'s readers may be given entry `e`'s header and content parts on `u`'s thing by its newest key
    /// (spec/keys.md §10).
    pub(super) fn passes_to(&self, u: &Unit, e: &Entry) -> bool {
        self.judged(|st| {
            let Some(t) = u.tid() else { return false };
            let floor = st.write_floor(&t);
            let Some(m) = st.ix.commits.get(&e.commit) else { return false };
            e.parts.iter().filter_map(|ai| Some((*ai, m.view.aspects.get(*ai)?))).filter(|(_, a)| a.tid == t).all(|(ai, a)| st.passes_on(&e.commit, ai, &t, a.ak.as_str(), floor))
        })
    }

    /// Blob `id`'s key under `u`: in the clear for a role entry, under the roles secret of the unit's newest
    /// key for a certificate, under that key for the rest. None where this node may not encrypt by it.
    pub(super) fn wrap(&mut self, u: &Unit, form: Form, id: &BlobId, key: &Secret32, order: u64) -> Result<Option<Wrap>> {
        if form == Form::Role {
            return Ok(Some(Wrap::Open(osis_crypto::open_wrap(key, order))));
        }
        let Some((_, k)) = u.tid().and_then(|t| self.judged(|st| st.write_key(&t).filter(|_| st.may_encrypt(&t)))) else { return Ok(None) };
        let secret = if form == Form::Certificate { k.roles_secret() } else { k.secret().clone() };
        Ok(Some(Wrap::Sealed(osis_crypto::wrap(&secret, id, key, order)?)))
    }

    /// Takes blob `bytes`, an entry under `u` with wrap `wrap`: what of it opens here is ingested, with the
    /// key each part came under.
    pub fn open_entry(&mut self, u: &Unit, wrap: &Wrap, bytes: &[u8]) -> Result<Opened> {
        match self.take_entry(u, wrap, bytes) {
            Err(e) if e.class() == ErrorClass::BadInput => Ok(Opened::Bad),
            r => r,
        }
    }

    fn take_entry(&mut self, u: &Unit, wrap: &Wrap, bytes: &[u8]) -> Result<Opened> {
        let id = osis_blob::blob_id(bytes);
        if self.core.faults.open_fault.contains(&id) {
            return Err(Error::BadInput("a planted refusal"));
        }
        let secrets = self.judged(|st| st.unit_secrets(u));
        let Some((by, key, _)) = osis_blob::unwrap_any(secrets.iter().map(|x| &x.0), &id, wrap) else { return Ok(Opened::Shut) };
        let (prefix, plain) = osis_blob::open(bytes, &key)?;
        if Record::is(&plain) {
            let r = Record::decode(&plain)?;
            let t = r.id();
            // Invariant: whoever may ask for an actor's keys may give them, so a key unit holds nothing of another's
            let of = match &r {
                Record::Thing(_) => None,
                Record::Actor(a) => Some(a.id()),
                Record::Succession(s) => Some(s.actor()),
                Record::Told(s, _) => self.core.ix.successions.get(s).map(|h| h.signed.actor()),
            };
            if u.actor().is_some_and(|f| of.is_some_and(|of| of != f) || matches!(r, Record::Thing(_))) {
                return Err(Error::BadInput("a record in the key unit of another actor"));
            }
            if !self.core.st.has_record(&t)
                && let Some(l) = self.judged(|st| st.lacks(&r))
            {
                if let (Lack::Key(f), Record::Succession(s)) = (l, &r)
                    && self.core.actor(&f).is_some()
                {
                    self.core.applying.ahead.refused(f, s.body.ts);
                }
                return Ok(Opened::Refused(l));
            }
            self.note_record(&id, t)?;
            let mut new = false;
            if !self.core.st.has_record(&t) {
                match r {
                    r if crate::apply::awaits_record(&self.core.st, &r) => new = self.learn_records(vec![r])? > 0,
                    // (what is told by a succession held for nothing stays nowhere)
                    Record::Told(..) => {}
                    r => self.core.st.loose.keep(id, r),
                }
            }
            if let RecordId::Told(s) = t {
                self.note_told(&s, &id)?;
            }
            return Ok(Opened::Record(new));
        }
        // a key unit holds records alone
        let Some(of_unit) = u.tid() else { return Err(Error::BadInput("a commit in a key unit")) };
        let env = Envelope::decode(&plain)?;
        // what is in the clear is a role commit: content so is its sender's fault
        if wrap.is_open() && !env.header.kind.is_role() {
            return Err(Error::BadInput("content under an open wrap"));
        }
        let Some(h) = self.held_resolved(env.header.clone())? else {
            return self.take_unresolved(env, &prefix, id, &key);
        };
        let ais = env.ais();
        if ais.iter().any(|ai| *ai >= h.aspects.len()) {
            return Err(Error::BadInput("part index out of range"));
        }
        if !prefix.agrees(osis_commit::blob_end(&h, &ais)?.map(Time), osis_blob::Class::of_marker(h.ephemeral)) {
            return Err(Error::BadInput("blob prefix disagrees with its header"));
        }
        let of = |s: &Section| s.ais.first().and_then(|ai| h.aspects.get(*ai)).map(|a| a.tid);
        let st = &self.core.st;
        let opened = env.open(|s| match (s.under, of(s)) {
            (None, _) => Some(key.clone()),
            (Some(k), Some(t)) if crate::closure::reads(st, &t) => st.data_key(&t, &k).map(|k| k.secret().clone()),
            _ => None,
        })?;
        let copy = env.sections.iter().any(|s| s.under.is_none());
        // a copy's parts on the unit's thing came under the key its wrap opened by
        let wrapped = by.and_then(|i| secrets.get(i)).and_then(|x| x.1);
        let mut under: Vec<(Tid, KeyId, Vec<&osis_commit::Part>)> = Vec::new();
        for s in &env.sections {
            let (Some(t), parts) = (of(s), s.ais.iter().filter_map(|ai| opened.commit.part(*ai)).collect::<Vec<_>>()) else { continue };
            match (s.under, wrapped) {
                (Some(k), _) => under.push((t, k, parts)),
                (None, Some(k)) => under.push((of_unit, k, parts.into_iter().filter(|p| h.aspects.get(p.ai).is_some_and(|a| a.tid == of_unit)).collect())),
                _ => {}
            }
        }
        if h.ephemeral == Some(osis_commit::EphClass::Relay) {
            return Ok(Opened::Relayed(self.ingest_relay_blob(opened.commit)?));
        }
        self.note_opened(&h, &under);
        let parts: PartSet = opened.commit.parts.iter().map(|p| p.ai).collect();
        let thing = role_of(&h);
        let row = BlobOf {
            commit: env.id(),
            memory: h.ephemeral.is_some(),
            things: parts.iter().filter_map(|ai| h.aspects.get(*ai)).map(|a| a.tid).collect(),
            sealed: opened.sealed.iter().map(Section::digest).collect(),
            shut: shut_under(&opened.sealed),
            parts,
            copy,
            ends: prefix.expiry(),
            request: osis_commit::carries_request(&h, &ais),
            unchecked: false,
            salt: *prefix.salt(),
            role: thing,
            ais: ais.into_iter().collect(),
            seal: Some(Arc::new(BlobSeal { len: bytes.len() as u64, key, sections: opened.seals })),
        };
        let c = env.id();
        let took = self.take_opened(&opened.commit)?;
        // a blob of a commit refused is as never received
        if !matches!(took, Ingested::Refused(..)) {
            self.run(|tx| note_blob(tx, &id, row))?;
        }
        Ok(Opened::Commit(c, took))
    }

    fn note_record(&mut self, b: &BlobId, t: RecordId) -> Result<()> {
        if self.core.ix.record_blobs.contains_key(b) {
            return Ok(());
        }
        self.run(|tx| {
            tx.core.ix.record_blobs.put(RecordBlobs(()), *b, t);
            Ok(())
        })
    }

    /// The blob that every node makes in the clear of what succession `s` tells, made of what is held of it.
    fn told_blob(&mut self, s: &SuccessionId) -> Result<Option<(BlobId, Vec<u8>)>> {
        let Some(plain) = self.read(|tx| crate::actors::record(tx, &RecordId::Told(*s)))?.map(|r| r.encode()) else { return Ok(None) };
        let (key, salt) = BlobKey::of_record(&Secret32::from_bytes([0; 32]), &plain);
        let bytes = osis_blob::frame_under(key, &osis_blob::Prefix::new(salt, None)?, &plain)?.1;
        Ok(Some((osis_blob::blob_id(&bytes), bytes)))
    }

    /// `b` holds what succession `s` tells. Where it is the one every node makes it is made again whenever asked (`made_told`), so what
    /// is told is kept once.
    fn note_told(&mut self, s: &SuccessionId, b: &BlobId) -> Result<()> {
        if self.core.ix.tolds.get(s) != Some(&None) {
            return Ok(());
        }
        let Some((_, bytes)) = self.told_blob(s)?.filter(|x| x.0 == *b) else { return Ok(()) };
        self.run(|tx| {
            tx.blobs.made(b, bytes.len() as u64, false);
            crate::actors::set_told_blob(tx, s, Some((*b, bytes.len() as u64)));
            Ok(())
        })
    }

    /// Record blob `b` made again, where the engine makes it (`note_told`).
    pub(super) fn made_told(&mut self, b: &BlobId) -> Result<Option<Vec<u8>>> {
        let Some(RecordId::Told(s)) = self.record_blob(b) else { return Ok(None) };
        if self.core.ix.tolds.get(&s).copied().flatten().is_none_or(|x| x.0 != *b) {
            return Ok(None);
        }
        Ok(self.told_blob(&s)?.map(|x| x.1))
    }

    /// The record that blob `b` holds, where it is a record blob opened or sealed here.
    pub fn record_blob(&self, b: &BlobId) -> Option<RecordId> {
        self.core.ix.record_blobs.get(b).copied()
    }

    /// Every record blob noted, and a cursor over those noted from now on.
    pub fn record_blobs(&self) -> (Vec<BlobId>, osis_base::memo::Feed<BlobId>) {
        (self.core.ix.record_blobs.keys().copied().collect(), self.core.ix.record_blobs.feed())
    }

    /// Whether entry `id` under `u` is one every node holding `u` opens (spec/sync-store.md §2 Wraps), whatever
    /// `u` carries now.
    pub fn role_entry(&self, u: &Unit, id: &BodyId) -> bool {
        self.core.ix.commits.get(&id.commit).is_some_and(|m| m.view.kind.is_role() && m.view.aspects.first().is_some_and(|a| Some(a.tid) == u.tid()))
    }

    /// The units held here whose scope has `t`.
    pub fn carrying(&mut self, t: &Tid) -> Result<BTreeSet<Unit>> {
        self.follow_kept()?;
        let own = self.core.st.holdings(t).into_iter().map(|x| x.0);
        Ok(own.chain(self.kept_over(t)).collect())
    }

    /// Nothing here names record blob `b` any more: its record goes, where it alone brought it and nothing awaited it.
    pub fn record_blob_gone(&mut self, b: &BlobId) -> Result<()> {
        self.core.st.loose.forget(b);
        if !self.core.ix.record_blobs.contains_key(b) {
            return Ok(());
        }
        self.run(|tx| {
            if let Some(RecordId::Told(s)) = tx.core.ix.record_blobs.take(RecordBlobs(()), b)
                && let Some((_, len)) = tx.core.ix.tolds.get(&s).copied().flatten().filter(|x| x.0 == *b)
            {
                tx.blobs.unmade(b, None, len, false);
                crate::actors::set_told_blob(tx, &s, None);
            }
            Ok(())
        })
    }

    /// Takes blob `b` (`env`), whose header's lists are not held: its header alone, which pends for them, the
    /// blob opened again once they are (`BlobOf::unchecked`).
    fn take_unresolved(&mut self, env: Envelope, prefix: &osis_blob::Prefix, b: BlobId, key: &Secret32) -> Result<Opened> {
        if env.header.ephemeral == Some(osis_commit::EphClass::Relay) {
            return Err(Error::BadInput("a relay-only commit with linked lists"));
        }
        let c = env.id();
        let env_thing = role_of(&env.header);
        let row = BlobOf { commit: c, memory: env.header.ephemeral.is_some(), parts: PartSet::new(), sealed: env.sections.iter().map(Section::digest).collect(), shut: BTreeMap::new(), copy: env.sections.iter().any(|s| s.under.is_none()), ends: prefix.expiry(), request: false, unchecked: true, salt: *prefix.salt(), ais: env.ais().into_iter().collect(), things: BTreeSet::new(), role: env_thing, seal: None };
        // a role commit is held only with its grant parts (spec/commits.md §2 Held whole), which open by the blob's key:
        // without them it would be refused once its lists come
        let held = match env.header.kind.is_role() {
            true => env.open(|s| s.under.is_none().then(|| key.clone()))?.commit,
            false => CommitBlob { header: env.header, sigs: env.sigs, parts: Vec::new() },
        };
        let took = self.take_opened(&held)?;
        // a blob of a commit refused is as never received
        if !matches!(took, Ingested::Refused(..)) {
            self.run(|tx| note_blob(tx, &b, row))?;
        }
        Ok(Opened::Commit(c, took))
    }

    /// The ephemeral signals this node fired and has not sent, each commit sealed for every unit its parts
    /// are in here (spec/sync-compaction.md §2 Relay-only commits). One this node may not encrypt now is not
    /// sent.
    pub fn take_relays(&mut self, rng: &mut dyn NodeRng) -> Result<Vec<(CommitId, Sent)>> {
        let mut out = Vec::new();
        for c in self.take_signals() {
            let h = &c.blob.header;
            let things: BTreeSet<Tid> = h.things().into_iter().filter(|t| self.core.ix.closure.reads_now(t)).collect();
            let st = &self.core.st;
            let key = |t: &Tid| st.write_key(t).filter(|_| st.may_encrypt(t)).map(|(id, k)| (k.secret().clone(), Some(id)));
            let env = osis_commit::seal_commit(&c.blob, |ai| h.aspects.get(ai).map(|a| a.tid), |t, _| key(t.as_ref()?), &[], rng)?;
            let prefix = osis_blob::Prefix::new(osis_blob::Prefix::random_salt(rng), osis_commit::blob_end(h, &env.ais())?.map(Time))?.with_class(osis_blob::Class::of_marker(h.ephemeral));
            let (blob_key, bytes) = osis_blob::frame(&prefix, &env.encode(), rng)?;
            let (id, order) = (osis_blob::blob_id(&bytes), super::fetch_order(h));
            let mut made = Vec::new();
            for u in things.into_iter().map(Unit::Thing) {
                if let Some(wrap) = self.wrap(&u, Form::Shared, &id, &blob_key, order)? {
                    made.push((u, Made { id, bytes: bytes.clone(), wrap }));
                }
            }
            out.push((c.id, made));
        }
        Ok(out)
    }

    fn take_opened(&mut self, b: &CommitBlob) -> Result<Ingested> {
        match b.header.ephemeral {
            Some(_) => self.ingest_memory(&b.encode()),
            None => self.ingest(&b.encode(), Vec::new()),
        }
    }
}
