//! What a unit carries of a commit, and its blobs made and opened (spec/sync-judgement.md §1, §2;
//! spec/sync-store.md §2 Wraps; spec/keys.md §10).
//!
//! - `State::carried`: the entries of a commit under a unit, a function of what is held: content bodies, one
//!   per time their deltas end; a role commit whole under its own thing's units; what an actor's log shows
//!   of it under its log, and under a kept unit whose readers judge by it.
//! - `Engine::seal_entry`: such an entry as a fresh blob with its wrap. Content goes under each thing's newest
//!   current key and only where this node may encrypt by it; a section that may not be made goes as it came
//!   in a held blob, or not at all.
//! - `Engine::open_entry`: an entry's blob opened and taken.

use super::bodies::note_blob;
use crate::Ingested;
use crate::closure::evidence::By;
use crate::engine::facts::Fact;
use crate::engine::maps::JMap;
use crate::engine::{Engine, Hold, State};
use crate::error::{Error, Result};
use crate::sync::{BlobOf, BlobSeal, Holding, PartSet, Unit, UnitKind, Wrap};
use osis_base::{BlobId, Classified, CommitId, CreationRecord, ErrorClass, KeyId, Tid, Time};
use osis_commit::{CommitBlob, Envelope, Section};
use osis_crypto::{BlobKey, NodeRng, Secret32};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What a unit of kind `k` carries of its own thing that every node holding it judges, so whose evidence goes open: who
/// keeps the thing in a blind store judges its role commits alone, who follows it those its log has.
fn judged_open(k: UnitKind) -> &'static [By] {
    match k {
        UnitKind::Thing => &[By::Role, By::Body, By::Stamp],
        UnitKind::Kept => &[By::Role, By::Stamp],
        UnitKind::Log => &[By::Role],
    }
}

/// One entry of a commit under a unit.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Entry {
    pub commit: CommitId,
    /// Its prefix expiry: when its deltas end.
    pub ends: Option<Time>,
    pub parts: PartSet,
    pub form: Form,
    /// The `roles.0` part alone of another thing's commit, as evidence (spec/sync-judgement.md §2 Evidence).
    pub grants: bool,
    /// That part is wanted under the unit and not held here: what stands on it waits.
    pub lacks: bool,
    /// Of a role commit: one entry, its header alone too.
    pub logged: bool,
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

/// Per record blob opened or sealed here, the things whose records it holds.
pub struct RecordBlobs(());

impl Fact for RecordBlobs {
    const PREFIX: &'static [u8] = b"rb/";
    type Map = JMap<BlobId, BTreeSet<Tid>>;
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

/// The thing of role commit `h`, if it is one, and whether a blob listing parts `ais` carries its `roles.0` part alone.
fn role_of<'a>(h: &osis_commit::Header, ais: impl IntoIterator<Item = &'a usize>) -> (Option<Tid>, bool) {
    let mut ais = ais.into_iter();
    let alone = ais.next().filter(|_| ais.next().is_none()).and_then(|ai| h.aspects.get(*ai)).is_some_and(|a| a.ak.as_str() == osis_commit::retention::ROLES);
    let thing = h.aspects.first().map(|a| a.tid).filter(|_| h.kind.is_role());
    (thing, alone && thing.is_some())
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

/// What names an entry among a commit's under a unit, whatever blob holds it: its commit, when its deltas
/// end, and whether it is the header alone or another thing's `roles.0` part alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BodyId {
    pub commit: CommitId,
    pub ends: Option<Time>,
    pub header: bool,
    pub grants: bool,
}

impl BodyId {
    /// `c`'s body of its deltas ending at `ends`.
    pub fn of(commit: CommitId, ends: Option<Time>) -> BodyId {
        BodyId { commit, ends, header: false, grants: false }
    }
    /// `c`'s header alone, which never ends.
    pub fn header(commit: CommitId) -> BodyId {
        BodyId { commit, ends: None, header: true, grants: false }
    }
    /// The least ID of the commit's.
    pub fn first(commit: CommitId) -> BodyId {
        BodyId::of(commit, None)
    }
}

impl Entry {
    pub fn id(&self) -> BodyId {
        BodyId { commit: self.commit, ends: self.ends, header: self.parts.is_empty() && !self.logged, grants: self.grants }
    }
    /// Its blob is one section under the blob key, holding what this entry holds and no more.
    pub fn copy(&self) -> bool {
        self.form != Form::Shared
    }
    /// It is of a role commit, or a header others judge by: whoever holds the unit needs it, whatever
    /// covers its commit.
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
    pub(crate) fn carried(&self, u: &Unit, h: Holding, things: &BTreeMap<Tid, bool>, c: &CommitId) -> Vec<Entry> {
        let Some(m) = self.ix.commits.get(c) else { return Vec::new() };
        let entry = |ends, parts, form| Entry { commit: *c, ends, parts, form, grants: false, lacks: false, logged: false };
        if m.view.kind.is_role() {
            let Some(t) = m.view.aspects.first().map(|a| a.tid) else { return Vec::new() };
            let own = t == u.tid && u.kind != UnitKind::Log;
            // one whose path gives nothing on the way goes as its header, if at all
            let ends = self.gives(c) && self.path_ends(c, &t);
            let whole = || (0..m.parts()).filter(|ai| m.holds(*ai) && !ends).collect();
            // a thing of the scope: whole, as its boxes are how the unit's readers open it
            if own {
                // a reader keeps one that gives nothing as it came (spec/sync-judgement.md §3)
                return (h == Holding::Read || self.gives(c)).then(|| Entry { logged: true, ..entry(None, whole(), Form::Role) }).into_iter().collect();
            }
            let base = match (u.kind, things.get(&t)) {
                (UnitKind::Kept, Some(true)) => self.gives(c).then(|| (whole(), false)),
                (UnitKind::Kept, Some(false)) => self.log_parts(&t, c),
                (UnitKind::Log, _) if t == u.tid => self.log_parts(&t, c),
                _ => None,
            };
            let form = if u.kind == UnitKind::Kept { Form::Certificate } else { Form::Role };
            // what the unit carries rests on a grant it writes: for its own thing as all judge it, and for a kept unit's
            // readers, sealed, the content of every thing of the scope
            let open = judged_open(u.kind);
            // one not held is wanted for what may apply once it comes too
            let wanted = || self.shown_on(&u.tid, &[By::Waits, By::Idle], c).filter(|g| !g.1);
            let shown = if t == u.tid { None } else { self.shown_on(&u.tid, open, c).or_else(wanted) };
            let sealed = || (u.kind == UnitKind::Kept && h == Holding::Read).then(|| things.iter().filter(|x| *x.1).find_map(|(x, _)| self.shown_on(x, &By::READERS, c)))?;
            // and what its readers judge by which of its boxes lead back: to no other, a blind store included
            let ring = || (h == Holding::Read && u.kind != UnitKind::Log).then(|| self.ring_shown(&u.tid, c))?;
            let (grants, at) = match shown {
                Some(g) => (Some(g), Form::Role),
                None if u.kind == UnitKind::Thing => (ring(), Form::Role),
                None => (sealed().or_else(ring), Form::Certificate),
            };
            let grants = grants.filter(|g| !g.1 || self.gives(c));
            let alone = |(ai, held): (usize, bool), form| Entry { grants: true, lacks: !held, logged: true, ..entry(None, if held { PartSet::from([ai]) } else { PartSet::new() }, form) };
            return match (base, grants) {
                (None, g) => g.map(|g| alone(g, at)).into_iter().collect(),
                // a blob holding another thing's `roles.0` part and nothing else is that part alone, as its blob says
                // (`Engine::blob_body`), however the unit came to carry it
                (Some((parts, lacks)), None) => {
                    let alone = t != u.tid && m.view.aspect(&t, osis_commit::retention::ROLES).is_some_and(|ai| parts == PartSet::from([ai]));
                    vec![Entry { lacks, logged: true, grants: alone, ..entry(None, parts, form) }]
                }
                // the part alone, whichever asks for it, is one entry, open to all who do
                (Some((parts, _)), Some(g)) if parts.is_empty() || parts == PartSet::from([g.0]) => vec![alone(g, at)],
                (Some((mut parts, lacks)), Some(g)) if at == Form::Certificate => {
                    parts.extend(g.1.then_some(g.0));
                    vec![Entry { lacks: lacks || !g.1, logged: true, ..entry(None, parts, form) }]
                }
                (Some((parts, lacks)), Some(g)) => vec![Entry { lacks, logged: true, ..entry(None, parts, form) }, alone(g, at)],
            };
        }
        if u.kind == UnitKind::Log {
            // what destroyed the actor: the headers it is judged by
            let shows = crate::retention::destroy::judged_destroyed(self, &u.tid, c);
            return shows.then(|| entry(None, PartSet::new(), Form::Role)).into_iter().collect();
        }
        let mut out = Vec::new();
        // a request's header is for every node holding the unit of what it drops from
        if m.header.purge.iter().any(|i| *i.tid() == u.tid) {
            out.push(entry(None, PartSet::new(), Form::Role));
        }
        if h != Holding::Read {
            return out;
        }
        let mut by: BTreeMap<Option<Time>, PartSet> = BTreeMap::new();
        for (ai, a) in m.view.aspects.iter().enumerate() {
            if things.get(&a.tid) == Some(&true) && matches!(m.hold(ai), Some(Hold::Body | Hold::Missing(_) | Hold::Dropped(_))) {
                by.entry(m.header.ends(ai).map(Time)).or_default().insert(ai);
            }
        }
        for (ends, parts) in by {
            // a destroyed thing's boxes are gone: the unit's readers open none of its sections
            let shut = parts.iter().filter_map(|ai| m.view.aspects.get(*ai)).any(|a| a.tid != u.tid && self.destroyed(&a.tid));
            out.push(entry(ends, parts, if shut { Form::Copy } else { Form::Shared }));
        }
        out
    }

    /// The secrets an entry under a unit of `t` is tried with (spec/wire.md §5 Wrap): `t`'s keys, the newest
    /// first, each with its roles secret, then the roles secrets held alone; each with its key.
    pub(super) fn unit_secrets(&self, t: &Tid) -> Vec<(Secret32, Option<KeyId>)> {
        let mut keys = self.read_keys_of(t);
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
    /// The entries commit `c` has under `u` as held here: what another holder of `u` is given of it.
    pub fn unit_entries(&mut self, u: &Unit, c: &CommitId) -> Result<Vec<Entry>> {
        let (all, gives) = (self.bodies_as(u, Holding::Read, c)?, self.gives(c));
        let Some(m) = self.core.ix.commits.get(c) else { return Ok(Vec::new()) };
        let held = |e: &Entry| Entry { parts: e.parts.iter().copied().filter(|ai| m.holds(*ai)).collect(), ..e.clone() };
        Ok(all.iter().filter(|_| gives || !m.view.kind.is_role()).map(|e| (e, held(e))).filter(|(e, h)| e.parts.is_empty() || !h.parts.is_empty() || e.judges()).map(|x| x.1).collect())
    }

    /// The entries commit `c` has under `u` at a node holding `u` as `h` (`State::carried`), and the header of
    /// one lasting on a thing of the unit that no body of it stays for (spec/history.md §8).
    pub(crate) fn bodies_as(&mut self, u: &Unit, h: Holding, c: &CommitId) -> Result<Bodies> {
        let things = self.things_of(u)?;
        let mut out = self.judged(|st| st.carried(u, h, &things, c));
        if h == Holding::Read && u.kind != UnitKind::Log && !out.iter().any(|e| e.ends.is_none()) && self.may_last(c) {
            let on = |_: &crate::engine::Core, t: &Tid| things.get(t) == Some(&true);
            if self.read(|tx| crate::retention::lasting(tx, c, &on))? {
                out.push(Entry { commit: *c, ends: None, parts: PartSet::new(), form: Form::Shared, grants: false, lacks: false, logged: false });
            }
        }
        Ok(out.into())
    }

    /// Whether commit `c` is one that may last (spec/history.md §8 Lasting): a content commit of a request or
    /// of a delta that never leaves history.
    fn may_last(&self, c: &CommitId) -> bool {
        let Some(m) = self.core.ix.commits.get(c).filter(|m| !m.view.kind.is_role() && !m.view.memory) else { return false };
        m.view.purges || m.header.aspects.iter().any(|a| crate::retention::history::permanent(&self.core, &m.header, a))
    }

    /// The things whose commits `u` carries: all it covers for a kept unit, its own for another.
    pub(crate) fn things_of(&mut self, u: &Unit) -> Result<Arc<BTreeMap<Tid, bool>>> {
        match u.kind {
            UnitKind::Kept => self.covers(u),
            UnitKind::Thing | UnitKind::Log => Ok(Arc::new(BTreeMap::from([(u.tid, true)]))),
        }
    }

    /// The creation records `u` carries beside its commits: in the clear its own thing's and those of the paths its
    /// role entries are judged by (`State::records_on`), and, of a kept unit, sealed, those of the things its certificates
    /// are on and of the paths its content is judged by.
    pub fn unit_records(&mut self, u: &Unit) -> Result<(Vec<CreationRecord>, Vec<CreationRecord>)> {
        let things = self.things_of(u)?;
        Ok(self.judged(|st| {
            let clear: BTreeSet<Tid> = st.records_on(&u.tid, judged_open(u.kind)).into_iter().chain([u.tid]).collect();
            let of_readers = things.iter().filter(|x| u.kind == UnitKind::Kept && *x.1).flat_map(|(t, _)| st.records_on(t, &By::READERS));
            let sealed: BTreeSet<Tid> = things.keys().copied().chain(of_readers).filter(|t| !clear.contains(t)).collect();
            let held = |ts: BTreeSet<Tid>| ts.iter().filter_map(|t| st.created(t).cloned()).collect();
            (held(clear), held(sealed))
        }))
    }

    /// `records` as a record blob under `u`, in the clear where `open`. None where this node may not encrypt
    /// under `u`'s thing.
    pub fn seal_records(&mut self, u: &Unit, records: &[CreationRecord], open: bool, rng: &mut dyn NodeRng) -> Result<Option<Made>> {
        let prefix = osis_blob::Prefix::new(osis_blob::Prefix::random_salt(rng), None)?;
        let (key, bytes) = osis_blob::frame(&prefix, &osis_commit::record_blob::encode_record_blob(records), rng)?;
        let id = osis_blob::blob_id(&bytes);
        let form = if open { Form::Role } else { Form::Certificate };
        let Some(wrap) = self.wrap(u, form, &id, &key, 0)? else { return Ok(None) };
        self.note_records(&id, records.iter().map(CreationRecord::tid).collect())?;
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
        // a shared blob takes every part held that ends then
        let shared = e.form == Form::Shared && !e.parts.is_empty();
        blob.parts.retain(|p| e.parts.contains(&p.ai) || shared && h.ends(p.ai).map(Time) == e.ends);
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
        let kept: Vec<&Section> = env.sections.iter().filter(|s| !s.ais.iter().any(|ai| blob.part(*ai).is_some())).collect();
        let (sealed, shut) = (kept.iter().map(|s| s.digest()).collect(), shut_under(kept));
        let things = e.parts.iter().filter_map(|ai| h.aspects.get(*ai)).map(|a| a.tid).collect();
        let (role, alone) = role_of(&h, &ais);
        let seal = Some(Arc::new(BlobSeal { len: bytes.len() as u64, key, sections }));
        let row = BlobOf { commit: c, memory: h.ephemeral.is_some(), parts: blob.parts.iter().map(|p| p.ai).filter(|ai| ais.contains(ai)).collect(), sealed, shut, copy: e.copy(), ends: e.ends, unchecked: false, salt, ais, things, grants: BTreeSet::new(), role, alone, seal };
        self.run(|tx| note_blob(tx, &id, row))?;
        Ok(Some(Made { id, bytes, wrap }))
    }

    /// Whether `u`'s readers may be given entry `e`'s header and content parts on `u`'s thing by its newest key
    /// (spec/keys.md §10).
    pub(super) fn passes_to(&self, u: &Unit, e: &Entry) -> bool {
        self.judged(|st| {
            let floor = st.write_floor(&u.tid);
            let Some(m) = st.ix.commits.get(&e.commit) else { return false };
            e.parts.iter().filter_map(|ai| Some((*ai, m.view.aspects.get(*ai)?))).filter(|(_, a)| a.tid == u.tid).all(|(ai, a)| st.passes_on(&e.commit, ai, &u.tid, a.ak.as_str(), floor))
        })
    }

    /// Blob `id`'s key under `u`: in the clear for a role entry, under the roles secret of the unit's newest
    /// key for a certificate, under that key for the rest. None where this node may not encrypt by it.
    pub(super) fn wrap(&mut self, u: &Unit, form: Form, id: &BlobId, key: &Secret32, order: u64) -> Result<Option<Wrap>> {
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
        if self.core.faults.open_fault.contains(&id) {
            return Err(Error::BadInput("a planted refusal"));
        }
        let secrets = self.judged(|st| st.unit_secrets(&u.tid));
        let Some((by, key)) = osis_blob::unwrap_any(secrets.iter().map(|x| &x.0), &id, wrap) else { return Ok(Opened::Shut) };
        let (prefix, plain) = osis_blob::open(bytes, &key)?;
        if let Ok(records) = osis_commit::record_blob::decode_record_blob(&plain) {
            self.note_records(&id, records.iter().map(CreationRecord::tid).collect())?;
            let (now, later): (Vec<CreationRecord>, Vec<CreationRecord>) = records.into_iter().partition(|r| crate::apply::awaits_record(&self.core.st, &r.tid()));
            for r in later {
                if self.core.created(&r.tid()).is_none() {
                    self.core.st.loose.keep(id, r);
                }
            }
            return Ok(Opened::Records(self.learn_records(now)?));
        }
        let env = Envelope::decode(&plain)?;
        // a role commit of another thing that pends: reach reads what it is on (`State::seen_by`)
        let other = env.header.aspects.first().map(|a| a.tid).filter(|t| env.header.kind.is_role() && *t != u.tid && u.kind != UnitKind::Log);
        let Some(h) = self.held_resolved(env.header.clone())? else {
            let took = self.take_unresolved(env, &prefix, id)?;
            self.opened_under(u, other, &took);
            return Ok(took);
        };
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
        let (thing, alone) = role_of(&h, &ais);
        let row = BlobOf {
            commit: env.id(),
            memory: h.ephemeral.is_some(),
            things: parts.iter().filter_map(|ai| h.aspects.get(*ai)).map(|a| a.tid).collect(),
            sealed: opened.sealed.iter().map(Section::digest).collect(),
            shut: shut_under(&opened.sealed),
            parts,
            copy,
            ends: prefix.expiry(),
            unchecked: false,
            salt: *prefix.salt(),
            role: thing,
            alone,
            ais: ais.into_iter().collect(),
            grants: crate::closure::evidence::said(&self.core.st, &h, &env.id(), &opened.commit.parts),
            seal: Some(Arc::new(BlobSeal { len: bytes.len() as u64, key, sections: opened.seals })),
        };
        let c = env.id();
        let took = self.take_opened(&opened.commit)?;
        self.run(|tx| note_blob(tx, &id, row))?;
        let took = Opened::Commit(c, took);
        self.opened_under(u, other, &took);
        Ok(took)
    }

    /// What `took` opened under `u`, a role commit of thing `on`, where it pends.
    fn opened_under(&mut self, u: &Unit, on: Option<Tid>, took: &Opened) {
        if let (Some(on), Opened::Commit(c, _)) = (on, took)
            && self.core.ix.pending.contains_key(c)
        {
            self.core.note_opened_under(&u.tid, c, &on);
        }
    }

    fn note_records(&mut self, b: &BlobId, tids: BTreeSet<Tid>) -> Result<()> {
        if self.core.ix.record_blobs.contains_key(b) {
            return Ok(());
        }
        self.run(|tx| {
            tx.core.ix.record_blobs.put(RecordBlobs(()), *b, tids);
            Ok(())
        })
    }

    /// The things whose records blob `b` holds, where it is a record blob opened or sealed here.
    pub fn record_blob(&self, b: &BlobId) -> Option<&BTreeSet<Tid>> {
        self.core.ix.record_blobs.get(b)
    }

    /// Every record blob noted, and a cursor over those noted from now on.
    pub fn record_blobs(&self) -> (Vec<BlobId>, osis_base::memo::Feed<BlobId>) {
        (self.core.ix.record_blobs.keys().copied().collect(), self.core.ix.record_blobs.feed())
    }

    /// Whether entry `id` under `u` is one every node holding `u` opens (spec/sync-store.md §2 Wraps), whatever
    /// `u` carries now.
    pub fn role_entry(&self, u: &Unit, id: &BodyId) -> bool {
        let Some(m) = self.core.ix.commits.get(&id.commit) else { return false };
        match m.view.kind.is_role() {
            true => u.kind == UnitKind::Log || id.grants || m.view.aspects.first().is_some_and(|a| a.tid == u.tid),
            false => u.kind == UnitKind::Log || id.header && m.header.purge.iter().any(|i| *i.tid() == u.tid),
        }
    }

    /// Whether entry `id` as `u` carries it is a role entry: the evidence of content a kept unit's readers alone judge
    /// is sealed for them.
    pub fn carried_open(&mut self, u: &Unit, id: &BodyId) -> Result<bool> {
        let carried = if id.grants { self.unit_body(u, id)? } else { None };
        Ok(self.role_entry(u, id) && carried.is_none_or(|e| e.form == Form::Role))
    }

    /// The units held here whose scope has `t`.
    pub fn carrying(&mut self, t: &Tid) -> Result<BTreeSet<Unit>> {
        self.follow_kept()?;
        let own = self.core.st.holdings(t).into_iter().map(|x| x.0).filter(|u| u.kind != UnitKind::Log);
        let over = self.kept_over(t).into_iter().filter(|x| x.1).map(|x| x.0);
        Ok(own.chain(over).collect())
    }

    /// Nothing here names record blob `b` any more: what it alone brought and nothing awaited goes.
    pub fn record_blob_gone(&mut self, b: &BlobId) -> Result<()> {
        self.core.st.loose.forget(b);
        if !self.core.ix.record_blobs.contains_key(b) {
            return Ok(());
        }
        self.run(|tx| {
            tx.core.ix.record_blobs.take(RecordBlobs(()), b);
            Ok(())
        })
    }

    /// Takes blob `b` (`env`), whose header's lists are not held: its header alone, which pends for them, the
    /// blob opened again once they are (`BlobOf::unchecked`).
    fn take_unresolved(&mut self, env: Envelope, prefix: &osis_blob::Prefix, b: BlobId) -> Result<Opened> {
        if env.header.ephemeral == Some(osis_commit::EphClass::Relay) {
            return Err(Error::BadInput("a relay-only commit with linked lists"));
        }
        let c = env.id();
        let env_thing = role_of(&env.header, &[]).0;
        let row = BlobOf { commit: c, memory: env.header.ephemeral.is_some(), parts: PartSet::new(), sealed: env.sections.iter().map(Section::digest).collect(), shut: BTreeMap::new(), copy: env.sections.iter().any(|s| s.under.is_none()), ends: prefix.expiry(), unchecked: true, salt: *prefix.salt(), ais: env.ais().into_iter().collect(), things: BTreeSet::new(), grants: BTreeSet::new(), role: env_thing, alone: false, seal: None };
        let took = self.take_opened(&CommitBlob { header: env.header, sigs: env.sigs, parts: Vec::new(), keys: BTreeMap::new() })?;
        self.run(|tx| note_blob(tx, &b, row))?;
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
