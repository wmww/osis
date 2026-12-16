//! Commit header: types, canonical encoding, commit ID, signature (spec/wire.md §4,
//! spec/commits.md §1, spec/crypto.md §2).

use crate::Error;
use crate::cbor::item;
use crate::path::{Paths, Split, ThingPath};
use osis_base::cbor::{Item, MAJOR_TAG, head, put_array, put_bytes, put_link, put_map, put_text, put_uint};
use osis_base::format::{CHUNK_THRESHOLD, FORMAT_VERSION, MAX_BLOB, MAX_OBJECT_DEPTH, TAG_SET, TID_LEN};
use osis_base::{Ak, CommitId, Limits, Link, Reader, SignKey, Tid, Ts};
use std::sync::Arc;
use osis_crdt::DeltaKind;
use osis_crypto::{Domain, Epoch, Secret32, VerifyingKey};
use osis_schema::{PurgeBy};

/// Decoder limits of commit structures (spec/wire.md §12).
pub(crate) const LIMITS: Limits = Limits::new(MAX_OBJECT_DEPTH, MAX_BLOB);
// `until` meaning forever (spec/wire.md §4).
pub const FOREVER: u64 = osis_schema::FOREVER;

/// Header `kind` (spec/wire.md §4, spec/commits.md §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Content = 0,
    Role = 1,
    ContentSnapshot = 2,
    RoleSnapshot = 3,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Content, Kind::Role, Kind::ContentSnapshot, Kind::RoleSnapshot];
    pub fn id(self) -> u64 {
        self as u64
    }
    pub fn from_id(id: u64) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == id)
    }
    /// Deltas only on role aspects.
    pub fn is_role(self) -> bool {
        matches!(self, Kind::Role | Kind::RoleSnapshot)
    }
    /// Carries own writes (a counter range); snapshots do not.
    pub fn has_own_writes(self) -> bool {
        !self.is_compaction()
    }
    /// Snapshot.
    pub fn is_compaction(self) -> bool {
        matches!(self, Kind::ContentSnapshot | Kind::RoleSnapshot)
    }
    /// How osis-crdt reads this kind's deltas (spec/crdt.md §2.4).
    pub fn delta_kind(self) -> DeltaKind {
        if self.is_compaction() { DeltaKind::Snapshot } else { DeltaKind::Writer }
    }
}

/// The header's ephemeral marker (spec/commits.md §1, §2; spec/wire.md §4): an ephemeral
/// commit holding state (`Plain`) or a relay-only one carrying ephemeral signals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EphClass {
    Plain = 0,
    Relay = 1,
}

impl EphClass {
    pub fn from_id(id: u64) -> Option<EphClass> {
        [EphClass::Plain, EphClass::Relay].into_iter().find(|c| *c as u64 == id)
    }
}

/// Dot form (spec/commits.md §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Form {
    Commit,
    /// Session form: dots `(Session(author, nonce), counter)`, counters per (aspect, session);
    /// every content commit with own writes, durable or memory.
    Session([u8; osis_crdt::SESSION_NONCE_LEN]),
}

impl Form {
    /// The own source of a commit of this form signed by `author` (`commit` for commit form).
    pub fn own_source(&self, author: Tid, commit: CommitId) -> osis_crdt::Source {
        match self {
            Form::Commit => osis_crdt::Source::commit(commit),
            Form::Session(nonce) => osis_crdt::Source::session(osis_crdt::Session { node: author, nonce: *nonce }),
        }
    }

    /// Counters per (aspect, source), contiguous: session form.
    pub fn counted(&self) -> bool {
        !matches!(self, Form::Commit)
    }

    fn put(&self, out: &mut Vec<u8>) {
        match self {
            Form::Commit => put_uint(out, 0),
            Form::Session(n) => {
                put_array(out, 2);
                put_uint(out, 1);
                put_bytes(out, n);
            }
        }
    }

    fn read(v: Item) -> Result<Form, Error> {
        if let Some(l) = v.as_list() {
            return match l.tuple() {
                Some([k, n]) if item::uint(k)? == 1 => Ok(Form::Session(item::bytes(n)?)),
                _ => Err(Error::Malformed("dot form")),
            };
        }
        match item::uint(v)? {
            0 => Ok(Form::Commit),
            _ => Err(Error::Malformed("dot form")),
        }
    }
}

/// One part's entry: the touched `(tid, ak)` it is on (spec/wire.md §4 `Aspect`) and its delta
/// hash. An entry's index among the header's is its part's index (`Part::ai`, `Section::ais`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AspectEntry {
    pub tid: Tid,
    pub ak: Ak,
    /// Counter range `[lo, hi)`; `0, 0` for kinds without own writes.
    pub lo: u64,
    pub hi: u64,
    pub purge_by: PurgeBy,
    /// Purged on replace (spec/history.md §3 Purge on replace).
    pub purge_on_replace: bool,
    /// The delta hash of the part's delta.
    pub hash: [u8; 32],
    /// The fire this delta claims to replace (a durable signal's, spec/history.md §7 Signals).
    pub replaces: Option<CommitId>,
    /// The floor of that fire as its writer read it (spec/history.md §7 Signals): a node whose
    /// own floor on the thing is above it lists the delta nowhere. 0 without `replaces`.
    pub original_floor: u64,
}

/// The epoch a commit's section of its parts on a thing is sealed under (spec/wire.md §4
/// `WriteEpoch`, in the thing's aspect group): a content commit's read write epoch, the sync
/// epoch of a role commit writing the thing's `keys.0` or `secrets.0`, which its role parts
/// there go under at every node. Named as the random epoch it derives from, of the
/// last thing of `chain` (the thing itself where `chain` is empty), and its derivation list, per
/// hop up the record chain the mint admin, nearest first.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WriteEpoch {
    pub epoch: Epoch,
    pub chain: Vec<Tid>,
}

impl WriteEpoch {
    /// Its layout rules for thing `t` (spec/wire.md §4 field 7): at most `MAX_CHAIN_DEPTH` things,
    /// none twice, not `t`; none in a `role` commit, which names its epoch as itself.
    pub(crate) fn check(&self, t: &Tid, role: bool) -> Result<(), Error> {
        if role && !self.chain.is_empty() {
            return Err(Error::Malformed("a role commit's write epoch with a derivation list"));
        }
        let mut seen = std::collections::BTreeSet::from([*t]);
        if self.chain.len() > osis_base::format::MAX_CHAIN_DEPTH || !self.chain.iter().all(|x| seen.insert(*x)) {
            return Err(Error::Malformed("write epoch derivation list"));
        }
        Ok(())
    }

    fn put(&self, out: &mut Vec<u8>) {
        put_array(out, 2);
        put_array(out, 2);
        put_uint(out, self.epoch.n());
        put_bytes(out, self.epoch.nonce());
        put_array(out, self.chain.len());
        self.chain.iter().for_each(|t| put_tid_bytes(out, t));
    }

    fn read(r: &mut Reader<'_>, t: &Tid, role: bool) -> Result<WriteEpoch, Error> {
        if r.array()? != 2 || r.array()? != 2 {
            return Err(Error::Malformed("write epoch arity"));
        }
        let epoch = Epoch::new(r.uint()?, r.fixed::<32>()?).map_err(|_| Error::Malformed("write epoch n"))?;
        // by its count, before any is read: a linked list's bytes may be one chunk repeated
        let k = r.array()?;
        if k > osis_base::format::MAX_CHAIN_DEPTH {
            return Err(Error::Malformed("write epoch derivation list"));
        }
        let chain = (0..k).map(|_| read_tid(r)).collect::<Result<Vec<_>, _>>()?;
        let e = WriteEpoch { epoch, chain };
        e.check(t, role)?;
        Ok(e)
    }
}

/// A purge request item (spec/wire.md §4).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PurgeItem {
    /// The delta on that aspect of the commit stamped `ts` whose own writes are `src`'s (its session,
    /// or a commit-form commit's ID): one commit per stamp and source on an aspect, so it names
    /// that commit's delta where its header is not held too (spec/history.md §8 Purge).
    Commit { tid: Tid, ak: Ak, ts: Ts, src: osis_crdt::Source },
    /// Every delta on that aspect of every commit with a smaller `ts`.
    Aspect { tid: Tid, ak: Ak },
    /// Every delta on that aspect of every commit with a smaller `ts` whose purge author is
    /// `author` (spec/history.md §8 Purge).
    Author { tid: Tid, ak: Ak, author: Tid },
}

/// The index of the entry on `(tid, ak)` in `items`, sorted as a header's aspects are
/// (spec/wire.md §4: by the canonical bytes of `[tid, ak]`, which order by tid, then by the key's
/// length, then its bytes): a search.
pub fn aspect_position<T>(items: &[T], tid: &Tid, ak: &str, key: impl Fn(&T) -> (&Tid, &str)) -> Option<usize> {
    let want = aspect_order(tid, ak);
    items
        .binary_search_by(|x| {
            let (t, a) = key(x);
            aspect_order(t, a).cmp(&want)
        })
        .ok()
}

/// The aspect sort key: orders as the canonical bytes of `[tid, ak]` do.
pub(crate) fn aspect_order<'a>(tid: &'a Tid, ak: &'a str) -> (&'a Tid, usize, &'a [u8]) {
    (tid, ak.len(), ak.as_bytes())
}

/// The indexes of the entries on `tid` in `items`, sorted as `aspect_position` reads them.
pub fn aspects_on<T>(items: &[T], tid: &Tid, key: impl Fn(&T) -> &Tid) -> std::ops::Range<usize> {
    items.partition_point(|x| key(x) < tid)..items.partition_point(|x| key(x) <= tid)
}

impl Header {
    /// The index of its aspect `(tid, ak)`'s part (`aspect_position`).
    pub fn aspect_index(&self, tid: &Tid, ak: &str) -> Option<usize> {
        aspect_position(&self.aspects, tid, ak, |a| (&a.tid, a.ak.as_str()))
    }

    /// The things it writes, distinct, in the order of its aspects (that of a split path's
    /// entries).
    pub fn things(&self) -> Vec<Tid> {
        let mut out: Vec<Tid> = self.aspects.iter().map(|a| a.tid).collect();
        out.dedup();
        out
    }

    /// Its one purge author (spec/history.md §2), in the clear in either form: a member of
    /// the path it states for every thing it writes.
    pub fn purge_author(&self) -> Tid {
        self.path.purge_author(self.author)
    }

    /// The path a split commit states for the thing at `i` among those it writes, opened under
    /// path key `key`: `None` where it is no split commit or the key does not open that entry.
    pub fn open_path(&self, i: usize, key: &[u8; 32]) -> Option<ThingPath> {
        let Paths::Split(s) = &self.path else { return None };
        let listed = Split::open(key, s.entries.get(i)?)?;
        let t = self.things().get(i).copied()?;
        Some(crate::path::thing_path(listed, &self.author, &self.purge_author(), &t))
    }

    /// The epoch its section of parts on thing `t` is sealed under (`epochs`).
    pub fn epoch_of(&self, t: &Tid) -> Option<&WriteEpoch> {
        self.epochs.binary_search_by(|(x, _)| x.cmp(t)).ok().and_then(|i| self.epochs.get(i)).map(|(_, e)| e)
    }

    /// Whether it states the split form.
    pub fn is_split(&self) -> bool {
        matches!(self.path, Paths::Split(_))
    }

    /// The things a request destroying a thing names (`[tid, created.0]`, spec/history.md §11
    /// Destruction): a header-only copy of a split commit carries their path keys.
    pub fn destroyed(&self) -> impl Iterator<Item = &Tid> {
        self.purge.iter().filter(|p| matches!(p, PurgeItem::Aspect { ak, .. } if ak.as_str() == crate::retention::CREATED)).map(|p| p.tid())
    }
}

impl PurgeItem {
    pub fn tid(&self) -> &Tid {
        match self {
            PurgeItem::Commit { tid, .. } | PurgeItem::Aspect { tid, .. } | PurgeItem::Author { tid, .. } => tid,
        }
    }
    pub fn ak(&self) -> &Ak {
        match self {
            PurgeItem::Commit { ak, .. } | PurgeItem::Aspect { ak, .. } | PurgeItem::Author { ak, .. } => ak,
        }
    }
}

/// The header lists that may go by link (spec/wire.md §4, "Inline or link").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ListField {
    Aspects,
    Purge,
    Frontier,
}

impl ListField {
    pub const ALL: [ListField; 3] = [ListField::Aspects, ListField::Purge, ListField::Frontier];
}

/// Root links of the lists that go by link; `None` = inline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Links {
    pub aspects: Option<Link>,
    pub purge: Option<Link>,
    pub frontier: Option<Link>,
}

impl Links {
    pub fn get(&self, f: ListField) -> Option<&Link> {
        match f {
            ListField::Aspects => self.aspects.as_ref(),
            ListField::Purge => self.purge.as_ref(),
            ListField::Frontier => self.frontier.as_ref(),
        }
    }
    pub fn set(&mut self, f: ListField, l: Option<Link>) {
        let slot = match f {
            ListField::Aspects => &mut self.aspects,
            ListField::Purge => &mut self.purge,
            ListField::Frontier => &mut self.frontier,
        };
        *slot = l;
    }
}

/// A commit header (spec/wire.md §4 `Header`). A list that goes by link is empty until
/// [`Header::resolve`](crate::Header::resolve) fills it; its link stays in `links`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// The thing the commit is signed as (spec/wire.md §4 field 1, `Author`): the commit is by it.
    pub author: Tid,
    /// The key that signs it where it is not the one `author`'s record holds: the second form
    /// `[tid, signing_key]`. Which key verifies the signature is read with the record
    /// (`osis_engine`'s `commit_key`): a decoder holds no record.
    pub key: Option<SignKey>,
    /// The paths it states, one per thing it writes (spec/wire.md §4 field 2).
    pub path: Paths,
    pub kind: Kind,
    pub ts: Ts,
    pub form: Form,
    /// The commit's expiry T, wall ms (spec/history.md §9): every delta of it expires then.
    pub expires: Option<u64>,
    pub aspects: Vec<AspectEntry>,
    /// Per thing a content commit writes, ascending by tid, the epoch it writes the thing's parts
    /// under (in the aspect list, spec/wire.md §4 `Group`); none in a role commit.
    pub epochs: Vec<(Tid, WriteEpoch)>,
    pub purge: Vec<PurgeItem>,
    pub undoes: Option<CommitId>,
    /// 16 random bytes: a split commit's path keys and a departs mark take it (spec/keys.md §6
    /// Names, spec/crypto.md §4 Path entry).
    pub blind: [u8; 16],
    /// The frontier's commit IDs, ascending and distinct (spec/data-model.md §9 `frontier`,
    /// exactly `{0: set<32-byte ID>}` on the wire, inline or linked): read straight from its
    /// bytes, shared with what judges it (osis-perm's `Frontier`).
    pub frontier: Option<Arc<[CommitId]>>,
    pub links: Links,
    /// Set on an ephemeral commit (kept in memory by every node, never stored).
    pub ephemeral: Option<EphClass>,
    /// A content snapshot that is its writer's own cover at a removal (spec/validity.md §1.7,
    /// Own cover; spec/wire.md §4 field 13): only its writer drops a body under it.
    pub own_cover: bool,
}

// ---- encode

fn put_tid_bytes(out: &mut Vec<u8>, t: &Tid) {
    put_bytes(out, t.as_bytes());
}

/// An aspect's six items on the wire, inside its thing's group: its fields but its tid.
fn put_aspect(out: &mut Vec<u8>, a: &AspectEntry) {
    put_text(out, a.ak.as_str());
    put_uint(out, a.lo);
    put_uint(out, a.hi);
    put_uint(out, a.purge_by.to_wire(a.purge_on_replace));
    put_bytes(out, &a.hash);
    // `[]`, `[id]`, or `[id, floor]` with the floor above 0 (spec/wire.md §4)
    match a.replaces {
        None => put_array(out, 0),
        Some(c) => {
            put_array(out, if a.original_floor > 0 { 2 } else { 1 });
            put_bytes(out, &c.0);
            if a.original_floor > 0 {
                put_uint(out, a.original_floor);
            }
        }
    }
}

fn put_purge(out: &mut Vec<u8>, p: &PurgeItem) {
    match p {
        PurgeItem::Commit { tid, ak, ts, src } => {
            put_array(out, 4);
            put_tid_bytes(out, tid);
            put_text(out, ak.as_str());
            put_uint(out, ts.to_u64());
            match src.kind() {
                osis_crdt::SourceKind::Session(s) => put_bytes(out, &s.to_bytes()),
                osis_crdt::SourceKind::Commit(c) => put_bytes(out, &c.0),
                osis_crdt::SourceKind::Derived(_) => put_bytes(out, &[]),
            }
        }
        PurgeItem::Aspect { tid, ak } => {
            put_array(out, 2);
            put_tid_bytes(out, tid);
            put_text(out, ak.as_str());
        }
        PurgeItem::Author { tid, ak, author } => {
            put_array(out, 3);
            put_tid_bytes(out, tid);
            put_text(out, ak.as_str());
            put_tid_bytes(out, author);
        }
    }
}

/// Canonical bytes of a purge item, its sort key.
pub(crate) fn purge_bytes(p: &PurgeItem) -> Vec<u8> {
    let mut out = Vec::new();
    put_purge(&mut out, p);
    out
}

/// `Opt(X)` of `x`, written by `put`.
fn put_opt<T>(out: &mut Vec<u8>, x: Option<T>, put: impl FnOnce(&mut Vec<u8>, T)) {
    put_array(out, usize::from(x.is_some()));
    if let Some(x) = x {
        put(out, x);
    }
}

impl Header {
    /// Appends list `f` (or the frontier's value) as it would sit inline; false for an absent
    /// frontier.
    fn put_list(&self, out: &mut Vec<u8>, f: ListField) -> bool {
        match f {
            ListField::Aspects => {
                // `[Group+]`, `Group := [tid, WriteEpoch?, (six items per aspect)+]`: one per thing
                let groups: Vec<&[AspectEntry]> = self.aspects.chunk_by(|a, b| a.tid == b.tid).collect();
                put_array(out, groups.len());
                for g in groups {
                    let Some(first) = g.first() else { continue };
                    let epoch = self.epoch_of(&first.tid);
                    put_array(out, 1 + usize::from(epoch.is_some()) + ASPECT_ITEMS * g.len());
                    put_tid_bytes(out, &first.tid);
                    if let Some(e) = epoch {
                        e.put(out);
                    }
                    g.iter().for_each(|a| put_aspect(out, a));
                }
            }
            ListField::Purge => {
                put_array(out, self.purge.len());
                self.purge.iter().for_each(|p| put_purge(out, p));
            }
            ListField::Frontier => match &self.frontier {
                Some(ids) => put_frontier(out, ids),
                None => return false,
            },
        }
        true
    }

    /// The canonical bytes of list `f` (or the frontier's value) as it would sit inline; `None`
    /// for an absent frontier.
    pub fn list_bytes(&self, f: ListField) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        self.put_list(&mut out, f).then_some(out)
    }

    fn put_position(&self, out: &mut Vec<u8>, f: ListField) {
        match (f, self.links.get(f)) {
            (ListField::Frontier, Some(l)) => {
                put_array(out, 1);
                put_link(out, l);
            }
            (ListField::Frontier, None) => put_opt(out, self.frontier.as_deref(), put_frontier),
            (_, Some(l)) => put_link(out, l),
            (_, None) => {
                self.put_list(out, f);
            }
        }
    }

    /// Canonical bytes of the header.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.encode_into(&mut out);
        out
    }

    pub(crate) fn encode_into(&self, out: &mut Vec<u8>) {
        self.encode_with(out, &|h, out, f| h.put_position(out, f));
    }

    /// The header's canonical bytes with each list `linked` names written empty and every other
    /// as it sits inline: what the lists that go by link are keyed by (`list_secret`), the same
    /// before they are written and once they are linked.
    fn skeleton(&self, linked: &dyn Fn(ListField) -> bool) -> Vec<u8> {
        let mut out = Vec::new();
        self.encode_with(&mut out, &|h, out, f| if linked(f) { put_array(out, 0) } else { h.put_position(out, f) });
        out
    }

    /// The key of this header's linked lists' content hashes (spec/wire.md §4 Inline or link):
    /// `kdf("header list", author dedup secret, skeleton)`. Two commits differing anywhere outside
    /// their linked lists key them apart, so a list's blobs serve one commit only and what its
    /// header costs a node to hold is what its author delivered for it (notes/decode-bounds.md).
    pub fn list_secret(&self, author_dedup: &Secret32) -> Secret32 {
        self.list_secret_for(author_dedup, &|f| self.links.get(f).is_some())
    }

    pub(crate) fn list_secret_for(&self, author_dedup: &Secret32, linked: &dyn Fn(ListField) -> bool) -> Secret32 {
        osis_crypto::kdf::kdf("header list", author_dedup.expose(), &self.skeleton(linked))
    }

    fn encode_with(&self, out: &mut Vec<u8>, position: &dyn Fn(&Header, &mut Vec<u8>, ListField)) {
        // the flags are trailing, absent when zero
        let flags = self.flags();
        put_array(out, 13 + usize::from(flags != 0));
        put_uint(out, FORMAT_VERSION);
        match &self.key {
            None => put_tid_bytes(out, &self.author),
            Some(k) => {
                put_array(out, 2);
                put_tid_bytes(out, &self.author);
                osis_base::cbor::encode_into(&k.to_value(), out);
            }
        }
        self.path.put(out);
        put_uint(out, self.kind.id());
        put_uint(out, self.ts.to_u64());
        self.form.put(out);
        put_opt(out, self.expires, put_uint);
        position(self, out, ListField::Aspects);
        position(self, out, ListField::Purge);
        put_opt(out, self.undoes, |out, c| put_bytes(out, &c.0));
        put_bytes(out, &self.blind);
        position(self, out, ListField::Frontier);
        put_opt(out, self.ephemeral, |out, c| put_uint(out, c as u64));
        if flags != 0 {
            put_uint(out, flags);
        }
    }

    /// The header's `flags` (spec/wire.md §4 field 13): bit 0 own cover.
    fn flags(&self) -> u64 {
        u64::from(self.own_cover)
    }

    /// Commit ID = BLAKE3(canonical header bytes).
    pub fn id(&self) -> CommitId {
        CommitId(osis_base::hash::hash(&self.encode()))
    }

    /// Whether every linked list has been resolved.
    pub fn is_resolved(&self) -> bool {
        ListField::ALL.into_iter().all(|f| self.links.get(f).is_none() || !self.list_is_empty(f))
    }

    pub(crate) fn list_is_empty(&self, f: ListField) -> bool {
        match f {
            ListField::Aspects => self.aspects.is_empty(),
            ListField::Purge => self.purge.is_empty(),
            ListField::Frontier => self.frontier.is_none(),
        }
    }
}

/// Verifies the signing key's signature of `sigs` for commit `id` (spec/crypto.md §2): what it
/// vouches for, kept with the commit so the same bytes are never checked again.
pub fn verify_signature(id: &CommitId, sigs: &crate::Sigs, key: &VerifyingKey) -> Result<Signed, Error> {
    key.verify(Domain::Commit, &id.0, &sigs.signature).map_err(|_| Error::BadSignature)?;
    Ok(Signed::of(id, sigs, key))
}

/// A commit signature that verified: the hash of the key, the commit ID it signs and the
/// signature bytes. It vouches only for
/// those exact bytes under that exact key (`vouches`): a copy of the commit with other signature
/// bytes, or the same bytes judged under another key, is not covered. Made only by
/// `verify_signature`, by its writer (`Built::signed`), or read back from where one was kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Signed([u8; 32]);

impl Signed {
    pub(crate) fn of(id: &CommitId, sigs: &crate::Sigs, key: &VerifyingKey) -> Signed {
        let mut b = Vec::with_capacity(32 + 32 + 64);
        b.extend_from_slice(key.as_bytes());
        b.extend_from_slice(&id.0);
        b.extend_from_slice(&sigs.signature.0);
        Signed(osis_base::hash::hash(&b))
    }

    /// Whether this is the verdict on `sigs` of commit `id` under `key`.
    pub fn vouches(&self, id: &CommitId, sigs: &crate::Sigs, key: &VerifyingKey) -> bool {
        *self == Signed::of(id, sigs, key)
    }

    pub fn to_bytes(self) -> [u8; 32] {
        self.0
    }

    /// One kept by this node (`to_bytes`): never bytes a peer sent.
    pub fn from_kept(b: [u8; 32]) -> Signed {
        Signed(b)
    }
}

// ---- decode

// Lists are read by shape, nothing built that the bytes do not pay for. `decode` of hostile bytes
// costs about 56 B per byte, too much at `MAX_LIST_BYTES` (`Header::resolve`).

// About the fewest bytes an item takes: what a list reserves for by its count, so a count the bytes
// cannot pay for reserves nothing. A wrong value only costs a reallocation.
const MIN_GROUP: usize = 57;
const MIN_PURGE: usize = 20;
const MIN_ID: usize = 33;

/// An array of items in strictly ascending bytes, a rule every list of a header keeps. So a repeated
/// chunk of a list ends the read where it starts.
fn read_items<'a, T>(r: &mut Reader<'a>, min_item: usize, mut item: impl FnMut(&mut Reader<'a>) -> Result<T, Error>) -> Result<Vec<T>, Error> {
    let n = r.array()?;
    let mut out = Vec::with_capacity(n.min(r.remaining() / min_item));
    let mut prev: &[u8] = &[];
    for _ in 0..n {
        let start = r.pos();
        out.push(item(r)?);
        let raw = r.since(start);
        if raw <= prev {
            return Err(Error::Malformed("list items not sorted and distinct"));
        }
        prev = raw;
    }
    Ok(out)
}

fn read_tid(r: &mut Reader<'_>) -> Result<Tid, Error> {
    Ok(Tid::from_bytes(r.fixed::<TID_LEN>()?))
}

fn read_ak(r: &mut Reader<'_>) -> Result<Ak, Error> {
    Ak::new(r.text()?).map_err(|_| Error::Malformed("aspect key"))
}

fn read_purge_by(r: &mut Reader<'_>) -> Result<(PurgeBy, bool), Error> {
    PurgeBy::from_wire(r.uint()?).ok_or(Error::Malformed("purge-by class"))
}

/// Items per aspect in a group (spec/wire.md §4 `Group`).
const ASPECT_ITEMS: usize = 6;

/// A thing's group of wire aspects `[tid, WriteEpoch?, (ak, lo, hi, by, hash, replaces)+]`: their
/// entries, the aspects strictly ascending by `ak` (`aspect_order`). The write epoch is there
/// exactly where every node seals the group's section under the epoch it names: every group of a
/// content commit, a role commit's holding a `keys.0` or `secrets.0` part (spec/wire.md §4 `Group`).
fn read_group(r: &mut Reader<'_>, role: bool) -> Result<(Tid, Option<WriteEpoch>, Vec<AspectEntry>), Error> {
    let n = r.array()?;
    // a content group always names one; a role group's arity tells
    let with_epoch = match n.checked_sub(1).map(|x| x % ASPECT_ITEMS) {
        Some(0) if role => false,
        Some(1) => true,
        _ => return Err(Error::Malformed("aspect group arity")),
    };
    let head = 1 + usize::from(with_epoch);
    if n <= head {
        return Err(Error::Malformed("aspect group arity"));
    }
    let tid = read_tid(r)?;
    let epoch = if with_epoch { Some(WriteEpoch::read(r, &tid, role)?) } else { None };
    let mut aspects: Vec<AspectEntry> = Vec::new();
    for _ in 0..(n - head) / ASPECT_ITEMS {
        let a = read_aspect(r, tid)?;
        if let Some(p) = aspects.last()
            && aspect_order(&tid, p.ak.as_str()) >= aspect_order(&tid, a.ak.as_str())
        {
            return Err(Error::Malformed("aspects not sorted and distinct"));
        }
        aspects.push(a);
    }
    if with_epoch != names_epoch(role, &aspects) {
        return Err(Error::Malformed("aspect group write epoch"));
    }
    Ok((tid, epoch, aspects))
}

/// Whether a group of these aspects names a write epoch (`read_group`).
pub(crate) fn names_epoch(role: bool, aspects: &[AspectEntry]) -> bool {
    !role || aspects.iter().any(|a| matches!(a.ak.as_str(), "keys.0" | "secrets.0"))
}

/// The groups of an aspect list, by tid strictly ascending (as `read_items` holds other lists'
/// items by their bytes, which a group's length head would order instead): a repeated chunk of the
/// list ends the read where it starts.
/// A header's aspects and write epochs (`Header::aspects`, `Header::epochs`).
type Groups = (Vec<AspectEntry>, Vec<(Tid, WriteEpoch)>);

fn read_groups(r: &mut Reader<'_>, role: bool) -> Result<Groups, Error> {
    let n = r.array()?;
    let mut out = Vec::with_capacity(n.min(r.remaining() / MIN_GROUP));
    let mut epochs = Vec::with_capacity(n.min(r.remaining() / MIN_GROUP));
    let mut prev: Option<Tid> = None;
    for _ in 0..n {
        let (tid, epoch, aspects) = read_group(r, role)?;
        if prev.is_some_and(|p| p >= tid) {
            return Err(Error::Malformed("aspect groups not sorted and distinct"));
        }
        prev = Some(tid);
        out.extend(aspects);
        epochs.extend(epoch.map(|e| (tid, e)));
    }
    Ok((out, epochs))
}

/// A wire aspect of thing `tid`, its six items.
fn read_aspect(r: &mut Reader<'_>, tid: Tid) -> Result<AspectEntry, Error> {
    let (ak, lo, hi) = (read_ak(r)?, r.uint()?, r.uint()?);
    let (purge_by, purge_on_replace) = read_purge_by(r)?;
    let hash = r.fixed::<32>()?;
    let (replaces, original_floor) = match r.array()? {
        0 => (None, 0),
        1 => (Some(CommitId(r.fixed::<32>()?)), 0),
        2 => {
            let c = CommitId(r.fixed::<32>()?);
            match r.uint()? {
                0 => return Err(Error::Malformed("aspect replaces floor 0")),
                f => (Some(c), f),
            }
        }
        _ => return Err(Error::Malformed("aspect replaces arity")),
    };
    Ok(AspectEntry { tid, ak, lo, hi, purge_by, purge_on_replace, hash, replaces, original_floor })
}

fn read_purge(r: &mut Reader<'_>) -> Result<PurgeItem, Error> {
    match r.array()? {
        2 => Ok(PurgeItem::Aspect { tid: read_tid(r)?, ak: read_ak(r)? }),
        3 => Ok(PurgeItem::Author { tid: read_tid(r)?, ak: read_ak(r)?, author: read_tid(r)? }),
        4 => {
            let (tid, ak) = (read_tid(r)?, read_ak(r)?);
            let ts = Ts::from_u64(r.uint()?).ok_or(Error::Malformed("purge ts"))?;
            let b = r.bytes()?;
            let src = match b.len() {
                31 => osis_crdt::Source::session(osis_crdt::Session::from_bytes(b.try_into().map_err(|_| Error::Malformed("purge source"))?)),
                32 => osis_crdt::Source::commit(CommitId(b.try_into().map_err(|_| Error::Malformed("purge source"))?)),
                _ => return Err(Error::Malformed("purge source")),
            };
            Ok(PurgeItem::Commit { tid, ak, ts, src })
        }
        _ => Err(Error::Malformed("purge item arity")),
    }
}

/// The commit IDs of a frontier's bytes: exactly `{0: set<32-byte ID>}` (spec/wire.md §4), read
/// as they come (32 B an ID held, against 34 sent).
pub fn frontier_ids(bytes: &[u8]) -> Result<Arc<[CommitId]>, Error> {
    let mut r = Reader::new(bytes);
    if r.map()? != 1 || r.uint()? != 0 {
        return Err(Error::Malformed("frontier"));
    }
    r.tag(TAG_SET)?;
    let ids = read_items(&mut r, MIN_ID, |r| Ok(CommitId(r.fixed::<32>()?)))?;
    r.end()?;
    Ok(ids.into())
}

/// Appends the frontier of `ids` (ascending, distinct): `{0: set<32-byte ID>}`, canonical.
pub fn put_frontier(out: &mut Vec<u8>, ids: &[CommitId]) {
    debug_assert!(ids.is_sorted_by(|a, b| a < b), "frontier IDs ascending and distinct");
    put_map(out, 1);
    put_uint(out, 0);
    head(out, MAJOR_TAG, TAG_SET);
    put_array(out, ids.len());
    for c in ids {
        put_bytes(out, &c.0);
    }
}

impl Header {
    /// Fills list `f` from its canonical bytes.
    pub(crate) fn read_list(&mut self, f: ListField, bytes: &[u8]) -> Result<(), Error> {
        if f == ListField::Frontier {
            self.frontier = Some(frontier_ids(bytes)?);
            return Ok(());
        }
        let r = &mut Reader::new(bytes);
        match f {
            ListField::Aspects => (self.aspects, self.epochs) = read_groups(r, self.kind.is_role())?,
            ListField::Purge => self.purge = read_items(r, MIN_PURGE, read_purge)?,
            ListField::Frontier => {}
        }
        Ok(r.end()?)
    }

    fn take_position(&mut self, f: ListField, v: Item, stored: bool) -> Result<(), Error> {
        let inner = if f == ListField::Frontier {
            match item::opt(v)? {
                None => return Ok(()),
                Some(x) => x,
            }
        } else {
            v
        };
        if let Some(l) = inner.as_link() {
            self.links.set(f, Some(l));
            return Ok(());
        }
        let bytes = inner.bytes();
        if !stored && bytes.len() > CHUNK_THRESHOLD {
            return Err(Error::Malformed("inline list above CHUNK_THRESHOLD"));
        }
        self.read_list(f, bytes)
    }

    /// Reads a header from its value. Linked lists stay unresolved. `stored`: one this node
    /// verified when it arrived (a stored commit record), read without the checks that cost
    /// (inline list sizes); the same header.
    pub(crate) fn read(v: Item, stored: bool) -> Result<Header, Error> {
        let items = item::list(v)?;
        let version = item::uint(items.first().ok_or(Error::Malformed("empty header"))?)?;
        // a lower version re-encodes otherwise: not canonical
        if version > FORMAT_VERSION {
            return Err(Error::UnknownVersion(version));
        }
        let all: Vec<Item> = items.into_iter().collect();
        // trailing: the flags (a uint), only where not zero; a zero or a reserved bit re-encodes
        // otherwise: not canonical
        let flags = match all.get(13..).unwrap_or_default() {
            [] => 0,
            [m] => item::uint(*m)?,
            _ => return Err(Error::Malformed("header arity")),
        };
        let Some([_, author, path, kind, ts, form, expires, aspects, purge, undoes, blind, frontier, ephemeral]) = all.get(..13).and_then(|x| <[Item; 13]>::try_from(x).ok()) else {
            return Err(Error::Malformed("header arity"));
        };
        let (author, key) = match author.as_list() {
            None => (item::tid(author)?, None),
            Some(l) => match (l.len(), l.first(), l.get(1)) {
                (2, Some(t), Some(k)) => (item::tid(t)?, Some(SignKey::from_value(&k.to_value().map_err(|_| Error::Malformed("author key"))?).ok_or(Error::Malformed("author key: no ed25519 signing_key"))?)),
                _ => return Err(Error::Malformed("author")),
            },
        };
        let mut h = Header {
            author,
            key,
            path: Paths::read(path, &author)?,
            kind: Kind::from_id(item::uint(kind)?).ok_or(Error::Malformed("kind"))?,
            ts: Ts::from_u64(item::uint(ts)?).ok_or(Error::Malformed("ts out of range"))?,
            form: Form::read(form)?,
            expires: item::opt(expires)?.map(item::uint).transpose()?,
            aspects: Vec::new(),
            epochs: Vec::new(),
            purge: Vec::new(),
            undoes: item::opt(undoes)?.map(|c| item::bytes(c).map(CommitId)).transpose()?,
            blind: item::bytes(blind)?,
            frontier: None,
            links: Links::default(),
            ephemeral: item::opt(ephemeral)?.map(|c| EphClass::from_id(item::uint(c)?).ok_or(Error::Malformed("ephemeral marker"))).transpose()?,
            own_cover: flags & 1 != 0,
        };
        h.take_position(ListField::Aspects, aspects, stored)?;
        h.take_position(ListField::Purge, purge, stored)?;
        h.take_position(ListField::Frontier, frontier, stored)?;
        Ok(h)
    }

    /// Decodes canonical header bytes (structure only: [`Header::validate`] checks the rules
    /// once linked lists are resolved).
    pub fn decode(b: &[u8]) -> Result<Header, Error> {
        let h = Header::read(Item::parse(b, &LIMITS)?, false)?;
        if h.encode() != b {
            return Err(Error::Malformed("not canonical"));
        }
        Ok(h)
    }

    /// `decode` of a header this node verified when it arrived (`read`'s `stored`): no canonical
    /// re-encode.
    pub fn decode_stored(b: &[u8]) -> Result<Header, Error> {
        Header::read(Item::parse(b, &LIMITS)?, true)
    }
}
