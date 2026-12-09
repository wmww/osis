//! The engine's facade for sync (`osis_sync`; notes/sync-facade.md): what sync reads of
//! plaintext and judgement, per unit, and the few commands it gives. Sync reaches the engine
//! only through these methods (and the opening, writing and clock calls any node makes); the
//! engine calls nothing of sync's. Every value call is a memo or reads stamped rows, so a sync
//! effect that reads one depends on exactly what the engine read; a value derived from one
//! whose reads move far more often than it does is kept per key instead, brought up to date by
//! `follow`.

pub(crate) mod bodies;
pub(crate) mod certified;
pub(crate) mod dial;
pub(crate) mod facts;
pub(crate) mod falls;
pub(crate) mod held;
pub(crate) mod own;
pub use own::OwnFeed;
pub(crate) mod rows;
pub(crate) mod pieces;
pub(crate) mod proofs;
pub use proofs::{Claim, ProvenThing, Prover, Proving};
pub use pieces::PieceLink;
pub(crate) mod certblobs;
pub use certblobs::{CertBlob, CertBlobs};
pub(crate) use certblobs::with_chains;
mod relay;
pub(crate) mod signing;
pub use relay::{Relay, RelayOpened};
pub(crate) mod set;
pub(crate) mod missing;
pub(crate) mod stranded;
pub(crate) mod units;
pub use stranded::Stranding;
#[cfg(test)]
mod tests_closure;
#[cfg(test)]
mod tests_facts;

pub use osis_blob::DialHint;

use crate::engine::DropFor;
use crate::error::Result;
use crate::per_unit::{Certs, HeadKeys};
use crate::{Engine, Ingested};
use osis_base::{Ak, BlobId, CommitId, Tid, Time};
use osis_crypto::{Secret32, SigningSecret, WRAP_LEN};
use osis_blob::{Address, Head};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// An entry's wrap, or a random filler (spec/sync-store.md §5).
pub type Wrap = [u8; WRAP_LEN];

pub use osis_blob::{Unit, UnitKind, UnitName};

/// The parts (part indexes) a blob holds.
pub type PartSet = BTreeSet<usize>;

/// The sections of a blob this node did not open, each by its digest (`Section::digest`): all a
/// node checked of them (spec/sync-compaction.md §1 Duplicates).
pub type SealedSet = BTreeSet<[u8; 32]>;

/// A held blob of a commit as duplicates compare it: its ID, the parts this node opened and
/// checked, its other sections by their bytes, and whether it is a per-unit copy.
#[derive(Clone, Copy, Debug)]
pub struct Dup<'a> {
    pub id: &'a BlobId,
    pub parts: &'a PartSet,
    pub sealed: &'a SealedSet,
    pub copy: bool,
}

impl Dup<'_> {
    /// Whether this blob is a duplicate of `o`, both blobs of one body under a unit, that body
    /// a per-unit copy or not (`body_copy`): the same delta set as this node checked it, and
    /// `o` of its kind (a blob of no section, a header alone, is of either) under a lower blob
    /// ID, or `o` a copy beside this shared blob where the body is a copy
    /// (spec/sync-compaction.md §1 Duplicates).
    pub fn duplicate_of(&self, o: &Dup<'_>, body_copy: bool) -> bool {
        let header = self.parts.is_empty() && self.sealed.is_empty();
        self.parts == o.parts && self.sealed == o.sealed && if self.copy == o.copy || header { o.id < self.id } else { body_copy && o.copy }
    }
}

/// A blob of a commit as this node opened or sealed it (`bp/` row, `Engine::blob_of`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobOf {
    pub commit: CommitId,
    /// The parts it opened (or sealed) of the commit.
    pub parts: PartSet,
    /// The sections it holds that this node did not open, or opened but could not check a part
    /// of against the header (its thing's record not held): by their bytes alone.
    pub sealed: SealedSet,
    /// A per-unit copy (spec/sync-judgement.md §1).
    pub copy: bool,
    /// Opened short of a check: a section is in `sealed` for want of a record, or the header's
    /// lists did not resolve (no section opened, its prefix unchecked). The blob opens again once
    /// its commit stops pending (`apply::unpend`, through `Engine::redeliver_feed`).
    pub unchecked: bool,
    /// Its prefix salt and the aspects its sections list, kept past its bytes: with the header,
    /// what makes its prefix again (`Engine::regenerate`) and what its sealed sections wait for
    /// (`Engine::blob_awaits_secrets`).
    pub salt: [u8; 16],
    pub ais: PartSet,
    /// What makes the blob again from the commit as held (`Engine::regenerate`): `None` for a blob
    /// that cannot be made again so.
    pub seal: Option<Arc<BlobSeal>>,
}

/// A commit blob's seal: its length, blob key, each section as kept (`osis_commit::SectionSeal`)
/// and its claim blocks (spec/sync-store.md §5: a blob made again carries them). With the prefix
/// salt (`BlobOf::salt`) and the commit as held it gives the blob byte for byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobSeal {
    pub len: u64,
    pub key: Secret32,
    pub sections: Vec<osis_commit::SectionSeal>,
    pub blocks: Vec<osis_blob::ClaimBlock>,
}

impl BlobOf {
    /// Of the body kind `copy` (a per-unit copy or the shared blob): a blob of no section, a
    /// header alone, is of either, as its bytes tell neither (spec/wire.md §4: a header-only copy
    /// has no section), so opening it again under another unit changes nothing it holds.
    pub(crate) fn of_kind(&self, copy: bool) -> bool {
        self.copy == copy || self.ais.is_empty()
    }
}

/// A blob of a commit held in the sync store, with an entry's wrap of it under a unit: what a
/// fresh encryption copies sections from (`Engine::seal_body`).
#[derive(Clone, Debug)]
pub struct HeldBlob {
    pub unit: Unit,
    pub wrap: Wrap,
    pub bytes: Vec<u8>,
}

/// What `open_entry` did with an entry's blob.
#[derive(Debug)]
pub enum Opened {
    /// A commit blob: opened with a held read secret and taken.
    Commit(CommitId, Ingested),
    /// A chunk, tree node or page a held commit links: stored.
    Linked,
    /// A record blob (spec/wire.md §3): its records learned.
    Records(BTreeSet<Tid>),
    /// No held secret opens it (or nothing held links it).
    NotOpen,
    /// It opened and is bad (its sender is to blame).
    Bad,
}

/// One body under a unit (spec/sync-judgement.md §2 Copies): a commit's sync unit body (`on`
/// none: the shared blob, a per-unit copy, or a header alone), or one of its certificate
/// copies on a thing outside the sync unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BodyId {
    pub commit: CommitId,
    pub on: Option<CopyOf>,
}

/// A certificate copy of a commit under a unit (spec/sync-judgement.md §2 Copies): its thing,
/// outside the sync unit, and its excerpt. `walk`: the parts a node keeping the unit's thing unread
/// reads (`Certs::walk`), under the sync roles secret, in a thing unit alone; else S's excerpt where it
/// holds a part the walk does not read, under a read roles secret (spec/crypto.md §4 Who wraps
/// under what).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopyOf {
    pub thing: Tid,
    pub walk: bool,
}

impl BodyId {
    /// `c`'s sync unit body.
    pub fn unit(c: CommitId) -> BodyId {
        BodyId { commit: c, on: None }
    }
}

/// A commit's bodies under the read units (`Engine::sync_bodies`): per unit, its sync unit
/// body (no copy) or a certificate copy (`CopyOf`). Sorted by key, one entry per
/// key: a commit has a body or two, which a `BTreeMap` keeps in a node of eleven, and every held
/// commit keeps its bodies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bodies(Box<[BodyEntry]>);

/// A body in `Bodies`: its (unit, copy) and what the unit carries of it.
pub type BodyEntry = ((Unit, Option<CopyOf>), BodyMeta);

impl Bodies {
    pub fn get(&self, k: &(Unit, Option<CopyOf>)) -> Option<&BodyMeta> {
        self.0.binary_search_by(|e| e.0.cmp(k)).ok().and_then(|i| self.0.get(i)).map(|e| &e.1)
    }
    pub fn contains_key(&self, k: &(Unit, Option<CopyOf>)) -> bool {
        self.get(k).is_some()
    }
    pub fn keys(&self) -> impl Iterator<Item = &(Unit, Option<CopyOf>)> {
        self.0.iter().map(|e| &e.0)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&(Unit, Option<CopyOf>), &BodyMeta)> {
        self.0.iter().map(|e| (&e.0, &e.1))
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
}

/// The last entry of each key, in key order.
impl FromIterator<BodyEntry> for Bodies {
    fn from_iter<I: IntoIterator<Item = BodyEntry>>(it: I) -> Bodies {
        let m: BTreeMap<(Unit, Option<CopyOf>), BodyMeta> = it.into_iter().collect();
        Bodies(m.into_iter().collect())
    }
}

/// One body under a unit: what S carries of it (spec/sync-judgement.md §1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyMeta {
    pub parts: PartSet,
    pub expires: Option<Time>,
    /// Fetch order (spec/wire.md §5).
    pub order: u64,
    /// A per-unit copy, not the shared blob.
    pub copy: bool,
    /// A certificate copy.
    pub certificate: bool,
    pub header_only: bool,
    /// A header-only certificate copy of a held minting of these things, whose records go under
    /// the unit (its closure lacks them): sync judges it by its standing among each thing's
    /// mintings (`Engine::mintings_of`, spec/history.md §11 A thing's mintings travel with its
    /// record). Empty for any other body.
    pub mints: BTreeSet<Tid>,
}

/// The facts the judgement of one body at one unit reads (spec/sync-judgement.md §3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyFacts {
    /// In S's required set.
    pub required: bool,
    /// A closure body (not a certificate).
    pub closure: bool,
    /// Dropped here, and why.
    pub dropped: Option<DropFor>,
    /// Judged invalid here: a content commit no part of which is valid, each invalid (dropped as
    /// invalid, or held: an own commit) or dropped as covered, one at least invalid; never one
    /// carrying a request in force (`purge::drops_nothing`). Its entries leave the own store with
    /// no tombstone and are never deleted at a peer (spec/sync-judgement.md §4 Own store, Deletes).
    pub invalid: bool,
    /// A role commit giving nothing held here (`Engine::gives`): may-hold, its entries kept
    /// charged to their bringers (spec/sync-store.md §5 Peer budget), never deleted at a peer.
    pub idle: bool,
    /// A delta of it is kept (before its keep-at-least bound).
    pub kept: bool,
    /// Wall ms from which a right holder may delete it at peers keeping S unread once covered
    /// and dropped: `MAX_DRIFT` past the latest keep-at-least bound of its parts (0: at once;
    /// spec/history.md §4 Keep at least, spec/sync-compaction.md §1).
    pub peer_delete_from: u64,
    /// Covered by a held valid snapshot under S; `None` while that cannot be judged yet. Not
    /// judged where `kept`, which decides first (`Some(false)`).
    pub covered: Option<bool>,
    /// The lasting header of a commit lasting on a thing of the closure.
    pub lasting_header: bool,
}

/// A must-not-hold condition only the engine judges (spec/sync-judgement.md §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MustNot {
    Purged,
}

/// How a held blob of a commit loses to another of it (`Engine::blob_loses`, spec/sync-judgement.md
/// §3 Per blob).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loss {
    /// Fewer unopened sections, or the same under a lower ID: it leaves the own log only.
    Spare,
    /// The other carries a part only a blob carries that it lacks: must-not-hold, deleted at a
    /// source showing the other.
    Needed,
}

/// A held blob as a strip leaves it (`Engine::strip_of`): what a delete of it at a peer waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Strip {
    /// Its parts held here: each carried there by another blob of the commit.
    pub live: PartSet,
    /// Per part it strips as covered, the held valid snapshots reaching it (`bodies::reachers`):
    /// one of each shown there, so a reader learning the rest from there counts it covered.
    pub covers: Vec<BTreeSet<CommitId>>,
    /// The latest `Dropped::peer_delete_from` of those parts: deleted there no earlier.
    pub from: u64,
}

/// What forgetting and covers make of a held commit (`Engine::held_fate`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldFate {
    /// The engine would forget it once no entry of it is known (`Engine::forgettable`).
    pub forgettable: bool,
    /// Its held parts that drop as covered now (`Engine::covered_drops`); none asked where
    /// `forgettable`.
    pub drops: Arc<Vec<(Tid, Ak)>>,
}

/// What `read` judges one body at a unit on beside `BodyFacts` (`read_facts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadFacts {
    pub body: BodyFacts,
    pub must_not: Option<MustNot>,
    /// Written here.
    pub own: bool,
    /// Written here by a repair (`Engine::relink`): the blobs it encrypted afresh, never repaired
    /// by way of it (spec/sync-store.md §1 Repair); empty for any other commit.
    pub repair_fresh: Arc<BTreeSet<BlobId>>,
    /// A role commit or a purge request (spec/sync-judgement.md §4 Role entries first).
    pub role: bool,
    /// Snapshots of its aspects stamped later than it that this node does not hold, each with
    /// whether it was judged invalid (spec/sync-judgement.md §3 established uncovered).
    pub later_unheld: Vec<(CommitId, bool)>,
    /// It counts as never received again (spec/sync-judgement.md §4 Dropped bodies).
    pub missing: bool,
    /// It counts so and is asked for by ID: its commit's ask has not ended (`sync::missing`).
    pub asked: bool,
}

/// Whether a writer may promote a deposited commit (spec/sync-deposits.md §2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Promote {
    /// Yes, with its evidence to log beside it.
    Yes { evidence: Certs },
    NotYet,
    Never,
}

/// The node's sync set (spec/sync-set.md §2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncSet {
    /// Each unit and how it is held.
    pub ids: BTreeMap<Unit, Holding>,
    /// Things in N's closure with no unit this node may hold.
    pub unsyncable: BTreeSet<Tid>,
}

/// The sync set's rows' cursor over the things that may have entered `Engine::sync_things`
/// (`Engine::things_entered`); unstarted until its first read.
#[derive(Clone, Default)]
pub(crate) struct ThingsFeed(Option<Entered>);

impl std::fmt::Debug for ThingsFeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ThingsFeed")
    }
}

/// `ThingsFeed`'s cursor: over the things the sync set's walk reaches. A copy reads on from
/// where the original stands (inside a world copy, the copy's logs).
#[derive(Clone)]
pub(crate) struct Entered {
    held: osis_base::memo::Feed<Tid>,
    /// The links followed (`FollowedLinks::followed_feed`).
    links: [osis_base::memo::Feed<Tid>; 2],
    /// The things followed for wanted things a peer found (`Found::by`).
    found: osis_base::memo::Feed<Tid>,
}

/// Wanted things a peer found (spec/sync-opens.md §4 Wanted): per wanted thing the record chain
/// the peer named, and per thing followed for them (each such wanted thing, in the stub class,
/// and its chain's things, as stubs) the wanted things it is followed for. In memory: sync holds
/// what peers found durably and sets it again at a start (`Engine::set_found`). Who writes it: a
/// peer's word, which costs stubs followed until the record arrives.
#[derive(Clone)]
pub(crate) struct Found {
    chains: osis_base::memo::Stamped<Tid, Vec<Tid>>,
    pub(crate) by: osis_base::memo::Stamped<Tid, BTreeSet<Tid>>,
}

impl Default for Found {
    fn default() -> Found {
        Found { chains: osis_base::memo::Stamped::named("sync: found chains"), by: osis_base::memo::Stamped::named("sync: found") }
    }
}

impl Found {
    /// The wanted things found, each with its chain.
    pub(crate) fn chains(&self) -> &BTreeMap<Tid, Vec<Tid>> {
        &self.chains
    }

    /// The thing above `x` on a found chain (`x` a found thing or one of its chain's): the
    /// mint admin a peer named, by which the secrets tried on `x`'s record blobs and role entries
    /// are picked while its record is not held (spec/sync-opens.md §4 Wanted).
    pub(crate) fn above(&self, x: &Tid) -> Option<Tid> {
        self.by.get(x)?.iter().find_map(|t| {
            let chain = self.chains.get(t)?;
            match t == x {
                true => chain.first().copied(),
                false => chain.iter().position(|y| y == x).and_then(|i| chain.get(i + 1)).copied(),
            }
        })
    }

    /// The sharing points a peer found `x` within (`x` a found thing or one of its chain's): each
    /// found chain's top, or the found thing where its chain is empty.
    pub(crate) fn points(&self, x: &Tid) -> BTreeSet<Tid> {
        let Some(ts) = self.by.get(x) else { return BTreeSet::new() };
        ts.iter().filter_map(|t| Some(self.chains.get(t)?.last().copied().unwrap_or(*t))).collect()
    }

    /// Sets wanted thing `t`'s chain (none: found no more).
    pub(crate) fn set(&mut self, t: Tid, chain: Option<Vec<Tid>>) {
        let was = self.chains.remove(&t).map(|c| (t, c));
        for x in was.iter().flat_map(|(t, c)| std::iter::once(*t).chain(c.iter().copied())) {
            self.by.update(x, |v| {
                let mut v = v.unwrap_or_default();
                v.remove(&t);
                (!v.is_empty()).then_some(v)
            });
        }
        let Some(chain) = chain else { return };
        for x in std::iter::once(t).chain(chain.iter().copied()) {
            self.by.update_fed(x, |v| {
                let mut v = v.unwrap_or_default();
                v.insert(t);
                Some(v)
            });
        }
        self.chains.insert(t, chain);
    }
}

/// How this node syncs one thing of N's closure (spec/sync-set.md §2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThingSync {
    /// Its thing unit: read, or, where the thing is held as a stub, for role entries alone
    /// (`Engine::thing_holdings` tells which).
    Read(Vec<Unit>),
    /// Kept unread: its kept unit, by a sync secret alone (spec/sync.md §3), and its thing unit
    /// as a stub (spec/sync-set.md §2 Stubs).
    Unread(Vec<Unit>),
    /// Held, with no unit this node may hold.
    Unsyncable,
}

impl ThingSync {
    /// The units this node opens and judges as a reader does: each of a thing read or followed
    /// as a stub, and the thing unit a node keeping the thing unread follows as a stub.
    pub fn opened(&self) -> Vec<Unit> {
        match self {
            ThingSync::Read(ids) => ids.clone(),
            ThingSync::Unread(ids) => ids.iter().filter(|s| !s.is_kept()).copied().collect(),
            ThingSync::Unsyncable => Vec::new(),
        }
    }
}

/// How a node holds a unit (spec/sync.md §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Holding {
    Read,
    /// Its role entries alone, opened and judged as a reader does, and none of its thing's
    /// content.
    Stub,
    Unread,
}

impl Holding {
    /// Whether a read secret of S's thing is held: S's entries are opened and judged as a reader
    /// does (all of them read, its role entries alone held as a stub).
    pub fn opens(self) -> bool {
        self != Holding::Unread
    }
}

/// A thing's head here (spec/sync-store.md §3), where it has units here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitHead {
    pub head: Arc<Head>,
    /// Whether the head is established: the thing's record is held and, kept unread, a secret of
    /// a current sync epoch of it (spec/sync-store.md §4). What signs, stamps and reads the
    /// thing's keys acts on an established head alone.
    pub established: bool,
}

/// A sync secret of a unit's thing held here, by what it opens and signs with (spec/sync-store.md
/// §2): its sync key, sync proof, and its sync and deposit keys.
#[derive(Clone)]
pub struct HeldSync {
    pub epoch: osis_crypto::Epoch,
    pub sync_pk: [u8; 32],
    pub proof: [u8; 32],
    pub sync: SigningSecret,
    pub deposit: SigningSecret,
}

/// What a reader of S opens and acts with (spec/sync-opens.md §4, spec/sync-store.md §3).
#[derive(Clone, Default)]
pub struct ReadCredentials {
    /// Its head of S.
    pub head: Option<Arc<Head>>,
    /// The role keys held at its head.
    pub keys: HeadKeys,
    /// Each sync secret of S's thing held here, newest first: tested (spec/sync-opens.md §4
    /// Admissible), and what it acts with at a peer whose head bears its sync key.
    pub held: Vec<HeldSync>,
    /// The claim keys tested (spec/sync-opens.md §4 Admissible, tests): at the step keys of its
    /// head and of the heads Head answers gave (`Engine::hear_heads`), of each head sync epoch no
    /// held sync secret derives, of each holder this node reaches S's thing through
    /// (`Engine::claimants`), each with the sync key of its epoch where known (which signs the
    /// answer).
    pub claim_keys: Vec<(Option<[u8; 32]>, SigningSecret)>,
    /// Where in `claim_keys` those of heard heads alone begin: what a start cannot compute again.
    pub heard_from: usize,
    /// Holding no secret of S's thing and no head sync key to claim at, a digest of whose claims
    /// it would test at a head (`Engine::claimants`): those claim keys are its tested credentials
    /// once a Head answer gives the head, so a change of them asks Head again (spec/sync-opens.md
    /// §5 Testing): a holder refused Head before it held the keys a role reaches it through.
    pub claimants: Option<[u8; 32]>,
    /// The read proof of each read secret of S's thing held here, newest first, each with whether
    /// its epoch is current (spec/sync-opens.md §4 Admissible: a current one shown, all tested).
    pub read: Vec<HeldRead>,
}

/// A read secret of S's thing held here: its epoch, its read proof, and whether the epoch is current.
#[derive(Clone, Debug)]
pub struct HeldRead {
    pub epoch: osis_crypto::Epoch,
    pub proof: [u8; 32],
    pub current: bool,
}

impl ReadCredentials {
    /// The held sync secret whose sync key is `pk`.
    pub fn at(&self, pk: &[u8; 32]) -> Option<&HeldSync> {
        self.held.iter().find(|h| h.sync_pk == *pk)
    }

    /// The held sync secrets of its head's sync epochs.
    pub fn at_head(&self) -> impl Iterator<Item = &HeldSync> {
        let head: Vec<[u8; 32]> = self.head.iter().flat_map(|h| h.keys(osis_crypto::RoleKey::Sync)).map(|k| k.to_bytes()).collect();
        self.held.iter().filter(move |h| head.contains(&h.sync_pk))
    }
}

/// Per kept unit this node holds while it reads its thing (`Core::kept_at_readers`), its scope as
/// last followed (`fx`), and per thing the kept units whose scope holds it (`over`):
/// `Engine::follow_kept_scopes`. Derived: an open follows every one afresh.
#[derive(Clone)]
pub(crate) struct KeptScopes {
    pub(crate) fx: osis_base::memo::Effects<Tid, Arc<BTreeSet<Tid>>>,
    pub(crate) over: osis_base::memo::Stamped<Tid, BTreeSet<Tid>>,
}

impl Default for KeptScopes {
    fn default() -> KeptScopes {
        KeptScopes { fx: osis_base::memo::Effects::new("sync: kept scopes"), over: osis_base::memo::Stamped::named("sync: kept over") }
    }
}

impl KeptScopes {
    /// Notes whether kept unit `k`'s scope holds `x`.
    pub(crate) fn set(&mut self, x: Tid, k: Tid, on: bool) {
        let mut ks = self.over.get(&x).cloned().unwrap_or_default();
        let moved = if on { ks.insert(k) } else { ks.remove(&k) };
        if !moved {
            return;
        }
        if ks.is_empty() {
            self.over.remove(&x);
        } else {
            self.over.insert(x, ks);
        }
    }
}

/// The holders a node reaches S's thing through (spec/sync-opens.md §4 Admissible, tests): the
/// role secret of each read, then sync, keyset of each such holder it holds (newest first, each
/// KEM key once), and whether the public is one (it tests the public's claim key): wherever it
/// tests claims, or at its head alone where it holds S without reading it.
#[derive(Clone, Default)]
pub(crate) struct Claimants {
    pub(crate) keys: Vec<osis_crypto::RoleSecret>,
    /// The things `keys` are of (a link's target for a link's key).
    pub(crate) by: BTreeSet<Tid>,
    pub(crate) public: bool,
    /// S held without reading it (kept unread, or its thing as a stub): the public's claim at its
    /// head is its one word of the public's role (spec/sync-store.md §3 Taking a claim).
    pub(crate) public_at_head: bool,
}

impl Claimants {
    /// Whose claims are tried: the holders and whether the public's is. A holder's new keyset
    /// is left out: it gives the holder no new role, and a grant made since moves the head's
    /// claim keys, which a peer answering Head tells (spec/sync-opens.md §5 HeadMoved).
    pub(crate) fn digest(&self) -> [u8; 32] {
        let mut h = osis_base::hash::Hasher::new();
        h.update(&[self.public as u8, self.public_at_head as u8]);
        for t in &self.by {
            h.update(t.as_bytes());
        }
        h.finalize()
    }

    /// The claim keys at each of `step_keys` of `s` (spec/sync-store.md §3 Claim key), per step
    /// key: each holder's with its role secret (none where its DH is non-contributory; derived
    /// once while asked, `ClaimKeys`), then the public's (`None`) where it is one.
    pub(crate) fn claim_keys(&self, kept: &mut ClaimKeys, s: &Unit, step_keys: &[[u8; 32]]) -> Vec<Vec<(Option<&osis_crypto::RoleSecret>, SigningSecret)>> {
        let holders: Vec<[u8; 32]> = self.keys.iter().map(|k| k.kem().public().x25519()).collect();
        let mut asked = kept.0.remove(s).unwrap_or_default();
        let mut now = BTreeMap::new();
        let keys = step_keys
            .iter()
            .map(|sk| {
                let mut at = Vec::new();
                for (k, h) in self.keys.iter().zip(&holders) {
                    let x = match asked.now.remove(&(*h, *sk)).or_else(|| asked.before.remove(&(*h, *sk))).or_else(|| now.get(&(*h, *sk)).cloned()) {
                        Some(x) => x,
                        None => osis_crypto::claim_key(k.kem().x25519(), sk, &s.tid, sk).ok(),
                    };
                    now.insert((*h, *sk), x.clone());
                    at.extend(x.map(|x| (Some(k), x)));
                }
                if self.public || self.public_at_head {
                    at.push((None, osis_crypto::public_claim_key(&s.tid, sk)));
                }
                at
            })
            .collect();
        // a holder not reached now keeps nothing: its secret may be gone
        asked.now.retain(|(h, _), _| holders.contains(h));
        if !(now.is_empty() && asked.now.is_empty()) {
            kept.0.insert(*s, Asked { before: asked.now, now });
        }
        keys
    }
}

/// The claim keys derived per unit synced (`Claimants::claim_keys`): those of a unit's last two
/// asks, by holder (its X25519 key) and step key, so a unit asked again at keys it was asked at
/// derives none. Bounded by live state: what a unit is asked of now, of the holders it reaches
/// now, while it is synced (its keys go when it stops, `Engine::shredding`). In memory only.
#[derive(Clone, Default)]
pub(crate) struct ClaimKeys(BTreeMap<Unit, Asked>);

/// One unit's claim keys: of its last ask, and of the ask before.
#[derive(Clone, Default)]
struct Asked {
    now: BTreeMap<([u8; 32], [u8; 32]), Option<SigningSecret>>,
    before: BTreeMap<([u8; 32], [u8; 32]), Option<SigningSecret>>,
}

impl ClaimKeys {
    /// Units keeping claim keys (tests).
    #[cfg(test)]
    pub(crate) fn units(&self) -> usize {
        self.0.len()
    }
}

impl ReadCredentials {
    /// What tells two apart (`Engine::read_credentials` is a memo): its public values.
    #[allow(clippy::type_complexity)]
    fn public(&self) -> (Option<osis_blob::HeadId>, &HeadKeys, Vec<([u8; 32], [u8; 32])>, Vec<(Option<[u8; 32]>, [u8; 32])>) {
        (self.head.as_ref().map(|h| h.id()), &self.keys, self.held.iter().map(|h| (h.sync_pk, h.proof)).collect(), self.claim_keys.iter().map(|(k, c)| (*k, c.verifying_key().to_bytes())).collect())
    }
}

impl PartialEq for ReadCredentials {
    fn eq(&self, o: &ReadCredentials) -> bool {
        self.public() == o.public() && self.heard_from == o.heard_from
    }
}

impl std::fmt::Debug for ReadCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.public().fmt(f)
    }
}

/// The keys this node signs entries of a unit with (spec/sync-deposits.md).
#[derive(Clone, Default)]
pub struct SigningKeys {
    /// Its head's write key, established here: stamps and deletes.
    pub stamp: Option<SigningSecret>,
    /// The deposit key its head bears, from a held sync secret.
    pub deposit: Option<SigningSecret>,
}

/// `caps^.0` of this node (spec/sync-store.md §5 Caps).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Caps {
    pub policy: BTreeMap<String, u64>,
    pub things: BTreeMap<Tid, ThingCaps>,
}

/// One thing's limits in place of the policy's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThingCaps {
    pub entries: u64,
    pub bytes: u64,
}


impl Engine {
    // Ingest

    // Held parts and bodies

    /// Brings the facade values kept per entry (`Core::read_things` per unit;
    /// `Core::wrap_blocks`, per thing and walk; each read
    /// thing's certificates per piece and commit, `certified`; its thing lists per rotation,
    /// `listed`; `Core::sync_bodies` and `Core::held_fates`, per commit; `Core::read_facts`, per unit and commit) up to date with what moved since
    /// the last call: whether any entry moved. Each refreshes itself when asked, and a reader of an
    /// entry not yet refreshed counts it moved (`memo::Cutoff`), so this keeps the cutoff: run
    /// before the modules' `due()` (the driver, once per settle round, and until it moves
    /// nothing), an entry derived again to the same value moves none of its readers.
    /// Not done at each transaction's end: the read things come from the sync set, a whole walk,
    /// so a burst of n transactions between two sync steps would cost n walks, not one
    /// (notes/engine.md).
    pub fn follow(&mut self) -> Result<bool> {
        self.follow_rows()?;
        let moved = self.follow_read_things()?;
        let moved = osis_base::memo::Cutoff::refresh_in(self, |e| &e.core.pass_wanted, |e, s| e.pass_wanted_fresh(s))? | moved;
        self.follow_own()?;
        let moved = osis_base::memo::Cutoff::refresh_in(self, |e| &e.core.wrap_blocks, |e, (a, walk, role)| e.wrap_blocked_read(a, *walk, *role))? | moved;
        let moved = self.follow_cert_records()? | moved;
        self.follow_kept_scopes()?;
        let moved = osis_base::memo::Cutoff::refresh_in(self, |e| &e.core.sync_bodies, |e, c| e.sync_bodies_read(c))? | moved;
        let moved = osis_base::memo::Cutoff::refresh_in(self, |e| &e.core.sync_body_rows, |e, k| e.sync_body_read(k))? | moved;
        // a body's facts read every value above
        let moved = osis_base::memo::Cutoff::refresh_in(self, |e| &e.core.read_facts, |e, (s, c)| e.read_facts_now(s, c))? | moved;
        Ok(osis_base::memo::Cutoff::refresh_in(self, |e| &e.core.held_fates, |e, c| e.held_fate_now(c))? | moved)
    }

    /// Brings the read things kept per unit (`read_thing`) and the per-thing rows up to
    /// date: whether any moved. Before each memo reading them is asked (`follow_bodies`,
    /// `read_credentials`, `dial_peers`, `may_hold`, `others_may_hold`), so a row derived again
    /// to the same value leaves the memo's answer standing (a row not refreshed reruns it).
    pub(crate) fn follow_read_things(&mut self) -> Result<bool> {
        let moved = self.follow_thing_rows()?;
        Ok(osis_base::memo::Cutoff::refresh_in(self, |e| &e.core.read_things, |e, s| e.read_thing_now(s))? | moved)
    }

    /// The reads the per-commit and per-body rows (`Core::sync_bodies`, `sync_body_rows`,
    /// `read_facts`, `held_fates`) hold, for counts of what following a held commit costs
    /// (issues/memory-per-commit.md).
    pub fn sync_reads_held(&self) -> usize {
        let c = &self.core;
        c.sync_bodies.reads_held() + c.sync_body_rows.reads_held() + c.read_facts.reads_held() + c.held_fates.reads_held()
    }

    /// `sync_reads_held`'s reads per followed key, by container (`Effects::held_reads`), for
    /// by-hand probes of what a held commit keeps.
    pub fn sync_held_reads(&self) -> Vec<osis_base::memo::HeldReads> {
        let c = &self.core;
        [c.sync_bodies.held_reads(), c.sync_body_rows.held_reads(), c.read_facts.held_reads(), c.held_fates.held_reads()].into_iter().flatten().collect()
    }

    /// What `read` judges `c`'s body under `s` on beside `BodyFacts` (`ReadFacts`). Kept per
    /// (unit, commit) from its first ask (`Core::read_facts`, a `memo::Cutoff`, refreshed by
    /// `follow`): a reader moves only when the facts do; `unfollow_facts` lets a key go.
    pub fn read_facts(&mut self, s: &Unit, c: &BodyId) -> Result<ReadFacts> {
        osis_base::memo::Cutoff::get_in(self, |e| &e.core.read_facts, &(*s, *c), |e, (s, c)| e.read_facts_now(s, c))
    }

    /// `c`'s carriers under `s`, its body taken as covered (spec/sync-compaction.md §1 Carriers):
    /// per delta needing one, the commits one of which must be held where the body leaves. Not
    /// kept: a judgement asks only where it would let an entry of the body go, so a body whose
    /// entries went reads nothing of the snapshots extending its chain of covers.
    pub fn carriers(&mut self, s: &Unit, c: &BodyId) -> Result<Vec<BTreeSet<CommitId>>> {
        self.carriers_now(s, c)
    }

    /// Stops keeping `c`'s facts under `s` (`read_facts`): its judgement went idle.
    pub fn unfollow_facts(&mut self, s: &Unit, c: &BodyId) {
        self.core.read_facts.unfollow(&(*s, *c));
    }

    /// What forgetting and covers make of commit `c` (`HeldFate`): `None` once it is not held.
    /// Kept per commit from its first ask (`Core::held_fates`, a `memo::Cutoff`, refreshed by
    /// `follow`), so a reader moves only when the fate does; `unfollow_fate` lets a key go.
    pub fn held_fate(&mut self, c: &CommitId) -> Result<Option<HeldFate>> {
        osis_base::memo::Cutoff::get_in(self, |e| &e.core.held_fates, c, |e, c| e.held_fate_now(c))
    }

    /// Stops keeping `c`'s fate (`held_fate`) and bodies (`sync_bodies`): it left read.
    pub fn unfollow_fate(&mut self, c: &CommitId) {
        self.core.held_fates.unfollow(c);
        self.core.sync_bodies.unfollow(c);
        self.core.sync_body_rows.unfollow_from(&(*c, Unit::thing(Tid::from_bytes([0; 15])), None), |k| k.0 == *c);
    }

    /// `held_fate` derived anew.
    fn held_fate_now(&mut self, c: &CommitId) -> Result<Option<HeldFate>> {
        if !self.core.ix.commits.contains_key(c) {
            return Ok(None);
        }
        let forgettable = self.forgettable(c)?;
        let drops = if forgettable { Vec::new() } else { self.covered_drops(c)? };
        Ok(Some(HeldFate { forgettable, drops: Arc::new(drops) }))
    }

    /// A cursor over the commits held from now on (`memo::Feed`; a start lists `commit_ids`).
    pub fn commit_feed(&self) -> osis_base::memo::Feed<CommitId> {
        self.core.ix.commits.feed()
    }

    /// Whether held commit `c` gives anything held: a part valid here (spec/sync-store.md §5 Peer
    /// budget). An entry of one that does not is charged to the peer that brought it unless
    /// stamped, whoever signed it (a role entry taken on its own signature included).
    pub fn gives(&mut self, c: &CommitId) -> bool {
        self.core.ix.commits.get(c).is_some_and(|m| m.gives())
    }

    /// A cursor over the held commits whose `gives` moves from now on (a role commit judged
    /// again as the timeline moves).
    pub fn gives_feed(&self) -> crate::engine::GivesFeed {
        self.core.ix.commits.gives_feed()
    }

    /// A cursor over the commits this node stops holding from now on (`memo::Removals`):
    /// forgotten whole, or unindexed to be held again.
    pub fn unheld_feed(&self) -> osis_base::memo::Removals<CommitId> {
        self.core.ix.commits.removals()
    }

    /// A cursor over the commits this node comes to pend from now on (`memo::Feed`).
    pub fn pending_feed(&self) -> osis_base::memo::Feed<CommitId> {
        self.core.ix.pending.feed()
    }

    /// A cursor over the commits this node stops pending from now on (`memo::Removals`): its
    /// pending copy forgotten, or held.
    pub fn unpending_feed(&self) -> osis_base::memo::Removals<CommitId> {
        self.core.ix.pending.removals()
    }

    /// A cursor over the blobs this node stops noting from now on (`memo::Removals`):
    /// `blob_commit` names nothing for one (its commit forgotten other than with lost access,
    /// or the blob opened again bad).
    pub fn unnoted_feed(&self) -> osis_base::memo::Removals<BlobId> {
        self.core.ix.blob_parts.removals()
    }

    /// A cursor over the blobs this node comes to open or seal from now on (`blob_commit` names
    /// their commit; `memo::Feed`, a blob noted again included).
    pub fn blob_feed(&self) -> osis_base::memo::Feed<BlobId> {
        self.core.ix.blob_parts.feed()
    }

    /// A cursor over the held commits that pended no more from now on (their waiting parts
    /// joined or went, `memo::Feed`): each may be judged again (`pends`).
    pub fn unpended_feed(&self) -> osis_base::memo::Feed<CommitId> {
        self.core.waits.unpended.feed()
    }

    /// Certificate blob `b` sealed here under `s` is in the own store no more: its row goes.
    pub fn forget_cert_blob(&mut self, s: &Unit, b: &BlobId) -> Result<()> {
        let (s, b) = (*s, *b);
        self.run(|tx| certblobs::forget_blob(tx, &s, &b))
    }

    /// Takes a piece's bytes (a blob a held body links, `pieces`' missing) from a store entry:
    /// held here from now on (`put_blobs`).
    pub fn take_piece(&mut self, b: &BlobId, bytes: Vec<u8>) -> Result<()> {
        if osis_blob::blob_id(&bytes) != *b {
            return Ok(());
        }
        self.put_blobs(vec![(*b, bytes)])
    }

    /// Freed links judged freed (spec/sync-compaction.md §1 Freed links), whole: a start lists
    /// them, then follows `freed_feed` and `freed_link` per row.
    pub fn freed_rows(&mut self) -> Vec<(BlobId, Tid)> {
        self.core.ix.freed.keys().copied().collect()
    }

    /// A cursor over the freed links judged from now on (`memo::Feed`).
    pub fn freed_feed(&self) -> osis_base::memo::Feed<(BlobId, Tid)> {
        self.core.ix.freed.feed()
    }

    /// Freed link `b` of thing `t`, while judged freed and in the set (stamped): its link's salt
    /// is the piece salt `t` gives it. None where bytes of `b` held here (come since it was judged
    /// without them) do not bear that salt: no piece of `t`, nothing is dropped or deleted
    /// through it (spec/sync-compaction.md §1 Freed links).
    // Invariant: nothing goes through a freed link of t but a blob bearing t's piece salt. Its
    // writer fixes a blob's salt under the dedup secret of the thing it framed it for, and the
    // blob ID covers it: a writer of t1 linking t2's blob cannot make it bear t1's.
    pub fn freed_link(&mut self, b: &BlobId, t: &Tid) -> Result<Option<Arc<crate::retention::freed::Freed>>> {
        let Some(f) = self.core.ix.freed.get(&(*b, *t)).cloned() else { return Ok(None) };
        let head = self.read(|tx| tx.blobs.read(b, 0, osis_blob::SALT_END))?;
        Ok(head.is_none_or(|h| osis_blob::prefix_salt(&h) == Some(f.link.salt)).then_some(f))
    }

    // Keys and secrets for a unit

    /// The node's sync set (spec/sync-set.md §2), whole: `sync_things` and `thing_sync` of each.
    /// For listing; a module follows `sync_things` and `thing_sync` per thing.
    pub fn sync_set(&mut self) -> Result<Arc<SyncSet>> {
        osis_base::memo::Memo::get_in(self, |e| &e.core.sync_set, &(), |e| e.sync_set_now())
    }

    /// How this node syncs thing `t` (read, kept unread, unsyncable, plain); reads only `t`'s keys:
    /// a read of its row (`Core::thing_syncs`).
    pub fn thing_sync(&mut self, t: &Tid) -> Result<ThingSync> {
        osis_base::memo::Cutoff::get_in(self, |e| &e.core.thing_syncs, t, |e, t| e.thing_sync_now(t))
    }

    /// The units held here carrying thing `t` (spec/sync-status.md §3: a wait on a thing):
    /// its own and those of the sync units holding it, read or kept unread (spec/sync-set.md §2:
    /// what a unit carries).
    pub fn carrying(&mut self, t: &Tid) -> Result<BTreeSet<Unit>> {
        self.carrying_now(t, false)
    }

    /// Every read secret an entry of `s` is tried under (`open_entry`): held, current or not, its
    /// thing's and those derived from its mint admin's. A parked entry waits on these alone.
    pub fn opening_secrets(&mut self, s: &Unit) -> Result<Vec<osis_crypto::Secret32>> {
        let mut out = Vec::new();
        if let Some(t) = self.opening_thing(s)? {
            out.extend(self.opening_secrets_of(&t));
        }
        Ok(out)
    }

    /// What this node opens and acts with as a reader of `s` (`None`: it does not read `s`): also
    /// for a unit it left while a read secret of its thing is held, which sync keeps syncing
    /// until a complete pass after it left (spec/sync-set.md §3).
    pub fn read_credentials(&mut self, s: &Unit) -> Result<Option<Arc<ReadCredentials>>> {
        self.follow_read_things()?;
        osis_base::memo::Memo::get_in(self, |e| &e.core.read_credentials, s, |e| e.read_credentials_now(s))
    }

    /// The sharing points whose open covers `s`'s thing (spec/sync-opens.md §4 Covers), each with
    /// its effective role there, by the role parts held: the thing itself where it is a sharing
    /// point (admin), and every sharing point holding a role on it, through holders and record
    /// grants. A memo per unit.
    pub fn covering(&mut self, s: &Unit) -> Result<Arc<BTreeMap<Tid, osis_base::Role>>> {
        osis_base::memo::Memo::get_in(self, |e| &e.core.covering, s, |e| Ok(Arc::new(e.core.covering_now(&s.tid))))
    }

    /// The sharing points whose open covers `s`'s thing for a peer following it as a stub
    /// (spec/sync-opens.md §4 Covers), by the role parts held: those covering it at sync or
    /// above, those on which it holds sync or above, through holders and record grants, and those
    /// covering at sync a thing a grant on it ever gave sync or above; with its record not held,
    /// those a peer found it within (Wanted). A memo per unit.
    pub fn stub_covering(&mut self, s: &Unit) -> Result<Arc<BTreeSet<Tid>>> {
        osis_base::memo::Memo::get_in(self, |e| &e.core.stub_covering, s, |e| Ok(Arc::new(e.core.stub_covering_now(&s.tid))))
    }

    /// Whether `t` is followed as a sharing point (`Core::opened_as_point`).
    pub fn is_sharing_point(&mut self, t: &Tid) -> bool {
        self.core.opened_as_point(t)
    }

    /// Whether this node publishes a `dial.0` entry (a reader can pull from it,
    /// spec/sync-judgement.md §4 Own store; `publish_dial`: its node root's list keeps it).
    pub fn publishes_dial(&mut self) -> Result<bool> {
        let Some(root) = self.core.node_root else { return Ok(false) };
        Ok(self.get_typed(&root, &osis_schema::core_types::DIAL)?.is_some_and(|d| !d.is_empty()))
    }

    /// The nodes this node may dial for S (spec/sync-opens.md §1 Whom to dial), each at the
    /// address it is known by here: of S read or held as a stub, those the `dial.0` lists of S's
    /// things name (the driver never dials its own key). A memo per unit; for dialing only,
    /// never proof.
    pub fn dial_peers(&mut self, s: &Unit) -> Result<Arc<Vec<Address>>> {
        self.follow_read_things()?;
        osis_base::memo::Memo::get_in(self, |e| &e.core.dial_peers, s, |e| e.dial_peers_now(s))
    }

    /// Whether the entries of held commit `c` are role entries (spec/sync-store.md §6 Role
    /// entries): a role commit or a commit carrying a purge request. What a
    /// writer stamps under the role-entry domain, and what a peer holding the unit's thing
    /// as a stub is shown.
    pub fn role_commit(&mut self, c: &CommitId) -> bool {
        let Some(h) = self.header(c) else { return false };
        h.kind.is_role() || self.core.ix.commits.get(c).is_some_and(|m| m.view.purges)
    }

    /// Held commit `c`'s `ts` (spec/crdt.md §2.2): a node's own commits in the order it made them,
    /// the order sync logs what it logs together (spec/sync-judgement.md §4 Own store).
    pub fn commit_ts(&mut self, c: &CommitId) -> Option<osis_base::Ts> {
        self.header(c).map(|h| h.ts)
    }

    /// Whether held blob `b` under `s` is a role entry: a blob of a `role_commit`, or a record
    /// or list blob noted under `s`.
    pub fn role_entry(&mut self, s: &Unit, b: &BlobId) -> bool {
        self.cert_blob_noted(s, b) || self.blob_commit(b).is_some_and(|c| self.role_commit(&c))
    }

    /// The commit a held blob opened or was sealed as (`blob_parts`' row).
    pub fn blob_commit(&mut self, b: &BlobId) -> Option<CommitId> {
        self.core.ix.blob_parts.get(b).map(|x| x.commit)
    }

    /// Whether thing `t` was made here: a held minting of it is this node's own commit. Such a
    /// node has no first sync of `t`'s unit to wait for (spec/sync-streams.md §5).
    pub fn minted_here(&self, t: &Tid) -> bool {
        crate::retention::destroy::mintings(&self.core, t).iter().any(|m| self.core.ix.commits.get(&m.commit).is_some_and(|x| x.origin == crate::events::Origin::Local))
    }

    /// Whether commit `c` is held here (applied or judged).
    pub fn holds_commit(&mut self, c: &CommitId) -> bool {
        self.core.ix.commits.contains_key(c)
    }

    /// Whether commit `c`, or parts of it, pend here (spec/commits.md §4: kept only while
    /// something carries it, `apply::carriers` forgets it once nothing does).
    pub fn pends(&mut self, c: &CommitId) -> bool {
        self.core.ix.pending.contains_key(c)
    }

    /// The blobs of commit `c` opened or sealed here.
    pub fn commit_blobs(&mut self, c: &CommitId) -> Result<Arc<Vec<BlobId>>> {
        Ok(Arc::new(self.core.ix.commit_blobs.get(c).into_iter().flatten().copied().collect()))
    }

    /// The commits logged with role commit `c` wherever it is logged (spec/keys.md §12 Carried).
    pub fn logged_with(&mut self, c: &CommitId) -> Result<Arc<Vec<CommitId>>> {
        Ok(Arc::new(self.logged_with_now(c)?))
    }

    /// The commits logged with role commit `c` under the units it goes under (spec/keys.md
    /// §12 Carried, names): the held rotation commits of the keysets its boxes to holders
    /// name, and of those its keysets record holders were left out at; and, for a rotation,
    /// the held commits its names point to (each epoch it introduces, as its history entries
    /// opened here name them).
    pub(crate) fn logged_with_now(&mut self, c: &CommitId) -> Result<Vec<CommitId>> {
        let Some(h) = self.header(c) else { return Ok(Vec::new()) };
        let id = *c;
        let mut out = Vec::new();
        for a in h.aspects.iter().filter(|a| a.ak.as_str() == "keys.0").map(|a| a.tid).collect::<BTreeSet<Tid>>() {
            let Some(ep) = self.epochs(&a) else { continue };
            for r in osis_keys::ROLES {
                for (e, info) in ep.role(r).epochs() {
                    if self.core.ix.epoch_intro.get(&(a, r, *e)).is_some_and(|x| x.1 == id) {
                        out.extend(info.names.iter().flat_map(|n| n.list.iter().map(|x| x.key.commit)).filter(|x| self.core.ix.commits.contains_key(x)));
                    }
                }
            }
        }
        let things: BTreeSet<Tid> = h.aspects.iter().filter(|a| matches!(a.ak.as_str(), "secrets.0" | "keys.0")).map(|a| a.tid).collect();
        for a in things {
            let (si, ki) = (h.aspect_index(&a, "secrets.0"), h.aspect_index(&a, "keys.0"));
            let (w, k) = self.read(|tx| {
                let w = match si {
                    Some(si) => crate::apply::held_fragment(tx, &id, si)?.map(|f| crate::apply::keys::secrets_write(&f)),
                    None => None,
                };
                let k = match ki {
                    Some(ki) => crate::apply::held_fragment(tx, &id, ki)?.map(|f| crate::apply::keys::keys_write(&f)),
                    None => None,
                };
                Ok((w, k))
            })?;
            out.extend(crate::rotation::members::carried(&self.core, w.as_ref(), k.as_ref()));
        }
        out.sort();
        out.dedup();
        out.retain(|x| x != c);
        Ok(out)
    }


    /// Begins a complete pass: the next pass place, one count with the role commits' arrivals
    /// from elsewhere, so a pass begun at place `p` counts for a want at `since` only when
    /// `p > since`.
    pub fn begin_pass(&mut self) -> u64 {
        self.begin_pass_now()
    }

    /// What sync's role duties follow per thing (`osis_sync::life`: `joined_link_ended`): a cursor over the (holder, thing) pairs named from now on, and every thing
    /// a holder is named on now.
    pub fn role_things(&self) -> (osis_base::memo::Feed<(Tid, Tid)>, BTreeSet<Tid>) {
        let held = &self.core.ix.held;
        (held.pairs_feed(), held.holders().flat_map(|h| held.named_on(h)).copied().collect())
    }

    /// Whether `t` is named a holder on now (`role_things`): a thing that is no longer has no
    /// holder duty to follow (stamped: moves when its last holder goes).
    pub fn named_a_holder(&self, t: &Tid) -> bool {
        self.core.ix.held.holders_of(t).next().is_some()
    }

    /// The pass place now: a pass begun after this call begins above it.
    pub fn pass_place(&self) -> u64 {
        self.core.place
    }

    /// A complete pass of `s` begun at place `began` (`begin_pass`) ended (spec/sync-status.md
    /// §1): kept durably, the last per unit; the re-seal and history-add trigger (`pass_end`)
    /// and history completeness read it.
    pub fn note_complete_pass(&mut self, s: &Unit, began: u64) -> Result<()> {
        self.note_complete_pass_now(s, began)
    }

    // Timers and config

    /// When the writer's time next leaves the interval of a value a follower settled
    /// (`memo::Clock::next`): the driver folds it into the node's wake.
    pub fn clock_next(&self) -> Option<Time> {
        self.core.time.next().map(Time)
    }

    /// Whether the memo clock reached `t`: a value judged by it holds on that side of `t`, and a
    /// follower's wakes the driver when `t` passes (`clock_next`).
    pub fn reached(&self, t: Time) -> bool {
        self.core.time.reached(t.0)
    }

    /// The writer's time is `now` (`memo::Clock::set`).
    pub fn set_now(&mut self, now: Time) {
        self.core.time.set(now.0);
    }

}

#[cfg(test)]
mod tests_clock {
    use crate::local_peer::LocalPeer;
    use osis_base::Time;

    // `reached` (sync's deadlines, e.g. a link's follow time, spec/links.md §2 Redeem): settled
    // by a follower before `t`, it sets a wake at `t`, and holds once the clock is there.
    #[test]
    fn reached_wakes_at_its_time() {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let e = &mut lp.peers[0].engine;
        let now = e.now();
        e.set_now(now);
        let t = Time(now.0 + 10_000);
        let mut fx: osis_base::memo::Effects<u8, bool> = osis_base::memo::Effects::new("test follower");
        fx.want(1);
        fx.due();
        assert_eq!(fx.settle(&1, || e.reached(t)), Some((None, false)));
        assert_eq!(e.clock_next(), Some(t), "a wake at t");
        e.set_now(t);
        assert_eq!(fx.due(), [1]);
        assert!(e.reached(t));
    }
}
