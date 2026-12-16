//! What a unit carries of a commit, and its blobs made and opened (spec/sync-judgement.md §1, §2;
//! spec/sync-store.md §2 Wraps; spec/keys.md §10).
//!
//! - `State::carried`: the entries of a commit under a unit, a function of what is held: content bodies, one
//!   per time their deltas end; a role commit whole under its own thing's units; what an actor's log shows
//!   of it under its log, and under a kept unit whose store judges by it.
//! - `Engine::seal_entry`: such an entry as a fresh blob with its wrap. Content goes under each thing's newest
//!   current key and only where this node may encrypt by it; a section that may not be made goes as it came
//!   in a held blob, or not at all.
//! - `Engine::open_entry`: an entry's blob opened and taken.

use super::bodies::note_blob;
use crate::Ingested;
use crate::engine::{Engine, State};
use crate::error::{Error, Result};
use crate::sync::{BlobOf, BlobSeal, PartSet, Unit, UnitKind, Wrap};
use osis_base::{BlobId, Classified, CommitId, CreationRecord, ErrorClass, KeyId, Tid, Time};
use osis_commit::{CommitBlob, Envelope, Section};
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
    /// This unit's alone, its parts under the blob key.
    Copy,
    /// A role entry: what every node holding the unit reads, its key in the clear.
    Role,
    /// Another thing's role parts in a kept unit, for its readers by the roles secret.
    Certificate,
}

/// A blob made for a unit.
#[derive(Clone, Debug)]
pub struct Made {
    pub id: BlobId,
    pub bytes: Vec<u8>,
    pub wrap: Wrap,
}

/// One blob under each unit it goes under.
pub type Sent = Vec<(Unit, Made)>;

/// What taking an entry's blob did.
#[derive(Debug)]
pub enum Opened {
    Commit(CommitId, Ingested),
    /// Creation records: how many were new of those something here awaits. The others are kept loose until
    /// something does or the blob goes (`Engine::record_blob_gone`).
    Records(usize),
    /// A relay-only commit: whether it was new here, so passed on.
    Relayed(bool),
    /// No key held opens it.
    Shut,
    /// It opened and is bad: its sender is to blame.
    Bad,
}

impl State {
    /// The entries commit `c` has under `u`, whose scope is `scope`.
    pub(crate) fn carried(&self, u: &Unit, scope: &BTreeSet<Tid>, c: &CommitId) -> Vec<Entry> {
        let Some(m) = self.ix.commits.get(c) else { return Vec::new() };
        let entry = |ends, parts, form| Entry { commit: *c, ends, parts, form };
        if m.view.kind.is_role() {
            let Some(t) = m.view.aspects.first().map(|a| a.tid) else { return Vec::new() };
            let own = t == u.tid && u.kind != UnitKind::Log;
            // a thing of the scope: whole, as its boxes are how the unit's readers open it
            let parts = match own || u.kind == UnitKind::Kept && scope.contains(&t) {
                true => self.gives(c).then(|| (0..m.parts()).filter(|ai| m.holds(*ai)).collect()),
                false if t == u.tid || u.kind == UnitKind::Kept && self.judged_under(u, scope, &t) => self.log_parts(&t, c),
                false => None,
            };
            let form = if u.kind == UnitKind::Kept && !own { Form::Certificate } else { Form::Role };
            return parts.map(|p| entry(None, p, form)).into_iter().collect();
        }
        if u.kind == UnitKind::Log {
            return Vec::new();
        }
        let mut out = Vec::new();
        // a request's header is for every node holding the unit of what it drops from
        if m.header.purge.iter().any(|i| *i.tid() == u.tid) {
            out.push(entry(None, PartSet::new(), Form::Role));
        }
        let mut by: BTreeMap<Option<Time>, PartSet> = BTreeMap::new();
        for ai in (0..m.parts()).filter(|ai| m.holds(*ai)) {
            by.entry(m.header.ends(ai).map(Time)).or_default().insert(ai);
        }
        let on = |ai: &usize| m.view.aspects.get(*ai).is_some_and(|a| scope.contains(&a.tid));
        for (ends, parts) in by {
            let mine: PartSet = parts.iter().copied().filter(|ai| on(ai)).collect();
            if mine.is_empty() {
                continue;
            }
            out.push(match u.kind == UnitKind::Kept && mine.len() < parts.len() {
                true => entry(ends, mine, Form::Copy),
                false => entry(ends, parts, Form::Shared),
            });
        }
        out
    }

    /// Whether a store of kept unit `u` is given `t`'s role commits sealed (spec/sync-judgement.md §2 Inside a
    /// kept unit): `t` is in its scope or reached from there, and its thing does not reach it, whose log says
    /// so in the clear.
    fn judged_under(&self, u: &Unit, scope: &BTreeSet<Tid>, t: &Tid) -> bool {
        *t != u.tid && (scope.contains(t) || scope.iter().any(|x| self.reaches_thing(x, t))) && !self.reaches_thing(&u.tid, t)
    }

    /// The secrets an entry under a unit of `t` is tried with (spec/wire.md §5 Wrap): `t`'s keys, the newest
    /// first, each with its roles secret, then the roles secrets held alone; each with its key.
    fn unit_secrets(&self, t: &Tid) -> Vec<(Secret32, Option<KeyId>)> {
        let mut keys = self.read_keys_of(t);
        let held = self.thing_keys(t);
        keys.sort_by_key(|(id, _)| std::cmp::Reverse(held.records.get(id).map(|r| r.n)));
        let alone = self.roles_secrets(t).into_iter().map(|s| (s, None));
        keys.iter().flat_map(|(id, k)| [(k.secret().clone(), Some(*id)), (k.roles_secret(), None)]).chain(alone).collect()
    }

    /// The key part `ai` of `c` on `t` goes under afresh, where this node may encrypt it so.
    fn sealing_key(&self, c: &CommitId, ais: &[usize], t: &Tid) -> Option<(Secret32, Option<KeyId>)> {
        let m = self.ix.commits.get(c)?;
        let (id, k) = self.write_key(t).filter(|_| self.may_encrypt(t))?;
        let floor = self.key_floor(t, &id);
        let passes = |ai: &usize| m.view.aspects.get(*ai).is_some_and(|a| self.passes_on(c, *ai, t, a.ak.as_str(), floor));
        ais.iter().all(passes).then(|| (k.secret().clone(), Some(id)))
    }
}

impl Engine {
    /// The entries commit `c` has under `u`.
    pub fn unit_entries(&mut self, u: &Unit, c: &CommitId) -> Result<Vec<Entry>> {
        let scope = self.scope(u)?;
        Ok(self.judged(|st| st.carried(u, &scope, c)))
    }

    /// The creation records `u` carries beside its commits: in the clear its own thing's, which its role
    /// entries are judged by, and, of a kept unit, sealed, those of the things its certificates are on.
    pub fn unit_records(&mut self, u: &Unit) -> Result<(Vec<CreationRecord>, Vec<CreationRecord>)> {
        let scope = self.scope(u)?;
        Ok(self.judged(|st| {
            let held = |t: &Tid| st.created(t).cloned();
            let mut more: Vec<CreationRecord> = match u.kind {
                UnitKind::Kept => st.ix.held.all_things().iter().filter(|t| st.judged_under(u, &scope, t)).filter_map(held).collect(),
                _ => Vec::new(),
            };
            more.sort_by_key(CreationRecord::tid);
            (held(&u.tid).into_iter().collect(), more)
        }))
    }

    /// `records` as a record blob under `u`, in the clear where `open`. None where this node may not encrypt
    /// under `u`'s thing.
    pub fn seal_records(&mut self, u: &Unit, records: &[CreationRecord], open: bool, rng: &mut dyn NodeRng) -> Result<Option<Made>> {
        let prefix = osis_blob::Prefix::new(osis_blob::Prefix::random_salt(rng), None)?;
        let (key, bytes) = osis_blob::frame(&prefix, &osis_commit::record_blob::encode_record_blob(records), rng)?;
        let id = osis_blob::blob_id(&bytes);
        let form = if open { Form::Role } else { Form::Certificate };
        Ok(self.wrap(u, form, &id, &key, 0)?.map(|wrap| Made { id, bytes, wrap }))
    }

    /// Entry `e` of `u` as a fresh blob, `held` the sections of held blobs of its commit, which go as they
    /// came where this node may not make one afresh (spec/keys.md §10 Passing on). None where a part of it
    /// can go neither way, or no wrap may be made.
    pub fn seal_entry(&mut self, u: &Unit, e: &Entry, held: &[Section], rng: &mut dyn NodeRng) -> Result<Option<Made>> {
        let c = e.commit;
        let Some(blob) = self.read(|tx| tx.get_commit(&c))? else { return Ok(None) };
        let Some(h) = self.header(&c) else { return Ok(None) };
        let mut blob = (*blob).clone();
        blob.parts.retain(|p| e.parts.contains(&p.ai));
        let key = BlobKey::fresh(rng);
        let (env, sections) = if e.parts.is_empty() {
            osis_commit::seal_header_only_keyed(&blob, &h, key.secret(), rng)?
        } else if e.form == Form::Shared {
            let thing = |ai: usize| h.aspects.get(ai).map(|a| a.tid);
            let st = &self.core.st;
            osis_commit::seal_commit_keyed(&blob, &h, thing, |t, ais| st.sealing_key(&c, ais, t.as_ref()?), held, rng)?
        } else {
            osis_commit::seal_commit_keyed(&blob, &h, |_| (), |(), _| Some((key.secret().clone(), None)), &[], rng)?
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
        if matches!(e.form, Form::Shared | Form::Copy) && !self.passes_to(u, e) {
            return Ok(None);
        }
        let Some(wrap) = self.wrap(u, e.form, &id, &key, order)? else { return Ok(None) };
        let sealed = env.sections.iter().filter(|s| !s.ais.iter().any(|ai| blob.part(*ai).is_some())).map(Section::digest).collect();
        let things = e.parts.iter().filter_map(|ai| h.aspects.get(*ai)).map(|a| a.tid).collect();
        let seal = Some(Arc::new(BlobSeal { len: bytes.len() as u64, key, sections }));
        let row = BlobOf { commit: c, memory: h.ephemeral.is_some(), parts: blob.parts.iter().map(|p| p.ai).filter(|ai| ais.contains(ai)).collect(), sealed, copy: e.form != Form::Shared, ends: e.ends, unchecked: false, salt, ais, things, seal };
        self.run(|tx| note_blob(tx, &id, row))?;
        Ok(Some(Made { id, bytes, wrap }))
    }

    /// Whether `u`'s readers may be given entry `e`'s header and content parts on `u`'s thing by its newest key
    /// (spec/keys.md §10).
    fn passes_to(&self, u: &Unit, e: &Entry) -> bool {
        self.judged(|st| {
            let floor = st.write_floor(&u.tid);
            let Some(m) = st.ix.commits.get(&e.commit) else { return false };
            e.parts.iter().filter_map(|ai| Some((*ai, m.view.aspects.get(*ai)?))).filter(|(_, a)| a.tid == u.tid).all(|(ai, a)| st.passes_on(&e.commit, ai, &u.tid, a.ak.as_str(), floor))
        })
    }

    /// Blob `id`'s key under `u`: in the clear for a role entry, under the roles secret of the unit's newest
    /// key for a certificate, under that key for the rest. None where this node may not encrypt by it.
    fn wrap(&mut self, u: &Unit, form: Form, id: &BlobId, key: &Secret32, order: u64) -> Result<Option<Wrap>> {
        if form == Form::Role {
            return Ok(Some(Wrap::Open(osis_crypto::open_wrap(key, order))));
        }
        let Some((_, k)) = self.judged(|st| st.write_key(&u.tid).filter(|_| st.may_encrypt(&u.tid))) else { return Ok(None) };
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
        let secrets = self.judged(|st| st.unit_secrets(&u.tid));
        let Some((by, key)) = osis_blob::unwrap_any(secrets.iter().map(|x| &x.0), &id, wrap) else { return Ok(Opened::Shut) };
        let (prefix, plain) = osis_blob::open(bytes, &key)?;
        if let Ok(records) = osis_commit::record_blob::decode_record_blob(&plain) {
            let (now, later): (Vec<CreationRecord>, Vec<CreationRecord>) = records.into_iter().partition(|r| crate::apply::awaits_record(&self.core.st, &r.tid()));
            for r in later {
                if self.core.created(&r.tid()).is_none() {
                    self.core.st.loose.keep(id, r);
                }
            }
            return Ok(Opened::Records(self.learn_records(now)?));
        }
        let env = Envelope::decode(&plain)?;
        let Some(h) = self.held_resolved(env.header.clone())? else { return Ok(Opened::Shut) };
        let ais = env.ais();
        if ais.iter().any(|ai| *ai >= h.aspects.len()) {
            return Err(Error::BadInput("part index out of range"));
        }
        if !prefix.agrees(osis_commit::blob_end(&h, &ais)?.map(Time), osis_blob::Class::of_marker(h.ephemeral)) {
            return Err(Error::BadInput("blob prefix disagrees with its header"));
        }
        // what is in the clear is a role commit or a request's header: content so is its sender's fault
        if wrap.is_open() && !h.kind.is_role() && !ais.is_empty() {
            return Err(Error::BadInput("content under an open wrap"));
        }
        let of = |s: &Section| s.ais.first().and_then(|ai| h.aspects.get(*ai)).map(|a| a.tid);
        let st = &self.core.st;
        let opened = env.open(|s| match (s.under, of(s)) {
            (None, _) => Some(key.clone()),
            (Some(k), Some(t)) if crate::closure::reads(st, &t) => st.read_key(&t, &k).map(|k| k.secret().clone()),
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
                (None, Some(k)) => under.push((u.tid, k, parts.into_iter().filter(|p| h.aspects.get(p.ai).is_some_and(|a| a.tid == u.tid)).collect())),
                _ => {}
            }
        }
        if h.ephemeral == Some(osis_commit::EphClass::Relay) {
            return Ok(Opened::Relayed(self.ingest_relay_blob(opened.commit)?));
        }
        self.note_opened(&h, &under);
        let parts: PartSet = opened.commit.parts.iter().map(|p| p.ai).collect();
        let row = BlobOf {
            commit: env.id(),
            memory: h.ephemeral.is_some(),
            things: parts.iter().filter_map(|ai| h.aspects.get(*ai)).map(|a| a.tid).collect(),
            sealed: opened.sealed.iter().map(Section::digest).collect(),
            parts,
            copy,
            ends: prefix.expiry(),
            unchecked: false,
            salt: *prefix.salt(),
            ais: ais.into_iter().collect(),
            seal: Some(Arc::new(BlobSeal { len: bytes.len() as u64, key, sections: opened.seals })),
        };
        let c = env.id();
        let took = self.take_opened(&opened.commit)?;
        self.run(|tx| note_blob(tx, &id, row))?;
        Ok(Opened::Commit(c, took))
    }

    /// No entry here names record blob `b` any more: what it alone brought and nothing awaited goes.
    pub fn record_blob_gone(&mut self, b: &BlobId) {
        self.core.st.loose.forget(b);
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
            let env = osis_commit::seal_commit(&c.blob, h, |ai| h.aspects.get(ai).map(|a| a.tid), |t, _| key(t.as_ref()?), &[], rng)?;
            let prefix = osis_blob::Prefix::new(osis_blob::Prefix::random_salt(rng), osis_commit::blob_end(h, &env.ais())?.map(Time))?.with_class(osis_blob::Class::of_marker(h.ephemeral));
            let (blob_key, bytes) = osis_blob::frame(&prefix, &env.encode(), rng)?;
            let (id, order) = (osis_blob::blob_id(&bytes), super::fetch_order(h));
            let mut made = Vec::new();
            for u in things.into_iter().map(Unit::thing) {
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
