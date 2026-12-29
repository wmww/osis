//! The engine's facade for sync (notes/sync-facade.md): what sync reads of plaintext and judgement, per
//! unit, and the few commands it gives. The engine calls nothing of sync's. Every value is a memo or
//! reads stamped rows, so a sync effect that reads one depends on exactly what the engine read.

pub(crate) mod dial;
pub(crate) mod peers;

pub use crate::per_unit::pieces::PieceLink;
pub use crate::per_unit::facts::BodyFacts;
pub use crate::per_unit::own::OwnFeed;
pub use crate::per_unit::units::{Bodies, BodyId, Entry, Form, Made, Opened, Sent};
pub use osis_blob::{DialHint, Unit, UnitName, Wrap};
pub use crate::keys::lost::Loss as Lost;
pub use crate::actors::KeySide;
pub use peers::{By, Roles, StampKey, role_in};

use crate::Engine;
use crate::error::Result;
use osis_base::memo::Memo;
pub use osis_commit::RecordId;
use osis_base::{ActorId, BlobId, CommitId, KeyId, Tid, Time};
use osis_crypto::Secret32;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

crate::engine::declare::derived! {
/// What sync asks most.
pub(crate) struct Memos {
    /// `Engine::dial_peers` per unit.
    dial_peers: Memo<Unit, Arc<Vec<DialHint>>> = "sync: dial peers",
    /// `Engine::refresh_dial`'s owed entry: asked at every input's end.
    dial_owed: Memo<(), crate::sync::dial::DialOwed> = "sync: dial owed",
    /// `Engine::common` per pair of actors.
    common: Memo<(ActorId, ActorId), Arc<(Roles, Roles)>> = "sync: common",
}
}

/// How a node holds a unit (spec/sync-set.md §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Holding {
    /// As a reader of its thing: opened and judged.
    Read,
    /// In a blind store.
    Kept,
    /// An actor's key unit.
    Open,
    /// Its thing wanted, its grants not held (spec/sync-opens.md §4 Wanted): for its role entries alone. Never in
    /// the engine's sync set: sync holds one while a peer names it.
    Wanted,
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
    /// Whether the commit is a memory commit, as its header says: known while it waits, and once
    /// it is held here no more.
    pub memory: bool,
    /// The parts it opened (or sealed) of the commit.
    pub parts: PartSet,
    /// The sections it holds that this node did not open, or opened but could not check a part
    /// of against the header (its thing's record not held): by their bytes alone.
    pub sealed: SealedSet,
    /// The key each part in a section it did not open is under.
    pub shut: BTreeMap<usize, KeyId>,
    /// A per-unit copy (spec/sync-judgement.md §1).
    pub copy: bool,
    /// Its prefix expiry: when each delta it holds ends.
    pub ends: Option<Time>,
    /// Its deltas are `purge.0` parts alone (`Form::Header`).
    pub request: bool,
    /// Opened short of a check: a section is in `sealed` for want of a record, or the header's
    /// lists did not resolve (no section opened, its prefix unchecked). The blob opens again once
    /// its commit stops pending (`waits::redeliver`).
    pub unchecked: bool,
    /// Its prefix salt and the aspects its sections list, kept past its bytes: with the header,
    /// what makes its prefix again (`Engine::regenerate`) and what its sealed sections wait for.
    pub salt: [u8; 16],
    pub ais: PartSet,
    /// The things of the parts it opened (`parts`), from the header as opened: what its
    /// redelivery reads once the commit is neither held nor pending (`waits::redeliver`).
    pub things: BTreeSet<Tid>,
    /// The thing whose role commit it is of, if any.
    pub role: Option<Tid>,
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
}

impl BlobOf {
    /// The body it is of.
    pub(crate) fn body(&self) -> BodyId {
        // one entry per role commit, whatever it shows of it
        BodyId { commit: self.commit, ends: self.ends, header: (self.request || self.ais.is_empty()) && self.role.is_none() }
    }
    /// Of the kind `copy`: a header alone is of either.
    pub(crate) fn of_kind(&self, copy: bool) -> bool {
        self.copy == copy || self.ais.is_empty()
    }
}

/// A blob held, with an entry's wrap of it: what a fresh encryption copies sections from (`Engine::seal_body`).
#[derive(Clone, Debug)]
pub struct HeldBlob {
    pub unit: Unit,
    pub wrap: Wrap,
    pub bytes: Vec<u8>,
}

/// How a held blob of a commit loses to another of it (`Engine::blob_loses`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loss {
    /// A duplicate, or fewer sections this node did not open: it leaves the own log only.
    Spare,
    /// The other carries a part only a blob carries that it lacks: must-not-hold.
    Needed,
}

/// A held blob as a strip leaves it (`Engine::strip_of`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Strip {
    /// Its parts held here: each must be carried there by another blob of the commit.
    pub live: PartSet,
    /// Per part it strips as covered, the held valid snapshots reaching it: one of each must be shown there.
    pub covers: Vec<BTreeSet<BodyId>>,
    /// Deleted there no earlier than this wall ms.
    pub from: u64,
}

/// What forgetting and covers make of a held commit (`Engine::held_fate`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldFate {
    /// It may be forgotten once no entry of it is known (`Engine::forgettable`).
    pub forgettable: bool,
    /// Its held parts that drop as covered now.
    pub drops: Arc<Vec<(Tid, osis_base::Ak)>>,
}

impl Engine {
    /// Brings up to date the values kept per key that sync's effects read: only to keep work small, as each
    /// refreshes itself when read. The driver runs it once per settle round, before its modules' dues.
    pub fn follow(&mut self) -> Result<()> {
        crate::keys::read::Views::follow(&self.core.st);
        self.follow_units();
        self.follow_rows()?;
        self.follow_own()
    }

    /// Whether `who` may have at least `role` on `t` on some side (spec/sync-store.md §3 Readings).
    pub fn may_have(&self, t: &Tid, who: &osis_base::ActorId, role: osis_base::Role) -> bool {
        self.judged(|st| st.roles_may(t).get(who) >= Some(&role))
    }

    /// A cursor over the commits held from now on (`memo::Feed`; a start lists `commit_ids`).
    pub fn commit_feed(&self) -> osis_base::memo::Feed<CommitId> {
        self.core.ix.commits.feed()
    }

    /// A cursor over the grants a write of which comes or goes as one that could have applied from now on.
    pub fn could_feed(&self) -> osis_base::memo::Feed<crate::apply::Lack> {
        self.core.perm.could_feed()
    }

    /// A cursor over the commits this node stops holding from now on (`memo::Removals`):
    /// forgotten whole, or unindexed to be held again.
    pub fn unheld_feed(&self) -> osis_base::memo::Removals<CommitId> {
        self.core.ix.commits.removals()
    }

    /// A cursor over the commits this node stops pending from now on (`memo::Removals`): its
    /// pending copy forgotten, or held.
    pub fn unpending_feed(&self) -> osis_base::memo::Removals<CommitId> {
        self.core.ix.pending.removals()
    }

    /// A cursor over the blobs this node comes to open or seal from now on (`blob_commit` names
    /// their commit; `memo::Feed`, a blob noted again included).
    pub fn blob_feed(&self) -> osis_base::memo::Feed<BlobId> {
        self.core.ix.blob_parts.feed()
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
        self.core.ix.freed.freed().keys().copied().collect()
    }

    /// A cursor over the freed links judged from now on (`memo::Feed`).
    pub fn freed_feed(&self) -> osis_base::memo::Feed<(BlobId, Tid)> {
        self.core.ix.freed.freed().feed()
    }

    /// Freed link `b` of thing `t`, while judged freed and in the set (stamped): its link's salt
    /// is the piece salt `t` gives it. None where bytes of `b` held here (come since it was judged
    /// without them) do not bear that salt: no piece of `t`, nothing is dropped or deleted
    /// through it (spec/sync-compaction.md §1 Freed links).
    // Invariant: nothing goes through a freed link of t but a blob bearing t's piece salt. Its
    // writer fixes a blob's salt under the dedup secret of the thing it framed it for, and the
    // blob ID covers it: a writer of t1 linking t2's blob cannot make it bear t1's.
    pub fn freed_link(&mut self, b: &BlobId, t: &Tid) -> Result<Option<Arc<crate::retention::freed::Freed>>> {
        let Some(f) = self.core.ix.freed.freed().get(&(*b, *t)).cloned() else { return Ok(None) };
        let head = self.read(|tx| tx.blobs.read(b, 0, osis_blob::SALT_END))?;
        Ok(head.is_none_or(|h| osis_blob::prefix_salt(&h) == Some(f.link.salt)).then_some(f))
    }

    /// The thing holding this node's settings (spec/sync-set.md §1): its node root's `settings^.0`, while it writes
    /// that.
    pub fn settings_thing(&mut self) -> Result<Option<Tid>> {
        let Some(t) = self.settings_named()? else { return Ok(None) };
        Ok(self.judged(|st| st.node_role(&t)).filter(|r| *r >= osis_base::Role::Write).map(|_| t))
    }

    /// The thing its node root's `settings^.0` names, whatever this node holds of it.
    pub fn settings_named(&mut self) -> Result<Option<Tid>> {
        let n = self.core.root();
        Ok(self.get_typed(&n, &osis_schema::core_types::SETTINGS)?.map(|w| w.0))
    }

    /// This node's caps: its entry in the `caps^.0` of the thing holding its settings.
    pub fn caps(&mut self) -> Result<Arc<Caps>> {
        use osis_schema::core_types as ct;
        let Some(s) = self.settings_thing()? else { return Ok(Arc::default()) };
        let me = osis_schema::Codec::to_value(&osis_base::Weak(self.core.root()));
        let c = match self.get_at(&s, &ct::CAPS.name(), &[osis_crdt::PathSeg::Key(me)])? {
            Some(v) => <ct::Caps as osis_schema::Codec>::from_value(&v).unwrap_or_default(),
            None => ct::Caps::default(),
        };
        Ok(Arc::new(Caps { policy: c.policy, things: c.things.into_iter().map(|(t, x)| (t.0, ThingCaps { entries: x.entries, bytes: x.bytes })).collect() }))
    }

    /// Whether blob `b` carries a record kept only for its entry here (`Loose`).
    pub fn carries_loose(&self, b: &BlobId) -> bool {
        self.core.st.loose.carries(b)
    }

    /// Whether something here awaits a record this one is loose for.
    pub fn record_awaited(&self, r: &RecordId) -> bool {
        !self.core.st.has_record(r) && self.core.st.loose.get(r).is_some_and(|x| crate::apply::awaits_record(&self.core.st, x))
    }

    /// Whether this node publishes a `dial.0` entry (a reader can pull from it,
    /// spec/sync-judgement.md §4 Own store; `publish_dial`: its node root's list keeps it).
    pub fn publishes_dial(&mut self) -> Result<bool> {
        let n = self.core.root();
        Ok(self.get_typed(&n, &osis_schema::core_types::DIAL)?.is_some_and(|d| !d.is_empty()))
    }

    /// The nodes this node may dial for S (spec/sync-opens.md §1 Whom to dial), each by the
    /// name and address it is known by here: of S read, those the `dial.0` of S's thing gives (the driver never dials its
    /// own key). A memo per unit; for dialing only, never proof.
    pub fn dial_peers(&mut self, s: &Unit) -> Result<Arc<Vec<DialHint>>> {
        osis_base::memo::Memo::get_in(self, |e| &e.core.facade.dial_peers, s, |e| e.dial_peers_now(s))
    }

    /// Whether the entries of held commit `c` are role entries (spec/sync-store.md §2 Wraps): a role
    /// commit's. Open to every node holding the thing's units, one
    /// keeping it in a blind store included.
    pub fn role_commit(&self, c: &CommitId) -> bool {
        self.core.ix.commits.get(c).is_some_and(|m| m.view.kind.is_role())
    }

    /// Held commit `c`'s `ts` (spec/crdt.md §2.2): a node's own commits in the order it made them,
    /// the order sync logs what it logs together (spec/sync-judgement.md §4 Own store).
    pub fn commit_ts(&mut self, c: &CommitId) -> Option<osis_base::Ts> {
        self.header(c).map(|h| h.ts)
    }

    /// The commit a held blob opened or was sealed as (`blob_parts`' row).
    pub fn blob_commit(&mut self, b: &BlobId) -> Option<CommitId> {
        self.core.ix.blob_parts.get(b).map(|x| x.commit)
    }

    /// Who made held commit `c`: its author, then, as far as this node reads, who wrote it behind that one, one step in at a time
    /// (spec/actors.md §6). A step whose signature does not verify ends it.
    pub fn made_by(&self, c: &CommitId) -> Vec<ActorId> {
        self.judged(|st| {
            let mut out: Vec<ActorId> = st.ix.commits.get(c).map(|m| m.view.author).into_iter().collect();
            let mut at = st.ix.inner_authors.get(c);
            while let Some(m) = at.filter(|m| m.actor != ActorId::NONE) {
                out.push(m.actor);
                at = m.inner.as_deref();
            }
            out
        })
    }

    /// Whether this node made held commit `c`, whoever it is by.
    pub fn made_here(&self, c: &CommitId) -> bool {
        self.judged(|st| st.ix.commits.get(c).is_some_and(|m| m.made_here()))
    }

    /// Whether thing `t` was made here: a held commit that made it is this node's own. Such a
    /// node has no first sync of `t`'s unit to wait for (spec/sync-streams.md §5).
    pub fn minted_here(&self, t: &Tid) -> bool {
        self.core.carrying_record(t).any(|(c, _)| self.core.ix.commits.get(&c).is_some_and(|x| x.origin == crate::events::Origin::Local))
    }

    /// Whether commit `c` is held here (applied or judged).
    pub fn holds_commit(&self, c: &CommitId) -> bool {
        self.core.ix.commits.contains_key(c)
    }

    /// Whether commit `c`, or parts of it, pend here (spec/commits.md §4: kept only while
    /// something carries it, `apply::carriers` forgets it once nothing does).
    pub fn pends(&self, c: &CommitId) -> bool {
        self.core.ix.pending.contains_key(c)
    }

    /// Whether commit `c` pends whole here, not parked: its entries are unjudged
    /// (spec/sync-judgement.md §1 Unjudged blobs).
    pub fn pends_unjudged(&mut self, c: &CommitId) -> bool {
        !self.core.ix.commits.contains_key(c) && self.core.ix.pending.get(c).is_some_and(|r| !matches!(r, crate::apply::Reason::Parked))
    }

    /// Whether every pass in flight as commit `c` came to pend has ended (spec/history.md §12
    /// Judged at the end of the pass): its unjudged entries leave once it has, still pending
    /// (spec/sync-judgement.md §1 Unjudged blobs). A stamped read of the passes in flight.
    pub fn pend_passes_ended(&self, c: &CommitId) -> bool {
        crate::apply::carriers::pend_over(&self.core, c)
    }

    /// The blobs of commit `c` opened or sealed here.
    pub fn commit_blobs(&mut self, c: &CommitId) -> Result<Arc<Vec<BlobId>>> {
        Ok(Arc::new(self.core.ix.blob_parts.by().get(c).into_iter().flatten().copied().collect()))
    }

    /// Begins a complete pass: the next pass place, one count with the role commits' arrivals
    /// from elsewhere, so a pass begun at place `p` counts for a want at `since` only when
    /// `p > since`.
    pub fn begin_pass(&mut self) -> u64 {
        self.begin_pass_now()
    }

    /// The pass place now: a pass begun after this call begins above it.
    pub fn pass_place(&self) -> u64 {
        self.core.place
    }

    /// A complete pass of `s` begun at place `began` (`begin_pass`) ended (spec/sync-status.md
    /// §1): kept durably, the last per unit; the re-seal and history-add trigger (`upkeep`)
    /// and history completeness read it.
    pub fn note_complete_pass(&mut self, s: &Unit, began: u64) -> Result<()> {
        self.note_complete_pass_now(s, began)
    }

    /// When the writer's time next leaves the interval of a value a follower settled
    /// (`memo::Clock::next_wake`): the driver folds it into the node's wake.
    pub fn clock_next(&mut self) -> Option<Time> {
        self.core.time.next_wake().map(Time)
    }

    /// Whether the memo clock reached `t`: a value judged by it holds on that side of `t`, and a
    /// follower's wakes the driver when `t` passes (`clock_next`).
    pub fn reached(&self, t: Time) -> bool {
        self.core.time.reached(t.0)
    }

    /// A step of the driver's begins at `now` (`memo::Clock::set`; `Engine::step_to_now`).
    pub fn set_now(&mut self, now: Time) {
        self.core.time.set(now.0);
        self.core.mono = self.mono();
    }
}
