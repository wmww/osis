//! The engine: one node's local state over its `Store` (notes/architecture.md §2: the node
//! talks to `Store` only). Synchronous, no I/O of its own, time from a `Clock`, randomness
//! injected. Every mutating call runs in one store transaction; engine events are sent after
//! it is durable. A failed transaction puts back the in-memory indexes (`maps`)
//! and evicts the states it wrote.

pub(crate) mod acting;
pub(crate) mod blobs;
pub(crate) mod clock;
pub(crate) mod commits;
pub use commits::{AspectView, Commits, Meta, View};
pub(crate) mod decoded;
pub(crate) mod edits;
mod faults;
pub(crate) mod filing;
pub(crate) mod declare;
pub(crate) mod checks;
pub(crate) mod held;
pub mod listing;
pub mod facts;
pub(crate) mod index;
pub(crate) mod judge;
pub(crate) mod maps;
pub(crate) mod own;
mod notify;
mod part;
pub use part::{DropFor, Dropped, Hold, Missing, Owned};
mod run;
pub(crate) use run::sound;
use osis_base::memo;
pub(crate) mod pages;
pub(crate) mod large;
pub(crate) mod read;
pub(crate) mod reads;
pub mod refs;
pub mod rec;
pub mod records;
pub(crate) mod roles;
pub(crate) mod stamped;
pub(crate) mod state;
pub(crate) mod tables;
pub(crate) mod tree_refs;
pub(crate) mod view;
mod tx;
mod testing;
#[cfg(debug_assertions)]
mod explain;
pub(crate) mod work;
pub mod write;

#[doc(hidden)]
pub use faults::Steps;
#[doc(hidden)]
pub use testing::{CommitDigest, IndexDigest, IndexField, Package};
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use explain::Row;
pub use large::Trees;
pub use write::Mutation;
pub use tx::Tx;
pub use stamped::State;
pub(crate) use tx::{ask, clear_table, scan_local_pages, scan_table};

use crate::apply::Reason;
use crate::error::{Error, Result};
use crate::events::{Events, Fires};
use crate::identity::Identity;
use facts::Facts;
use osis_commit::{CommitBlob, Header};
use osis_base::{ActorId, Ak, BlobId, Clock, CommitId, Tid, Ts, Time};
use osis_crdt::{Dot, Fragment, SourceKind};
use osis_crypto::{CryptoRng, SeededRng};
use maps::{Indexed, JMap, JNested, JSet, JSetMap, Sole};
pub use held::Point;
use osis_store::{Shred, Store};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

/// Answers of `Engine::memo`, kept per engine: one memo shared by several engines (a harness's,
/// over its nodes) never gives one engine's answer for another's, whose own stamps may stand.
pub struct Kept<K, V>(memo::Memo<(u64, K), V>);

impl<K: std::hash::Hash + Eq + Clone, V: Clone + PartialEq + std::fmt::Debug> Kept<K, V> {
    pub fn new(name: &'static str) -> Self {
        Kept(memo::Memo::new(name))
    }
}

/// A copy keeps the answers inside a world copy, as `Memo` does.
impl<K: std::hash::Hash + Eq + Clone, V: Clone> Clone for Kept<K, V> {
    fn clone(&self) -> Self {
        Kept(self.0.clone())
    }
}

/// `Engine::instance`: one sequence for the process.
static INSTANCES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The header whose canonical bytes are `bytes`, if they hash to `id` and decode.
pub(crate) fn decode_stored_header(id: &CommitId, bytes: &[u8]) -> Option<Header> {
    if osis_base::hash::hash(bytes) != id.0 {
        return None;
    }
    Header::decode_stored(bytes).ok()
}

/// What `apply::run_batched` does on one aspect at its end.
#[derive(Default, Clone, PartialEq)]
pub(crate) struct Batched {
    /// Whether it is rebuilt, and whether that was asked in the memory class.
    pub rebuild: bool,
    pub memory: bool,
    /// Writes of forgotten commits to take off the gone list, after the rebuild if any
    /// (`apply::unindex_commit`): until then it strips their values.
    pub unlist: Vec<Owned>,
}

declare::indexes! {
/// `Core`'s indexes (`maps`): persistent, so a mark is a clone.
#[doc(hidden)]
pub struct Indexes {
    /// Perm inputs: applied role commits, `created.0` records.
    pub held: held::Held = apart,
    pub commits: Commits = apart,
    pub actors: Facts<crate::actors::Records>,
    pub successions: Facts<crate::actors::Successions>,
    pub tolds: Facts<crate::actors::Tolds>,
    /// Held commits with a part not held (`Hold::Missing`), per aspect.
    pub missing: Sole<filing::Filing, JSetMap<(Tid, Ak), CommitId>> => Sole::over(JSetMap::by_run(|k| thing_run(&k.0))),
    /// The commits of `missing`: the asks table's subjects.
    pub lacking: Sole<filing::Filing, JSet<CommitId>>,
    /// The held commits that purge or release (`View::purges`): the grades table's subjects.
    pub requests: Sole<filing::Filing, JSet<CommitId>>,
    /// Held commits per aspect their header lists: (`ts`, commit), whatever the part's validity
    /// and whether its body is held. Invariant: it finds
    /// commits, never decides anything alone, since any author's header can list any aspect.
    /// What a thing has reads the state (`Tx::state`); what a commit counts for (a field's retention) reads its parts valid here
    /// (`Meta::valid_at`), body held or not.
    pub by_aspect: Sole<filing::Filing, JSetMap<(Tid, Ak), (Ts, CommitId)>> => Sole::over(JSetMap::by_run(|k| thing_run(&k.0))),
    /// The same per thing: (`ts`, commit), one of each commit that lists an aspect of it.
    pub by_thing: Sole<filing::Filing, JSetMap<Tid, (Ts, CommitId)>>,
    /// Of `by_aspect`, the commits whose part there is purged on replace, or, held snapshots,
    /// carry writes so (derived, as `Core::put_meta` and `Indexes::snapshots` keep it).
    pub on_replace: Sole<filing::Filing, JSetMap<(Tid, Ak), (Ts, CommitId)>>,
    /// `by_aspect`'s keys, aspect first: the things holding a commit on each aspect, read per
    /// aspect (the link-seed things).
    pub aspect_things: Sole<filing::Filing, JSetMap<Ak, Tid>>,
    /// The places listing walks on a durable signal: every fire but the honored versions, valid
    /// or not (`edits`, persisted).
    pub originals: Sole<edits::Folding, JSetMap<(Tid, Ak), (Ts, CommitId)>>,
    /// A durable signal's valid parts claiming `replaces`, per (thing, aspect, named commit, author):
    /// (`ts`, version). Forged claims are keyed under another author and are never read (`edits`).
    pub versions: Sole<edits::Folding, JSetMap<(Tid, Ak, CommitId, ActorId), (Ts, CommitId)>>,
    /// Snapshots held per aspect, with their frontiers and `Absorbed`: the bodies
    /// carrying a write besides its own (spec/history.md §5).
    pub snapshots: Sole<filing::Filing, JNested<(Tid, Ak), (Ts, CommitId), HeldSnapshot>> = apart,
    /// Per coverer, the commits with a dropped part naming it (`Dropped::covered_by`;
    /// derived, as `Core::put_meta` keeps it): what a coverer forgotten hands its own covers
    /// down to (`apply::unindex_commit`).
    pub covered_under: Sole<filing::Filing, JSetMap<CommitId, CommitId>>,
    /// Per forgotten coverer a held part still names, the covers its parts dropped under
    /// (`retention::handed`): the chain of covers runs past it.
    pub handed: Facts<crate::retention::handed::Hands>,
    /// Per aspect the newest `ts` of a valid delta purged on replace whose commit was forgotten here
    /// (`apply::unindex_commit`): an undo may have replaced it (`undo::history_tells`).
    pub forgotten: Facts<crate::apply::unindex::Forgotten>,
    /// Per aspect, the commits forgotten here whose writes a held snapshot of it still carries,
    /// each with its stamp and purge facts from its header (`retention::names`): what a purge names it by and judges it by.
    pub forgotten_names: Facts<crate::retention::names::Names>,
    /// Where a later memory part finds what it supersedes.
    pub supersedable: crate::retention::memory::Supersedable = apart,
    /// Node- and session-form ranges per (tid, ak, own source): (lo, commit) -> hi. Keyed by
    /// commit too: equivocating commits of one range are all held (spec/commits.md §4).
    pub ranges: Sole<filing::Filing, JNested<(Tid, Ak, osis_crdt::Source), (u64, CommitId), u64>>,
    /// Written only through `apply::waits::set_pending`, with `pend_found`.
    pub pending: Sole<crate::apply::waits::Pending, JMap<CommitId, Reason>> = apart,
    /// Per pending commit, when it came to pend (`retention::needed::Since`): the passes in
    /// flight then, whose end ends its unjudged entries' wait (`Engine::pend_passes_ended`).
    /// Memory only: an open's examinations set it again, under the open's standing pass.
    pub pend_since: Sole<crate::apply::waits::Pending, JMap<CommitId, crate::retention::needed::Since>> = session,
    /// The blob waits (`apply::walks`): each waiting slot's walk, kept while it lacks a blob and
    /// its commit keeps it (the keeps table). Memory only: an open's examinations walk again.
    pub walks: Sole<crate::apply::walks::Walking, JMap<(CommitId, crate::apply::walks::Slot), crate::apply::walks::Walk>> = apart,
    /// The blobs `walks` lack, each with the slots lacking it: the walk table's subjects.
    pub lacked: Sole<crate::apply::walks::Walking, JSetMap<BlobId, (CommitId, crate::apply::walks::Slot)>> = apart,
    /// Memory commits admitted, their value trees walked at the next round (`walks::trees_of`).
    pub walk_trees: Sole<crate::apply::walks::Walking, JSet<CommitId>> = apart,
    /// What each pending commit's last examination found (`apply::pend::found`): the act of the
    /// pend table runs where its verdict differs. Derived from `pending`, never persisted.
    pub pend_found: Sole<crate::apply::pend::Finding, JMap<CommitId, Arc<crate::apply::pend::Found>>> = apart,
    /// What the drop tables judge.
    pub drops: crate::retention::drops::Subjects,
    /// The listing bounds told.
    pub listing_told: listing::Told,
    /// The pending commits by what their found verdicts await (`apply::pend::Await`).
    pub awaits: Sole<crate::apply::pend::Finding, JSetMap<crate::apply::pend::Await, CommitId>> = apart,
    /// Pending commits per thing they need held (`retention::needed`): its author, as a held commit's, and the thing whose record
    /// or chain it awaits (`apply::pend::Found::needs`).
    pub pend_by: Sole<crate::apply::pend::Finding, JSetMap<osis_commit::RecordId, CommitId>> = apart,
    /// The pending commits by each thing they write on (`pend::Found::on`).
    pub pend_on: Sole<crate::apply::pend::Finding, JSetMap<Tid, CommitId>> = apart,
    pub void: Facts<filing::Void>,
    /// The links dropped bodies freed.
    pub freed: crate::retention::freed::FreedLinks,
    /// What waits on a pass's end.
    pub needed: crate::retention::needed::Waits,
    /// The commit, parts and unopened sections each opened or sealed blob holds (`per_unit::bodies`).
    pub blob_parts: Facts<crate::per_unit::bodies::BlobRows>,
    /// Ground marks per aspect and per thing (`per_unit::ground`, spec/sync-judgement.md §5): counts
    /// of events, not derived from the commits held, so no rebuild compares them.
    pub aspect_marks: Facts<crate::per_unit::ground::AspectMarks>,
    pub thing_marks: Facts<crate::per_unit::ground::ThingMarks>,
    /// Self-revokes waiting to be held elsewhere (`waits::held`).
    pub held_wait: Facts<crate::waits::held::Waiting>,
    /// Per pending commit, its carriers (`apply::carriers`, rows `pc/`): an event, not derived
    /// from the commits held, so no rebuild compares it.
    pub carriers: Facts<crate::apply::carriers::Carriers>,
    /// The key each held content part came under.
    pub opened_under: Facts<crate::per_unit::opened::OpenedUnder>,
    pub record_blobs: Facts<crate::per_unit::units::RecordBlobs>,
    /// Per unit, the place (`Core::place`) the last complete pass sync noted of it began at
    /// (`waits::held`): an event, not derived from the commits held, so no rebuild compares it.
    pub passes: Facts<crate::waits::held::Passes>,
    /// Per thing, the place (`Core::place`) the newest role commit on it (`roles.0`, `secrets.0`,
    /// `keys.0`) applied from elsewhere arrived at (`waits::held`): an event, as `passes`.
    pub role_arrivals: Facts<crate::waits::held::Arrivals>,
    /// Per target and actor of a link that is to be ended, the place it was first judged so at.
    pub end_from: Facts<crate::waits::held::EndFrom>,
    /// Per held commit with a missing part, its ask (`waits::missing`): an event, as `passes`.
    pub asks: Facts<crate::waits::missing::Asks>,
    /// Per commit owed redelivery, what it was owed for when last named (`waits::redeliver`):
    /// memory only, an open names every owed commit again.
    pub redeliver_found: Sole<crate::waits::redeliver::Naming, JMap<CommitId, Arc<crate::waits::redeliver::Owed>>> = session,
    /// Deltas whose value-carrying writes are gone (expired, purged).
    pub gone: crate::retention::gone::Gone,
    /// What each held role commit says of keys in the clear (`keys`).
    pub said: Facts<crate::keys::Said>,
    /// What this node found of it, opening it (`keys`).
    pub found: Facts<crate::keys::Founds> = apart,
    /// The secrets this node opened, by thing and key (`keys`).
    pub opened: Facts<crate::keys::Opened> = apart,
    /// What held commits hide of things' actors, opened; the seeds that gave; who made each (`keys::seeds`).
    pub hidden: Facts<crate::keys::seeds::Hidden> = apart,
    pub held_seeds: Facts<crate::keys::seeds::HeldSeeds> = apart,
    pub inner_authors: Facts<crate::keys::seeds::InnerAuthors> = apart,
    /// By author, the held commits that say who made them and are not among `inner_authors`.
    pub unmade: Sole<filing::Filing, JSetMap<ActorId, CommitId>> = apart,
    /// Things whose destruction was acted on (`State::destroyed`, `retention::destroy::settle`), until it
    /// falls or the thing is released.
    pub destroyed: Facts<crate::retention::destroy::Destroyed>,
    /// Per value aspect whose bodies leave history in order (`retention::leaving`): each held
    /// valid part replaced there, by (replaced-at, commit), in history or not.
    pub leaving: Facts<crate::retention::leaving::Leaving>,
    /// Per aspect whose bodies leave history in order, the last place out of history (its
    /// cursor, moved by `retention::leaving`'s verdict).
    pub leave_from: Facts<crate::retention::leaving::LeaveFrom>,
    /// What each held `retention^.0` delta of a thing reading as a setting says, in key order,
    /// valid or not (spec/history.md §3 The setting; `validity::setting_now` reads the current one).
    pub retention: Sole<crate::apply::validity::Setting, JNested<Tid, Point, Arc<osis_schema::core_types::RetentionSetting>>>,
    /// Retained copies, each by the actors it hangs on (`keys::lost`).
    pub kept: Facts<crate::keys::lost::Retained>,
    /// What each held body counted in the reference index holds (`refs::bodies`).
    pub ref_bodies: Facts<refs::bodies::Bodies>,
    /// The aspects waiting for a snapshot this node may not write yet.
    pub cover_waiting: crate::retention::replace::Waiting,
    /// Aspects this node owes a re-snapshot, with the bodies it must cover (`retention::resnapshots`): the re-snapshot table's subjects.
    pub resnapshots_owed: Facts<crate::retention::resnapshots::Resnapshots>,
    /// The node closure (`closure`): derived, built again by an open.
    pub closure: crate::closure::Closure = apart,
}
}

/// The steps run inside a transaction, each applied fully or not at all (`Tx::step`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    /// One pending commit examined and applied again (`Engine::settle_outside`).
    Commit,
    /// One part judged alone (`apply::examine`).
    Part,
    /// What one succession tells, opened (`keys::seeds::open_told_of`).
    Told,
    /// One write owed of a thing's keys (`keys::act::finish`).
    Keys,
    /// The vouches owed on one thing written (`flows::vouches::write_owed`).
    Vouches,
    /// One purge-on-replace cover written (`retention::replace`).
    Cover,
    /// One owed re-snapshot written (`retention::resnapshots`).
    Resnapshot,
    /// The drop table's acts, together or one subject alone (`retention::drops::act_steps`).
    Drop,
}

/// A point `Core::rollback_to` goes back to: what a rollback restores, as it was (clones:
/// persistent, `maps`).
pub(crate) struct CoreMark {
    ix: Indexes,
    perm: held::PermMark,
    trusted: crate::sides::Kept,
    events: (usize, usize),
    pub(crate) work: work::Work,
    /// `store_rows`: a row written alone (a commit record, a leftover) changes no index.
    records: u64,
}

/// A snapshot part's frontiers and `Absorbed` (commit, author).
pub(crate) type Gives = (osis_crdt::Frontiers, Vec<(CommitId, ActorId)>, osis_crdt::Facts);

/// A held snapshot of an aspect: `ts`, ID, frontiers, `Absorbed` (commit, author),
/// the bounds of what its held part carries (`retention::snapshot::Carried`), and the commits it
/// carries whose writes are purged on replace, as its `Facts` state.
pub(crate) type HeldSnapshot = (Ts, CommitId, osis_crdt::Frontiers, Vec<(CommitId, ActorId)>, crate::retention::snapshot::Carried, BTreeSet<(Ts, osis_crdt::Source)>);

/// A decoded commit record: its head (received, origin, dropped parts) and blob.
pub(crate) type CommitRecord = (index::RecordHead, CommitBlob);

/// About the bytes of decoded states kept from one transaction to the next (`Core::trim_states`), counted as they are in
/// memory (a set of numbers takes about 20 times what its rows do) when read and written, as weighing a state at each write
/// would cost the whole of it. Performance switch: at 0 each transaction reads
/// its states from the store; at infinity every state touched since the open stays in memory.
const STATES_MAX: usize = 16 << 20;

/// In-memory state over the store: caches and indexes, rebuilt by `load`. The indexes are
/// persistent (`maps`): a failed transaction puts them back. Cloned only by
/// `test_copy`.
#[doc(hidden)]
#[derive(Clone)]
pub struct Core {
    /// The stamped state verdicts read (`State`): every field below is the writer's alone.
    pub st: State,
    pub(crate) latest: clock::Latest,
    /// The monotonic clock as the step began (`Engine::step_to_now`): what the step's
    /// notifications are noted at (`Events::notify`).
    pub(crate) mono: osis_base::Mono,
    /// The states read and written, decoded (`Tx::load_lazy`), a paged one as far as it was loaded.
    pub states: HashMap<(Tid, Ak), Option<Fragment>>,
    /// About the bytes put in `states` since it was last emptied (`trim_states`).
    pub(crate) states_moved: usize,
    /// The tables a transaction's end acts on (`tables`).
    pub(crate) tables: tables::Tables,
    /// The store's row change count (`Store::row_changes`): what `rollback_to` drops the caches
    /// over the store for.
    pub(crate) store_rows: memo::Changes,
    /// The pass place (`waits::held`): one strictly increasing count that both stamps a role
    /// commit's arrival from elsewhere and begins a complete pass, so the two never tie. Never
    /// rolled back; an open takes the highest place stored.
    pub place: u64,
    /// Counts the erasures (`Engine::erased`).
    pub erased: u64,
    /// Page indexes of the cached states kept paged in the store.
    pub pages: HashMap<(Tid, Ak), pages::StatePages>,
    /// What is kept of the trust set, and the forks told of.
    pub(crate) trusted: crate::sides::Kept,
    /// What the running transaction has yet to settle.
    pub(crate) work: work::Work,
    /// What the keys owed are judged by.
    pub(crate) duties: crate::keys::act::Duties,
    /// What the role flows keep: secrets and seals read, link keys.
    pub(crate) flows: crate::flows::Kept,
    /// What each unit carries, as derived.
    pub(crate) units: crate::per_unit::Carried,
    /// What follows the node closure: the sync set and its rows.
    pub(crate) closure: crate::closure::Kept,
    /// What sync asks most.
    pub(crate) facade: crate::sync::Memos,
    /// What sync is asked for.
    pub(crate) asked: crate::waits::Kept,
    /// The tables that take waiting copies in.
    pub(crate) applying: crate::apply::Kept,
    /// What this node may owe a vouch for on each thing (`flows::vouches::Owed`), followed: settled at each transaction's end
    /// that moved what it read.
    pub(crate) vouches: crate::flows::vouches::Owed,
    /// What tests planted.
    #[doc(hidden)]
    pub faults: faults::Faults,
    /// What the end checks have yet to read.
    #[cfg(debug_assertions)]
    pub(crate) unchecked: checks::Unchecked,
    pub events: Events,
    /// Somebody hears fires (`Engine::hear_fires`).
    pub(crate) fires_heard: bool,
    /// A delivery's batch (spec/validity.md §5.1) runs (`Engine::begin_batch`): its writer steps end no batch. Outside
    /// one each writer step is a batch.
    pub(crate) batch: bool,
    /// What the node owes of its own, left for its input's end (`own::Owed`).
    pub(crate) own_owed: own::Owed,
    /// Own commits made partway through an input, ever (`Engine::own_written_partway`): none,
    /// unless a write goes around `own`.
    pub(crate) own_partway: u64,
    /// This open's session (spec/crdt.md §2.1): the own source of its content commits, durable
    /// and memory; its counters live in the store's memory overlay.
    pub session: osis_crdt::Session,
    /// This open's second session: the own source of its expiring memory commits (spec/crdt.md
    /// §2.1), so an expired commit, forgotten with its counters, leaves no gap in `session`'s
    /// ranges that a snapshot frontier could not pass.
    pub expiring: osis_crdt::Session,
    /// Sessions this open began after its first (`fresh_session`).
    pub later_sessions: u64,
    /// The compaction trigger's state (spec/sync-compaction.md §1 trigger), in memory.
    pub compaction: crate::retention::compact::Trigger,
    /// Things a held memory part fell on (turned invalid or purged, `retention::memory::fell`):
    /// node-sync asks its peers for their live ephemeral entries of the units holding them again
    /// (`Engine::fell_feed`, spec/sync-compaction.md §1 A snapshot turning invalid). Each is told
    /// to the feed and goes once its transaction committed (`Work::fell`): the set holds none.
    pub fell: memo::StampedSet<Tid>,
    /// Drop table subjects whose act faulted alone (`retention::drops::act_steps`): taken as
    /// agreeing with their verdict until the next open, which starts it empty.
    pub(crate) drops_aside: BTreeSet<(CommitId, usize)>,
    /// The aspects whose cover would cover nothing, each with what it was judged on (`retention::replace`): none is
    /// written again until that moves.
    pub(crate) covers_aside: BTreeMap<(Tid, Ak), [u8; 32]>,
    /// The running transaction takes one unit alone (`Engine::split_units`; an arrival tried
    /// again after a fault): the commits a thing entering the node closure wakes are left to
    /// the next transaction (`apply::take_due`), so a fault of theirs is theirs alone.
    pub(crate) alone: bool,
    /// Per aspect undo has checked, which held parts write each position (`undo::touch`).
    pub(crate) touches: crate::undo::touch::Touches,
    /// What retention keeps of a body's bounds.
    pub(crate) bounds: crate::retention::bounds::Memos,
    /// The roots each source of a thing links (`engine/tree_refs.rs`).
    pub(crate) tree_roots: memo::Memo<(Tid, tree_refs::Source), Arc<Vec<osis_base::Link>>>,
    /// Commits' parts a read found a link of whose blob is not held (`Engine::missed_blob`): the next blob stored tells them
    /// to who hears them again (`Tx::store_blobs`). Bounded by the entries held. A link whose blob never comes stays noted
    /// while a hearer reads it again, so each blob stored costs a read of the entries holding one.
    pub missed: BTreeSet<(Tid, Ak, CommitId)>,
    /// Stored commit records and their parts, decoded once per write of the record
    /// (`decoded::DecodedCommits`).
    pub(crate) decoded: decoded::DecodedCommits,
}

impl Core {
    /// Tests only (`Engine::test_copy`): this state for a copy of the node, inside a
    /// world copy (`osis_base::copying`). Commit listeners are not copied (their owner listens
    /// again); event subscribers neither (`Events`).
    pub(crate) fn test_copy(&self) -> Core {
        let mut c = self.clone();
        c.fires_heard = false;
        c
    }
}

impl crate::engine::State {
    /// The held commits with a delta on `t`.
    pub fn on_thing(&self, t: &Tid) -> impl Iterator<Item = CommitId> + '_ {
        self.ix.by_thing.get(t).into_iter().flatten().map(|x| x.1)
    }

    /// Each part on `t` not held: its AK and commit (a range of `Indexes::missing`).
    pub(crate) fn missing_on(&self, t: &Tid) -> impl Iterator<Item = (&Ak, &CommitId)> {
        let t = *t;
        self.ix.missing.run(thing_run(&t), (t, Ak::MIN)..).take_while(move |((x, _), _)| *x == t).flat_map(|((_, ak), cs)| cs.iter().map(move |c| (ak, c)))
    }

    /// Whether `t` exists here: its record is held and it has not been destroyed. What may read a thing
    /// asks this; what judges commits on it asks `created`, a record being identity.
    pub fn exists(&self, t: &Tid) -> bool {
        self.created(t).is_some() && !self.destroyed(t)
    }

    /// Perm over the held set (`held::Perms`), the one way to read it. Every change of
    /// the held set is given to it before the change returns (`update_perm`; a batch
    /// operation gives its changes at its end and reads no walk before): no read sees it behind.
    pub fn perm(&self) -> &held::Perms {
        debug_assert!(!self.ix.held.is_touched(), "perm read behind the held set");
        &self.perm
    }

    /// The node root (spec/sync-set.md §1).
    pub(crate) fn root(&self) -> Tid {
        self.id.root()
    }

    /// The node's actor, which it writes as and holds roles as where it is no other.
    pub(crate) fn me(&self) -> ActorId {
        self.id.actor()
    }

    /// The snapshots held of aspect `k`, by (`ts`, ID) (`Indexes::snapshots`).
    pub fn held_snapshots<'a>(&'a self, k: &(Tid, Ak)) -> impl DoubleEndedIterator<Item = &'a HeldSnapshot> + use<'a> {
        self.ix.snapshots.get(k).into_iter().flat_map(|i| i.values())
    }

    /// The held commits carrying `t`'s record, those that made it, each with the index of its `created.0` part (its body held or not).
    pub(crate) fn carrying_record<'s>(&'s self, t: &Tid) -> impl Iterator<Item = (CommitId, usize)> + 's {
        let ak = Ak::new(osis_commit::retention::CREATED).ok();
        let held = ak.as_ref().and_then(|ak| self.ix.by_aspect.get(&(*t, ak.clone())));
        let t = *t;
        held.into_iter().flatten().filter_map(move |(_, c)| Some((*c, self.ix.commits.get(c)?.aspect(&t, ak.as_ref()?)?)))
    }

    /// Whether `t` is destroyed (spec/history.md §11): its record's `expires` has passed, or a destruction of it
    /// stands. A thing whose record is not held is unknown, not destroyed.
    /// Invariant: read off the record and the role commits alone, which come to whoever holds the thing, so a node
    /// that never held what was written on it judges as one that did.
    pub fn destroyed(&self, t: &Tid) -> bool {
        self.created(t).is_some_and(|r| r.expires.is_some_and(|x| self.time.reached(x)) || self.destroyers(t).next().is_some())
    }

    /// The held destructions of `t` that stand.
    pub(crate) fn destroyers(&self, t: &Tid) -> impl Iterator<Item = CommitId> + '_ {
        let ak = Ak::new(osis_commit::retention::PURGE).ok();
        let on = ak.and_then(|ak| self.ix.by_aspect.get(&(*t, ak)));
        on.into_iter().flatten().map(|x| x.1).filter(|c| {
            let destroys = |m: &Meta| m.header.destroys().is_some();
            self.ix.commits.get(c).is_some_and(|m| destroys(m) && self.perm().verdicts(c).request_roles(&osis_perm::WriteId(*c, crate::apply::validity::request_part(&m.header, 0))).is_some_and(|r| r.admin))
        })
    }

    /// The held aspects of `t` and their commits (a range of `by_aspect`).
    pub fn aspects_of<'a>(&'a self, t: &Tid) -> impl Iterator<Item = (&'a (Tid, Ak), Places<'a>)> + use<'a> {
        let t = *t;
        self.ix.by_aspect.run(thing_run(&t), (t, Ak::MIN)..).take_while(move |((x, _), _)| *x == t).inspect(|_| osis_base::costs::count("aspects of a thing walked", 1))
    }
}


impl Core {
    /// The held commits of either class with a delta on `k`.
    pub fn held_on<'a>(&'a self, k: &(Tid, Ak)) -> impl Iterator<Item = CommitId> + 'a {
        self.ix.by_aspect.get(k).into_iter().flatten().map(|x| x.1)
    }

    /// Notes what an update of perm changed (`osis_perm::Changed`): the commits whose verdicts may have moved
    /// (`held::Perms::verdicts`) are those of a grant write that is new or whose standing moved, with its commit's other parts (a
    /// may-grant grant's seals rest on how it applies, `validity::judged_by`), the deltas it reaches, and the role commits
    /// resting on a grant whose lowerings moved: what strikes one already fallen; and whatever the words for moved, held or not, though
    /// it stands as it did: whether one is owed goes by them (`held::Perms::words_for`).
    pub(crate) fn perm_changed(&mut self, c: &osis_perm::Changed) {
        let perm = self.perm.peek();
        let struck = c.cuts.keys().flat_map(|(a, t)| perm.acts_resting(a, t));
        let moved: BTreeSet<CommitId> = c.parts.iter().map(|w| w.0).chain(perm.reached(c).into_iter().map(|w| w.0)).chain(struck).chain(c.named.iter().copied()).chain(c.dates.iter().copied().map(CommitId::from)).collect();
        self.perm.verdicts_moved(moved.into_iter());
    }

    /// The first of `ids` perm reads behind the index (`held::Perms::behind`), uncounted.
    #[cfg(debug_assertions)]
    pub(crate) fn walk_behind<'a>(&self, ids: impl Iterator<Item = &'a CommitId>) -> Option<CommitId> {
        let read = |id: &CommitId| Some((crate::apply::validity::reading(self, id)?, self.carriers(id)));
        osis_base::costs::paused(|| osis_perm::uncounted(|| memo::unrecorded(|| self.perm.behind(ids.filter_map(read)))))
    }

    /// The held snapshots carrying held commit `id`.
    pub(crate) fn carriers(&self, id: &CommitId) -> Vec<osis_perm::WriteId> {
        let m = self.ix.commits.get(id).filter(|_| !self.ix.void.contains(id));
        m.map(|m| crate::retention::snapshot::carriers(self, id, &m.view)).unwrap_or_default()
    }

    /// Changes perm in place (`sides`), brought up to the held set first.
    pub(crate) fn change_perm(&mut self, f: impl FnOnce(&mut osis_perm::Perm) -> osis_perm::Changed) {
        self.update_perm();
        let c = self.st.perm.change(f);
        self.perm_changed(&c);
    }

    /// Gives perm the held set's changes since it last took them; what moved in it waits for `rejudge_all`.
    pub fn update_perm(&mut self) {
        if !self.ix.held.is_touched() {
            return;
        }
        let _s = osis_base::costs::span("perm");
        let held::Moved { records, commits: ids, actors, successions } = self.ix.held.take_moves();
        let st = &self.st;
        let records: Vec<_> = records.into_iter().map(|t| (t, st.mint_admin(&t))).collect();
        let actors: Vec<_> = actors.into_iter().map(|f| (f, st.actor(&f).map(|r| osis_perm::Keys::of(&r.keys)))).collect();
        let gone_successions: Vec<_> = successions.iter().copied().filter(|s| !st.ix.successions.contains_key(s)).collect();
        let successions: Vec<_> = successions.iter().filter_map(|s| st.succession(s)).collect();
        let mut gone = Vec::new();
        let (mut commits, mut carriers) = (Vec::new(), BTreeMap::new());
        for id in &ids {
            match crate::apply::validity::reading(st, id) {
                Some(c) => {
                    commits.push(c);
                    carriers.insert(*id, self.carriers(id));
                }
                None => {
                    gone.push(*id);
                    carriers.insert(*id, Vec::new());
                }
            }
        }
        // Invariant: a commit held already may be given again, as a part of it goes, and that is no making of it: its side was
        // chosen then, and its user may have chosen another since
        let new: BTreeSet<CommitId> = ids.iter().filter(|c| self.st.perm.peek().takings(c).is_empty()).copied().collect();
        let c = self.st.perm.update(&osis_perm::Moves { records: &records, actors: &actors, gone: &gone, commits: &commits, gone_successions: &gone_successions, successions: &successions }, &carriers);
        self.perm_changed(&c);
        crate::sides::after_update(self, &new);
    }

    /// Whether a validity verdict, whether a request may purge, or how far a path is judged may be due for `rejudged`
    /// (`apply::validity::Table`, `retention::purge::Grades`).
    pub fn stale(&self) -> bool {
        self.tables.validity.as_ref().is_some_and(|t| t.may_be_due()) || self.tables.grades.as_ref().is_some_and(|t| t.may_be_due())
    }

    /// `stale`, but for verdicts that read a thing's keys as they wait to be read again (`memo::Cutoff`),
    /// which no transaction does: judged once they are.
    pub fn moved_again(&self) -> bool {
        self.tables.validity.as_ref().is_some_and(|t| t.moved()) || self.tables.grades.as_ref().is_some_and(|t| t.moved())
    }

    /// Notes that the running transaction writes the state of `k` (evicted on rollback).
    pub fn wrote(&mut self, k: (Tid, Ak)) {
        self.work.written.push_back(k);
    }

    /// Notes that the running transaction changes the indexes or a state (drops derived caches).
    pub fn touch(&mut self) {
        self.work.dirty = true;
    }

    /// Keeps `f` as the state of `k`, just read or written whole, its bytes counted with those of its row here (an aspect with
    /// no state has one too).
    fn keep_state(&mut self, k: (Tid, Ak), f: Option<Fragment>) {
        self.states_moved += size_of::<((Tid, Ak), Option<Fragment>)>() + k.1.as_str().len() + f.as_ref().map_or(0, Fragment::approx_bytes);
        self.states.insert(k, f);
    }

    /// As a transaction or read begins: every decoded state is forgotten once `STATES_MAX` bytes of them were read and
    /// written. Never within one, which holds what it loaded.
    fn trim_states(&mut self) {
        if self.states_moved > STATES_MAX {
            self.states.clear();
            self.pages.clear();
            self.states_moved = 0;
        }
    }

    /// The running transaction committed: what it changed is forgotten.
    fn committed(&mut self) {
        self.closure.committed();
        self.ix.commit();
        self.work.written.clear();
        self.work.counted.clear();
        self.work.dirty = false;
    }

    /// Drops the count of every thing counted since `m` (`Work::counted`): what it read of a blob
    /// a failed step or transaction held is read anew.
    pub(crate) fn forget_reach_since(&mut self, m: &CoreMark) {
        for t in self.work.counted.skip(m.work.counted.len()) {
            self.st.reach.forget(&t);
        }
    }

    /// A point to undo back to (`rollback_to`): the start of a transaction or of a step
    /// (`Tx::step`). The walk holds every held change made so far (`timelines`), so what is stale
    /// by it is in the mark, and the walk put back with the held set is the walk of it.
    pub(crate) fn mark(&mut self) -> CoreMark {
        debug_assert!(!self.ix.held.is_touched(), "a mark with the walk behind the held set");
        CoreMark {
            ix: self.ix.clone(),
            perm: self.perm.mark(),
            trusted: self.trusted.clone(),
            events: self.events.queued(),
            work: self.work.clone(),
            records: self.store_rows.get(),
        }
    }

    /// Whether anything stored or indexed changed since `m` (what `rollback_to` drops every cache
    /// for).
    fn changed_since(&mut self, m: &CoreMark) -> bool {
        // a record written alone (`put_commit`, `leftover::put`) changes no index: its stamp says
        self.work.dirty || self.work.written.len() > m.work.written.len() || self.ix.writes() != m.ix.writes() || self.store_rows.get() != m.records
    }

    /// What `rollback_to` would restore that moved since `m`, by name (`Engine::read`'s check).
    #[cfg(debug_assertions)]
    fn moved_since(&mut self, m: &CoreMark) -> Vec<&'static str> {
        [
            ("indexes", self.ix.writes() != m.ix.writes()),
            ("events", self.events.queued() != m.events),
            ("work", self.work.moved_since(&m.work)),
            ("records", self.store_rows.get() != m.records),
        ]
        .into_iter()
        .filter_map(|(f, moved)| moved.then_some(f))
        .collect()
    }

    /// Puts back what `m` holds, and drops every cache where anything changed (they stay when
    /// nothing was: a failed read keeps them). The rest of `Core` needs no undoing: memos and
    /// followed tables move with the stamps of what is put back, a set-aside, a hint or an
    /// estimate may name more than stands (its reader checks), and what is set outside
    /// transactions none changes. Inside an `Undoable` stretch the caller ends undone: that
    /// stamps what is put back here by value as written again (`Stamps::restored`).
    pub(crate) fn rollback_to(&mut self, mut m: CoreMark) {
        let changed = self.changed_since(&m);
        self.trusted = std::mem::take(&mut m.trusted);
        if changed {
            // the node closure's follower, if it acted on what goes back (`closure::Follow`)
            self.closure.rolled_back();
            self.touches.clear();
            for k in self.work.written.skip(m.work.written.len()) {
                self.states.remove(&k);
                self.pages.remove(&k);
            }
        }
        // the held set keeps its queues (`Held::restore`), and the timelines go back beside it:
        // the walk at the mark took every change before it (`mark`), its trust set included; validity flags are restored with `commits`
        let held = std::mem::take(&mut self.ix.held);
        let old_held = std::mem::replace(&mut m.ix.held, held);
        self.ix = m.ix;
        self.ix.held.restore(old_held);
        self.perm.restore(m.perm);
        self.events.truncate(m.events);
        self.work = m.work;
    }

    /// Begins new plain and expiring sessions (spec/crdt.md §2.1), once an own session-form
    /// write of the current ones turned invalid: a lowering's invalid body would stop every
    /// snapshot's frontier for its session below it for good (spec/sync-compaction.md §2), so what this
    /// node writes after a grant again starts a session with no such hole. The plain nonce's
    /// count steps by one (`nonce_count`, no random draw), so `own_plain` recognises every
    /// session of the open. Unique: within the open the first 8 bytes stay fixed (the flip tells
    /// plain from expiring) and the count is distinct below 2^64 steps; another open of this node
    /// collides only if its random first 8 bytes equal these (or their flip) and the count
    /// windows overlap, about steps/2^127 a pair. A step needs a fallen write under the current
    /// sessions, so steps never outnumber writes, and a session costs other nodes only through them.
    pub(crate) fn fresh_session(&mut self) {
        let mut n = self.session.nonce;
        let count = nonce_count(&n).wrapping_add(1);
        n[8..].copy_from_slice(&count.to_be_bytes());
        self.session.nonce = n;
        self.expiring.nonce = expiring_nonce(&n);
        self.later_sessions = self.later_sessions.saturating_add(1);
    }

    /// The nonces this node writes under now: its own sessions (what an own write falling starts
    /// anew, `fresh_session`).
    pub(crate) fn current_sessions(&self) -> BTreeSet<Nonce> {
        BTreeSet::from([self.session.nonce, self.expiring.nonce])
    }

    /// Whether `n` is the nonce of a plain session of this open (`fresh_session`).
    pub(crate) fn own_plain(&self, n: &Nonce) -> bool {
        let now = self.session.nonce;
        n[..8] == now[..8] && nonce_count(&now).wrapping_sub(nonce_count(n)) <= self.later_sessions
    }

    /// An empty `Core`, its step begun at wall time `now` and monotonic time `mono`.
    fn new(id: Identity, (now, mono): (u64, osis_base::Mono), session: osis_crdt::Session, expiring: osis_crdt::Session, store_rows: memo::Changes) -> Core {
        let key_salt = osis_base::hash::derive_key("osis node key index", id.key().seed().expose());
        let mut core = Core {
            st: State {
                followed: Default::default(),
                reach: Default::default(),
                kept_at_readers: memo::StampedSet::default(),
                flights: Default::default(),
                loose: Default::default(),
                link_actors: Default::default(),
                retained: Default::default(),
                keys: Default::default(),
                history_holds: memo::Cutoff::new("history holds targets"),
                id,
                perm: held::Perms::default(),
                ix: Indexes::default(),
                time: Default::default(),
                key_salt,
            },
            latest: clock::Latest::default(),
            mono,
            states: HashMap::new(),
            states_moved: 0,
            place: 0,
            erased: 0,
            pages: HashMap::new(),
            trusted: Default::default(),
            duties: Default::default(),
            flows: Default::default(),
            units: Default::default(),
            closure: Default::default(),
            facade: Default::default(),
            asked: Default::default(),

            applying: Default::default(),
            work: Default::default(),
            vouches: Default::default(),
            faults: Default::default(),
            #[cfg(debug_assertions)]
            unchecked: Default::default(),
            events: Events::default(),
            fires_heard: false,
            batch: false,
            own_owed: Default::default(),
            own_partway: 0,
            session,
            expiring,
            later_sessions: 0,
            compaction: Default::default(),
            fell: Default::default(),
            drops_aside: Default::default(),
            covers_aside: Default::default(),
            alone: false,
            store_rows,
            touches: Default::default(),
            bounds: Default::default(),
            tree_roots: memo::Memo::new("tree roots"),
            missed: BTreeSet::new(),
            decoded: Default::default(),
            tables: Default::default(),
        };
        core.applying = crate::apply::Kept::over(&core.st);
        core.tables = tables::Tables::new(&core.st);
        // a load judges at the time it runs
        core.time.set(now);
        core
    }

    /// The time, the one every rule judges by: the memo clock's judging time (`Clock::now`), the
    /// wall clock as the step began (`Engine::step_to_now`), or a read's own time
    /// (`Engine::judging`). Inside a memo or `Effects` settle computing it is recorded (bounded
    /// by the `until` the judgement read, else that time alone), so a judgement holds only over
    /// the times it judged for. A step never reads the wall clock again: everything it decides
    /// and stamps agrees on one time.
    pub fn now(&self) -> Time {
        Time(self.time.now())
    }

}

impl State {
    /// The commit that wrote dot `d` on `(tid, ak)`, if held.
    pub fn commit_of(&self, tid: &Tid, ak: &Ak, d: &Dot) -> Option<CommitId> {
        let d = d.origin();
        match d.src.kind() {
            SourceKind::Commit(c) => Some(*c),
            SourceKind::Session(_) => {
                let m = self.ix.ranges.get(&(*tid, ak.clone(), d.src.clone()))?;
                let ((_, c), hi) = m.range(..=(d.ctr, CommitId([0xff; 32]))).next_back()?;
                (d.ctr < *hi).then_some(*c)
            }
            SourceKind::Derived(_) => None,
        }
    }

    /// The expiry of the delta that wrote dot `d` on `(tid, ak)` (its commit's header, kept past
    /// the body; spec/crdt.md §4.7): `None` if that commit is not known.
    pub fn write_expiry(&self, tid: &Tid, ak: &Ak, d: &Dot) -> Option<Option<u64>> {
        let m = self.ix.commits.get(&self.commit_of(tid, ak, d)?)?;
        m.aspect(tid, ak).map(|ai| m.header.ends(ai))
    }
}

/// The places held on one aspect (`Indexes::by_aspect`'s members).
pub(crate) type Places<'a> = maps::Members<'a, (Tid, Ak), (Ts, CommitId)>;

/// The run of a thing's entries in a map keyed by thing first (`JMap::by_run`).
pub(crate) fn thing_run(a: &Tid) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    a.hash(&mut h);
    h.finish()
}

/// The run of an actor's entries in a map keyed by actor first.
pub(crate) fn actor_run(a: &ActorId) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    a.hash(&mut h);
    h.finish()
}

/// A stored commit record's `(head, blob)`, its header's linked lists filled from the head.
pub(crate) fn decode_commit_record(v: &[u8]) -> Result<CommitRecord> {
    let (head, rest) = index::parse_head(v)?;
    let mut blob = CommitBlob::decode_stored(rest).map_err(|_| Error::Corrupt("commit blob"))?;
    head.resolve(&mut blob.header)?;
    Ok((head, blob))
}

/// One node's engine.
pub struct Engine {
    /// This engine among every one built in the process (`Kept`); a test copy keeps its
    /// original's, as it keeps its memos' answers.
    instance: u64,
    store: Store,
    store_rng: SeededRng,
    /// The node's one store of ciphertext (`osis_store::Ciphertext`): every blob the engine
    /// holds, a part of the same file as `store`, so the two land together (`land`).
    blobs: Arc<dyn osis_store::Ciphertext>,
    /// Stamps what the engine holds of `blobs`, by blob (`blobs::Cipher`).
    blob_stamps: osis_base::memo::Stamps,
    /// Closed by its owner (`close`), a commit or landing failed, or a failed transaction lost work taken out of memory
    /// (`take_units`): the node is closed (`closed`).
    shut: bool,
    /// Why its owner closed it (`close`).
    fault: Option<String>,
    /// Writer steps under way (`run`, `step_end`): the outermost ends the step.
    depth: u32,
    pub(crate) rng: Box<dyn osis_crypto::NodeRng>,
    #[doc(hidden)]
    pub core: Core,
    /// The local ephemeral write path's own state (`crate::ephemeral`): the undo log,
    /// unsent ephemeral signals, delivered relay-only commits.
    pub(crate) eph: crate::ephemeral::Eph,
    /// The raw clock, private to where a step or read begins (`wall`, `step_to_now`,
    /// `judging`) and to a driver's waits (`mono`): nothing inside a step reads it (`Core::now`).
    clock: Arc<dyn Clock>,
    /// What the end checks have yet to check.
    #[cfg(debug_assertions)]
    pub(crate) checks: checks::Checks,
}

type Nonce = [u8; osis_crdt::SESSION_NONCE_LEN];

/// This open's two sessions of node `node` (spec/crdt.md §2.1): the plain writes' under a random
/// nonce, so no two opens of one store (a restored copy, two live copies) share a source, and
/// the expiring writes' under `expiring_nonce` of it (drawing a second nonce would move every
/// later draw).
fn sessions(author: ActorId, rng: &mut dyn CryptoRng) -> (osis_crdt::Session, osis_crdt::Session) {
    let mut nonce = [0u8; osis_crdt::SESSION_NONCE_LEN];
    rng.fill_bytes(&mut nonce);
    (osis_crdt::Session { author, nonce }, osis_crdt::Session { author, nonce: expiring_nonce(&nonce) })
}

/// The expiring session's nonce beside plain nonce `n`: `n` with its first bit flipped (distinct
/// from every plain nonce of the open, whose first bytes all equal `n`'s, and across opens as
/// `n` is).
fn expiring_nonce(n: &Nonce) -> Nonce {
    let mut x = *n;
    x[0] ^= 0x80;
    x
}

/// The count in plain nonce `n`'s last 8 bytes (`Core::fresh_session` steps it).
fn nonce_count(n: &Nonce) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&n[8..]);
    u64::from_be_bytes(b)
}

impl Engine {
    /// Transactions of the engine's store since the open that changed anything.
    pub fn committed(&self) -> u64 {
        self.store.committed()
    }

    /// Whether the node is closed: a durable write of its store failed, a failed transaction lost work taken out of memory (`take_units`), or its owner
    /// closed it after a failure of its own (`close`). Every call fails `Error::Store(Broken)`
    /// from then on (`open_check`), and the next open recovers from what is durable
    /// (notes/local-store.md, Failed writes).
    pub fn closed(&self) -> bool {
        // takes no lock: the ciphertext store is sync's too, which may hold it while asking
        self.shut || self.store.closed()
    }

    /// Closes the node (`closed`): its owner failed in a way that leaves what it holds in memory
    /// beside the engine unknown (a failed sync step). The first `why` is kept.
    pub fn close(&mut self, why: &dyn std::fmt::Display) {
        self.fault.get_or_insert_with(|| why.to_string());
        self.shut = true;
    }

    /// Closes the node and lets go of its store, which can be opened again at once.
    pub fn release(&mut self) {
        self.shut = true;
        self.store.release();
    }

    /// What closed it, where its owner did (`close`).
    pub fn fault(&self) -> Option<&str> {
        self.fault.as_deref()
    }

    /// `Err(Store(Broken))` once the node is closed (`closed`).
    pub(crate) fn open_check(&self) -> Result<()> {
        match self.closed() {
            true => Err(Error::Store(osis_store::Error::Broken)),
            false => Ok(()),
        }
    }

    /// `f`'s answer for `k`, kept in `memo` while everything it read stands (`osis_base::memo`):
    /// how a caller outside the engine keeps what it read of it. Outside a memo's computation it
    /// is judged at the wall clock, as a read is, so a kept answer never outlives an expiry or
    /// `until` it read.
    pub fn memo<K: std::hash::Hash + Eq + Clone, V: Clone + PartialEq + std::fmt::Debug>(&mut self, kept: &Kept<K, V>, k: &K, f: impl Fn(&mut Engine) -> Result<V>) -> Result<V> {
        self.open_check()?;
        self.judging_now(|e| {
            let k = (e.instance, k.clone());
            let mut at = (e, kept);
            memo::Memo::get_in(&mut at, |c| &c.1.0, &k, |c| f(&mut *c.0))
        })
    }

    /// The engine of node `id` over `store`, its indexes empty (`create` writes them, `open`
    /// loads them).
    fn over(store: Store, store_rng: SeededRng, blobs: Arc<dyn osis_store::Ciphertext>, clock: Arc<dyn Clock>, mut rng: Box<dyn osis_crypto::NodeRng>, id: Identity) -> Engine {
        let (session, expiring) = sessions(id.actor(), &mut *rng);
        let rows = store.row_changes();
        Engine { instance: INSTANCES.fetch_add(1, std::sync::atomic::Ordering::Relaxed), store, store_rng, blobs, blob_stamps: Default::default(), shut: false, fault: None, depth: 0, rng, core: Core::new(id, (clock.now_wall_ms().0, clock.mono()), session, expiring, rows), eph: crate::ephemeral::Eph::default(), clock, #[cfg(debug_assertions)] checks: Default::default() }
    }

    /// A new node over an empty store, a part of the file `blobs` is in: a fresh signing key and
    /// its node root (`bootstrap`), landed with what the file staged before, its making among it
    /// (`Store::create_parts`): a file that is a store has its node.
    pub fn create(store: Store, blobs: Arc<dyn osis_store::Ciphertext>, clock: Arc<dyn Clock>, mut rng: Box<dyn osis_crypto::NodeRng>) -> Result<Engine> {
        let mut seed = [0u8; 32];
        rng.fill_bytes(&mut seed);
        let store_rng = SeededRng::from_seed(seed);
        let id = Identity::generate(&mut *rng);
        let mut e = Engine::over(store, store_rng, blobs, clock, rng, id);
        // the signing seed, then the node root's creation nonce
        let seed_bytes = [e.core.id.key().seed().expose().as_slice(), e.core.id.record().nonce.as_slice()].concat();
        // a new store: its (empty) persisted index is current
        e.stage();
        e.run(|tx| {
            tx.txn.put_local(records::SEED, &seed_bytes, Shred::No)?;
            crate::actors::loaded(tx.core);
            tx.core.update_perm();
            index::write_all(tx)
        })?;
        e.bootstrap()?;
        e.land()?;
        Ok(e)
    }

    /// Opens an existing node (`create`) and re-examines its pending commits.
    pub fn open(mut store: Store, blobs: Arc<dyn osis_store::Ciphertext>, clock: Arc<dyn Clock>, mut rng: Box<dyn osis_crypto::NodeRng>) -> Result<Engine> {
        let mut seed = [0u8; 32];
        rng.fill_bytes(&mut seed);
        let mut store_rng = SeededRng::from_seed(seed);
        let s = {
            let mut txn = store.transaction(&mut store_rng)?;
            txn.get_local(records::SEED)?.ok_or(Error::Corrupt("no seed"))?
        };
        let (s, nonce) = s.split_at_checked(32).ok_or(Error::Corrupt("seed"))?;
        let s: [u8; 32] = s.try_into().map_err(|_| Error::Corrupt("seed"))?;
        let nonce: [u8; 32] = nonce.try_into().map_err(|_| Error::Corrupt("seed"))?;
        let id = Identity::node(osis_crypto::Secret32::from_bytes(s), nonce);
        let mut e = Engine::over(store, store_rng, blobs, clock, rng, id);
        e.landing(Engine::load)?;
        Ok(e)
    }

    /// Reads the store whole, at open.
    fn load(&mut self) -> Result<()> {
        #[cfg(debug_assertions)]
        {
            self.checks.load(true);
        }
        let rebuilt = match self.load_core(false) {
            // a persisted index that does not decode is rebuilt from the commit records
            Err(Error::Corrupt(_)) => self.load_core(true)?,
            r => r?,
        };
        // the node closure walked afresh (`closure::settle`); where it was rebuilt, the states judged by other rules
        // re-joined and the index persisted for the next open
        self.run(|tx| {
            let Some(stale) = rebuilt else { return Ok(()) };
            for (tid, ak) in &stale {
                crate::apply::rejoin(tx, tid, ak)?;
            }
            index::write_all(tx)
        })?;
        #[cfg(debug_assertions)]
        {
            self.checks.load(false);
        }
        Ok(())
    }

    /// The node's first start (`flows::node::first_start`).
    fn bootstrap(&mut self) -> Result<()> {
        self.run(crate::flows::node::first_start)
    }

    /// A local record of the API layer (`osis`), never synced.
    pub fn app_record(&mut self, name: &str) -> Result<Option<Vec<u8>>> {
        let k = [records::APP, name.as_bytes()].concat();
        self.read(|tx| Ok(tx.txn.get_local(&k)?))
    }

    /// Writes a local record of the API layer.
    pub fn set_app_record(&mut self, name: &str, value: &[u8]) -> Result<()> {
        let k = [records::APP, name.as_bytes()].concat();
        self.run(|tx| Ok(tx.txn.put_local(&k, value, Shred::No)?))
    }

    /// Drops a local record of the API layer.
    pub fn remove_app_record(&mut self, name: &str) -> Result<()> {
        let k = [records::APP, name.as_bytes()].concat();
        self.run(|tx| Ok(tx.txn.remove_local(&k, Shred::No).map(drop)?))
    }

    /// The mint admin of `tid` (`None`: a thing minted with a key or an unknown thing).
    pub fn mint_admin(&self, tid: &Tid) -> Option<ActorId> {
        self.core.mint_admin(tid)
    }

    /// The node root (spec/sync-set.md §1).
    pub fn root(&self) -> Tid {
        self.core.root()
    }

    /// The node's actor, a freestanding one.
    pub fn node_actor(&self) -> ActorId {
        self.core.me()
    }

    pub fn identity(&self) -> &Identity {
        &self.core.id
    }

    /// The wall clock: the time a step begun now would judge at. The one read of it in the
    /// engine is where a step or a read begins (`step_to_now`, `judging`); inside, every rule
    /// reads `Core::now`. For drivers deciding when to step, and callers outside the engine.
    pub fn wall(&self) -> Time {
        self.clock.now_wall_ms()
    }

    /// The monotonic clock (`osis_base::Mono`): what a driver's waits run on.
    pub fn mono(&self) -> osis_base::Mono {
        self.clock.mono()
    }

    /// A channel of engine events, sent after durability.
    pub fn subscribe(&mut self) -> Receiver<Fires> {
        self.core.events.subscribe()
    }

    /// Tests only (world copies): a subscription whose receiver holds `pending` first
    /// (`Events::test_subscribe_with`).
    #[doc(hidden)]
    pub fn test_subscribe_with(&mut self, pending: Vec<Fires>) -> Receiver<Fires> {
        self.core.events.test_subscribe_with(pending)
    }

    /// The core loaded from the store into a blank one (`rebuild`: ignoring the persisted index); the aspects to join
    /// again, where it was rebuilt from the commit records.
    fn load_core(&mut self, rebuild: bool) -> Result<Option<Vec<(Tid, Ak)>>> {
        self.core = self.blank_core((self.wall().0, self.clock.mono()));
        let reads = osis_store::Reads::start();
        let r = {
            let txn = self.store.transaction(&mut self.store_rng)?;
            let mut tx = Tx { txn, blobs: blobs::Cipher::new(&*self.blobs, &self.blob_stamps), core: &mut self.core, rng: &mut *self.rng, held_pages: Default::default() };
            sound(&reads, crate::apply::load(&mut tx, rebuild))
        };
        if r.is_ok() {
            self.core.resumed();
        }
        // what a load found held has not just arrived
        self.core.ix.held.take_records();
        #[cfg(debug_assertions)]
        self.core.unchecked.perm.clear();
        self.core.committed();
        r
    }

    /// An empty `Core` begun at `at` (`Core::new`) with this one's identity and sessions.
    fn blank_core(&self, at: (u64, osis_base::Mono)) -> Core {
        Core::new(self.core.id.clone(), at, self.core.session, self.core.expiring, self.store.row_changes())
    }
}
