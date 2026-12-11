//! The engine: one node's local state over its `Store` (notes/architecture.md §2: the node
//! talks to `Store` only). Synchronous, no I/O of its own, time from a `Clock`, randomness
//! injected. Every mutating call runs in one store transaction; engine events are sent after
//! it is durable. A failed transaction puts back the in-memory indexes (`maps`)
//! and evicts the states it wrote.

pub(crate) mod acting;
pub use acting::MintAdmin;
pub(crate) mod blobs;
pub(crate) mod clock;
pub(crate) mod commits;
pub use commits::{Commits, Meta};
pub(crate) mod decoded;
pub(crate) mod edits;
pub(crate) mod held;
pub(crate) use held::On;
pub mod listing;
pub(crate) mod index;
pub(crate) mod judge;
pub(crate) mod maps;
use osis_base::memo;
pub(crate) mod pages;
pub(crate) mod large;
pub(crate) mod read;
pub(crate) mod reads;
pub mod refs;
pub mod records;
pub(crate) mod secrets;
pub(crate) mod stamped;
pub(crate) mod state;
pub(crate) mod tree_refs;
pub(crate) mod view;
mod tx;
mod testing;
#[cfg(debug_assertions)]
mod explain;
pub mod write;

#[doc(hidden)]
pub use testing::{CommitDigest, IndexDigest, IndexField};
#[doc(hidden)]
pub use secrets::HandSecrets;
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use explain::Row;
pub use large::Trees;
pub use write::Mutation;
pub use tx::Tx;
pub use stamped::State;
pub(crate) use tx::{EachRow, clear_table, scan_local_pages, scan_table};

use crate::apply::Reason;
use crate::error::{Error, Result};
use crate::events::{Event, Events};
use crate::identity::Identity;
use crate::sync::units::Written;
use clock::Hlc;
use osis_commit::{CommitBlob, Form, Header};
use osis_base::{Ak, BlobId, Clock, CommitId, Tid, Ts, Time};
use osis_crdt::{Dot, Fragment, SourceKind};
use osis_crypto::{CryptoRngCore, SeededRng};
use osis_keys::ThingEpochs;
use maps::{Indexed, JMap, JNested, JSet, JSetMap};
use osis_perm::Point;
use osis_store::{Backend, RootStorage, Shred, Store, StoreConfig};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

/// Engine configuration.
#[derive(Clone, Debug, Default)]
pub struct Config {
    pub store: StoreConfig,
}


/// What a node holds of one part of an applied commit: one state, so no part is both dropped
/// and missing, or held as its leftover and dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hold {
    /// Its body. `whole`: a plain part whose delta replaces the aspect whole
    /// (`retention::snapshot::replaces`), what stands as an own replace (`Indexes::own_replaces`).
    Body { whole: bool },
    /// Its leftover: the body without the writes gone here (expired, purged: its own, or copies
    /// it carries; `retention::make_leftover`, `retention::strip_carried`), read from
    /// `records::LEFTOVER` as the body. Held for the engine, no body for node-sync
    /// (`Meta::body_gone`). `own_live`: none of its own writes gone (a snapshot, which has none,
    /// always while unexpired), held so only for the copies it lost; such a leftover is a body
    /// like a whole one for keep bounds, covering and a purge naming it. Else its own writes are
    /// gone and it is held for the copies it carries (`Meta::own_gone`; spec/history.md §8
    /// Dropping a body). `whole` as for `Body`, judged on the leftover (which keeps every reset).
    Leftover { whole: bool, own_live: bool },
    /// Every delta of it dropped (as covered, expired or purged), with what it keeps.
    Dropped(Dropped),
    /// None of its deltas held here: a part that may still arrive late, or never, or one dropped
    /// under a cover since turned invalid (`retention::drops`) (spec/validity.md §2.6: a
    /// snapshot's copies of their writes count).
    Missing(Missing),
}

/// Why a part is missing, where it matters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Missing {
    #[default]
    Plain,
    /// Reopened to be fetched again (`retention::drops`: valid again, uncovered, a
    /// fall), memory class: a memory commit holding no part stays known while one is
    /// (`retention::kept_invalid`), so a superseded part beside it does not take the commit, and
    /// the part to come, with it (`retention::memory::forget_if_spent`).
    ToFetch,
}

/// Why a part dropped, where that decides whether it can come back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DropFor {
    /// For its bounds or expiry.
    #[default]
    Other,
    /// As covered (compaction, `Engine::drop_body`, with a coverer): it comes back as missing once
    /// no coverer carries it.
    Cover,
    /// While invalid, at the end of the transaction that judged it: it comes back as missing when
    /// it turns valid (`retention::drops`).
    Invalid,
    /// Its thing was destroyed (`retention::destroy`): as `Other`, but an own-gone leftover goes too.
    Destroyed,
}

/// What a dropped part keeps in its commit record (spec/history.md §8).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dropped {
    /// The held valid snapshots that covered its body when it dropped (a forgotten one carries
    /// as the covers it dropped under do, `retention::handed`): their copies of its
    /// writes are its writes (`apply::rebuild`); once none carries it, a part dropped as
    /// covered is missing again (`retention::drops`).
    pub covered_by: BTreeSet<CommitId>,
    pub why: DropFor,
    /// A part dropped as covered: the wall ms from which a right holder may delete its body at
    /// peers, `MAX_DRIFT` past its keep-at-least bound when it had one (0: at once). A local drop
    /// follows this node's clock alone; a delete at peers waits for every node's clock to agree
    /// (spec/history.md §4 Keep bounds).
    pub peer_delete_from: u64,
    /// A part dropped as covered: when it was replaced, judged while held (`Dating`). What its
    /// drop rested on: it stands while out of history by it (`retention::drops`), so a setting
    /// heard late that puts it back in history makes it missing, fetched back (spec/history.md
    /// §4 Fetched back). No earlier than holders holding more judge it (spec/history.md §1
    /// Replaced at): at worst a body out of history at them is fetched back and judged again on
    /// arrival. Goes with the header.
    pub dated: Dating,
    /// A `retention^.0` part dropped as covered: the setting it read as and its timeline stamp
    /// (`validity::note_settings`), so it stays in its thing's timeline (spec/history.md §3
    /// Timeline). Goes with the header.
    pub setting: Option<(osis_base::Ts, Arc<osis_schema::core_types::RetentionSetting>)>,
    /// Its `rotation_role` note when it dropped: a judgment the body made, kept so re-judging
    /// the part (and a rebuild) needs no body.
    pub role: Option<osis_base::Role>,
    /// The keysets a `keys.0` body wrote (`apply::keys::keysets_of`): a role commit's are
    /// `epoch_intro` candidates; every valid one's are held keysets (`keysets`, spec/keys.md
    /// §5 Holders' keysets), and an invalid one's held invalid.
    pub keysets: Vec<KeysetRec>,
    /// A memory part vanished as superseded (spec/sync-compaction.md §2): the later parts of its author's
    /// that superseded it (the lane's carriers once its commit is forgotten). Never stored:
    /// memory commits are not.
    pub superseded_by: BTreeSet<CommitId>,
    /// A part dropped as covered that its blobs drop too (spec/sync-judgement.md §3 Per blob,
    /// `sync::bodies::strips`): set, for good, by the purge-on-replace verdict of its aspect
    /// (`retention::replace`) once a held valid snapshot reaches it by its tables
    /// while a setting purges on replace, or by a purge request standing on it
    /// (`retention::purge::purge_one`), so a strip is an event of the transaction making it true.
    pub strips: bool,
}

/// The aspects of `m`'s parts not held (`Indexes::missing`).
fn missing_of(m: &Meta) -> BTreeSet<(Ak, Tid)> {
    m.view.aspects.iter().enumerate().filter(|(ai, _)| m.missing(*ai)).map(|(_, a)| (a.ak.clone(), a.tid)).collect()
}

/// The coverers the dropped parts of `m` name (`Dropped::covered_by`).
fn covers_of(m: &Meta) -> BTreeSet<CommitId> {
    m.dropped_parts().flat_map(|(_, d)| d.covered_by.iter().copied()).collect()
}

/// When a part dropped as covered was replaced, as judged while it was held (`Dropped::dated`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dating {
    /// Not replaced (or no drop as covered).
    #[default]
    Live,
    /// Replaced at the first `ts`, its oldest dead write at the second.
    Replaced(osis_base::Ts, osis_base::Ts),
    /// Dropped at the clock `.0` where no setting kept history for its aspect, so no date was judged:
    /// replaced no later than that, if at all (`retention::bounds::cover_bounds`).
    Undated(osis_base::Ts),
}

impl Dropped {
    pub(crate) fn as_cover(&self) -> bool {
        self.why == DropFor::Cover
    }
}

/// A keyset a `keys.0` body wrote: its role, epoch, the epochs its supersedes list names, its
/// KEM public key (`None`: another suite, or malformed: never sealed to) and the lowerings it
/// carries (spec/keys.md §5, Carried lowerings).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeysetRec {
    pub role: osis_base::Role,
    pub epoch: osis_crypto::Epoch,
    pub lists: Vec<osis_crypto::Epoch>,
    pub kem: Option<osis_crypto::KemPublicKey>,
    /// The digest of the rotation's names it publishes (spec/keys.md §6 Names).
    pub names: osis_keys::NamesDigest,
    /// The keysets of holders it records its rotation left them out at, each with its
    /// causes' commits (spec/keys.md §12, Left out).
    pub left_out: Vec<(Tid, osis_crypto::Epoch, Vec<CommitId>)>,
    /// The commits whose lowerings it carries: those it lists, and its rotation commit where it
    /// `lowers` (the commit its write names, `KeysBody::of`).
    pub lowerings: Vec<CommitId>,
    /// The commits whose writes of it the body holds (`HeldKeyset::by`).
    pub by: Vec<CommitId>,
    /// A write keyset's write key (spec/crypto.md §3).
    pub key: Option<[u8; 32]>,
    /// The stamp of the write in the body that wrote it (a snapshot's copy keeps its rotation's).
    pub at: Option<Ts>,
}

/// A valid keyset body noted (`Indexes::keysets`): the epochs the supersedes lists of the bodies
/// writing it name, joined, the key of its earliest body carrying a KEM key of suite 1 (the key
/// itself is read from that body when sealing to it, `apply::keys::keyset_kem`: an index row of
/// it would be its third copy; earliest, so two bodies naming different keys give every node
/// the same), the key of its
/// earliest body (the order rule reads it), the names digests they
/// publish, each with its body's author (what binds a history entry to a rotator,
/// spec/keys.md §12 Sealing: a forger's body binds entries to the forger), the left-out keysets they
/// record with their causes, joined (spec/keys.md §12, Left out: read at the thing's current
/// epochs), and the lowerings they carry, joined (Carried lowerings: its rotation commit among
/// them where it lowers). Held only once those lowerings are (`Core::keyset`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeldKeyset {
    pub lists: BTreeSet<osis_crypto::Epoch>,
    pub kem_in: Option<osis_perm::Point>,
    /// The key of its earliest valid body; `None` only before one is noted.
    pub since: Option<osis_perm::Point>,
    pub names: BTreeSet<(osis_keys::NamesDigest, Tid)>,
    pub left_out: BTreeMap<Tid, BTreeMap<osis_crypto::Epoch, BTreeSet<CommitId>>>,
    pub lowerings: BTreeSet<CommitId>,
    /// The commits whose writes of it its bodies hold (its rotation commit; a snapshot's copy
    /// by its stamps): whose boxes at its epoch it waits for (`rotation::members::set_waiting`).
    pub by: BTreeSet<CommitId>,
    /// Its public key (a write keyset's write key), as its earliest valid body names it
    /// (`since`): every node reads the same one.
    pub key: Option<[u8; 32]>,
}

/// Boxes to holders at one epoch of a thing by one commit (`Indexes::sealed`, `Indexes::boxed`):
/// per holder the keysets they name, joined.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SealedAt {
    pub keysets: BTreeMap<Tid, BTreeSet<osis_crypto::Epoch>>,
}

impl HeldKeyset {
    /// Whether a body of it is ordered before `p`.
    pub fn held_before(&self, p: &osis_perm::Point) -> bool {
        self.since.is_some_and(|s| s < *p)
    }
}

/// A snapshot part's frontiers and `Absorbed` (commit, author).
pub(crate) type Gives = (osis_crdt::Frontiers, Vec<(CommitId, Tid)>, osis_crdt::Facts);

impl Hold {
    /// Part `ai` as stored: `head`'s dropped and stripped parts (its `Dropped` taken), then the
    /// meta row's `missing` and `whole` bits (`index::meta_row`).
    pub(crate) fn stored(ai: usize, head: &mut index::RecordHead, missing: bool, whole: bool) -> Hold {
        if let Some(d) = head.dropped.remove(&ai) {
            Hold::Dropped(d)
        } else if head.stripped.contains(&ai) {
            Hold::Leftover { whole, own_live: head.own_live.contains(&ai) }
        } else if missing {
            Hold::Missing(Missing::Plain)
        } else {
            Hold::Body { whole }
        }
    }
}

/// What a node decided of the path a split commit states for each thing it writes
/// (`apply::paths::decided`): the path opened, `None` where its entry opens to a bad list, absent
/// while it opens nowhere here.
pub type Decided = BTreeMap<Tid, Option<osis_commit::Path>>;

/// What the per-commit indexes (`apply::index_commit`, validity, the role filter) read of
/// a header (`View::of`), with what this node decided of a split commit's paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub ts: Ts,
    pub kind: osis_commit::Kind,
    pub form: Form,
    pub author: Tid,
    /// The key it names as its signing key (`Header::key`, the second form); `None`: its
    /// author's record's.
    pub key: Option<osis_base::SignKey>,
    /// Its one purge author (`Header::purge_author`), in the clear in either path form: a member
    /// of the path of every thing it writes.
    pub purge_author: Tid,
    /// In a split commit, what this node decided of each thing's path (`Decided`): a part on a
    /// thing whose path is not known is judged invalid. `None` where the path is in the clear.
    pub paths: Option<Arc<Decided>>,
    /// A memory commit (the ephemeral marker): held in memory, never durable to node-sync,
    /// receipts or lowering frontiers.
    pub memory: bool,
    pub aspects: Vec<AspectView>,
    /// A role commit's frontier (`validity::header_frontier`; perm's adaptation reads it
    /// for lowerings); `None` on other kinds.
    pub frontier: Option<Arc<osis_perm::Frontier>>,
    /// It carries a request, a purge or a release (`Header::purge`; `retention::lasting`).
    pub purges: bool,
    /// The header's own-cover marker (spec/wire.md §4 field 17; `retention::others_own_cover`).
    pub own_cover: bool,
}

/// One aspect entry as `View` keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AspectView {
    pub tid: Tid,
    pub ak: Ak,
    pub lo: u64,
    pub hi: u64,
    /// The fire it claims to replace (spec/history.md §7 Signals).
    pub replaces: Option<CommitId>,
    /// That fire's floor as its writer read it (`osis_commit::AspectEntry::original_floor`).
    pub original_floor: u64,
}

impl View {
    /// The view of `h`, the things of a split commit whose paths are known here `paths`.
    pub fn of(h: &Header, paths: Option<Arc<Decided>>) -> View {
        // what `View::aspect` searches by (spec/wire.md §4)
        debug_assert!(h.aspects.is_sorted_by_key(|a| (a.tid, a.ak.as_str().len(), a.ak.as_str().as_bytes())), "aspects sorted");
        View {
            ts: h.ts,
            kind: h.kind,
            form: h.form,
            author: h.author,
            key: h.key,
            purge_author: h.purge_author(),
            paths,
            memory: h.ephemeral.is_some(),
            aspects: h.aspects.iter().map(|a| AspectView { tid: a.tid, ak: a.ak.clone(), lo: a.lo, hi: a.hi, replaces: a.replaces, original_floor: a.original_floor }).collect(),
            frontier: if h.kind == osis_commit::Kind::Role { crate::apply::validity::header_frontier(h) } else { None },
            purges: !h.purge.is_empty(),
            own_cover: h.own_cover,
        }
    }

    /// Its purge author where that is not its author.
    pub fn other_purge_author(&self) -> Option<Tid> {
        Some(self.purge_author).filter(|x| *x != self.author)
    }

    /// Whether the path it states for thing `t` is known here and not bad (`paths`).
    pub fn path_known(&self, t: &Tid) -> bool {
        self.paths.as_ref().is_none_or(|p| p.get(t).is_some_and(Option::is_some))
    }

    /// The index of aspect `(tid, ak)`'s part (`osis_commit::aspect_position`).
    pub fn aspect(&self, tid: &Tid, ak: &str) -> Option<usize> {
        osis_commit::aspect_position(&self.aspects, tid, ak, |a| (&a.tid, a.ak.as_str()))
    }

    /// The indexes of its aspects on `tid` (`osis_commit::aspects_on`).
    pub fn aspects_on(&self, tid: &Tid) -> std::ops::Range<usize> {
        osis_commit::aspects_on(&self.aspects, tid, |a| &a.tid)
    }
}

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

/// The rebuild of one aspect `apply::run_batched` runs.
#[derive(Default, Clone, PartialEq)]
pub struct Batched {
    /// Asked in the memory class.
    pub memory: bool,
    /// Writes of forgotten memory commits to take off the gone list once rebuilt
    /// (`apply::unindex_commit`): until then the rebuild strips their values.
    pub unlist: Vec<Owned>,
}

/// The writes one delta holds as its own: one delta of one node (`[lo, hi)`), a commit-form commit, or exact dots of
/// one node (writes snapshots carry, `ctrs` sorted).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Owned {
    /// Counters `lo..hi` of a session source (session form).
    Range { src: osis_crdt::Source, lo: u64, hi: u64 },
    Commit(CommitId),
    Dots { src: osis_crdt::Source, ctrs: Vec<u64> },
}

impl Owned {
    fn of_form(form: Form, author: Tid, id: &CommitId, lo: u64, hi: u64) -> Owned {
        match form {
            Form::Commit => Owned::Commit(*id),
            f => Owned::Range { src: f.own_source(author, *id), lo, hi },
        }
    }
    pub fn of(h: &Header, id: &CommitId, ai: usize) -> Option<Owned> {
        let a = h.aspects.get(ai)?;
        Some(Owned::of_form(h.form, h.author, id, a.lo, a.hi))
    }
    /// `of` from the commit's `View`.
    pub fn of_view(v: &View, id: &CommitId, ai: usize) -> Option<Owned> {
        let a = v.aspects.get(ai)?;
        Some(Owned::of_form(v.form, v.author, id, a.lo, a.hi))
    }
    /// Whether `d` (an origin dot, never `Derived`) belongs to this delta.
    pub fn owns(&self, d: &Dot) -> bool {
        match (self, d.src.kind()) {
            (Owned::Range { src, lo, hi }, _) => d.src == *src && *lo <= d.ctr && d.ctr < *hi,
            (Owned::Commit(c), SourceKind::Commit(x)) => c == x,
            (Owned::Dots { src, ctrs }, _) => d.src == *src && ctrs.binary_search(&d.ctr).is_ok(),
            _ => false,
        }
    }
    /// Whether a dot of `src` with a counter in `lo..hi` belongs to this delta.
    pub fn owns_range(&self, src: &osis_crdt::Source, lo: u64, hi: u64) -> bool {
        match (self, src.kind()) {
            (Owned::Range { src: s, lo: a, hi: b }, _) => s == src && lo < *b && *a < hi,
            (Owned::Commit(c), SourceKind::Commit(x)) => c == x,
            (Owned::Dots { src: s, ctrs }, _) => s == src && ctrs.get(ctrs.partition_point(|c| *c < lo)).is_some_and(|c| *c < hi),
            _ => false,
        }
    }
}

/// Declares `Indexes` and its `Indexed` impl from one field list, so no index can be left out
/// of commit or of the write count.
macro_rules! indexes {
    ($($(#[$a:meta])* pub $f:ident: $t:ty,)*) => {
        /// `Core`'s indexes (`maps`): persistent, so a mark is a clone.
        #[doc(hidden)]
        #[derive(Clone, Default)]
        pub struct Indexes {
            $($(#[$a])* pub $f: $t,)*
        }

        /// Every index's name, in declaration order (the index check's coverage test).
        #[cfg(test)]
        pub(crate) const INDEX_NAMES: &[&str] = &[$(stringify!($f),)*];

        impl Indexes {
            /// Each index's stamps named by its field.
            fn named(mut self) -> Self {
                $(self.$f.name(concat!("index: ", stringify!($f)));)*
                self
            }
        }

        impl Indexes {
            /// Every index's contents (tests: a rollback puts them back).
            #[cfg(test)]
            pub(crate) fn contents(&self) -> String {
                [$(format!("{} {:?}", stringify!($f), self.$f),)*].join("\n")
            }
        }

        impl Indexed for Indexes {
            fn commit(&mut self) {
                $(self.$f.commit();)*
            }
            fn writes(&self) -> u64 {
                0 $(+ self.$f.writes())*
            }
        }
    };
}

indexes! {
    /// Perm inputs: applied role commits, `created.0` records.
    pub held: held::Held,
    pub commits: Commits,
    /// Commits with a part invalid here, per aspect (`Core::index_validity`).
    pub invalid: JSetMap<(Tid, Ak), CommitId>,
    /// Held commits with a part not held (`Hold::Missing`), per aspect, AK first: among
    /// them the commits a removal of a reference there must cover (`write::seeing`).
    pub missing: JSetMap<(Ak, Tid), CommitId>,
    /// `missing`'s keys, thing first: whether a thing holds a missing part is read per thing
    /// (`Engine::unit_settled`).
    pub missing_things: JSetMap<Tid, Ak>,
    /// Held commits per aspect their header lists: (`ts`, commit), whatever the part's validity
    /// and whether its body is held. Invariant (also for `by_thing`): it finds
    /// commits, never decides anything alone, since any author's header can list any aspect.
    /// What a thing has reads the state (`Tx::state`); what a commit counts for (a field's retention) reads its parts valid here
    /// (`Meta::valid_at`), body held or not.
    pub by_aspect: JSetMap<(Tid, Ak), (Ts, CommitId)>,
    /// `by_aspect`'s keys, aspect first: the things holding a commit on each aspect, read per
    /// aspect (the things with a `secrets.0`, the link-seed things).
    pub aspect_things: JSetMap<Ak, Tid>,
    /// The places listing walks on a durable signal: every fire but the honored versions, valid
    /// or not (`edits`, persisted).
    pub originals: JSetMap<(Tid, Ak), (Ts, CommitId)>,
    /// A durable signal's valid parts claiming `replaces`, per (thing, aspect, named commit, purge author):
    /// (`ts`, version). Forged claims are keyed under another purge author and are never read (`edits`).
    pub versions: JSetMap<(Tid, Ak, CommitId, Tid), (Ts, CommitId)>,
    /// Compaction snapshots held per aspect, with their frontiers and `Absorbed`: the bodies
    /// carrying a write besides its own (spec/history.md §5).
    pub snapshots: JNested<(Tid, Ak), (Ts, CommitId), HeldSnapshot>,
    /// Per coverer, the commits with a dropped part naming it (`Dropped::covered_by`;
    /// derived, as `Core::put_meta` keeps it): what a coverer forgotten hands its own covers
    /// down to (`apply::unindex_commit`).
    pub covered_under: JSetMap<CommitId, CommitId>,
    /// Per forgotten coverer a held part still names, the covers its parts dropped under
    /// (`retention::handed`, `records::HANDED`): the chain of covers runs past it.
    pub handed: JMap<CommitId, Arc<crate::retention::handed::Handed>>,
    /// Per coverer, the forgotten coverers whose kept covers name it (derived from `handed`).
    pub handed_under: JSetMap<CommitId, CommitId>,
    /// Per aspect the newest `ts` of a commit forgotten here with a valid part on it
    /// (`apply::unindex_commit`): what stands for the forgotten parts an undo may have replaced
    /// (`undo::replaced_kept`). A durable commit's row persists (`records::FORGOTTEN`).
    pub forgotten: JMap<(Tid, Ak), Ts>,
    /// Per aspect, the commits forgotten here whose writes a held snapshot of it still carries,
    /// each with its stamp and purge facts from its header (`retention::names`,
    /// `records::FORGOTTEN_NAMES`): what a purge names it by and judges it by.
    pub forgotten_names: JNested<(Tid, Ak), CommitId, crate::retention::names::Name>,
    /// Per (thing, aspect, author) the held parts of plain commits of a coverable aspect (`retention::snapshot::own_aspect`): what an own replace may cover, without
    /// walking the aspect (derived, as `Core::put_meta` keeps it).
    pub own_held: JSetMap<(Tid, Ak, Tid), (Ts, CommitId)>,
    /// `own_held`'s subset of whole replaces (spec/history.md §6 Own replaces), any validity:
    /// the candidates that may cover an older commit of the author.
    pub own_replaces: JSetMap<(Tid, Ak, Tid), (Ts, CommitId)>,
    /// Held commits per thing they hold a delta of (re-judging a thing's deltas).
    pub by_thing: JSetMap<(Tid, Tid), CommitId>,
    /// Held split commits with a thing whose path opens nowhere here yet (`View::paths`), opened
    /// again as role inputs move (`apply::paths::refresh`).
    pub paths_unknown: JSet<CommitId>,
    /// Held commits carrying a purge request, per thing they have a delta on (a request has one
    /// on each thing it names, spec/history.md §8): what finds a thing's requests
    /// (`retention::destroy`) without reading its other commits.
    pub purges_on: JSetMap<Tid, CommitId>,
    /// Held commits per (purge author, author), where those differ: each such thing is needed
    /// while one is held (`retention::needed::Need::Acting`). Interim
    /// (issues/stated-path-certificates.md).
    pub by_acting: JSetMap<(Tid, Tid), CommitId>,
    /// Held commits by the write epochs their headers name (`apply::index_commit`): a held part
    /// waits again once its epoch does (`atomic::wait_again`).
    pub by_named_epoch: JSetMap<(Tid, osis_crypto::Epoch), CommitId>,
    /// Node- and session-form ranges per (tid, ak, own source): (lo, commit) -> hi. Keyed by
    /// commit too: equivocating commits of one range are all held (spec/commits.md §4).
    pub ranges: JNested<(Tid, Ak, osis_crdt::Source), (u64, CommitId), u64>,
    /// Written only through `apply::waits::set_pending`, with `pend_found`.
    pub pending: JMap<CommitId, Reason>,
    /// What each pending commit's last examination found (`apply::pend::found`): the act of the
    /// pend table runs where its verdict differs. Derived from `pending`, never persisted.
    pub pend_found: JMap<CommitId, Arc<crate::apply::pend::Found>>,
    /// The parts dropped or judged invalid (`retention::drops::subject`): the drop table's
    /// subjects. Derived from `commits` (`Core::index_drops`), never persisted.
    pub drops: JSet<(CommitId, usize)>,
    /// The pending commits by what their found verdicts await (`apply::pend::Await`).
    pub awaits: JSetMap<crate::apply::pend::Await, CommitId>,
    /// Pending commits per thing they need held (`retention::needed`): its author (and
    /// purge author where it differs, from the header), as a held commit's, and the thing whose record
    /// or chain it awaits. Derived from `pending`, never persisted.
    pub pend_by: JSetMap<Tid, CommitId>,
    /// `pend_by`'s keys per pending commit.
    pub pend_needs: JMap<CommitId, Arc<Vec<Tid>>>,
    /// Pending commits per secret that would open more of their `secrets.0` boxes, keyed by its
    /// holder: those not held at the boxes' last read (`apply::keys::read_boxes`), so a pending
    /// commit is read again once one is (`apply::keys::reread_pending`). Derived from the pending
    /// rows (the open's `reopen_all` reads each), never persisted.
    pub pend_awaits: JSetMap<Tid, (osis_keys::Need, CommitId)>,
    /// `pend_awaits`' entries per pending commit.
    pub pend_awaited: JMap<CommitId, Arc<Vec<osis_keys::Need>>>,
    pub void: JSet<CommitId>,
    /// Freed links, by (blob, thing) (`retention::freed`, rows `records::FREED`): the freed
    /// table's subjects.
    pub freed_rows: JMap<(osis_base::BlobId, Tid), Arc<crate::retention::freed::Freed>>,
    /// `freed_rows` by thing: the reach table's subjects (`tree_refs::settle`).
    pub freed_on: JSetMap<Tid, osis_base::BlobId>,
    /// Freed links walked, while their verdict says they are freed (`retention::freed`): what
    /// sync deletes. Kept by the freed table, loaded as the rows were left.
    pub freed: JMap<(osis_base::BlobId, Tid), Arc<crate::retention::freed::Freed>>,
    /// Things outside the node closure waiting to be judged for what a held thing needs, each
    /// with when (`retention::needed::Since`): an arrival, a lost need, a release. Kept by the
    /// needed table and the arrivals; memory only (an open judges every held thing).
    pub needs_wait: JMap<Tid, crate::retention::needed::Since>,
    /// The commit, parts and unopened sections each opened or sealed blob holds (`sync::bodies`).
    pub blob_parts: JMap<osis_base::BlobId, Arc<crate::sync::BlobOf>>,
    /// `blob_parts`' blobs per commit: they go with it (`sync::bodies::forget`).
    pub commit_blobs: JSetMap<CommitId, osis_base::BlobId>,
    /// The certificate blobs sealed here per unit, each with what it carries
    /// (`sync::certblobs`).
    pub cert_blobs: JMap<crate::sync::Unit, Arc<crate::sync::CertBlobs>>,
    /// Fall marks per aspect (`sync::falls`, spec/sync-judgement.md §5): a count of events, not
    /// derived from the commits held, so no rebuild compares it.
    pub falls: JMap<(Tid, Ak), u64>,
    /// Self-removals waiting to be held elsewhere (`sync::held`).
    pub held_wait: JSet<CommitId>,
    /// Per pending commit, its carriers (`apply::carriers`, rows `pc/`): an event, not derived
    /// from the commits held, so no rebuild compares it.
    pub carriers: JSetMap<CommitId, crate::apply::carriers::Carrier>,
    /// `carriers` by fire and report: what each carries.
    pub carrying: JSetMap<crate::apply::carriers::Carrier, CommitId>,
    /// Per thing, the commits with an opening written under an epoch of it (`per_unit::opened`,
    /// `records::OPENED_UNDER`): what goes with the thing.
    pub opened_under: JSetMap<Tid, CommitId>,
    /// Per unit, the place (`Core::place`) the last complete pass sync noted of it began at
    /// (`sync::held`): an event, not derived from the commits held, so no rebuild compares it.
    pub passes: JMap<crate::sync::Unit, u64>,
    /// Per thing, the place (`Core::place`) the newest role commit on it (`roles.0`, `secrets.0`,
    /// `keys.0`) applied from elsewhere arrived at (`sync::held`): an event, as `passes`.
    pub role_arrivals: JMap<Tid, u64>,
    /// Per cause a rule waits a complete pass after (`sync::held::Cause`), the place (`Core::place`)
    /// this node first judged it at (`sync::held`): an event, as `passes`.
    pub cause_at: JMap<crate::sync::held::Cause, u64>,
    /// Per held commit with a missing part, its ask (`sync::missing`): memory only, an event,
    /// as `passes`.
    pub asks: JMap<CommitId, crate::sync::missing::Ask>,
    /// Per (thing, holder), a re-seal a stranded report asked for (`sync::stranded`, rows `rs/`):
    /// an event, so no rebuild compares it.
    pub reseal_asks: JMap<(Tid, Tid), crate::sync::stranded::Ask>,
    /// Deltas whose value-carrying writes are gone (expired, purged).
    pub gone: JSetMap<(Tid, Ak), Owned>,
    /// The epochs this node holds per thing, as recorded (derived epochs aside: `Core::epochs`).
    pub secrets: JMap<Tid, ThingEpochs>,
    /// Things held destroyed (`Core::destroyed`), rows `records::DESTROYED`: kept where a
    /// destruction lands or falls (`retention::destroy::apply_destructions`) and where a thing is
    /// released, derived from the mintings when the index is rebuilt. What
    /// `Engine::destroyed_upstream` walks.
    pub destroyed: JSet<Tid>,
    /// Per thing whose `actor.0` is held, whether it is an actor (spec/keys.md §1 Actors;
    /// `apply::keys::refresh_actor`).
    pub actors: JMap<Tid, bool>,
    /// Held commits whose `keys.0` part on a thing wrote a keyset in its body, any validity
    /// (`records::OWN_SECRETS`): thing -> commits.
    pub keyset_parts: JSetMap<Tid, CommitId>,
    /// Held role commits whose `actor.0` part on a thing writes false in its body, any validity
    /// (`records::UNMAKINGS`): (commit, thing). The walk reads each as a closing part
    /// (spec/permissions.md §1.5 Close; `validity::read`).
    pub unmakings: JSet<(CommitId, Tid)>,
    /// Keyed grant entries seen: (target, entry dot) -> (holder, the held role commit creating
    /// it).
    pub holder_keys: JMap<(Tid, Dot), (osis_base::Holder, CommitId)>,
    /// Per held role commit, the held role commits creating the entries its resets name
    /// (`holder_keys`): what its grant writes are read through (`validity::note_reads`).
    pub reads_from: JSetMap<CommitId, CommitId>,
    /// `reads_from` the other way: per held role commit, those reading through its entries.
    pub read_by: JSetMap<CommitId, CommitId>,
    /// Per thing, the commits named by its held valid keysets (`keysets`: each carried lowering
    /// and left-out cause) and by the left-out records of its held valid `keys.0` parts (a
    /// grant's causes): what the keep rule keeps while named (`Core::judge_gives`). Persisted.
    pub names_on: JSetMap<Tid, CommitId>,
    /// `names_on` the other way: per commit, the things naming it.
    pub named_on: JSetMap<CommitId, Tid>,
    /// Role commits whose removed keys are not known yet.
    pub unresolved: JSet<CommitId>,
    /// Roles `secrets.0` and `keys.0` deltas need (by commit and part index).
    pub rotation_role: JMap<(CommitId, usize), osis_base::Role>,
    /// Per value aspect whose bodies leave history in order (`retention::leaving`): each held
    /// valid part replaced there, by (replaced-at, commit), in history or not. Persisted
    /// (`records::LEAVING`).
    pub leaving: JSetMap<(Tid, Ak), (Ts, CommitId)>,
    /// `leaving` by part: (commit, thing, aspect) to its row's replaced-at (derived).
    pub dated: JMap<(CommitId, Tid, Ak), Ts>,
    /// Per aspect whose bodies leave history in order, the last place out of history (its
    /// cursor, moved by `retention::leaving`'s verdict). Persisted (`records::LEAVE_FROM`).
    pub leave_from: JMap<(Tid, Ak), crate::retention::leaving::From>,
    /// What each held `retention^.0` delta of a thing reading as a setting says, in key order,
    /// valid or not (spec/history.md §3 The setting; `validity::setting_now` reads the current one).
    pub retention: JNested<Tid, Point, Arc<osis_schema::core_types::RetentionSetting>>,
    /// Keyed boxes per holder: holder -> (thing, box key), from `secrets.0` entries seen.
    pub boxes_to: JSetMap<Tid, (Tid, osis_base::Value)>,
    /// Per thing, the things down its record chains that hold boxes (`flows::holds_boxes`): what
    /// its secrets moving moves of its own (`flows::derived_below`), however many things below
    /// it hold none. Derived (`Core::note_boxes`).
    pub boxes_below: JSetMap<Tid, Tid>,
    /// Per thing holding boxes, the things it is listed under in `boxes_below` (derived).
    pub boxes_up: JSetMap<Tid, Tid>,
    /// Every held `addenda.0` delta (spec/validity.md §2.3, Addenda), by (thing, commit):
    /// its author's write whether its body is held or not, with the entries its body says while
    /// held (`validity::note_addenda`, `validity::forget_addendum_body`).
    pub addenda: JMap<(Tid, CommitId), Arc<crate::apply::validity::Addendum>>,
    /// `addenda` by the removal an entry is keyed by: (thing, addendum commit).
    pub addenda_keyed: JSetMap<CommitId, (Tid, CommitId)>,
    /// Removals to gather again at the end of the transaction (`flows::addenda`): every held
    /// one at an open, then those whose gathering a walk change or late part may have moved.
    pub addenda_due: JSet<CommitId>,
    /// What each held removal's judgement gathered (`flows::addenda::Gathered`): gathered anew
    /// only when what it reads may have changed (`addenda_due`), read by its decide
    /// (`Core::addenda_owed`). Memory only.
    pub addenda_gathered: JMap<CommitId, Arc<crate::flows::addenda::Gathered>>,
    /// The candidates of each kept gathering (`addenda_gathered`): (candidate, removal). A
    /// candidate leaving the held set makes its removals due again
    /// (`flows::addenda::note_leaving`). Memory only.
    pub addenda_candidates: JSet<(CommitId, CommitId)>,
    /// The removals judged by `flows::addenda`, by the grants their writes are on: (target,
    /// holder, the removal's `ts`, removal). A walk change naming such a grant at or before the
    /// removal, or a delta stated through it, makes it due again (`flows::addenda::wake`).
    pub addenda_wake: JSet<(Tid, osis_base::Holder, osis_base::Ts, CommitId)>,
    /// Each epoch's rotation commit, from its keyset record in the `keys.0` state, live or
    /// removed (`Intro`, spec/keys.md §1 Epochs and keysets): (thing, role, epoch). Absent: no
    /// record. What a box naming the keyset carries (spec/keys.md §12, Carried) and the rotator
    /// departure reads (§10).
    pub epoch_intro: EpochIntro,
    /// The held valid keysets (spec/keys.md §5, held keyset): (thing, role, epoch) for each
    /// keyset a held valid `keys.0` body (a role commit's delta or a compaction snapshot; kept
    /// once dropped, `Dropped::keysets`) writes. `Core::keysets_of` reads one thing's.
    pub keysets: JMap<(Tid, osis_base::Role, osis_crypto::Epoch), HeldKeyset>,
    /// The keysets invalid `keys.0` bodies write (held, or their records once dropped,
    /// `Dropped::keysets`), each with those bodies' commits: (thing, role, epoch) -> commits. A
    /// keyset here and not in `keysets` is held invalid (spec/keys.md §5, Held keyset).
    pub keysets_invalid: JSetMap<(Tid, osis_base::Role, osis_crypto::Epoch), CommitId>,
    /// What the invalid bodies of each keyset in `keysets_invalid` name: the lowerings they
    /// carry and the causes they record. One naming a defeated lowering is not taken in
    /// (`Core::named_held`, spec/validity.md §5.4).
    pub keysets_invalid_names: JSetMap<(Tid, osis_base::Role, osis_crypto::Epoch), CommitId>,
    /// The causes of the left-out records each held valid `keys.0` part of a thing puts (a
    /// grant's, spec/keys.md §12 Left out): (thing, commit, holder) -> causes. A part not held
    /// names nothing (`rotation::members::write_taken`).
    pub out_causes: JSetMap<(Tid, CommitId, Tid), CommitId>,
    /// The commits holding a lowering this node's reading defeats (spec/validity.md §5.4,
    /// `sides::defeat`): a keyset carrying one, or a record naming one as a cause, is not held
    /// (`Core::keyset`, `cause_held`), so all that names it waits.
    pub defeated: JSet<CommitId>,
    /// The commits holding this node's fork lowerings (spec/validity.md §5.4, `sides::defeat`),
    /// `defeated` among them: the names a box put later is judged by (spec/keys.md §5 Stale,
    /// `rotation::members::late_stale`).
    pub forks: JSet<CommitId>,
    /// The boxes each commit wrote at each epoch (spec/keys.md §9 Established: an epoch waits
    /// for the keysets its rotation commit's boxes name): (thing, commit, role, epoch) for each
    /// box a held valid `secrets.0` body (a role commit's piece or a compaction snapshot) puts,
    /// by the commits its write names, whatever later writes do at its key (a rotation whose
    /// epoch waits here may remove it from the state). By commit, so one commit's boxes are a
    /// range (`retention::role_keeps`).
    pub sealed: JMap<(Tid, CommitId, osis_base::Role, osis_crypto::Epoch), SealedAt>,
    /// The boxes of the `secrets.0` state (spec/keys.md §5 Stale): (thing, role, epoch, commit)
    /// for each live box record, by the commits its dot and writes name, per holder the
    /// keysets it names (none for the open form; `apply::keys::note_boxed`).
    pub boxed: JMap<(Tid, osis_base::Role, osis_crypto::Epoch, CommitId), SealedAt>,
    /// The step entries of each sync epoch (spec/sync-store.md §3 Step key): (thing, epoch) for
    /// each sync epoch a held valid `keys.0` body puts one at, each step key with its claim epoch.
    pub steps: JSetMap<(Tid, osis_crypto::Epoch), StepEntry>,
    /// Things lost by an `until` passing alone, waiting for node-sync to hear their units out
    /// (`rotation::lost::TIMED_LOST`): thing -> when first judged (engine ms).
    pub timed_lost: JMap<Tid, u64>,
    /// Boxes this node's own claim reached, per thing (`rotation::claimed`, rows `cl/`): an
    /// event, not derived from the commits held.
    pub claimed: JSetMap<Tid, (osis_base::Role, osis_crypto::Epoch)>,
    /// Kept copies (`rotation::lost`): each lost thing kept and the holders it hangs on.
    pub kept: JSetMap<Tid, Tid>,
    /// Per commit, the parts with a kept references row (`refs::kept`, its `PARTS` rows): source,
    /// AK, part index. Loaded from the rows.
    pub kept_parts: JSetMap<CommitId, (Tid, Ak, usize)>,
    /// Aspects holding a purge-on-replace body this node would cover or the trigger owes a weighing
    /// (`compact::Trigger::owe`), that this node may not snapshot yet (`snapshot::snapshot_waits`): the subjects of the may-write table
    /// (`retention::replace::wake_covers`). Not persisted: an open judges every held
    /// purge-on-replace aspect again, owes the trigger's weighings again
    /// (`Engine::owe_unwritable_held`).
    pub cover_waiting: JSet<(Tid, Ak)>,
    /// Aspects this node owes a re-snapshot, with the bodies it must cover (`retention::resnapshots`,
    /// rows `records::RESNAPSHOTS_OWED`): the re-snapshot table's subjects.
    pub resnapshots_owed: JMap<(Tid, Ak), Arc<crate::retention::resnapshots::Owed>>,
    /// The node closure (`sync::units`): derived, built again by an open.
    pub closure: crate::sync::units::Closure,
}

/// The steps run inside a transaction, each applied fully or not at all (`Tx::step`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// One pending commit examined and applied again (`Engine::settle_outside`).
    Commit,
    /// One part judged alone (`apply::examine`).
    Part,
    /// The addenda one removal owes written (`flows::addenda::write_owed`).
    Addenda,
    /// One purge-on-replace cover written (`retention::replace`).
    Cover,
    /// One owed re-snapshot written (`retention::resnapshots`).
    Resnapshot,
}

/// Tests: after `skip` more steps of kind `site` run, every later one fails (`BadInput`), before
/// it runs or, `after`, once it ran in full.
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct StepFault {
    pub site: Step,
    pub after: bool,
    pub skip: u32,
}

/// Whether a commit listener is on a thing (`Engine::listen_commits`).
pub type CommitListeners = Arc<dyn Fn(&Tid) -> bool + Send + Sync>;

/// A point `Core::rollback_to` goes back to: the indexes, sides and schemas as they were (clones:
/// persistent, `maps`), the lengths of the lists that only grow within a transaction, and the
/// work lists a step's start holds (a copy: they are empty or small there).
pub(crate) struct CoreMark {
    ix: Indexes,
    timelines: held::TlMark,
    sides: crate::sides::Sides,
    schemas: JMap<String, Arc<osis_schema::Schema>>,
    written: usize,
    events: usize,
    commits_named: usize,
    listed_before: usize,
    killed: usize,
    to_date: usize,
    dates_moved: usize,
    bodies_rewritten: usize,
    died: usize,
    /// `wrote_on`'s length: a write undone owes no holding.
    wrote_on: usize,
    stale: (BTreeSet<Tid>, BTreeSet<Tid>, BTreeSet<Tid>, BTreeSet<CommitId>, bool),
    batched: Option<BTreeMap<(Tid, Ak), Batched>>,
    /// `fallen`: a snapshot a rolled-back flip owed is owed no more.
    fallen: BTreeSet<(Tid, Ak)>,
    memory_tx: bool,
    dirty: bool,
    /// `store_rows`: a row written alone (a commit record, a leftover) changes no index.
    records: u64,
    /// `reach_log`'s length.
    reached: usize,
    /// `walks`' log length (`walks::rolled_back`).
    walked: usize,
}

/// A held compaction snapshot of an aspect: `ts`, ID, frontiers, `Absorbed` (commit, author),
/// and the bounds of what its held part carries (`retention::snapshot::Carried`).
/// A step entry: its step key and claim epoch (`Indexes::steps`).
pub(crate) type StepEntry = ([u8; 32], osis_crypto::Epoch);

pub(crate) type HeldSnapshot = (Ts, CommitId, osis_crdt::Frontiers, Vec<(CommitId, Tid)>, crate::retention::snapshot::Carried);

/// A decoded commit record: its head (received, origin, dropped parts) and blob.
pub(crate) type CommitRecord = (index::RecordHead, CommitBlob);

/// In-memory state over the store: caches and indexes, rebuilt by `load`. The indexes are
/// persistent (`maps`): a failed transaction puts them back. Cloned only by
/// `test_copy`.
#[doc(hidden)]
#[derive(Clone)]
pub struct Core {
    /// The stamped state verdicts read (`State`): every field below is the writer's alone.
    pub st: State,
    pub hlc: Hlc,
    /// The monotonic clock as the step began (`Engine::step_to_now`): what the step's
    /// diagnostics are rate-limited by (`Events::diagnostic`).
    pub(crate) mono: osis_base::Mono,
    pub states: HashMap<(Tid, Ak), Option<Fragment>>,
    /// `flows::secrets_in` per thing (`memo`): `secrets.0` decoded once and patched by each
    /// join (`apply::atomic`, `Memo::amend`). A pass reads it many times and it grows with the
    /// roster.
    pub(crate) secrets_read: memo::Memo<Tid, Arc<osis_schema::core_types::Secrets>>,
    /// The reader boxes of a thing that count, by key (`flows::readers_counted`).
    pub(crate) readers_counted: memo::Memo<Tid, Arc<BTreeMap<osis_schema::core_types::BoxKey, Vec<osis_schema::core_types::SecretBox>>>>,
    /// `Engine::head_keys` per (thing, head) (`memo`): deriving them is some curve work.
    pub(crate) head_keys: memo::Memo<(Tid, osis_blob::HeadId), crate::per_unit::HeadKeys>,
    /// `Engine::read_credentials` per unit (`memo`): sync reads them at each entry it judges,
    /// and they derive a key per held sync secret.
    pub(crate) read_credentials: memo::Memo<crate::sync::Unit, Option<Arc<crate::sync::ReadCredentials>>>,
    /// `Engine::sync_things` (`memo`): asked every sync step and every ephemeral write, built
    /// again only when a closure, the shared set or the sync root it read moved.
    pub(crate) sync_things: memo::Memo<(), Arc<BTreeSet<Tid>>>,
    /// `Engine::sync_set` (`memo`): sync reads it every step.
    pub(crate) sync_set: memo::Memo<(), Arc<crate::sync::SyncSet>>,
    /// `Engine::dial_peers` per unit (`memo`): sync's dials read it at each move of what it read.
    pub(crate) dial_peers: memo::Memo<crate::sync::Unit, Arc<Vec<osis_base::Address>>>,
    pub(crate) covering: memo::Memo<crate::sync::Unit, Arc<BTreeMap<Tid, osis_base::Role>>>,
    pub(crate) stub_covering: memo::Memo<crate::sync::Unit, Arc<BTreeSet<Tid>>>,
    /// `Engine::proven` per (claims, copies) digest (`memo`): opens reads a connection's per sync
    /// ID at each step.
    pub(crate) proven: memo::Memo<[u8; 32], Arc<Vec<crate::sync::ProvenThing>>>,
    /// What each gathered removal owes at this node and may write now (`flows::addenda::Decides`),
    /// followed: settled at each transaction's end that moved what it read.
    pub(crate) addenda_owed: crate::flows::addenda::Decides,
    /// This node's role on a thing now (`Core::role_now`) per thing (`memo::Cutoff`), a row while
    /// a removal's decide reads it (`flows::addenda::Decides`): a role change on the thing that
    /// leaves this node's role as it was moves no reader.
    pub(crate) own_roles: memo::Cutoff<Tid, Option<osis_base::Role>>,
    /// The held split commits waiting for a path to open (`apply::paths::Wait`): built again
    /// from `Indexes::paths_unknown` where `None` (an open, a rollback).
    pub(crate) paths_wait: Option<crate::apply::paths::Wait>,
    /// The pend table (`apply::pend`), its subjects the pending set's keys; out only while it
    /// judges (`pend::due`).
    pub(crate) pend: Option<crate::apply::pend::Table>,
    /// The drop table (`retention::drops`), its subjects `Indexes::drops`; out only while it
    /// judges.
    pub(crate) drops: Option<crate::retention::drops::Table>,
    /// The handed table (`retention::handed`), its subjects `Indexes::handed`; out only while it
    /// judges.
    pub(crate) handed: Option<crate::retention::handed::Table>,
    /// The reach table (`tree_refs::settle`), its subjects `Indexes::freed_on`; out only while it
    /// judges.
    pub(crate) reach_table: Option<tree_refs::Table>,
    /// The freed table (`retention::freed`), its subjects `Indexes::freed_rows`; out only while it
    /// judges.
    pub(crate) freed: Option<crate::retention::freed::Table>,
    /// The re-snapshot table (`retention::resnapshots`), its subjects `Indexes::resnapshots_owed`;
    /// out only while it judges.
    pub(crate) resnapshots: Option<crate::retention::resnapshots::Table>,
    /// The asks table (`sync::missing`), its subjects the held commits and `Indexes::asks`; out
    /// only while it judges.
    pub(crate) asks: Option<crate::sync::missing::Table>,
    /// The loose records table (`apply::waits::LooseTable`), judged by `Engine::promote_loose`;
    /// out only while it judges.
    pub(crate) loose_records: Option<crate::apply::LooseTable>,
    /// The needed table (`retention::needed`), its subjects the things whose record or secrets
    /// are held and `Indexes::needs_wait`; out only while it judges.
    pub(crate) needed: Option<crate::retention::needed::Table>,
    /// The forgotten table (`apply::unindex`), its subjects `Indexes::forgotten`; out only while
    /// it judges.
    pub(crate) forgotten: Option<crate::apply::unindex::ForgottenTable>,
    /// The names table (`retention::names`), its subjects the aspects of
    /// `Indexes::forgotten_names`; out only while it judges.
    pub(crate) names: Option<crate::retention::names::Table>,
    /// The may-write table (`retention::replace`), its subjects `Indexes::cover_waiting`; out
    /// only while it judges.
    pub(crate) may_write: Option<crate::retention::replace::Table>,
    /// The purge-on-replace table (`retention::replace`), its subjects the aspects of
    /// `Indexes::by_aspect`; out only while it judges.
    pub(crate) none: Option<crate::retention::replace::NoneTable>,
    /// The leaving table (`retention::leaving`), its subjects `Indexes::leave_from`; out only
    /// while it judges.
    pub(crate) leaving: Option<crate::retention::leaving::Table>,
    /// The kept references table (`refs::kept`), its subjects the held commits and those with
    /// rows; out only while it judges.
    pub(crate) kept_refs: Option<refs::kept::Table>,
    /// The carriers table (`apply::carriers`), its subjects the pending set and the commits with
    /// carrier rows; out only while it judges.
    pub(crate) carriers: Option<crate::apply::carriers::Table>,
    /// The pend verdict of each copy an examination running began on (`pend::examining`), taken
    /// as what it found when it leaves the copy stored (`pend::found`).
    pub(crate) pend_seen: BTreeMap<CommitId, crate::apply::pend::Stands>,
    /// `Engine::holders_named` per commit (`memo`): a stub's excerpt reads it for every grant commit it
    /// excerpts, and it decodes role parts.
    pub(crate) holders_named: memo::Memo<CommitId, Arc<BTreeMap<usize, BTreeSet<Tid>>>>,
    /// `Engine::cert_epochs` per read thing (`memo`): what a certificate blob is wrapped under
    /// walks every commit giving read epochs' evidence.
    pub(crate) cert_epochs: memo::Memo<Tid, Arc<crate::per_unit::CertEpochs>>,
    /// `per_unit::opened::HeaderPass` per commit (`memo`): what judges a wrap of its header that
    /// no wrap moves, so a commit on k things is judged once, not per unit.
    pub(crate) header_pass: memo::Memo<CommitId, Arc<crate::per_unit::opened::HeaderPass>>,
    /// What a record's going brings per record (`Engine::record_certificates`): every
    /// certificate's records closure merges these, so a change derives the records it moved.
    pub(crate) record_certs: memo::Memo<Tid, Arc<crate::per_unit::Certs>>,
    /// What each read thing's certificates name, per commit (`sync::certified`): `sync_bodies`
    /// reads one commit's row.
    pub(crate) certified: crate::sync::certified::Certified,
    /// The evidence derivation over the held set (`evidence::kept`), which `certified` reads.
    pub(crate) evidence: crate::evidence::kept::Kept,
    /// The records each read thing's units carry as certificates (`sync::certblobs`).
    pub(crate) cert_records: crate::sync::certblobs::CertRecords,
    /// `rotation::departures` per thing (`memo`).
    pub(crate) departures: memo::Memo<Tid, Vec<osis_keys::Departure>>,
    /// `rotation::grant_departures` per thing (`memo`).
    pub(crate) grant_departures: memo::Memo<Tid, Vec<osis_keys::Departure>>,
    /// `rotation::blocked_roles_of` per (who, thing, walk) (`memo`).
    pub(crate) blocked_roles: memo::Memo<(Tid, Tid, crate::rotation::Walk), BTreeSet<osis_base::Role>>,
    /// `rotation::rotation_due` per (who, thing, mode, roles kept) (`memo`).
    pub(crate) rotations_due: memo::Memo<(Tid, Tid, crate::rotation::Due, BTreeSet<osis_base::Role>), BTreeSet<osis_base::Role>>,
    /// The holders lacking a box of each thing (`rotation::reseal_candidates`, `memo`): O(roster)
    /// a pass otherwise.
    pub(crate) reseal_scans: memo::Memo<Tid, Vec<(Tid, BTreeSet<osis_base::Role>)>>,
    /// The store's row change count (`Store::row_changes`): what `rollback_to` drops the caches
    /// over the store for.
    pub(crate) store_rows: memo::Changes,
    /// `Core::role_key_epochs` per thing (`memo`).
    pub(crate) role_key_epochs: memo::Memo<Tid, Arc<crate::per_unit::RoleKeyEpochs>>,
    pub(crate) unread_of: memo::Memo<Tid, Arc<crate::per_unit::unread::Unread>>,
    /// The pass place (`sync::held`): one strictly increasing count that both stamps a role
    /// commit's arrival from elsewhere and begins a complete pass, so the two never tie. Never
    /// rolled back; an open takes the highest place stored.
    pub place: u64,
    /// `Engine::wrap_blocked` per (thing, walk) (`memo::Cutoff`), refreshed by `Engine::follow`.
    pub(crate) wrap_blocks: memo::Cutoff<(Tid, crate::rotation::Walk, osis_base::Role), bool>,
    /// `Engine::read_facts` per (unit, commit) (`memo::Cutoff`), refreshed by
    /// `Engine::follow`: a body's judgement moves only when its facts do, not with every write on
    /// its aspects.
    pub(crate) read_facts: memo::Cutoff<(crate::sync::Unit, crate::sync::BodyId), crate::sync::ReadFacts>,
    /// `Engine::sync_bodies` per commit (`memo::Cutoff`), refreshed by `Engine::follow`: each
    /// reader of a commit's bodies (sync read's, `read_facts`) reads one row, not the ~13 reads
    /// of a derivation.
    pub(crate) sync_bodies: memo::Cutoff<CommitId, Arc<crate::sync::Bodies>>,
    /// `Engine::sync_body` per (commit, unit, thing) (`memo::Cutoff`), each of `sync_bodies`'
    /// row, refreshed by `Engine::follow`: a body's reader moves only when that body does, not
    /// when the commit comes to have a body under another unit (an account's certificates,
    /// copied under each unit).
    pub(crate) sync_body_rows: memo::Cutoff<(CommitId, crate::sync::Unit, Option<crate::sync::CopyOf>), Option<crate::sync::BodyMeta>>,
    /// The per-thing facts every commit's bodies and their facts read (`memo::Cutoff`, refreshed
    /// first by `Engine::follow_thing_rows`), beside `State::thing_syncs`: whether a thing's keys
    /// open it (`opens_row`) and a thing's read floor (`read_floor_row`). Each body reads one row
    /// per thing, not the derivation's reads copied into every commit's.
    /// Each row goes with its thing (`unfollow_thing_rows`: the thing whose keys or floor it reads, or a thing its keys open).
    pub(crate) keys_opens: memo::Cutoff<(Tid, Tid), bool>,
    pub(crate) read_floors: memo::Cutoff<Tid, Option<crate::rotation::floors::ReadFloor>>,
    /// (opened thing, thing whose keys open it) of every `keys_opens` row: the rows a thing's leaving takes, found in
    /// O(those) (`unfollow_thing_rows`).
    pub(crate) opens_on: BTreeSet<(Tid, Tid)>,
    /// `Engine::held_fate` per commit (`memo::Cutoff`), refreshed by `Engine::follow`.
    pub(crate) held_fates: memo::Cutoff<CommitId, Option<crate::sync::HeldFate>>,
    /// Page indexes of the cached states kept paged in the store.
    pub pages: HashMap<(Tid, Ak), pages::StatePages>,
    pub detect: bool,
    /// The running transaction called `touch` (`rollback` drops the caches).
    pub dirty: bool,
    /// Pending commits waiting for a record or for deltas, with what their examination read
    /// (`apply::waits`): `settle_outside` leaves out those whose inputs did not change. A cache:
    /// dropped by a rollback that changed anything.
    pub(crate) waits: crate::apply::Waits,
    /// What validity may have changed for since the last `rejudge_all`: things whose timeline
    /// changed, commits whose other inputs changed (void, required roles), or
    /// everything (a rebuild at open).
    pub stale_things: BTreeSet<Tid>,
    /// Parts on `stale_under` by `stale_authors` wait for `rejudge_all` too.
    pub stale_authors: BTreeSet<Tid>,
    /// Whether this node answers removals with addenda (tests: an oracle checking that reads
    /// are a function of the received commits turns it off, `Engine::write_addenda`).
    pub addenda_on: bool,
    pub stale_under: BTreeSet<Tid>,
    /// What the purge requests whose right moved name (`osis_perm::paths::Changed::purges`),
    /// until `rejudge_all` judges the purges they cover again.
    pub purges_moved: BTreeSet<osis_perm::paths::Scope>,
    pub stale_commits: BTreeSet<CommitId>,
    pub stale_all: bool,
    pub events: Events,
    /// States the running transaction wrote (dropped from the cache on rollback).
    pub written: Vec<(Tid, Ak)>,
    /// Tests: let local commits break the writer-side role rules (to test receivers).
    pub skip_writer_rules: bool,
    /// The grant writes signed meanwhile may leave a thing with no untimed admin (`Engine::leaving_adminless`).
    pub(crate) leave_adminless: bool,
    /// Someone may listen to commit changes (`Engine::watch_commits`).
    pub(crate) commits_watched: bool,
    /// Someone may listen to backlinks (`Engine::watch_references`).
    pub(crate) refs_watched: bool,
    /// What `Core::commits_named` noted in the running transaction.
    commits_named: Vec<(Tid, Ak, CommitId)>,
    /// Whether a commit listener is on a thing (`Engine::listen_commits`).
    pub(crate) commit_listeners: Option<CommitListeners>,
    /// Per listened aspect the running transaction rebuilt whole (a validity flip, an un-merge,
    /// a drop), the commits listed there by state before it (`listing::before_rebuild`).
    pub(crate) listed_before: Vec<((Tid, Ak), BTreeSet<CommitId>)>,
    /// Commits with a write a join of the running transaction superseded, on listened aspects
    /// (`listing::listing_moved`).
    pub(crate) killed: Vec<(Tid, Ak, CommitId)>,
    /// Dated aspects whose every part's replaced-at the running transaction may have moved
    /// (`retention::leaving::ToDate`).
    pub(crate) to_date: crate::retention::leaving::ToDate,
    /// The bodies whose replaced-at the running transaction's changes of the held writes may
    /// have moved (`retention::bounds::settle_index`), for `date_due` to row.
    pub(crate) dates_moved: Vec<(Tid, Ak, CommitId)>,
    /// The parts whose leftover the running transaction wrote or removed (`leftover::put`): a
    /// body whose bytes may have changed under an unchanged form, joined again in its aspect's
    /// held writes (`retention::bounds::settle_index`).
    pub(crate) bodies_rewritten: Vec<(Tid, Ak, CommitId)>,
    /// Per aspect, how far the running transaction's changes are in its held writes
    /// (`retention::bounds::settle_index`): the lengths of the commits log and of
    /// `bodies_rewritten` then. Emptied by a rollback (every change is looked at again).
    pub(crate) index_settled: BTreeMap<(Tid, Ak), (usize, usize, usize, usize)>,
    /// The dated aspects on which a join of the running transaction superseded a write
    /// (`retention::mark_killed`): an aspect keeps held writes from its first death
    /// (`retention::bounds::settle_index`).
    pub(crate) died: Vec<(Tid, Ak)>,
    /// How many settles of held writes revived a write (`osis_crdt::Held::take_revived`), ever:
    /// a caller compares it before and after a change (an expiry stripping the state in place).
    pub(crate) revivals: u64,
    /// The commits whose held entries are wanted opened again (`Engine::redeliver_feed`), each
    /// with how many times it was named: sync follows them and lets each go once its entries
    /// opened (`Engine::redelivered`). Not put back by a rollback: naming one a rollback undid
    /// costs a look. A name goes with its commit (forgotten, or dropped from pending while not
    /// applied), so it holds at most one per commit held.
    pub(crate) redeliver: memo::Stamped<CommitId, u64>,
    /// Aspects whose deltas `Engine::commit_forged` replaces by bytes that do not decode.
    pub(crate) forge_bad: BTreeSet<(Tid, Ak)>,
    /// Tests: the running transaction writes states no held body gives (`Engine::damage_index`:
    /// another build's rules), so the rebuild check (`apply::check_rebuilt`) skips it.
    #[cfg(debug_assertions)]
    pub(crate) unchecked_tx: bool,
    /// Debug builds: the aspects valid whole joins or covered drops changed since the rebuild
    /// check last read them (`apply::check_rebuilt`), checked at the end of the engine's history
    /// (`Engine::checked_states`). A copy starts empty: its original checks their shared past.
    #[cfg(debug_assertions)]
    pub(crate) unchecked_states: BTreeSet<(Tid, Ak)>,
    /// Debug builds: the aspects whose history rows a transaction wrote or should have written
    /// since the row check last read them (`retention::leaving::rows_exact`), checked at the end
    /// of the engine's history. A copy starts empty, as for `unchecked_states`.
    #[cfg(debug_assertions)]
    pub(crate) unchecked_rows: BTreeSet<(Tid, Ak)>,
    /// Debug builds: what a load from the commit records read of each role commit's grant writes
    /// (`apply::load`), for `Engine::check_index` to compare with the persisted rows.
    #[cfg(debug_assertions)]
    pub(crate) rebuilt_perm: BTreeMap<CommitId, crate::apply::validity::PermParts>,
    /// Each commit built past the writer's rules, as sent, by ID (`Engine::take_forged`): one
    /// transaction may build more than the commit asked for (a writer's compaction after it).
    pub(crate) forged: BTreeMap<CommitId, Vec<u8>>,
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
    /// Aspects a held valid memory compaction snapshot turned invalid on, whose fresh snapshot
    /// the next `Engine::tick` writes (`apply::memory::resnapshot_fallen`; `next_timer` is now
    /// while any waits).
    pub fallen: BTreeSet<(Tid, Ak)>,
    /// Tests: after each per-entry `secrets.0` ingestion, check that ingesting the whole state
    /// learns nothing more (`apply::atomic::observe_secrets_keys`).
    #[cfg(test)]
    pub check_ingest: bool,
    /// Tests: apply every part decoded whole through the pre-streaming join (`apply::oracle`),
    /// the differential's oracle.
    #[cfg(test)]
    pub whole_apply: bool,
    /// Tests: the streamed apply fails after this many more pieces (`apply::atomic::each_piece`).
    #[cfg(test)]
    pub piece_fault: Option<usize>,
    /// Tests: steps of a kind fail (`Tx::step`).
    #[cfg(test)]
    pub(crate) step_fault: Option<StepFault>,
    /// Tests (osis-sync's too): applying this received commit faults every time, once it ran in
    /// full (`apply::ingest_blob`). Not carried over a reload.
    #[doc(hidden)]
    pub apply_fault: Option<CommitId>,
    /// Tests: a transaction doing this work (`EndFault`) faults at its end, every time, outside
    /// any step (as end work or a round's shared part erring would). Not carried over a reload.
    #[cfg(test)]
    pub(crate) end_fault: Option<EndFault>,
    /// Tests: this transaction did `end_fault`'s work (set where it does, read at its end).
    #[cfg(test)]
    pub(crate) end_fault_due: bool,
    /// The tick's units of work set aside for a fault (`Engine::take_units`): not run again
    /// until the next open, which starts it empty.
    pub(crate) ticks_aside: BTreeSet<crate::retention::TickUnit>,
    /// The running transaction takes one unit alone (`Engine::split_units`; an arrival tried
    /// again after a fault): the commits a thing entering the node closure wakes are left to
    /// the next transaction (`apply::take_due`), so a fault of theirs is theirs alone.
    pub(crate) alone: bool,
    /// Tests: the facts this node's snapshots state, over the true ones (`snapshot::facts_of`).
    #[cfg(test)]
    pub(crate) lie_facts: Option<osis_crdt::Facts>,
    /// Tests: this node's snapshots of this aspect fail with a local error of their own
    /// (`Engine::snapshot`), as one it cannot encode would.
    #[cfg(test)]
    pub(crate) snapshot_fault: Option<(Tid, Ak)>,
    /// Tests: the original's floor this node's edits claim, over the true one (`commit_in`).
    #[cfg(test)]
    pub(crate) lie_floor: Option<u64>,
    /// Tests: boxes this node's next grant writes beside its grantee's (`flows::grants`): a
    /// hostile granter's junk.
    #[cfg(test)]
    pub(crate) junk_boxes: Option<osis_keys::SecretsWrite>,
    /// Tests: this node's `secrets.0` snapshots key every epoch, verified or not
    /// (`apply::keys::vouched_only`): a hostile snapshot writer.
    #[cfg(test)]
    pub(crate) vouch_all: bool,
    /// Per unit, the heads Head answers gave, one per source that answered on a connection up
    /// now (spec/sync-store.md §6 Head: each answerer's word on its own head): step keys claims
    /// are computed at and found by beside this node's own. In memory only.
    pub(crate) heard: memo::Stamped<Tid, Arc<Vec<osis_blob::WireHead>>>,
    /// Claim keys derived for the units of the sync set (`ClaimKeys`). In memory only.
    pub(crate) claim_keys: crate::sync::ClaimKeys,
    /// Entries per claim page this node writes (spec/wire.md §5 Claim pages): `CLAIM_PAGE`, a
    /// smaller power of two in tests (`Engine::set_claim_page`).
    pub(crate) claim_page: usize,
    /// Link keys held by `Engine::hold_link_key` until `drop_link_key` (making a link, a redeem,
    /// bearer use).
    pub(crate) held_link_keys: BTreeMap<Tid, Arc<Identity>>,
    /// No purge-on-replace cover or drop (tests: an oracle holding every body, `Engine::keep_bodies`).
    pub keep_bodies: bool,
    /// The list bound, `MAX_LIST_BYTES` (tests: `Engine::list_bound`): what `receipt::fit` fits a
    /// frontier to and each listing is cut to; a thing list, written inline only, fits the smaller
    /// of it and `CHUNK_THRESHOLD`.
    pub list_bound: usize,
    /// Gone lists changed in this transaction, written at its end (`retention::persist_gone`).
    pub gone_dirty: BTreeSet<(Tid, Ak)>,
    /// Things a minting of arrived while the node held none since the pass in flight began
    /// (`Core::note_brought`), nothing of them forgotten since: a strong newly reaching one pulls
    /// nothing anew (`sync::units::refetch`). Emptied at a pass end (`Engine::settle_needs`); a
    /// thing goes from it once anything of it is forgotten sooner (`retention::forget`: a
    /// release, lost access; `apply::unindex_unreceived`: a commit forgotten whole, its parts
    /// waiting on other things with it; `apply::unreceive_outside`; `apply::carriers::forget`: a
    /// waiting part's last carrier gone). In memory only: an open starts it empty, so a strong then pulls
    /// anew.
    pub brought: BTreeSet<Tid>,
    /// The (context, thing) members entering the node closure since the last transaction's end
    /// (`apply::redeliver_entered`): a held commit missing a part on one that a blob of it opened is
    /// wanted redelivered (a thing kept unread read again enters a read context). `None` until
    /// the first such end, which reads every held commit.
    pub(crate) entered: Option<memo::Feed<Tid>>,
    /// While `Some` (a tick round's expiries): the rebuilds asked, one per aspect, run once
    /// when it ends (`apply::run_batched`).
    pub batched: Option<BTreeMap<(Tid, Ak), Batched>>,
    /// Per aspect undo has checked, which held parts write each position (`undo::touch`).
    pub(crate) touches: crate::undo::touch::Touches,
    /// `Engine::part_keeps` per commit but for the clock (`retention::bounds::commit_bounds`,
    /// `memo`).
    pub(crate) part_bounds: memo::Memo<CommitId, Arc<Vec<(u64, u64)>>>,
    /// The roots each source of a thing links (`Engine::tree_refs`, `memo`).
    pub(crate) tree_roots: memo::Memo<(Tid, tree_refs::Source), Arc<Vec<osis_base::Link>>>,
    /// The things whose count (`State::reach`) was taken since the transaction began: a failed
    /// step or transaction drops theirs (`forget_reach_since`), as it may have read blobs it held.
    pub(crate) reach_log: Vec<Tid>,
    /// At or before the earliest retention timer held (wall ms; `u64::MAX`: none): set by
    /// `tick` and at open, lowered by every timer put (`Engine::timers_due`).
    pub timer_floor: u64,
    /// Things whose `retention^.0` deltas arrived, flipped or dropped this transaction: what their
    /// settings judge is judged again at its end (`retention::settings_changed`).
    pub settings_due: BTreeSet<Tid>,
    /// Commits named by some thing or by none since the last `Core::judge_names` (`Core::name`,
    /// `Core::unname`): judged again by the keep rule there.
    pub names_moved: BTreeSet<CommitId>,
    /// Per thing, the epochs whose secret its record came to hold this transaction (for reading,
    /// or checked), till the pending commits awaiting them are read (`apply::keys::reread_pending`).
    pub learned_due: BTreeMap<Tid, BTreeSet<(osis_base::Role, osis_keys::Epoch)>>,
    /// The commits on durable signal aspects `edits::settle` refolds besides those the changed commits
    /// names: a keep bound passed with no meta changing (`edits::time_passed`).
    pub refold: BTreeSet<(Tid, Ak, CommitId)>,
    /// The units pulled anew (`flows::pull_anew`) since a test peer last took them
    /// (`Engine::take_pulled_anew`; `None`: nothing kept).
    pub pulled_anew: Option<BTreeSet<crate::sync::Unit>>,
    /// Openings of sections not yet written beside their commit (`per_unit::opened`): `ou/` rows
    /// by commit, written with its record (`Tx::put_commit`), read as rows until then; a commit
    /// never held (a relay-only one) is judged on them alone.
    pub openings: BTreeMap<CommitId, crate::per_unit::opened::Rows>,
    /// Aspects (`None`) and commits' parts (`Some`, that change's) a read found a link of whose
    /// blob is not held (`Engine::missed_blob`): the next blob stored re-delivers them to watches
    /// (`Tx::store_blobs`: `Cause::Fetched`, `Event::Commits`). Bounded by the aspects and entries
    /// held. A link whose blob never comes stays noted while a watch re-reads it, so each blob
    /// stored costs a re-read of the watched aspects and entries holding one (an aspect's re-read
    /// already costs its size).
    pub missed: BTreeSet<(Tid, Ak, Option<CommitId>)>,
    /// `Engine::delta_live` per delta (`memo`).
    pub(crate) live_bodies: memo::Memo<(CommitId, Tid, Ak), bool>,
    /// `Engine::piece_below` per piece link (`memo`): a node's links, decoded once while held.
    pub(crate) pieces_below: memo::Memo<crate::sync::PieceLink, Option<Arc<Vec<crate::sync::PieceLink>>>>,
    /// `Engine::piece_roots` per (commit, parts) (`memo`): a body's links, decoded once while held.
    pub(crate) piece_roots: memo::Memo<(CommitId, crate::sync::PartSet), Arc<Vec<crate::sync::PieceLink>>>,
    /// Aspect rebuilds run (`apply::rebuild`). Tests: what a validity change costs.
    pub rebuilds: u64,
    /// Stored commit records and their parts, decoded once per write of the record
    /// (`decoded::DecodedCommits`).
    pub(crate) decoded: decoded::DecodedCommits,
    /// The running transaction is a memory one (`Tx::set_memory`).
    pub memory_tx: bool,
    /// The blob waits: kept walks of what waiting commits lack, indexed by blob (`walks::Walks`).
    pub(crate) walks: crate::apply::walks::Walks,
    /// `Engine::unit_head` per thing (`memo`).
    pub(crate) unit_heads: memo::Memo<Tid, Option<crate::sync::UnitHead>>,
    /// The view of every thing's readings (`Engine::readings`, `memo`).
    pub(crate) readings: memo::Memo<(), Arc<crate::sides::Readings>>,
    /// The sync set per unit (`sync::rows`), followed per thing.
    pub(crate) sync_rows: crate::sync::rows::SyncRows,
    /// `Engine::pass_wanted` per unit asked (`memo::Cutoff`), refreshed by `follow`.
    pub(crate) pass_wanted: memo::Cutoff<crate::sync::Unit, Option<u64>>,
    /// `Engine::read_thing` per unit asked (`memo::Cutoff`), refreshed by `follow` and
    /// before the memos reading it.
    pub(crate) read_things: memo::Cutoff<crate::sync::Unit, Option<Tid>>,
    /// `Engine::own_commits` per unit asked, followed per candidate (`sync::own`).
    pub(crate) own_commits: crate::sync::own::OwnCommits,
    /// `Engine::held_links` (`memo`).
    pub(crate) links: memo::Memo<(), std::sync::Arc<Vec<crate::flows::HeldLink>>>,
    /// `Engine::caught_up` per sync unit (`memo`).
    pub(crate) caught_up: memo::Memo<Tid, bool>,
    /// The follower of the node closure's out-lists (`sync::units::settle`).
    pub(crate) closure_follow: crate::sync::units::Follow,
    /// `Engine::sync_unit` per thing (`memo`).
    pub(crate) unit_of: memo::Memo<Tid, Arc<BTreeSet<Tid>>>,
    /// This node's node root (spec/sync-set.md §1), from its first start (`records::NODE_ROOT`).
    pub(crate) node_root: Option<Tid>,
    /// The things the running transaction's own commits made or wrote, each held at its end as
    /// it says (spec/sync-set.md §2 Writing, Minting a thing).
    pub(crate) wrote_on: Vec<Written>,
    /// Sync units the handle reads and writes at another node (`osis` sources): what is here of them
    /// may be behind, syncing or not (`readable_by`). `Engine::set_sourced` sets it.
    pub(crate) sourced_elsewhere: Arc<BTreeSet<Tid>>,
    /// The scopes of those kept units, per thing the ones holding it (`Engine::follow_kept_scopes`).
    pub(crate) kept_scopes: crate::sync::KeptScopes,
}

impl Core {
    /// Whether a table acting at a transaction's end may give a key now (`Verdicts::may_be_due`):
    /// a move between transactions (`Engine::moved_between`) then owes a transaction. The pend
    /// and loose records tables act outside one (`Engine::settle_outside`).
    pub(crate) fn tables_may_be_due(&self) -> bool {
        fn due<T>(t: &Option<T>, f: impl Fn(&T) -> bool) -> bool {
            t.as_ref().is_some_and(f)
        }
        due(&self.drops, |t| t.may_be_due())
            || due(&self.handed, |t| t.may_be_due())
            || due(&self.reach_table, |t| t.may_be_due())
            || due(&self.freed, |t| t.may_be_due())
            || due(&self.resnapshots, |t| t.may_be_due())
            || due(&self.asks, |t| t.may_be_due())
            || due(&self.needed, |t| t.may_be_due())
            || due(&self.forgotten, |t| t.may_be_due())
            || due(&self.names, |t| t.may_be_due())
            || due(&self.may_write, |t| t.may_be_due())
            || due(&self.none, |t| t.may_be_due())
            || due(&self.leaving, |t| t.may_be_due())
            || due(&self.kept_refs, |t| t.may_be_due())
            || due(&self.carriers, |t| t.may_be_due())
    }

    /// Tests only (`Engine::test_copy`): this state for a copy of the node, inside a
    /// world copy (`osis_base::copying`). Commit listeners are not copied (their owner listens
    /// again); event subscribers neither (`Events`).
    pub(crate) fn test_copy(&self) -> Core {
        let mut c = self.clone();
        c.commit_listeners = None;
        #[cfg(debug_assertions)]
        c.unchecked_states.clear();
        #[cfg(debug_assertions)]
        c.unchecked_rows.clear();
        c
    }
}

impl crate::engine::State {
    /// The held commits with a delta on `t`, by author.
    pub fn on_thing(&self, t: &Tid) -> impl Iterator<Item = CommitId> + '_ {
        run_of(&self.ix.by_thing, *t).flat_map(|(_, s)| s.iter().copied())
    }

    /// The held commits acting for `thing` by another author (a range of `by_acting`).
    pub fn acting_for(&self, thing: &Tid) -> impl Iterator<Item = CommitId> + '_ {
        run_of(&self.ix.by_acting, *thing).flat_map(|(_, s)| s.iter().copied())
    }

    /// Whether `t` exists here: its record is held and it has not been destroyed. What may read a thing
    /// asks this; what judges commits on it asks `created`, a record being identity.
    pub fn exists(&self, t: &Tid) -> bool {
        self.created(t).is_some() && !self.destroyed(t)
    }

    /// The walk over the held set (`held::Timelines`), the one way to read it. Every change of
    /// the held set is given to it before the change returns (`update_timelines`; a batch
    /// operation gives its changes at its end and reads no walk before): no read sees it behind.
    pub fn timelines(&self) -> &held::Timelines {
        debug_assert!(!self.ix.held.is_touched(), "the walk read behind the held set");
        &self.timelines
    }

    /// This node's tid: its node thing, which it writes as and holds roles as
    /// (spec/permissions.md §1.2, own things).
    pub(crate) fn tid(&self) -> Tid {
        self.id.tid()
    }

    /// Held valid keyset `e` of role `r` of thing `m` (spec/keys.md §5, Held keyset): a valid
    /// body of it noted (`Indexes::keysets`), with the lowerings it carries and the left-out
    /// causes it records held here (`keyset_names_held`): until then it counts as not arrived, so
    /// nothing seals to it, finds a box stale by it, or descends through it, and its own epoch
    /// is not established (`rotation::members::set_waiting`).
    pub(crate) fn keyset(&self, m: &Tid, r: osis_base::Role, e: &osis_crypto::Epoch) -> Option<&HeldKeyset> {
        let k = (*m, r, *e);
        self.ix.keysets.get(&k).filter(|v| self.keyset_names_held(v))
    }

    /// Whether keyset `k` of role `r` of holder `m`, named by a box of a thing, is
    /// taken in here for what names it (spec/keys.md §5, Held keyset): held valid, held
    /// invalid (its box is stale), or newer than no keyset of `m` of role `r` held (no older
    /// keyset here to seal `m` at in its place: a derived epoch, which no keyset writes, among
    /// them).
    ///
    /// Invariant: a node holding a box naming a keyset of `m` it lacks never seals `m` at an older
    /// keyset on its strength (spec/keys.md §12 Carried): the part waits until the keyset
    /// arrives. Who writes the inputs: the box's writer names the keyset; a
    /// keyset that never comes stalls only that writer's part.
    pub(crate) fn named_held(&self, m: &Tid, r: osis_base::Role, k: &osis_crypto::Epoch) -> bool {
        self.keyset(m, r, k).is_some() || (self.keyset_invalid(m, r, k) && !self.invalid_names_defeated(m, r, k)) || !self.keysets_of(m).any(|(x, e, _)| x == r && e.n() < k.n())
    }

    /// The boxes held valid `secrets.0` bodies of thing `a` put, by epoch and writing commit
    /// (`Indexes::sealed`).
    pub(crate) fn sealed_noted(&self, a: &Tid) -> impl Iterator<Item = ((osis_base::Role, osis_crypto::Epoch, CommitId), &SealedAt)> {
        self.ix.sealed.run(thing_run(a), (*a, CommitId([0; 32]), osis_base::Role::Sync, osis_crypto::Epoch::ZERO)..).take_while(move |(k, _)| k.0 == *a).map(|(k, v)| ((k.2, k.3, k.1), v))
    }

    /// The boxes held valid `secrets.0` bodies of thing `a` put by commit `c`'s write, by role
    /// and epoch (`Indexes::sealed`).
    pub(crate) fn sealed_by(&self, a: &Tid, c: &CommitId) -> impl Iterator<Item = ((osis_base::Role, osis_crypto::Epoch), &SealedAt)> {
        let (a, c) = (*a, *c);
        self.ix.sealed.run(thing_run(&a), (a, c, osis_base::Role::Sync, osis_crypto::Epoch::ZERO)..).take_while(move |(k, _)| k.0 == a && k.1 == c).map(|(k, v)| ((k.2, k.3), v))
    }

    /// Whether thing `a`'s `secrets.0` state holds a box at an epoch of `r` (`Indexes::boxed`).
    pub(crate) fn boxes_role(&self, a: &Tid, r: osis_base::Role) -> bool {
        self.ix.boxed.run(thing_run(a), (*a, r, osis_crypto::Epoch::ZERO, CommitId([0; 32]))..).next().is_some_and(|(k, _)| k.0 == *a && k.1 == r)
    }

    /// Whether this node holds what keyset `v` names (spec/keys.md §5, Held keyset): the grant
    /// writes of each commit it carries (`HeldKeyset::lowerings`), and each cause its left-out
    /// records record (`cause_held`).
    ///
    /// Invariant: a keyset is taken in only with the commits its judgement rests on, so a node
    /// never reads a record void for want of its cause, and a rotation copies only records whose
    /// causes it holds (`members::records_at`). Who writes the inputs: the keyset's writers; a
    /// cause or lowering nobody holds keeps only that keyset from arriving.
    ///
    /// A carried commit holding a defeated lowering counts as not held (spec/validity.md §5.4):
    /// a keyset made knowing a lowering this node's side does not apply is the other side's, and
    /// waits with all that names it, so nothing here seals to it, encrypts under its epoch or
    /// takes in a write naming that epoch. The defeated set is the walk's output alone (who
    /// writes it: this node's reading of held grant writes and its trust set), so exclusion
    /// never feeds the walk.
    fn keyset_names_held(&self, v: &HeldKeyset) -> bool {
        v.lowerings.iter().all(|c| self.ix.held.grant_commit(c).is_some() && !self.ix.defeated.contains(c)) && v.left_out.values().flat_map(|xs| xs.values()).flatten().all(|c| self.cause_held(c))
    }

    /// Whether keyset `e` of role `r` of `m` is held invalid (spec/keys.md §5, Held keyset): an
    /// invalid body writes it and no valid one does.
    pub(crate) fn keyset_invalid(&self, m: &Tid, r: osis_base::Role, e: &osis_crypto::Epoch) -> bool {
        let k = (*m, r, *e);
        !self.ix.keysets.contains_key(&k) && self.ix.keysets_invalid.contains_key(&k)
    }

    /// Whether keyset `k` of role `r` of `m`, held invalid, names a lowering this node's reading
    /// defeats (`Indexes::keysets_invalid_names`): the other side's keyset of a forked holder,
    /// invalid here as its rotator was removed on this side. Not taken in (spec/validity.md §5.4),
    /// so a grant boxing there is not taken in for keys and an epoch boxing there waits.
    fn invalid_names_defeated(&self, m: &Tid, r: osis_base::Role, k: &osis_crypto::Epoch) -> bool {
        self.ix.keysets_invalid_names.get(&(*m, r, *k)).is_some_and(|cs| cs.iter().any(|c| self.ix.defeated.contains(c)))
    }

    /// The held valid keysets of thing `m`: (role, epoch, what is held of it) (`keyset`).
    pub(crate) fn keysets_of(&self, m: &Tid) -> impl Iterator<Item = (osis_base::Role, osis_crypto::Epoch, &HeldKeyset)> {
        self.keysets_noted(m).filter(|(_, _, v)| self.keyset_names_held(v))
    }

    /// The compaction snapshots held of aspect `k`, by (`ts`, ID) (`Indexes::snapshots`).
    pub fn held_snapshots<'a>(&'a self, k: &(Tid, Ak)) -> impl DoubleEndedIterator<Item = &'a HeldSnapshot> + use<'a> {
        self.ix.snapshots.get(k).into_iter().flat_map(|i| i.values())
    }

    /// Whether minting `ai` of `c` is gone or dropped by a purge or the destruction.
    pub(crate) fn minting_gone(&self, c: &CommitId, ai: usize) -> bool {
        let Some(m) = self.ix.commits.get(c) else { return false };
        crate::retention::is_gone(self, c, ai) || m.dropped(ai).is_some_and(|d| matches!(d.why, DropFor::Other | DropFor::Destroyed))
    }

    /// Whether `t` is an own thing of this node (spec/permissions.md §1.2 Own things): its node thing,
    /// a held link key.
    pub(crate) fn is_own(&self, t: &Tid) -> bool {
        *t == self.tid() || self.link_keys.contains_key(t)
    }

    /// Every keyset of thing `m` a valid body of which is noted (`Indexes::keysets`), held or not.
    /// The rotator of epoch `e` of role `r` of `a` (spec/keys.md §1 Epochs and keysets): the
    /// author of its rotation commit (`Indexes::epoch_intro`), by the commit's header where held,
    /// else as a held `keys.0` compaction snapshot's `Absorbed` names it. `None`: no record, or
    /// neither held.
    pub(crate) fn rotator(&self, a: &Tid, r: osis_base::Role, e: &osis_crypto::Epoch) -> Option<Tid> {
        let c = self.ix.epoch_intro.get(&(*a, r, *e))?.commit;
        if let Some(m) = self.ix.commits.get(&c) {
            return Some(m.view.author);
        }
        let ak = Ak::new("keys.0").ok()?;
        self.held_snapshots(&(*a, ak)).find_map(|x| x.3.iter().find(|(id, _)| *id == c).map(|x| x.1))
    }

    pub(crate) fn keysets_noted(&self, m: &Tid) -> impl Iterator<Item = (osis_base::Role, osis_crypto::Epoch, &HeldKeyset)> {
        self.ix.keysets.run(thing_run(m), (*m, osis_base::Role::Sync, osis_crypto::Epoch::ZERO)..).take_while(move |(k, _)| k.0 == *m).map(|(k, v)| (k.1, k.2, v))
    }

    /// Whether this node holds left-out cause `c` (spec/keys.md §12, Left out; Carried): its
    /// grant writes (a departure's or a grant's), or a `keys.0` part of it (a rotation commit's);
    /// one holding a defeated lowering counts as not held (spec/validity.md §5.4).
    pub(crate) fn cause_held(&self, c: &CommitId) -> bool {
        if self.ix.defeated.contains(c) {
            return false;
        }
        self.ix.held.grant_commit(c).is_some() || self.ix.commits.get(c).is_some_and(|m| m.view.aspects.iter().enumerate().any(|(ai, a)| a.ak.as_str() == "keys.0" && (m.holds(ai) || m.is_dropped(ai))))
    }

    /// The held mintings of `t`: its `created.0` deltas, each `(commit, delta index)`.
    pub(crate) fn mintings<'s>(&'s self, t: &Tid) -> impl Iterator<Item = (CommitId, usize)> + 's {
        let ak = Ak::new(osis_commit::retention::CREATED).ok();
        let held = ak.as_ref().and_then(|ak| self.ix.by_aspect.get(&(*t, ak.clone())));
        let t = *t;
        held.into_iter().flatten().filter_map(move |(_, c)| Some((*c, self.ix.commits.get(c)?.aspect(&t, ak.as_ref()?)?)))
    }

    /// Whether `t` is destroyed: a minting of it was held (`mintings`), and each is gone
    /// or dropped by a purge or the destruction (`retention::destroy`). One missing may yet come. A thing never held is unknown, not destroyed.
    pub fn destroyed(&self, t: &Tid) -> bool {
        let mut any = false;
        self.mintings(t).all(|(c, ai)| {
            any = true;
            self.minting_gone(&c, ai)
        }) && any
    }

    /// The held aspects of `t` and their commits (a range of `by_aspect`).
    pub fn aspects_of(&self, t: &Tid) -> impl Iterator<Item = (&(Tid, Ak), Places<'_>)> {
        let t = *t;
        self.ix.by_aspect.range((t, Ak::MIN)..).take_while(move |((x, _), _)| *x == t)
    }
}


/// (thing, role, epoch) -> the commit that introduced it: (ts, commit ID).
pub(crate) type EpochIntro = JMap<(Tid, osis_base::Role, osis_crypto::Epoch), Intro>;

/// An epoch's rotation commit as its record in the `keys.0` state names it
/// (`apply::keys::refresh_intro`, spec/keys.md §1 Epochs and keysets): the commit and, where the
/// record carries its creation stamp (a snapshot's copy), its `ts`. A function of the state
/// alone; its author, the epoch's rotator, is read apart (`State::rotator`), and its `ts` from
/// its header where held. Ordered earliest first, a known `ts` first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Intro {
    pub ts: Option<Ts>,
    pub commit: CommitId,
}

impl Intro {
    fn order(&self) -> (bool, Option<Ts>, CommitId) {
        (self.ts.is_none(), self.ts, self.commit)
    }
}

impl PartialOrd for Intro {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Intro {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.order().cmp(&o.order())
    }
}

impl Core {
    /// Commit `c`'s held entries are wanted opened again (`Engine::redeliver_feed`): named anew,
    /// so a follower reading an earlier naming does not let it go (`Engine::redelivered`).
    pub(crate) fn name_redeliver(&mut self, c: CommitId) {
        self.redeliver.update_fed(c, |n| Some(n.map_or(0, |n| n.wrapping_add(1))));
    }

    /// The held durable commits with a delta on `k` (`by_aspect` without memory commits).
    pub fn durable_on<'a>(&'a self, k: &(Tid, Ak)) -> impl Iterator<Item = CommitId> + 'a {
        self.ix.by_aspect.get(k).into_iter().flatten().map(|x| x.1).filter(|c| !self.ix.commits.get(c).is_some_and(|m| m.view.memory))
    }

    /// The held commits of either class with a delta on `k`.
    pub fn held_on<'a>(&'a self, k: &(Tid, Ak)) -> impl Iterator<Item = CommitId> + 'a {
        self.ix.by_aspect.get(k).into_iter().flatten().map(|x| x.1)
    }

    /// Sets whether the held commits `ids`, and what they read through, are kept beside what
    /// their other parts give (`Meta::gives`): some pass of the walk applies a grant write of one
    /// (a dropped lowering's drops stand, and a verdict reached in a pass stands past it), one is the
    /// contested write of a dispute told here (`sides`), kept on either side so the node can list
    /// the dispute and offer the choice (spec/validity.md §5.2 Sides), a held valid keyset or
    /// left-out record names one (`Indexes::named_on`: a carried lowering or a cause, whatever its
    /// own verdict), or a held role commit kept reads its grant writes through an entry it
    /// created (`Indexes::read_by`). Every other grant write of the other side gives nothing here.
    ///
    /// Invariant: what gives is the least set closed under what its kept grant writes are read
    /// through and what its held keysets and left-out records name, so a reader logging what
    /// gives logs all that a node pulling it needs to read those writes and take in those
    /// keysets (spec/validity.md §4 What gives; spec/sync-judgement.md §3 may-hold; spec/keys.md
    /// §5 Held keyset, Taken in for keys), and reads naming each other give nothing of
    /// themselves (a session writer can reset an entry of its own it has yet to write). Every
    /// role commit brought is held whole whatever it gives. A name keeps a commit only while a
    /// valid body naming it is held. Its inputs: the walk over held signed commits, the entries
    /// held role commits create and reset, the names of held valid `keys.0` bodies, and the
    /// sides, local and carried by nothing on the wire. Its cost: what `ids` read through,
    /// transitively, and their readers.
    pub(crate) fn judge_gives(&mut self, ids: impl IntoIterator<Item = CommitId>) {
        // only a commit `ids` read through can move with them: a reader outside stays as it is
        let mut down = BTreeSet::new();
        let mut todo: Vec<CommitId> = ids.into_iter().collect();
        while let Some(c) = todo.pop() {
            if self.ix.commits.get(&c).is_some() && down.insert(c) {
                todo.extend(self.ix.reads_from.get(&c).into_iter().flatten().copied());
            }
        }
        let own = |core: &Core, c: &CommitId| core.sides.names(c) || core.ix.named_on.contains_key(c) || core.timelines.role_commit(c).is_some_and(|rc| (0..rc.ops.len()).any(|i| core.timelines.gives(&osis_perm::WriteId(*c, i as u32))));
        let readers = |core: &Core, c: &CommitId| core.ix.read_by.get(c).into_iter().flatten().copied().collect::<Vec<_>>();
        let outside = |core: &Core, y: &CommitId| !down.contains(y) && core.ix.commits.get(y).is_some_and(|m| m.gives());
        // the least fixed point over `down`, from what gives there by itself or by a reader outside
        let mut gives = BTreeSet::new();
        let mut todo: Vec<CommitId> = down.iter().filter(|c| self.ix.commits.get(c).is_some_and(|m| m.parts_give()) || own(self, c) || readers(self, c).iter().any(|y| outside(self, y))).copied().collect();
        while let Some(c) = todo.pop() {
            if gives.insert(c) {
                todo.extend(self.ix.reads_from.get(&c).into_iter().flatten().filter(|x| down.contains(*x)).copied());
            }
        }
        for c in &down {
            let g = own(self, c) || readers(self, c).iter().any(|y| gives.contains(y) || outside(self, y));
            if self.ix.commits.get(c).is_some() {
                self.ix.commits.update(c, |m| m.set_kept(g));
            }
        }
    }

    /// Notes that thing `a` names commit `c` (`Indexes::names_on`), judged again at
    /// `judge_names` if no thing named it.
    pub(crate) fn name(&mut self, a: Tid, c: CommitId) {
        if self.ix.names_on.insert(a, c) {
            if !self.ix.named_on.contains_key(&c) {
                self.names_moved.insert(c);
            }
            self.ix.named_on.insert(c, a);
        }
    }

    /// Forgets every commit thing `a` names (`apply::keys::rebuild_keysets` notes them again);
    /// one no thing names any more is judged again at `judge_names`.
    pub(crate) fn unname(&mut self, a: &Tid) {
        let cs: Vec<CommitId> = self.ix.names_on.get(a).into_iter().flatten().copied().collect();
        for c in cs {
            self.ix.names_on.remove(a, &c);
            self.ix.named_on.remove(&c, a);
            if !self.ix.named_on.contains_key(&c) {
                self.names_moved.insert(c);
            }
        }
    }

    /// Judges again by the keep rule the commits whose naming moved (`judge_gives`).
    pub(crate) fn judge_names(&mut self) {
        let moved = std::mem::take(&mut self.names_moved);
        self.judge_gives(moved);
    }

    /// Notes what a timeline update changed (`osis_perm::Changed`): a role at any point moves
    /// only for those upstream of a changed grant's holder or a new record, and only down from
    /// its target or that record; what is below a new record has a new record chain.
    pub(crate) fn timelines_changed(&mut self, c: osis_perm::Changed) {
        // the removals whose gathering it may move are due again for addenda; a grant write that
        // is new or whose status moved is judged again with its commit's other parts: a
        // may-grant grant's boxes rest on how it applies (`validity::Judge::by_path`)
        crate::flows::addenda::note_changed(self, &c);
        let commits: BTreeSet<CommitId> = c.ops.iter().map(|w| w.0).collect();
        self.judge_gives(commits.iter().copied());
        self.stale_commits.extend(commits);
        // an un-making whose status moved: its body joins `actor.0` where the walk applies it
        // (`validity::Judge::by_path`)
        let unmakings: Vec<CommitId> = c.walk.parts.iter().filter(|w| self.ix.commits.get(&w.0).and_then(|m| m.header.aspects.get(w.1 as usize)).is_some_and(|a| crate::apply::validity::unmaking(self, &w.0, a))).map(|w| w.0).collect();
        self.stale_commits.extend(unmakings);
        // the deltas the walk's change reaches (`osis_perm::paths::Changed`)
        self.stale_commits.extend(c.reached.iter().map(|w| w.0));
        let below = self.ix.held.below(&c.created);
        self.stale_things.extend(below);
        let holders: BTreeSet<Tid> = c.grants().map(|p| p.0).chain(c.created.iter().copied()).collect();
        let targets: BTreeSet<Tid> = c.grants().map(|p| p.1).chain(c.created.iter().copied()).collect();
        let moved = self.ix.held.upstream(&holders);
        let under = self.ix.held.reach(&targets);
        // a role moved there, this node's maybe: an aspect weighed while this node could not
        // write it a weighing (`compact::Trigger::wake`)
        for t in &under {
            self.compaction.wake(t);
        }
        // what rests on a thing's roles besides validity (`rejudge_once` reads it for purges)
        self.stale_authors.extend(moved);
        self.stale_under.extend(under);
        // purge requests whose right moved: the deltas each names (`retention::rejudge_purges`)
        self.purges_moved.extend(c.walk.purges.iter().cloned());
    }

    /// The commits of `index` (by (thing, author)) on `under` by `authors`: O(the things and their
    /// authors), not their product.
    fn by_authors<'a>(index: &'a JSetMap<(Tid, Tid), CommitId>, under: &'a BTreeSet<Tid>, authors: &'a BTreeSet<Tid>) -> impl Iterator<Item = CommitId> + 'a {
        under.iter().flat_map(move |t| run_of(index, *t).filter(|(a, _)| authors.contains(a)).flat_map(|(_, s)| s.iter().copied()))
    }

    /// The commits on `under` by `authors` (`rejudge_once`), and those acting for one of `under`.
    pub(crate) fn authored_under<'a>(&'a self, under: &'a BTreeSet<Tid>, authors: &'a BTreeSet<Tid>) -> impl Iterator<Item = CommitId> + 'a {
        Self::by_authors(&self.ix.by_thing, under, authors)
    }

    /// Every keyset of thing `m` an invalid `keys.0` body writes (`Indexes::keysets_invalid`).
    /// Every (commit, holder) of thing `a` a left-out record is noted for (`Indexes::out_causes`).
    pub(crate) fn out_noted(&self, a: &Tid) -> impl Iterator<Item = (CommitId, Tid)> {
        self.ix.out_causes.run(thing_run(a), (*a, CommitId([0; 32]), Tid::from_bytes([0; osis_base::format::TID_LEN]))..).take_while(move |(k, _)| k.0 == *a).map(|(k, _)| (k.1, k.2))
    }

    pub(crate) fn keysets_invalid_noted(&self, m: &Tid) -> impl Iterator<Item = (osis_base::Role, osis_crypto::Epoch, maps::Members<'_, (Tid, osis_base::Role, osis_crypto::Epoch), CommitId>)> {
        self.ix.keysets_invalid.run(thing_run(m), (*m, osis_base::Role::Sync, osis_crypto::Epoch::ZERO)..).take_while(move |(k, _)| k.0 == *m).map(|(k, v)| (k.1, k.2, v))
    }


    /// The boxes of thing `a`'s `secrets.0` state, by epoch and writing commit (`Indexes::boxed`).
    pub(crate) fn boxed_noted(&self, a: &Tid) -> impl Iterator<Item = ((osis_base::Role, osis_crypto::Epoch, CommitId), &SealedAt)> {
        self.ix.boxed.run(thing_run(a), (*a, osis_base::Role::Sync, osis_crypto::Epoch::ZERO, CommitId([0; 32]))..).take_while(move |(k, _)| k.0 == *a).map(|(k, v)| ((k.1, k.2, k.3), v))
    }

    /// The boxes of thing `a`'s `secrets.0` state at epoch `e` of role `r`, by writing commit
    /// (`Indexes::boxed`).
    pub(crate) fn boxed_at(&self, a: &Tid, r: osis_base::Role, e: &osis_crypto::Epoch) -> impl Iterator<Item = (CommitId, &SealedAt)> {
        let (a, e) = (*a, *e);
        self.ix.boxed.run(thing_run(&a), (a, r, e, CommitId([0; 32]))..).take_while(move |(k, _)| k.0 == a && k.1 == r && k.2 == e).map(|(k, v)| (k.3, v))
    }


    /// Every sync epoch of thing `a` a valid `keys.0` body puts a step entry at (`Indexes::steps`).
    pub(crate) fn steps_noted(&self, a: &Tid) -> impl Iterator<Item = (osis_crypto::Epoch, maps::Members<'_, (Tid, osis_crypto::Epoch), StepEntry>)> {
        self.ix.steps.run(thing_run(a), (*a, osis_crypto::Epoch::ZERO)..).take_while(move |(k, _)| k.0 == *a).map(|(k, v)| (k.1, v))
    }

    /// Bounds the clock (`Clock::bound`) at the first time after now that a grant's `until` or a
    /// role commit's `ts` falls due on what reaches `things`: until then the clock alone moves
    /// no role on them, so the roles at now a judgement reads while the guard lives
    /// (`Core::now`) hold to it. Read by the grants on each thing and what holds a role on it
    /// (`Timelines::roles_on`, `on`), so a change elsewhere in their components moves nothing
    /// here.
    pub fn bound_to_horizon(&self, things: impl Iterator<Item = Tid>) -> osis_base::memo::Bound {
        self.time.bound(|now| self.horizon_at(now, things))
    }

    /// `bound_to_horizon`'s deadline, after `now`.
    fn horizon_at(&self, now: u64, things: impl Iterator<Item = Tid>) -> Option<u64> {
        let at = osis_perm::At::now(osis_base::Ts::make(Time(now), 0).unwrap_or_default());
        let mut seen: BTreeSet<Tid> = BTreeSet::new();
        let mut out: Option<u64> = None;
        let mut later = |t: u64| {
            if t > now {
                out = Some(out.map_or(t, |x| x.min(t)));
            }
        };
        for t in things {
            let up = self.timelines().roles_on(&t, at, &BTreeSet::new());
            for x in std::iter::once(t).chain(up.keys().copied()) {
                if !seen.insert(x) {
                    continue;
                }
                let Some(on) = self.timelines().on(&x) else { continue };
                for (_, e) in on.holders() {
                    if let Some(u) = e.until {
                        later(u.0);
                    }
                }
                for (mc, _) in on.applied() {
                    later(mc.ts.wall_ms().0);
                }
            }
        }
        out
    }

    /// Whether `t` takes writes here: it exists and a minting of it is held. A node that learned
    /// a thing's record raw (a record blob) cannot tell it was destroyed, and a write there would
    /// be one every node that saw the destruction ignores.
    pub fn writable(&self, t: &Tid) -> bool {
        self.exists(t) && self.mintings(t).next().is_some()
    }

    /// A minting of `t` arriving, not indexed yet: where the node holds none, nothing of `t` was
    /// forgotten (content on a thing counts as never received only while a minting of it is
    /// held, and forgetting keeps that commit known while a part of it may still bring the thing
    /// in), nor is before the pass in flight ends (content waiting on it counts as never received
    /// once that pass ends, spec/commits.md §4 Outside the node closure) unless it is forgotten
    /// sooner (a release, lost access), so `t` is `brought` until then (spec/sync-judgement.md §4
    /// Dropped bodies). Not judged on the arriving commit: a minting needs no authority, and any
    /// writer may mint a held thing again; one held already brings nothing.
    pub(crate) fn note_brought(&mut self, t: Tid) {
        if self.mintings(&t).next().is_none() {
            self.brought.insert(t);
        }
    }

    /// The first of `ids` the walk reads behind the index (`held::Timelines::behind`), uncounted.
    #[cfg(debug_assertions)]
    pub(crate) fn walk_behind<'a>(&self, ids: impl Iterator<Item = &'a CommitId>) -> Option<CommitId> {
        osis_base::costs::paused(|| osis_perm::uncounted(|| memo::unrecorded(|| self.timelines.behind(self, ids))))
    }

    /// The walk to change in place (`sides`), brought up to the held set first.
    pub(crate) fn timelines_mut(&mut self) -> &mut held::Timelines {
        self.update_timelines();
        &mut self.timelines
    }

    /// Gives the walk the held set's changes since it last took them: what moved, or `None`
    /// when nothing was touched.
    fn walk_held(&mut self) -> Option<osis_perm::Changed> {
        if !self.ix.held.is_touched() {
            return None;
        }
        let touched = self.ix.held.take_touched();
        let commits = self.ix.held.take_touched_commits();
        let mut tl = std::mem::take(&mut self.timelines);
        let changed = tl.update(&*self, &commits, &touched);
        self.timelines = tl;
        Some(changed)
    }

    /// Brings the walk up to the held set; what moved in it waits for `rejudge_all`.
    pub fn update_timelines(&mut self) {
        let _s = osis_base::costs::span("timelines");
        if let Some(changed) = self.walk_held() {
            let detect = self.detect.then(|| changed.clone());
            self.timelines_changed(changed);
            if let Some(c) = detect {
                crate::sides::after_update(self, &c);
            }
        }
    }

    /// Whether some validity waits for `rejudge_all`.
    pub fn stale(&self) -> bool {
        self.stale_all || !self.stale_things.is_empty() || !self.stale_commits.is_empty() || !self.stale_authors.is_empty()
    }

    /// Notes that the running transaction writes the state of `k` (evicted on rollback).
    pub fn wrote(&mut self, k: (Tid, Ak)) {
        self.written.push(k);
    }

    /// Notes that the running transaction changes the indexes or a state (drops derived caches).
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    /// The running transaction committed: what it changed is forgotten.
    fn committed(&mut self) {
        self.closure_follow.committed();
        self.ix.commit();
        self.schemas.commit();
        self.sides.commit();
        self.waits.retake_committed();
        self.written.clear();
        self.reach_log.clear();
        self.walks.committed();
        self.dirty = false;
    }

    /// Drops the count of every thing counted since `n` (`reach_log`): what it read of a blob a
    /// failed step or transaction held is read anew.
    pub(crate) fn forget_reach_since(&mut self, n: usize) {
        for t in self.reach_log.split_off(n.min(self.reach_log.len())) {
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
            timelines: self.timelines.mark(),
            sides: self.sides.clone(),
            schemas: self.schemas.clone(),
            written: self.written.len(),
            events: self.events.queued(),
            commits_named: self.commits_named.len(),
            listed_before: self.listed_before.len(),
            killed: self.killed.len(),
            to_date: self.to_date.len(),
            dates_moved: self.dates_moved.len(),
            bodies_rewritten: self.bodies_rewritten.len(),
            died: self.died.len(),
            wrote_on: self.wrote_on.len(),
            stale: (self.stale_things.clone(), self.stale_authors.clone(), self.stale_under.clone(), self.stale_commits.clone(), self.stale_all),
            batched: self.batched.clone(),
            fallen: self.fallen.clone(),
            memory_tx: self.memory_tx,
            dirty: self.dirty,
            records: self.store_rows.get(),
            reached: self.reach_log.len(),
            walked: self.walks.mark(),
        }
    }

    /// Whether anything stored or indexed changed since `m` (what `rollback_to` drops every cache
    /// for).
    fn changed_since(&mut self, m: &CoreMark) -> bool {
        // a record written alone (`put_commit`, `leftover::put`) changes no index: its stamp says
        self.dirty || self.written.len() > m.written || self.ix.writes() != m.ix.writes() || self.store_rows.get() != m.records
    }

    /// What `rollback_to` would restore that moved since `m`, by name (`Engine::read`'s check).
    #[cfg(debug_assertions)]
    fn moved_since(&mut self, m: &CoreMark) -> Vec<&'static str> {
        let stale = (&self.stale_things, &self.stale_authors, &self.stale_under, &self.stale_commits, self.stale_all);
        [
            ("indexes", self.ix.writes() != m.ix.writes()),
            ("sides", self.sides.writes() != m.sides.writes()),
            ("schemas", self.schemas.writes() != m.schemas.writes()),
            ("written", self.written.len() != m.written),
            ("events", self.events.queued() != m.events),
            ("commits_named", self.commits_named.len() != m.commits_named),
            ("listed_before", self.listed_before.len() != m.listed_before),
            ("killed", self.killed.len() != m.killed),
            ("to_date", self.to_date.len() != m.to_date),
            ("dates_moved", self.dates_moved.len() != m.dates_moved),
            ("bodies_rewritten", self.bodies_rewritten.len() != m.bodies_rewritten),
            ("died", self.died.len() != m.died),
            ("wrote_on", self.wrote_on.len() != m.wrote_on),
            ("stale", stale != (&m.stale.0, &m.stale.1, &m.stale.2, &m.stale.3, m.stale.4)),
            ("batched", self.batched != m.batched),
            ("memory_tx", self.memory_tx != m.memory_tx),
            ("dirty", self.dirty != m.dirty),
            ("records", self.store_rows.get() != m.records),
        ]
        .into_iter()
        .filter_map(|(f, moved)| moved.then_some(f))
        .collect()
    }

    /// Puts back the indexes, the timelines, the sides, the queued events and the work lists as
    /// they were at `m`, and drops every cache (they stay when nothing was changed: a failed read
    /// keeps them). Each field's class is listed in
    /// `rollback_classes`. Inside an `Undoable` stretch the caller ends undone (or, a commit that
    /// may have landed in part, `end_values`): that puts back the stamps of what is put back
    /// here by value (`Stamps::restored`).
    pub(crate) fn rollback_to(&mut self, mut m: CoreMark) {
        let changed = self.changed_since(&m);
        self.sides = std::mem::take(&mut m.sides);
        if changed {
            // the node closure's follower, if it acted on what goes back (`sync::units::Follow`)
            self.closure_follow.rolled_back();
            self.touches.clear();
            // what it followed may have gone back: built again from the restored index
            self.paths_wait = None;
            // every cache goes (`dirty` is restored below)
            self.touch();
            for k in self.written.split_off(m.written) {
                self.states.remove(&k);
                self.pages.remove(&k);
            }
        }
        self.dirty = m.dirty;
        self.waits.retake_rolled_back();
        // the held set keeps its queues (`Held::restore`), and the timelines go back beside it:
        // the walk at the mark took every change before it (`mark`), the sides' trust set
        // included; validity flags are restored with `commits`
        let held = std::mem::take(&mut self.ix.held);
        let old_held = std::mem::replace(&mut m.ix.held, held);
        self.ix = m.ix;
        self.ix.held.restore(old_held);
        self.timelines.restore(m.timelines);
        self.schemas = m.schemas;
        (self.stale_things, self.stale_authors, self.stale_under, self.stale_commits, self.stale_all) = m.stale;
        self.events.truncate(m.events);
        self.commits_named.truncate(m.commits_named);
        self.listed_before.truncate(m.listed_before);
        self.killed.truncate(m.killed);
        self.to_date.truncate(m.to_date);
        self.dates_moved.truncate(m.dates_moved);
        self.bodies_rewritten.truncate(m.bodies_rewritten);
        self.died.truncate(m.died);
        self.index_settled.clear();
        self.wrote_on.truncate(m.wrote_on);
        self.batched = m.batched;
        self.fallen = m.fallen;
        self.memory_tx = m.memory_tx;
    }

    /// What `rollback_to` does with each field: fails to compile when a field is added, so every
    /// new one is classified. A cache filled from a restored field goes in the dropped class.
    /// Returns the fields set outside transactions, which every transaction leaves as they were
    /// (debug builds compare them around each: one a transaction writes belongs in another class).
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    fn rollback_classes(c: &Core) -> String {
        let Core {
            // restored to the mark: put back by value (`ix`, `timelines`, `sides`, `schemas`)
            // or copied or cut back to its length
            st: State { ix: _, sides: _, schemas: _, timelines: _, time: _, id, key_salt, waiting_carried: _, epochs_of: _, seal_caps: _, found, link_keys, setting_timelines: _, kept_on: _, fights: _, fights_of: _, side_walks: _, side_roles: _, followed_links, covers: _, reach: _, thing_syncs: _, kept_at_readers, flights, loose: _ },
            events: _,
            commits_named: _,
            listed_before: _,
            killed: _,
            to_date: _,
            dates_moved: _,
            bodies_rewritten: _,
            index_settled: _,
            died: _,
            revivals: _,
            wrote_on: _,
            written: _,
            stale_things: _,
            stale_authors: _,
            stale_under: _,
            purges_moved: _,
            stale_commits: _,
            stale_all: _,
            batched: _,
            fallen: _,
            memory_tx: _,
            dirty: _,
            // drops what a failed step or transaction touched (`walks::rolled_back`)
            walks: _,
            // a failed step or transaction drops the counts it took (`forget_reach_since`)
            reach_log: _,
            // memos: each answer holds while what it read does (`memo`); the stamps of what a
            // rollback restores move
            role_key_epochs: _,
            unread_of: _,
            live_bodies: _,
            pieces_below: _,
            piece_roots: _,
            secrets_read: _,
            readers_counted: _,
            own_commits: _,
            head_keys: _,
            read_credentials: _,
            sync_things: _,
            sync_set: _,
            dial_peers: _,
            covering: _,
            stub_covering: _,
            proven: _,
            addenda_owed: _,
            // built again from `ix.paths_unknown` (`apply::paths::Wait`)
            paths_wait: _,
            // a verdict table (`memo::Verdicts`): what a rollback restores moves its reads, and a
            // copy given and not acted on is given again until it agrees
            pend: _,
            drops: _,
            handed: _,
            reach_table: _,
            freed: _,
            resnapshots: _,
            asks: _,
            loose_records: _,
            needed: _,
            forgotten: _,
            names: _,
            may_write: _,
            none: _,
            leaving: _,
            kept_refs: _,
            carriers: _,
            // taken by the examination that put it, within its step
            pend_seen: _,
            holders_named: _,
            cert_epochs: _,
            header_pass: _,
            record_certs: _,
            // followed (`Effects`): what a rollback restores moves its reads, so the next follow
            // indexes again
            certified: _,
            evidence: _,
            cert_records: _,
            wrap_blocks: _,
            own_roles: _,
            read_facts: _,
            sync_bodies: _,
            sync_body_rows: _,
            keys_opens: _,
            read_floors: _,
            // which `keys_opens` rows there are, true of them whatever a rollback undoes
            opens_on: _,
            held_fates: _,
            unit_heads: _,
            readings: _,
            sync_rows: _,
            pass_wanted: _,
            read_things: _,
            links: _,
            // heard heads: a Head answer's word, kept whatever is undone
            heard: _,
            // derived from secrets alone: true whatever is undone
            claim_keys: _,
            claim_page: _,
            caught_up: _,
            unit_of: _,
            closure_follow: _,
            node_root: _,
            part_bounds: _,
            tree_roots: _,
            departures: _,
            grant_departures: _,
            blocked_roles: _,
            rotations_due: _,
            reseal_scans: _,
            // decodes of commit records kept at each record's stamp (`decoded`): an undo
            // stamps the rows it restores
            decoded: _,
            // caches, dropped when anything changed (`states` and `pages` per written aspect)
            states: _,
            pages: _,
            waits: _,
            touches: _,
            // the store's count, read by `changed_since`
            store_rows: _,
            // work lists and hints a superset of which is harmless (the consumer re-checks each
            // entry against the restored state), and what a step only moves forward
            place: _,
            // the trigger's estimates and arms: a failed write counted more than landed, which
            // costs a weighing at most
            compaction: _,
            names_moved: _,
            learned_due: _,
            refold: _,
            settings_due: _,
            gone_dirty: _,
            brought: _,
            entered: _,
            pulled_anew: _,
            openings: _,
            redeliver: _,
            missed: _,
            timer_floor: _,
            // written between transactions only (`Engine::take_units`)
            ticks_aside: _,
            alone: _,
            hlc: _,
            mono: _,
            session: _,
            expiring: _,
            later_sessions: _,
            rebuilds: _,
            // set outside transactions: identity, configuration, node-sync's settings; checked
            // unchanged by every transaction (the value below, `Engine::run`)
            detect,
            addenda_on,
            skip_writer_rules,
            leave_adminless,
            commits_watched,
            refs_watched,
            commit_listeners,
            forge_bad,
            held_link_keys,
            keep_bodies,
            list_bound,
            sourced_elsewhere,
            kept_scopes: _,
            // test hooks and debug bookkeeping, set and taken anywhere
            forged: _,
            #[cfg(debug_assertions)]
            unchecked_tx: _,
            #[cfg(debug_assertions)]
            unchecked_states: _,
            #[cfg(debug_assertions)]
            unchecked_rows: _,
            #[cfg(debug_assertions)]
            rebuilt_perm: _,
            #[cfg(debug_assertions)]
            #[cfg(test)]
            check_ingest: _,
            #[cfg(test)]
            whole_apply: _,
            #[cfg(test)]
            piece_fault: _,
            #[cfg(test)]
            step_fault: _,
            apply_fault: _,
            #[cfg(test)]
            end_fault: _,
            #[cfg(test)]
            end_fault_due: _,
            #[cfg(test)]
            lie_facts: _,
            #[cfg(test)]
            snapshot_fault: _,
            #[cfg(test)]
            lie_floor: _,
            #[cfg(test)]
            junk_boxes: _,
            #[cfg(test)]
            vouch_all: _,
        } = c;
        let things = |m: &mut dyn Iterator<Item = &Tid>| m.copied().collect::<Vec<_>>();
        format!(
            "{:?}",
            (
                (id.tid(), detect, key_salt, addenda_on, skip_writer_rules, leave_adminless),
                (commits_watched, refs_watched, commit_listeners.is_some(), forge_bad, keep_bodies, list_bound, sourced_elsewhere, kept_at_readers.iter().collect::<Vec<_>>(), found.chains(), flights.state()),
                (things(&mut link_keys.keys()), things(&mut held_link_keys.keys()), followed_links.all()),
            )
        )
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
    /// sessions, so steps never outnumber writes, and a session costs holders only through them.
    pub(crate) fn fresh_session(&mut self) {
        let mut n = self.session.nonce;
        let count = nonce_count(&n).wrapping_add(1);
        n[8..].copy_from_slice(&count.to_be_bytes());
        self.session.nonce = n;
        self.expiring.nonce = expiring_nonce(&n);
        self.later_sessions = self.later_sessions.saturating_add(1);
    }

    /// The nonce `author` writes under, given this open's session nonce `base`: the node's own
    /// for itself; for another author one no reader can link to `base` or to another author's
    /// (spec/crdt.md §2.2): its first half and an offset to the count keyed on the node's seed,
    /// `base`'s first half and the author, so `own_plain` still tells the sessions of this open.
    pub(crate) fn nonce_as(&self, author: &Tid, base: Nonce) -> Nonce {
        if *author == self.id.tid() {
            return base;
        }
        let mut b = self.id.seed().expose().to_vec();
        b.extend_from_slice(&base[..8]);
        b.extend_from_slice(author.as_bytes());
        let h = osis_base::hash::derive_key("osis session nonce", &b);
        let mut offset = [0u8; 8];
        offset.copy_from_slice(&h[8..16]);
        let mut n = base;
        n[..8].copy_from_slice(&h[..8]);
        n[8..].copy_from_slice(&u64::from_be_bytes(offset).wrapping_add(nonce_count(&base)).to_be_bytes());
        n
    }

    /// The nonces this node writes under now: its own sessions (what an own write falling starts
    /// anew, `fresh_session`).
    pub(crate) fn current_sessions(&self) -> BTreeSet<Nonce> {
        std::iter::once(self.id.tid()).flat_map(|a| [self.nonce_as(&a, self.session.nonce), self.nonce_as(&a, self.expiring.nonce)]).collect()
    }

    /// Whether `n` is the nonce of a plain session of `author` of this open (`fresh_session`).
    pub(crate) fn own_plain(&self, author: &Tid, n: &Nonce) -> bool {
        let now = self.nonce_as(author, self.session.nonce);
        n[..8] == now[..8] && nonce_count(&now).wrapping_sub(nonce_count(n)) <= self.later_sessions
    }

    /// The key this node signs as `thing` by (spec/permissions.md §1.2 Signed as), with the key the
    /// header names (`None`: `thing`'s record's, the first form): the record's key where this
    /// node holds it, else the first held key holding a grant on `thing` that is alive now. The
    /// walk judges what the grant gives; a key with none here is never used.
    pub(crate) fn key_for(&self, thing: &Tid) -> Option<(&osis_crypto::SigningSecret, Option<osis_base::SignKey>)> {
        let ids = || std::iter::once(&self.id).chain(self.link_keys.values().map(|i| &**i));
        // a record this node made it holds before any commit carries it
        if let Some(i) = ids().find(|i| i.tid() == *thing) {
            return Some((i.signing(), None));
        }
        let held = ids().map(|i| i.signing());
        let record = self.created(thing).and_then(osis_base::CreationRecord::key);
        let ts = crate::flows::now_ts(self);
        let mut granted = None;
        for s in held {
            let k = osis_base::SignKey(s.verifying_key().to_bytes());
            if Some(k) == record {
                return Some((s, None));
            }
            if granted.is_none() && self.timelines().key_grants(thing, Some(ts)).contains_key(&k) {
                granted = Some((s, Some(k)));
            }
        }
        granted
    }

    /// An empty `Core`, its step begun at wall time `now` and monotonic time `mono`.
    fn new(id: Identity, (now, mono): (u64, osis_base::Mono), session: osis_crdt::Session, expiring: osis_crdt::Session, store_rows: memo::Changes) -> Core {
        let key_salt = osis_base::hash::derive_key("osis node key index", id.seed().expose());
        let mut core = Core {
            st: State {
                followed_links: Default::default(),
                fights: memo::Memo::new("fights"),
                fights_of: memo::Memo::new("fights of"),
                side_walks: memo::Memo::new("side walks"),
                side_roles: memo::Memo::new("side roles"),
                covers: memo::Memo::new("covered"),
                reach: Default::default(),
                thing_syncs: memo::Cutoff::new("sync: thing sync"),
                kept_at_readers: memo::StampedSet::default(),
                flights: Default::default(),
                loose: Default::default(),
                link_keys: Default::default(),
                epochs_of: memo::Memo::new("epochs"),
                seal_caps: memo::Memo::new("seal caps"),
                setting_timelines: memo::Memo::new("setting timeline"),
                kept_on: memo::Cutoff::new("history holds targets"),
                found: Default::default(),
                waiting_carried: memo::Memo::new("waiting snapshot: bound"),
                id,
                timelines: held::Timelines::default(),
                sides: crate::sides::Sides::default(),
                ix: Indexes {
                    epoch_intro: JMap::by_run(|k| thing_run(&k.0)),
                    keysets: JMap::by_run(|k| thing_run(&k.0)),
                    keysets_invalid: JSetMap::by_run(|k| thing_run(&k.0)),
                    keysets_invalid_names: JSetMap::by_run(|k| thing_run(&k.0)),
                    out_causes: JSetMap::by_run(|k| thing_run(&k.0)),
                    sealed: JMap::by_run(|k| thing_run(&k.0)),
                    boxed: JMap::by_run(|k| thing_run(&k.0)),
                    steps: JSetMap::by_run(|k| thing_run(&k.0)),
                    by_thing: JSetMap::by_run(|k| thing_run(&k.0)),
                    by_acting: JSetMap::by_run(|k| thing_run(&k.0)),
                    // what a write frees of a reading-only cap is read again (`waits::wake`)
                    secrets: JMap::noting_writes(),
                    ..Indexes::default()
                }
                .named(),
                schemas: JMap::default(),
                time: Default::default(),
                key_salt,
            },
            hlc: Hlc::new(Ts::default()),
            mono,
            states: HashMap::new(),
            secrets_read: memo::Memo::new("secrets: decode"),
            readers_counted: memo::Memo::new("secrets: reader boxes"),
            head_keys: memo::Memo::new("head keys: derive"),
            read_credentials: memo::Memo::new("sync: read credentials"),
            sync_things: memo::Memo::new("sync: things"),
            sync_set: memo::Memo::new("sync: sync set"),
            dial_peers: memo::Memo::new("sync: dial peers"),
            covering: memo::Memo::new("sync: covering"),
            stub_covering: memo::Memo::new("sync: stub covering"),
            proven: memo::Memo::new("sync: proven"),
            addenda_owed: crate::flows::addenda::Decides::default(),
            own_roles: memo::Cutoff::new("own roles"),
            paths_wait: None,
            holders_named: memo::Memo::new("holders named: read"),
            cert_epochs: memo::Memo::new("certificate epochs: read"),
            header_pass: memo::Memo::new("header pass: read"),
            record_certs: memo::Memo::new("certificates: a record's"),
            certified: Default::default(),
            evidence: Default::default(),
            cert_records: Default::default(),
            departures: memo::Memo::new("departures"),
            grant_departures: memo::Memo::new("departures: grant"),
            blocked_roles: memo::Memo::new("blocked roles"),
            rotations_due: memo::Memo::new("rotation due"),
            reseal_scans: memo::Memo::new("reseal: scan"),
            place: 0,
            wrap_blocks: memo::Cutoff::new("wrap blocked"),
            read_facts: memo::Cutoff::new("sync: read facts"),
            sync_bodies: memo::Cutoff::new("sync: bodies"),
            sync_body_rows: memo::Cutoff::new("sync: body"),
            keys_opens: memo::Cutoff::new("sync: keys open"),
            read_floors: memo::Cutoff::new("sync: read floor"),
            opens_on: BTreeSet::new(),
            held_fates: memo::Cutoff::new("sync: held fate"),
            pages: HashMap::new(),
            detect: false,
            stale_things: BTreeSet::new(),
            stale_authors: BTreeSet::new(),
            addenda_on: true,
            stale_under: BTreeSet::new(),
            purges_moved: BTreeSet::new(),
            stale_commits: BTreeSet::new(),
            stale_all: true,
            dirty: false,
            waits: crate::apply::Waits::default(),
            events: Events::default(),
            written: Vec::new(),
            skip_writer_rules: false,
            leave_adminless: false,
            commits_watched: false,
            refs_watched: false,
            commits_named: Vec::new(),
            commit_listeners: None,
            listed_before: Vec::new(),
            killed: Vec::new(),
            to_date: Default::default(),
            dates_moved: Vec::new(),
            bodies_rewritten: Vec::new(),
            index_settled: BTreeMap::new(),
            died: Vec::new(),
            revivals: 0,
            redeliver: memo::Stamped::named("engine: redeliver"),
            forge_bad: BTreeSet::new(),
            #[cfg(debug_assertions)]
            unchecked_tx: false,
            #[cfg(debug_assertions)]
            unchecked_states: BTreeSet::new(),
            #[cfg(debug_assertions)]
            unchecked_rows: BTreeSet::new(),
            #[cfg(debug_assertions)]
            rebuilt_perm: BTreeMap::new(),
            forged: BTreeMap::new(),
            session,
            expiring,
            later_sessions: 0,
            compaction: Default::default(),
            fallen: Default::default(),
            #[cfg(test)]
            check_ingest: false,
            #[cfg(test)]
            whole_apply: false,
            #[cfg(test)]
            piece_fault: None,
            #[cfg(test)]
            step_fault: None,
            apply_fault: None,
            #[cfg(test)]
            end_fault: None,
            #[cfg(test)]
            end_fault_due: false,
            ticks_aside: Default::default(),
            alone: false,
            #[cfg(test)]
            lie_facts: None,
            #[cfg(test)]
            snapshot_fault: None,
            #[cfg(test)]
            lie_floor: None,
            #[cfg(test)]
            junk_boxes: None,
            #[cfg(test)]
            vouch_all: false,
            heard: Default::default(),
            claim_keys: Default::default(),
            claim_page: osis_blob::CLAIM_PAGE,
            held_link_keys: Default::default(),
            role_key_epochs: memo::Memo::new("role key epochs"),
            unread_of: memo::Memo::new("unread"),
            store_rows,
            // judged once after an open: a commit applied before a restart left it owed
            keep_bodies: false,
            list_bound: osis_commit::MAX_LIST_BYTES,
            gone_dirty: BTreeSet::new(),
            // what arrived before the open but was not judged yet: all judged at the first settle
            brought: BTreeSet::new(),
            entered: None,
            batched: None,
            touches: Default::default(),
            part_bounds: memo::Memo::new("part bounds"),
            tree_roots: memo::Memo::new("tree roots"),
            reach_log: Vec::new(),
            timer_floor: 0,
            settings_due: BTreeSet::new(),
            names_moved: BTreeSet::new(),
            learned_due: BTreeMap::new(),
            refold: BTreeSet::new(),
            pulled_anew: None,
            openings: BTreeMap::new(),
            missed: BTreeSet::new(),
            live_bodies: memo::Memo::new("delta live"),
            pieces_below: memo::Memo::new("pieces: below"),
            piece_roots: memo::Memo::new("pieces: roots"),
            rebuilds: 0,
            decoded: Default::default(),
            memory_tx: false,
            walks: Default::default(),
            unit_heads: memo::Memo::new("unit heads"),
            readings: memo::Memo::new("readings"),
            sync_rows: Default::default(),
            pass_wanted: memo::Cutoff::new("sync: pass wanted"),
            read_things: memo::Cutoff::new("sync: read things"),
            own_commits: Default::default(),
            links: memo::Memo::new("held links"),
            caught_up: memo::Memo::new("sync: caught up"),
            closure_follow: Default::default(),
            unit_of: memo::Memo::new("sync: unit of"),
            node_root: None,
            wrote_on: Vec::new(),
            sourced_elsewhere: Arc::default(),
            kept_scopes: Default::default(),
            pend: None,
            drops: None,
            handed: None,
            reach_table: None,
            freed: None,
            resnapshots: None,
            asks: None,
            loose_records: None,
            needed: None,
            forgotten: None,
            names: None,
            may_write: None,
            none: None,
            leaving: None,
            kept_refs: None,
            carriers: None,
            pend_seen: BTreeMap::new(),
        };
        core.pend = Some(crate::apply::pend::table(&core.ix.pending));
        core.drops = Some(crate::retention::drops::table(&core.ix.drops));
        core.handed = Some(crate::retention::handed::table(&core.ix.handed));
        core.reach_table = Some(tree_refs::table(&core.ix.freed_on));
        core.freed = Some(crate::retention::freed::table(&core.ix.freed_rows));
        core.resnapshots = Some(crate::retention::resnapshots::table(&core.ix.resnapshots_owed));
        core.needed = Some(crate::retention::needed::table(&core.st));
        core.asks = Some(crate::sync::missing::table(&core.ix));
        core.loose_records = Some(crate::apply::loose_table(&core.st.loose));
        core.forgotten = Some(crate::apply::unindex::forgotten_table(&core.ix.forgotten));
        core.names = Some(crate::retention::names::table(&core.ix.forgotten_names));
        core.may_write = Some(crate::retention::replace::table(&core.ix.cover_waiting));
        core.none = Some(crate::retention::replace::none_table(&core.ix.by_aspect));
        core.leaving = Some(crate::retention::leaving::table(&core.ix.leave_from));
        core.kept_refs = Some(refs::kept::table(&core.ix.commits, &core.ix.kept_parts));
        core.carriers = Some(crate::apply::carriers::table(&core.ix.pending, &core.ix.carriers));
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

    /// A fresh `ts` for a local commit at the step's time (`Hlc::next`).
    pub(crate) fn next_ts(&mut self) -> Ts {
        let now = self.now();
        self.hlc.next(now)
    }

    /// The `ts` `next_ts` would give.
    pub(crate) fn peek_ts(&self) -> Ts {
        self.hlc.peek(self.now())
    }


    /// Queues `changes` as a commit event, if anyone may listen.
    pub(crate) fn commits_touched(&mut self, changes: Vec<(Tid, Ak, CommitId)>) {
        if self.commits_watched && !changes.is_empty() {
            self.events.queue(crate::events::Event::Commits(Arc::new(changes.into_iter().map(|(t, a, id)| crate::events::CommitChange::held(t, a, id)).collect())));
        }
    }

    /// Queues ephemeral signal fires (`CommitChange::fired`), if anyone may listen, and sends
    /// them: no transaction to wait for.
    pub(crate) fn commits_fired(&mut self, fired: Vec<crate::events::CommitChange>) {
        if self.commits_watched && !fired.is_empty() {
            self.events.queue(crate::events::Event::Commits(Arc::new(fired)));
        }
        self.events.flush();
    }

    /// Commit `c`'s part on `(tid, ak)` reads otherwise, by a change its meta does not show (its
    /// part gone already, now purged): told at the end of the transaction, with `commit_changes`.
    pub(crate) fn commits_named(&mut self, tid: Tid, ak: Ak, c: CommitId) {
        if self.commits_watched {
            self.commits_named.push((tid, ak, c));
        }
    }

    /// At the end of a transaction: the commits it changed whose part on an aspect holds or is
    /// judged otherwise now (`Engine::commit_row`), per aspect, from the changed commits: O(commits
    /// changed), in one place, whichever path changed them. Nothing without a commit watch: a fall of an aspect
    /// would hold every commit of it here.
    fn commit_changes(tx: &mut Tx<'_>) -> Result<()> {
        if !tx.core.commits_watched {
            return Ok(());
        }
        let state = |m: &Meta, ai: usize| (m.valid_at(ai), m.is_dropped(ai), m.stripped(ai), m.missing(ai));
        let mut out: BTreeSet<_> = std::mem::take(&mut tx.core.commits_named).into_iter().collect();
        // each changed commit's view (its last if gone) and whether it was held when the
        // transaction began
        let mut views: BTreeMap<CommitId, (Arc<View>, bool)> = BTreeMap::new();
        for (id, old) in tx.core.ix.commits.before() {
            let new = tx.core.ix.commits.get(id);
            let Some(m) = new.or(old) else { continue };
            views.insert(*id, (m.view.clone(), old.is_some()));
            for (ai, a) in m.view.aspects.iter().enumerate() {
                if old.map(|m| state(m, ai)) != new.map(|m| state(m, ai)) {
                    out.insert((a.tid, a.ak.clone(), *id));
                }
            }
        }
        // an honored version reads only through its original, which `edits::settle` names when
        // the version changed: one shown alone neither before nor after is not told, so a
        // listener hears an edit once, under the original
        let start = tx.core.ix.originals.was_in();
        let mut told = Vec::with_capacity(out.len());
        for (t, ak, c) in out {
            let view = match views.get(&c) {
                Some((v, existed)) => Some((v.clone(), *existed)),
                None => tx.core.ix.commits.get(&c).map(|m| (m.view.clone(), true)),
            };
            if let Some((v, existed)) = view
                && edits::unheard(tx, &c, &v, &t, &ak, &start, existed)?
            {
                continue;
            }
            told.push((t, ak, c));
        }
        tx.core.commits_touched(told);
        Ok(())
    }


    /// Sets `id`'s meta: every change to what a part holds goes through here or `take_meta`, so
    /// the indexes derived from it stay exact.
    pub(crate) fn put_meta(&mut self, id: CommitId, mut m: Meta) {
        // whether it is kept is the keep rule's (`judge_gives`): a commit new here is judged
        // below where named
        let new = match self.ix.commits.get(&id) {
            Some(o) => {
                m.set_kept(o.kept());
                false
            }
            None => true,
        };
        // scale checks: each call walks every part of the commit
        osis_base::costs::count("meta: parts indexed", m.view.aspects.len() as u64);
        let had = self.ix.commits.get(&id).map(missing_of).unwrap_or_default();
        let now = missing_of(&m);
        self.index_missing(&id, &had, &now);
        self.index_own(&id, &m, true);
        // a setting gone (purged) is no setting (`validity::settings`)
        let gone_settings: Vec<Tid> = m.view.aspects.iter().enumerate().filter(|(ai, a)| a.ak.as_str() == osis_commit::retention::RETENTION && self.ix.commits.get(&id).is_some_and(|o| o.own_gone(*ai) != m.own_gone(*ai))).map(|(_, a)| a.tid).collect();
        let had = self.ix.commits.get(&id).map(covers_of).unwrap_or_default();
        self.index_covers(&id, &had, &covers_of(&m));
        self.touches.note(&id, &m);
        let addenda: Vec<Tid> = m.view.aspects.iter().enumerate().filter(|(ai, a)| osis_schema::core_types::is_addenda(a.ak.as_str()) && self.ix.commits.get(&id).is_some_and(|o| o.valid_at(*ai)) != m.valid_at(*ai)).map(|(_, a)| a.tid).collect();
        self.ix.held.touch_commit(id);
        // what it reads through gives with it (`judge_gives`), its parts' verdicts among the reasons
        let parts_moved = self.ix.commits.get(&id).map_or(m.parts_give(), |o| o.parts_give() != m.parts_give());
        self.ix.commits.insert(id, m);
        self.index_drops(&id);
        self.index_kept_settings(&id);
        if new && self.ix.named_on.contains_key(&id) {
            self.judge_gives([id]);
        }
        if parts_moved {
            let from: Vec<CommitId> = self.ix.reads_from.get(&id).into_iter().flatten().copied().collect();
            self.judge_gives(from);
        }
        self.addenda_moved(&id, &addenda);
        for t in gone_settings {
            crate::apply::validity::setting_moved(self, &t);
        }
        self.update_timelines();
    }

    /// `t` arrived (its record learned or awaited, its minting held while content waits on it):
    /// judged once the pass that brought it ends (`retention::needed::Since`).
    pub(crate) fn note_arrived(&mut self, t: Tid) {
        let s = self.st.flights.since_arrival(self.place);
        self.st.ix.needs_wait.insert(t, s);
    }

    pub(crate) fn take_meta(&mut self, id: &CommitId) -> Option<Meta> {
        let m = self.ix.commits.remove(id)?;
        for ai in 0..m.parts() {
            self.st.ix.drops.remove(&(*id, ai));
        }
        self.ix.held.touch_commit(*id);
        // the sides taken in its disputes go with it
        crate::sides::forget_commit(self, id);
        osis_base::costs::count("meta: parts indexed", m.view.aspects.len() as u64);
        let had = missing_of(&m);
        self.index_missing(id, &had, &BTreeSet::new());
        self.index_own(id, &m, false);
        self.index_covers(id, &covers_of(&m), &BTreeSet::new());
        self.touches.note(id, &m);
        Some(m)
    }

    /// Moves commit `id` in `Indexes::missing` from aspects `was` to `now` (`missing_of`).
    fn index_missing(&mut self, id: &CommitId, was: &BTreeSet<(Ak, Tid)>, now: &BTreeSet<(Ak, Tid)>) {
        for k in was.difference(now) {
            self.ix.missing.remove(k, id);
            if !self.ix.missing.contains_key(k) {
                self.ix.missing_things.remove(&k.1, &k.0);
            }
        }
        for k in now.difference(was) {
            self.ix.missing.insert(k.clone(), *id);
            self.ix.missing_things.insert(k.1, k.0.clone());
        }
    }

    /// Moves commit `id` in `Indexes::covered_under` from coverers `was` to `now` (`covers_of`).
    fn index_covers(&mut self, id: &CommitId, was: &BTreeSet<CommitId>, now: &BTreeSet<CommitId>) {
        for s in was.difference(now) {
            self.ix.covered_under.remove(s, id);
        }
        for s in now.difference(was) {
            self.ix.covered_under.insert(*s, *id);
        }
    }

    /// `ix.own_held` and `ix.own_replaces` for commit `id` as `m` now stands: a part is in them
    /// while held (`add`: false, gone with its commit).
    fn index_own(&mut self, id: &CommitId, m: &Meta, add: bool) {
        use osis_commit::Kind;
        if m.view.memory || m.view.kind != Kind::Content {
            return;
        }
        for (ai, a) in m.view.aspects.iter().enumerate() {
            if !crate::retention::snapshot::own_aspect(&a.ak) {
                continue;
            }
            let k = (a.tid, a.ak.clone(), m.view.author);
            let e = (m.view.ts, *id);
            let held = add && m.holds(ai);
            if held {
                self.ix.own_held.insert(k.clone(), e);
            } else {
                self.ix.own_held.remove(&k, &e);
            }
            if held && m.whole(ai) {
                self.ix.own_replaces.insert(k, e);
            } else {
                self.ix.own_replaces.remove(&k, &e);
            }
        }
    }

    /// The verdicts of commit `id`'s addenda on `things` moved: what they list is touched and
    /// judged again. Whether any was.
    fn addenda_moved(&mut self, id: &CommitId, things: &[Tid]) -> bool {
        let listed: BTreeSet<CommitId> = things.iter().filter_map(|t| self.ix.addenda.get(&(*t, *id))).flat_map(|x| x.entries.iter().flat_map(|(_, l)| l.iter().copied())).filter(|c| self.ix.commits.contains_key(c)).collect();
        for c in &listed {
            self.ix.held.touch_commit(*c);
        }
        let any = !listed.is_empty();
        self.stale_commits.extend(listed);
        any
    }

    /// Re-indexes which parts of commit `id` are invalid here (call after setting `Meta::valid`).
    pub fn index_validity(&mut self, id: &CommitId) {
        let Some(m) = self.st.ix.commits.get(id) else { return };
        let mut settings = Vec::new();
        let mut addenda = Vec::new();
        for (ai, a) in m.view.aspects.iter().enumerate() {
            let k = (a.tid, a.ak.clone());
            let flipped = if m.valid_at(ai) { self.st.ix.invalid.remove(&k, id) } else { self.st.ix.invalid.insert(k.clone(), *id) };
            // an addendum's verdict is an input of the reading of what it lists against a
            // rotation (`validity::Judge::counts`)
            if flipped && osis_schema::core_types::is_addenda(a.ak.as_str()) {
                addenda.push(a.tid);
            }
            // a flip of a setting may move its thing's current setting (`validity::setting_moved`)
            if a.ak.as_str() == osis_commit::retention::RETENTION {
                settings.push(a.tid);
            }
        }
        for t in settings {
            crate::apply::validity::setting_moved(self, &t);
        }
        if self.addenda_moved(id, &addenda) {
            self.update_timelines();
        }
        edits::index_validity(self, id);
        self.index_drops(id);
    }

    /// A `retention^.0` part of commit `id` dropped as covered stays in `Indexes::retention` by
    /// the setting its drop kept (`Dropped::setting`); one neither held nor so dropped is no
    /// setting (spec/history.md §3 Timeline). A held one is `validity::note_settings`'.
    fn index_kept_settings(&mut self, id: &CommitId) {
        let Some(m) = self.st.ix.commits.get(id) else { return };
        let mut moved = Vec::new();
        for (ai, a) in m.view.aspects.iter().enumerate().filter(|(_, a)| a.ak.as_str() == osis_commit::retention::RETENTION) {
            let has: Vec<osis_perm::Point> = self.st.ix.retention.get(&a.tid).map(|l| l.keys().filter(|p| p.commit == *id).copied().collect()).unwrap_or_default();
            match m.hold(ai) {
                Some(Hold::Body { .. } | Hold::Leftover { .. }) => {}
                Some(Hold::Dropped(Dropped { why: DropFor::Cover, setting: Some((ts, s)), .. })) => {
                    let p = osis_perm::Point { ts: *ts, node: m.header.author, commit: *id };
                    if !has.contains(&p) {
                        moved.push((a.tid, Some((p, s.clone()))));
                    }
                }
                _ if !has.is_empty() => moved.push((a.tid, None)),
                _ => {}
            }
        }
        for (t, add) in moved {
            match add {
                Some((p, s)) => drop(self.st.ix.retention.insert(t, p, s)),
                None => crate::apply::validity::forget_setting(self, &t, id),
            }
            crate::apply::validity::setting_moved(self, &t);
        }
    }

    /// Notes which parts of commit `id` are the drop table's subjects (`Indexes::drops`), from
    /// its meta now (none once it is not held).
    fn index_drops(&mut self, id: &CommitId) {
        let n = self.st.ix.commits.get(id).map_or(0, |m| m.parts());
        for ai in 0..n {
            let on = self.st.ix.commits.get(id).is_some_and(|m| crate::retention::drops::subject(m, ai));
            match on {
                true => drop(self.st.ix.drops.insert((*id, ai))),
                false => drop(self.st.ix.drops.remove(&(*id, ai))),
            }
        }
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
        m.aspect(tid, ak).map(|_| m.header.expires)
    }
}

/// The places held on one aspect (`Indexes::by_aspect`'s members).
pub(crate) type Places<'a> = maps::Members<'a, (Tid, Ak), (Ts, CommitId)>;

/// The entries of `index` (keyed by thing, then another) on `t`, each with that other: a read
/// of `t`'s run alone (`thing_run`).
fn run_of(index: &JSetMap<(Tid, Tid), CommitId>, t: Tid) -> impl Iterator<Item = (Tid, maps::Members<'_, (Tid, Tid), CommitId>)> {
    index.run(thing_run(&t), (t, Tid::from_bytes([0; osis_base::format::TID_LEN]))..).take_while(move |((x, _), _)| *x == t).map(|((_, a), s)| (*a, s))
}

/// The run of a thing's entries in a map keyed by thing first (`JMap::by_run`).
pub(crate) fn thing_run(a: &Tid) -> u64 {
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
    /// holds, committed before the engine's own store.
    blobs: Arc<dyn osis_store::Ciphertext>,
    /// The next transaction's sequence in the ciphertext store's notes (`blobs::Cipher`).
    blob_seq: u64,
    /// Stamps what the engine holds of `blobs`, by blob (`blobs::Cipher`).
    blob_stamps: osis_base::memo::Stamps,
    /// A transaction's commit or its releases failed: `settle_blobs` runs before the next.
    pub(crate) blobs_unsettled: bool,
    /// The store's `Writes::failed` and `Writes::unknown` when this engine last read it whole
    /// (`load`): the next transaction reads it again once either moves (`reload_owed`).
    failed_seen: (u64, u64),
    /// A transaction acting on in-memory work taken outside it failed (`take_units`): the next
    /// transaction reads the store again (`reload_owed`).
    taken_failed: bool,
    /// Writer steps under way (`run`, `step_end`): the outermost ends the step.
    depth: u32,
    /// How many times the in-memory indexes were read from the store again (`load_fresh`): each
    /// replaces every memo stamp and feed a follower read (`Engine::loads`).
    loads: u64,
    pub(crate) rng: Box<dyn osis_crypto::NodeRng>,
    #[doc(hidden)]
    pub core: Core,
    /// The local ephemeral write path's own state (`crate::ephemeral`): the undo log,
    /// unsent ephemeral signals, delivered relay-only commits.
    pub(crate) eph: crate::ephemeral::Eph,
    /// The raw clock, private to where a step or read begins (`wall`, `step_to_now`,
    /// `judging`) and to a driver's waits (`mono`): nothing inside a step reads it (`Core::now`).
    clock: Arc<dyn Clock>,
    pub(crate) cfg: Config,
    /// Debug builds: a durable transaction changed a state or a commit's parts, or a transaction
    /// rolled back, since the end checks last ran (`end_checks`: at the drop or before a reload).
    #[cfg(debug_assertions)]
    index_unchecked: bool,
    /// Debug builds: a transaction ran since `checked_verdicts` last did.
    #[cfg(debug_assertions)]
    verdicts_unchecked: bool,
    /// Debug builds: commits this engine's transactions changed since the whole index check last
    /// ran (`whole_check_due`).
    #[cfg(debug_assertions)]
    changed_since_whole: u64,
    /// Debug builds: a transaction rolled back since the whole index check last ran: only it
    /// checks that memory is what the store loads.
    #[cfg(debug_assertions)]
    rolled_back: bool,
    /// Debug builds: the pasts this engine shares with copies (`Pasts`).
    #[cfg(debug_assertions)]
    pasts: std::sync::Mutex<Pasts>,
    /// Debug builds: the wall time the last transaction ran at, which the index is as of
    /// (`check_index`).
    #[cfg(debug_assertions)]
    last_tx_wall: Option<u64>,
    /// Debug builds: a load (`load`) began and has not finished, so the core is half loaded and
    /// the drop checks nothing.
    #[cfg(debug_assertions)]
    loading: bool,
    /// Tests: an index was edited in memory past the store, so `check_index` does not run.
    #[cfg(test)]
    pub(crate) index_poked: bool,
    /// Debug builds, set by a test (`Engine::check_every_tx`): `check_index` after every durable
    /// transaction and every rollback, not only at the end (to find the
    /// transaction that diverged, or to hold an input's every step to a fresh load).
    #[cfg(debug_assertions)]
    pub(crate) check_every_tx: bool,
}

/// Tests: the work that faults (`Core::end_fault`), at the end of its transaction unless said.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EndFault {
    /// Examining this commit (`apply::ingest_blob`) or running a timer of it (`retention::run_timer`).
    Commit(CommitId),
    /// Learning this thing's record (`apply::learn_records_in`).
    Record(Tid),
    /// Finding what a tick has due (`retention::find_due`), where it starts.
    Find,
    /// A writer step's end (`Engine::step_end`), once its acts ran: work of no unit.
    StepEnd,
}

type Nonce = [u8; osis_crdt::SESSION_NONCE_LEN];

/// This open's two sessions of node `node` (spec/crdt.md §2.1): the plain writes' under a random
/// nonce, so no two opens of one store (a restored copy, two live copies) share a source, and
/// the expiring writes' under `expiring_nonce` of it (drawing a second nonce would move every
/// later draw).
fn sessions(node: Tid, rng: &mut dyn CryptoRngCore) -> (osis_crdt::Session, osis_crdt::Session) {
    let mut nonce = [0u8; osis_crdt::SESSION_NONCE_LEN];
    rng.fill_bytes(&mut nonce);
    (osis_crdt::Session { node, nonce }, osis_crdt::Session { node, nonce: expiring_nonce(&nonce) })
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

/// `r`, then `f` while `r` is `Ok` (`f`'s error in its place): a transaction's end work, a step at a time.
fn then<T, U>(r: Result<T>, f: impl FnOnce() -> Result<U>) -> Result<T> {
    r.and_then(|v| f().map(|_| v))
}

/// The transaction's end, steps 1 and 2 (notes/engine.md): the flows while their writes bring
/// things into the node closure.
fn end_flows<T>(tx: &mut Tx<'_>, mut r: Result<T>) -> Result<T> {
    // explicit lowerings applied get this node's addenda (spec/validity.md §2.4 Writing addenda),
    // on what the node closure holds as this transaction leaves it (a node writes only
    // what it holds, spec/sync-set.md §2 Writing). The flows' own writes may bring
    // things into the node closure (an addendum makes the content it vouches for
    // valid, strongs included): what waits for them joins and the flows run again,
    // until nothing enters.
    let mut flows = osis_base::loop_guard::LoopGuard::new("Engine::run (the flows' writes bringing things into the node closure)");
    while r.is_ok() && !tx.txn.is_memory() {
        r = then(r, || crate::sync::units::settle(tx));
        // the pend table's acts: what waits to see a thing enter the node closure joins as it
        // enters (spec/commits.md §4 Outside the node closure), and whatever else moved a stored
        // copy's verdict in this transaction, the closure settled again
        let mut guard = osis_base::loop_guard::LoopGuard::new("Engine::run (what waits for things entering the node closure)");
        // each round wakes what things newly entered hold back, a thing entering as a commit
        // pending at the start applies: rounds by those, not by what is left pending
        let pending = tx.core.ix.pending.len() as u64;
        while r.is_ok() {
            match crate::apply::take_due(tx) {
                Ok(0) => break,
                Ok(n) => {
                    guard.round(n, || (pending + 2, format!("{pending} pending at the start")));
                    r = then(r, || crate::sync::units::settle(tx));
                }
                Err(e) => r = Err(e),
            }
        }
        // a commit pends only while carried (spec/commits.md §4 Pending storage)
        r = then(r, || crate::apply::carriers::settle(tx));
        r = then(r, || crate::flows::addenda::write_owed(tx));
        r = then(r, || crate::sync::units::settle(tx));
        if r.is_err() || !crate::apply::entering(tx) {
            break;
        }
        // each round brings a thing in
        flows.round((), || {
            let held = tx.core.ix.closure.things().count() as u64;
            (held + 2, format!("{held} things in the node closure"))
        });
    }
    r
}

/// The transaction's end, steps 3 and 4 (notes/engine.md): invalid bodies, settings, re-judging,
/// asks and covers; then destructions and what nothing held needs any more.
fn end_drops<T>(tx: &mut Tx<'_>, mut r: Result<T>) -> Result<T> {
    // the drop table's acts (`retention::drops`): a body judged invalid goes at the end of the
    // transaction that judged it (spec/history.md §10 Invalid), after this node's addenda vouched
    // for what they list, and a drop no reason holds any more is fetched again; a memory
    // transaction acts on memory parts only
    r = then(r, || crate::retention::drops::settle(tx));
    if !tx.core.settings_due.is_empty() {
        // the new timelines walk rows dated by this transaction's joins and validity
        // changes (a superseder turning invalid moves its victims' rows later), so the
        // walk tells no body early
        r = then(r, || crate::retention::leaving::date_due(tx));
        r = then(r, || crate::retention::settings_changed(tx));
    }
    tx.core.settings_due.clear();
    // each history cursor where its verdict stands (`retention::leaving`)
    r = then(r, || crate::retention::leaving::settle(tx));
    // what the steps above marked stale is judged, and the drops it moved acted on, in this
    // transaction
    r = then(r, || crate::retention::drops::settle(tx));
    r = then(r, || crate::sync::missing::settle(tx));
    if !tx.txn.is_memory() {
        // the tables below read the held writes from the rows
        r = then(r, || crate::retention::bounds::settle_changed(tx));
        r = then(r, || crate::retention::replace::wake_covers(tx));
    }
    r = then(r, || crate::retention::settle_none(tx));
    // the re-snapshots owed and due, each written in a step (`retention::resnapshots`)
    r = then(r, || crate::retention::resnapshots::settle(tx));
    // destructions and what nothing held needs any more, each letting more go
    // (`retention::needed`), judged on the node closure as it stands
    let mut guard = osis_base::loop_guard::LoopGuard::new("retention::needed (what nothing held needs)");
    while r.is_ok() && !tx.txn.is_memory() {
        r = then(r, || crate::retention::destroy::apply_destructions(tx));
        if r.is_err() || !crate::retention::needed::may_be_due(tx.core) {
            break;
        }
        r = then(r, || crate::sync::units::settle(tx));
        let mut acted = Vec::new();
        r = r.and_then(|v| crate::retention::needed::settle(tx).map(|w| {
            acted = w;
            v
        }));
        if acted.is_empty() {
            break;
        }
        // each thing acts at most thrice (a wait noted, then gone or stripped, then its wait dropped)
        let n = tx.core.needed.as_ref().map_or(0, |t| t.len() as u64);
        guard.round(acted, || (3 * n + 4, format!("{n} things")));
    }
    // what the held changes above moved in the walk is judged here: a transaction leaves the
    // next nothing of its own to judge, a split path the steps above let open included
    // (`apply::paths::refresh`: a commit whose path opens turns stale)
    if r.is_ok() {
        crate::apply::paths::refresh(tx);
    }
    then(r, || crate::retention::drops::settle(tx))
}

/// The transaction's end, step 5 (notes/engine.md): what follows every change above, settled
/// and stored.
fn end_settle<T>(tx: &mut Tx<'_>, mut r: Result<T>) -> Result<T> {
    r = then(r, || crate::retention::persist_gone(tx));
    tx.core.gone_dirty.clear();
    r = then(r, || edits::settle(tx));
    tx.core.refold.clear();
    // freed links judged once every rebuild ran: a walked one keeps no key here
    r = then(r, || crate::retention::freed::settle(tx));
    r = then(r, || crate::retention::names::settle(tx));
    r = then(r, || crate::apply::settle_forgotten(tx));
    r = then(r, || crate::retention::handed::settle(tx));
    r = then(r, || listing::listing_moved(tx));
    tx.core.listed_before.clear();
    tx.core.killed.clear();
    // the node closure follows every change above (spec/sync-set.md §2), and holds
    // what this transaction made
    r = then(r, || crate::sync::units::settle(tx).and_then(|()| crate::sync::units::check_written(tx)));
    tx.core.wrote_on.clear();
    // what stopped pending above loses its carriers
    if !tx.txn.is_memory() {
        r = then(r, || crate::apply::carriers::settle(tx));
    }
    tx.core.learned_due.clear();
    // the blob waits of what pends no more go (`apply::walks::settle`)
    crate::apply::walks::settle(tx.core);
    // the held writes follow every change of what is held above, so a verdict reads them from
    // the rows (`bounds::settle_changed`); then the history rows
    r = then(r, || crate::retention::bounds::settle_changed(tx));
    r = then(r, || crate::retention::leaving::date_due(tx));
    // the cursors follow the rows dated last
    r = then(r, || crate::retention::leaving::settle(tx));
    tx.core.to_date.clear();
    tx.core.dates_moved.clear();
    tx.core.bodies_rewritten.clear();
    tx.core.index_settled.clear();
    tx.core.died.clear();
    // every state written above stored in its form (`Tx::settle_states`)
    r = then(r, || tx.settle_placements().and_then(|()| tx.settle_states()));
    r = then(r, || Core::commit_changes(tx));
    #[cfg(test)]
    if std::mem::take(&mut tx.core.end_fault_due) {
        r = r.and(Err(Error::Corrupt("an end-work fault (tests)")));
    }
    r
}

impl Engine {
    /// How many times the engine read its indexes from the store again (an open, a reload after
    /// a write of unknown outcome): a follower of its memos (sync's modules)
    /// follows them afresh when it moves, as the old stamps and feeds see no further write.
    pub fn loads(&self) -> u64 {
        self.loads
    }

    /// `Store::writes` of the engine's store.
    pub fn store_writes(&self) -> osis_store::Writes {
        self.store.writes()
    }

    /// A store write failed since the store was last read whole, or a transaction acting on work
    /// taken outside it (`take_units`): the next transaction reads it again (`run`), and a tick is
    /// due (`next_timer`) so one runs with no other event.
    pub fn reload_owed(&self) -> bool {
        let w = self.store.writes();
        (w.failed, w.unknown) != self.failed_seen || self.taken_failed
    }

    /// Takes `units` (the pieces of work a transaction does: a commit arriving or woken, a tick's
    /// timer, a record learned) in one transaction, `take` doing a list of them. A fault there
    /// (`Error::is_fault`: this build's, never a store failure) is a unit's: each is taken again
    /// alone, in a transaction of its own (`Core::alone`), and one that faults so is set aside (`aside`,
    /// given the fault): its work is left undone until the next open, and the app told. A fault
    /// no unit brings alone is told as well. The outputs of the transactions that committed.
    /// `taken`: the units were taken out of memory outside the transaction (what woke pending
    /// commits, `apply::waits::wake`; loose records come to be awaited): an error left from here
    /// (a store failure, an `aside` failing) owes a reload, so what was taken is derived again as
    /// an open derives it, never lost while the node stays up (spec/commits.md §4: every arrival
    /// that applies examines again what waits for it).
    pub(crate) fn take_units<U: Clone, T>(&mut self, units: Vec<U>, taken: bool, mut take: impl FnMut(&mut Tx<'_>, Vec<U>) -> Result<T>, aside: impl FnMut(&mut Engine, U, Error) -> Result<()>) -> Result<Vec<T>> {
        self.in_step(|e| {
            let r = match e.run(|tx| take(tx, units.clone())) {
                Err(err) if err.is_fault() => e.split_units(units, err, take, aside),
                r => r.map(|v| vec![v]),
            };
            e.taken_failed |= taken && r.is_err();
            r
        })
    }

    /// `f` taking one unit alone (`Core::alone`).
    pub(crate) fn alone<T>(&mut self, f: impl FnOnce(&mut Engine) -> T) -> T {
        let was = std::mem::replace(&mut self.core.alone, true);
        let r = f(self);
        self.core.alone = was;
        r
    }

    /// `take_units` past a transaction taking `units` together that failed for `fault`: each
    /// taken alone (`alone`), set aside where that faults.
    pub(crate) fn split_units<U: Clone, T>(&mut self, units: Vec<U>, fault: Error, mut take: impl FnMut(&mut Tx<'_>, Vec<U>) -> Result<T>, mut aside: impl FnMut(&mut Engine, U, Error) -> Result<()>) -> Result<Vec<T>> {
        // one unit too: taken together it did the work of the commits it woke
        let mut out = Vec::new();
        let mut told = false;
        for u in units {
            match self.alone(|e| e.run(|tx| take(tx, vec![u.clone()]))) {
                Ok(v) => out.push(v),
                Err(e) if e.is_fault() => {
                    aside(self, u, e)?;
                    told = true;
                }
                Err(e) => return Err(e),
            }
        }
        if !told {
            crate::apply::tell_fault(&mut self.core, None, Vec::new(), &fault);
        }
        Ok(out)
    }

    /// A writer step begins (a transaction, a follow, a timer): the blobs settled if a commit
    /// of unknown outcome left them so, and the writer's time set to the wall clock, at which
    /// everything the step judges and stamps is (`Core::now`). The time.
    pub(crate) fn step_to_now(&mut self) -> Result<u64> {
        if self.blobs_unsettled {
            memo::unrecorded(|| self.settle_blobs())?;
        }
        let now = self.wall().0;
        self.core.time.set(now);
        self.core.mono = self.clock.mono();
        Ok(now)
    }

    /// While the guard lives, this thread judges at the later of the wall clock and the writer's
    /// time (`memo::Clock::judging`), as a read on a view does (`View`): the writer's time and
    /// wakes stay as they are. None inside a computation, which judges at its own time.
    pub(crate) fn judging(&self) -> Option<memo::Judging> {
        (!memo::computing()).then(|| self.core.time.judging(self.wall().0.max(self.core.time.writer())))
    }

    /// `f` over the stamped state, judged as a read is (`judging`): `View`'s reads of the state
    /// alone, on the live state.
    pub(crate) fn judged<T>(&self, f: impl FnOnce(&State) -> T) -> T {
        let _j = self.judging();
        f(&self.core.st)
    }

    /// `f` judged as a read is (`judging`).
    pub(crate) fn judging_now<T>(&mut self, f: impl FnOnce(&mut Engine) -> T) -> T {
        let _j = self.judging();
        f(self)
    }

    /// `f`'s answer for `k`, kept in `memo` while everything it read stands (`osis_base::memo`):
    /// how a caller outside the engine keeps what it read of it. Outside a memo's computation it
    /// is judged at the wall clock, as a read is, so a kept answer never outlives an expiry or
    /// `until` it read.
    pub fn memo<K: std::hash::Hash + Eq + Clone, V: Clone + PartialEq + std::fmt::Debug>(&mut self, kept: &Kept<K, V>, k: &K, f: impl Fn(&mut Engine) -> Result<V>) -> Result<V> {
        self.judging_now(|e| {
            let k = (e.instance, k.clone());
            let mut at = (e, kept);
            memo::Memo::get_in(&mut at, |c| &c.1.0, &k, |c| f(&mut *c.0))
        })
    }

    /// The engine of node `id` over `store`, its indexes empty (`create` writes them, `open`
    /// loads them).
    fn over(store: Store, store_rng: SeededRng, blobs: Arc<dyn osis_store::Ciphertext>, cfg: Config, clock: Arc<dyn Clock>, mut rng: Box<dyn osis_crypto::NodeRng>, id: Identity) -> Engine {
        let (session, expiring) = sessions(id.tid(), &mut *rng);
        let rows = store.row_changes();
        // its one writer is `run`, each transaction undone whole (`memo::Undoable`)
        let store = store.undoable();
        Engine { instance: INSTANCES.fetch_add(1, std::sync::atomic::Ordering::Relaxed), store, store_rng, blobs, blob_stamps: Default::default(), blob_seq: 1, blobs_unsettled: false, failed_seen: (0, 0), taken_failed: false, depth: 0, loads: 0, rng, core: Core::new(id, (clock.now_wall_ms().0, clock.mono()), session, expiring, rows), eph: crate::ephemeral::Eph::default(), clock, cfg, #[cfg(debug_assertions)] index_unchecked: false, #[cfg(debug_assertions)] verdicts_unchecked: false, #[cfg(debug_assertions)] changed_since_whole: 0, #[cfg(debug_assertions)] rolled_back: false, #[cfg(debug_assertions)] pasts: Default::default(), #[cfg(debug_assertions)] last_tx_wall: None, #[cfg(debug_assertions)] loading: false, #[cfg(test)] index_poked: false, #[cfg(debug_assertions)] check_every_tx: false }
    }

    /// A new node over an empty backend: a fresh signing key, its node thing and node root
    /// (`bootstrap`).
    pub fn create(backend: Box<dyn Backend>, root: Box<dyn RootStorage>, blobs: Arc<dyn osis_store::Ciphertext>, cfg: Config, clock: Arc<dyn Clock>, mut rng: Box<dyn osis_crypto::NodeRng>) -> Result<Engine> {
        let store = Store::create(backend, root, cfg.store, &mut *rng)?;
        let mut seed = [0u8; 32];
        rng.fill_bytes(&mut seed);
        let store_rng = SeededRng::from_seed(seed);
        let id = Identity::generate(&mut *rng);
        let mut e = Engine::over(store, store_rng, blobs, cfg, clock, rng, id);
        // the signing seed, then the node thing's creation nonce
        let seed_bytes = [e.core.id.seed().expose().as_slice(), e.core.id.record().nonce()].concat();
        // a new store: its (empty) persisted index is current
        e.run(|tx| {
            tx.txn.put_local(records::SEED, &seed_bytes, Shred::No)?;
            index::write_all(tx)
        })?;
        e.bootstrap()?;
        e.start_detection();
        Ok(e)
    }

    /// Opens an existing node and re-examines its pending commits.
    pub fn open(backend: Box<dyn Backend>, root: Box<dyn RootStorage>, blobs: Arc<dyn osis_store::Ciphertext>, cfg: Config, clock: Arc<dyn Clock>, mut rng: Box<dyn osis_crypto::NodeRng>) -> Result<Engine> {
        let mut store = Store::open(backend, root, cfg.store)?;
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
        let node_root = {
            let mut txn = store.transaction(&mut store_rng)?;
            txn.get_local(records::NODE_ROOT)?.map(|b| <[u8; osis_base::format::TID_LEN]>::try_from(b.as_slice()).map(Tid::from_bytes).map_err(|_| Error::Corrupt("node root"))).transpose()?
        };
        let mut e = Engine::over(store, store_rng, blobs, cfg, clock, rng, id);
        e.core.node_root = node_root;
        e.load()?;
        Ok(e)
    }

    /// Reads the store whole, as an open does: at open, and in place once the store works again
    /// after a write whose outcome was unknown (`run`).
    fn load(&mut self) -> Result<()> {
        #[cfg(debug_assertions)]
        {
            self.loading = true;
        }
        self.settle_blobs()?;
        self.reload()?;
        self.run(crate::flows::reopen_all)?;
        // a reload inside a transaction is no step's end
        self.settle_outside()?;
        self.forget_gone_causes()?;
        // what this node may not write could not be compacted: weighed once it may
        self.owe_unwritable_held()?;
        self.core.timer_floor = self.next_timer()?.unwrap_or(u64::MAX);
        #[cfg(debug_assertions)]
        {
            self.loading = false;
        }
        Ok(())
    }

    /// The ciphertext store's notes against this store (`blobs::Cipher`): a transaction this
    /// store committed (its sequence at most the one recorded) gets its forgotten blobs and releases, one it did not
    /// gets its holds released. Then the next sequence follows every one seen. At open, and after
    /// a commit whose outcome is unknown.
    fn settle_blobs(&mut self) -> Result<()> {
        let committed = {
            let mut txn = self.store.transaction(&mut self.store_rng)?;
            let v = txn.get_local(records::BLOB_SEQ)?;
            v.map(|b| <[u8; 8]>::try_from(b.as_slice()).map(u64::from_be_bytes).map_err(|_| Error::Corrupt("blob sequence"))).transpose()?.unwrap_or(0)
        };
        let mut t = self.blobs.begin();
        let notes = t.notes()?;
        let mut last = committed;
        for n in &notes {
            if n.seq <= committed {
                for id in &n.forgot {
                    t.forgot(id)?;
                }
            }
            let undo = if n.seq <= committed { &n.releases } else { &n.holds };
            for id in undo {
                t.release(id, false)?;
            }
            // what the engine makes again: as its committed store says (a seal noted, or gone
            // with its bytes kept again)
            let made = if n.seq <= committed { &n.made } else { &n.unmade };
            for (id, len) in made {
                t.made(id, *len, false)?;
            }
            t.unnote(n.seq)?;
            last = last.max(n.seq);
        }
        t.commit()?;
        // holds and releases of transactions never committed went
        self.blob_stamps.wrote_all();
        self.blob_seq = self.blob_seq.max(last + 1);
        self.blobs_unsettled = false;
        Ok(())
    }

    /// The node's first start (`flows::roots::first_start`).
    fn bootstrap(&mut self) -> Result<()> {
        self.run(crate::flows::roots::first_start)
    }

    /// Registers an app schema: typed views of its AKs for undo and large-value write-back
    /// (local writes through typed keys register theirs). Kept in the store: an open
    /// knows every schema registered before.
    pub fn register_schema(&mut self, s: Arc<osis_schema::Schema>) -> Result<()> {
        self.run(|tx| crate::engine::write::keep_schema(tx, &s, true))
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

    /// Reports a diagnostic of the API layer (deduped and rate-limited like the engine's).
    pub fn report(&mut self, d: crate::events::Diagnostic) {
        self.core.events.diagnostic(d, self.clock.mono());
    }

    /// `report`, rate-limited per `remote` it is about (a connection's address, or the kind of
    /// remote where none is known): one remote's flood leaves other remotes' reports.
    pub fn report_from(&mut self, d: crate::events::Diagnostic, remote: Vec<u8>) {
        self.core.events.diagnostic_from(d, remote, self.clock.mono());
    }

    /// The mint admin of `tid` (`None`: a thing minted with a key or an unknown thing).
    pub fn mint_admin(&self, tid: &Tid) -> Option<Tid> {
        self.core.mint_admin(tid)
    }

    /// Whether `tid` is an actor here (spec/keys.md §1 Actors): only an actor holds a role, by a
    /// grant or as mint admin.
    pub fn is_actor(&self, tid: &Tid) -> bool {
        self.core.is_actor(tid)
    }

    /// This node's tid: its node thing, which it writes as.
    pub fn tid(&self) -> Tid {
        self.core.tid()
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
    pub fn subscribe(&mut self) -> Receiver<Event> {
        self.core.events.subscribe()
    }

    /// Tests only (world copies): a subscription whose receiver holds `pending` first
    /// (`Events::test_subscribe_with`).
    #[doc(hidden)]
    pub fn test_subscribe_with(&mut self, pending: Vec<Event>) -> Receiver<Event> {
        self.core.events.test_subscribe_with(pending)
    }

    /// The units pulled anew since the last call (`flows::pull_anew`), keeping them from now on
    /// (a test peer's stand-in for sync's fetch from the start).
    #[doc(hidden)]
    pub fn take_pulled_anew(&mut self) -> BTreeSet<crate::sync::Unit> {
        self.core.pulled_anew.replace(BTreeSet::new()).unwrap_or_default()
    }

    /// The first `limit` local records under `prefix`, read in a store transaction dropped after:
    /// a read of rows alone, for a caller that reads nothing else through a `Tx` (`next_timer`).
    pub(crate) fn scan_local(&mut self, prefix: &[u8], limit: usize) -> Result<Vec<osis_store::KeyValue>> {
        Ok(self.store.transaction(&mut self.store_rng)?.scan_local(prefix, &[], limit)?)
    }

    /// What `f` returns, run as a read: in a store transaction dropped after, and whatever `f`
    /// changed in memory undone (`Core::rollback_to`), so it changes nothing. A read does none
    /// of a transaction's end work (`run`): that work follows changes, and a read keeps none.
    /// Caches it filled stay (they hold what is stored). Only for an `f` that changes nothing it
    /// should keep: a change (a lazy take-up) would be undone, dropping every cache, at each call,
    /// so a debug build panics at one that changed anything it undoes, the store or blobs.
    pub(crate) fn read<T>(&mut self, f: impl FnOnce(&mut Tx<'_>) -> Result<T>) -> Result<T> {
        self.judging_now(|e| e.read_now(f))
    }

    /// `read` at the time this thread judges at.
    fn read_now<T>(&mut self, f: impl FnOnce(&mut Tx<'_>) -> Result<T>) -> Result<T> {
        let _s = osis_base::costs::span("read");
        let stretch = memo::Undoable::start();
        let start = self.core.mark();
        let txn = self.store.transaction(&mut self.store_rng)?;
        let mut tx = Tx { txn, blobs: blobs::Cipher::new(&*self.blobs, &self.blob_stamps, self.blob_seq), core: &mut self.core, rng: &mut *self.rng, bound: None, held_pages: Default::default(), publishing: Vec::new(), random: Vec::new() };
        let r = f(&mut tx);
        // a read that changed something would have its change undone, and every cache dropped, at
        // every call
        #[cfg(debug_assertions)]
        {
            let mut moved = tx.core.moved_since(&start);
            moved.extend(tx.txn.wrote().then_some("store"));
            moved.extend(tx.blobs.changed().then_some("blobs"));
            assert!(moved.is_empty(), "Engine::read changed {moved:?}");
        }
        drop(tx);
        self.core.rollback_to(start);
        stretch.end(true);
        r
    }

    /// Runs `f` in one store transaction; events go out once it is durable. The outermost
    /// transaction of a writer step, once committed, ends the step (`step_end`).
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn run<T>(&mut self, f: impl FnOnce(&mut Tx<'_>) -> Result<T>) -> Result<T> {
        self.depth += 1;
        let r = self.run_tx(f);
        self.depth -= 1;
        then(r, || self.step_end())
    }

    /// `f` as one writer step: its transactions end no step of their own, the step ends once
    /// `f` returns `Ok` (`step_end`). A caller that takes a transaction's fault as its own
    /// (`take_units`, `tick`, an ingest) runs so: a fault of the step's end is none of its
    /// transactions'.
    pub(crate) fn in_step<T>(&mut self, f: impl FnOnce(&mut Engine) -> Result<T>) -> Result<T> {
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        then(r, || self.step_end())
    }

    /// The end of a writer step (the outermost `run`, or a move between transactions,
    /// `moved_between`): the tables whose acts run outside a transaction act while any is due
    /// (`settle_outside`), whichever entry point began the step. In a transaction taking one unit
    /// alone (`Core::alone`), the step's end is no part of that unit.
    fn step_end(&mut self) -> Result<()> {
        if self.depth > 0 {
            return Ok(());
        }
        self.depth += 1;
        let was = std::mem::replace(&mut self.core.alone, false);
        let r = self.settle_outside();
        self.core.alone = was;
        self.depth -= 1;
        #[cfg(test)]
        if self.core.end_fault == Some(EndFault::StepEnd) {
            return r.and(Err(Error::Corrupt("a step's end fault (tests)")));
        }
        r
    }

    /// What sync states between transactions moved (`Engine::passes_in_flight`, `set_sourced`,
    /// ...): a transaction runs where a table acting at a transaction's end may be due, and the
    /// step ends (`step_end`).
    pub(crate) fn moved_between(&mut self) -> Result<()> {
        match self.core.tables_may_be_due() {
            true => self.run(|_| Ok(())),
            false => self.step_end(),
        }
    }

    /// `run`'s transaction.
    #[cfg_attr(debug_assertions, track_caller)]
    fn run_tx<T>(&mut self, f: impl FnOnce(&mut Tx<'_>) -> Result<T>) -> Result<T> {
        let _s = osis_base::costs::span("tx");
        // debug builds: what the transaction notes (`osis_base::trace`) is tagged if it rolls back
        #[cfg(debug_assertions)]
        let (trace_mark, caller) = (osis_base::trace::len(), std::panic::Location::caller());
        // a store write failed (the device staying up), or a transaction acting on work taken
        // outside it (`take_units`): everything is read again as an open reads it, so nothing kept
        // in memory beside the store (work an operation took outside the transaction that failed:
        // wakes, due lists) differs from what a restart derives. One
        // whose outcome was unknown (its sync failed) may have landed after all: read once the
        // store works again, under a fresh session (that commit's counters may be taken)
        if self.reload_owed() {
            let w = self.store.writes();
            let seen = std::mem::replace(&mut self.failed_seen, (w.failed, w.unknown));
            let taken = std::mem::take(&mut self.taken_failed);
            // debug builds: what the reload replaces was what the store loads
            #[cfg(debug_assertions)]
            if w.unknown == seen.1 && self.index_unchecked {
                self.check_before_reload();
            }
            if w.unknown != seen.1 {
                self.core.fresh_session();
            }
            if let Err(e) = memo::unrecorded(|| self.load()) {
                self.failed_seen = seen;
                self.taken_failed = taken;
                return Err(e);
            }
            // what it read is durable: subscribers read everything again
            self.core.events.queue(crate::events::Event::Reloaded);
            self.core.events.flush();
        }
        let now = self.step_to_now()?;
        let _after;
        // changes made outside a transaction are not this one's to undo
        self.core.committed();
        #[cfg(test)]
        {
            self.core.end_fault_due = false;
        }
        self.core.memory_tx = false;
        // a rolled-back transaction leaves what a computation running it read as it was
        // (`memo::Undoable`: the indexes and the store are put back whole)
        let undoable = memo::Undoable::start();
        let start = self.core.mark();
        #[cfg(debug_assertions)]
        {
            self.core.unchecked_tx = false;
        }
        // debug builds: what is set outside transactions, which this one leaves as it is
        #[cfg(debug_assertions)]
        let outside = memo::unrecorded(|| Core::rollback_classes(&self.core));
        // debug builds: whether the transaction changed a state or a part
        #[cfg(debug_assertions)]
        let mut changed = false;
        // debug builds: how many commits it changed
        #[cfg(debug_assertions)]
        let mut commits_changed = 0u64;
        // debug builds: whether the transaction was durable (`flows::addenda::missed` after it)
        #[cfg(debug_assertions)]
        let mut durable = false;
        // the blobs it held, once committed
        let mut newly_held: Vec<BlobId> = Vec::new();
        // the ciphertext store committed, or the engine's store tried to: a failure past here
        // undoes less than the transaction wrote, so it ends the stretch kept
        let mut committing = false;
        let r = match self.store.transaction(&mut self.store_rng) {
            Ok(txn) => {
                let mut tx = Tx { txn, blobs: blobs::Cipher::new(&*self.blobs, &self.blob_stamps, self.blob_seq), core: &mut self.core, rng: &mut *self.rng, bound: None, held_pages: Default::default(), publishing: Vec::new(), random: Vec::new() };
                // the persisted index follows the in-memory indexes in the same transaction
                let mut r = f(&mut tx);
                // a memo running `f` reads what `f` reads: the transaction's own work around it
                // (its end's follow-ups, persisting, checks) is no part of `f`'s answer
                _after = memo::Unrecorded::start();
                r = end_flows(&mut tx, r);
                #[cfg(debug_assertions)]
                {
                    durable = !tx.txn.is_memory();
                }
                r = end_drops(&mut tx, r);
                r = end_settle(&mut tx, r);
                // every validity change was judged before the index is persisted
                debug_assert!(r.is_err() || (tx.core.stale_things.is_empty() && tx.core.stale_authors.is_empty() && tx.core.stale_commits.is_empty()), "stale validity left unjudged: {:?} {:?} {:?}", tx.core.stale_things, tx.core.stale_authors, tx.core.stale_commits);
                #[cfg(debug_assertions)]
                if r.is_ok() {
                    commits_changed = tx.core.ix.commits.before().len() as u64;
                    match crate::apply::check_rebuilt(&mut tx) {
                        Ok(c) => changed = c && !tx.txn.is_memory(),
                        Err(e) => r = Err(e),
                    }
                }
                let persisted = {
                    let _s = osis_base::costs::span("tx: persist index");
                    then(then(r, || crate::sides::persist(&mut tx)), || index::persist(&mut tx))
                };
                match persisted {
                    Ok(v) => {
                        let Tx { mut txn, mut blobs, .. } = tx;
                        committing = true;
                        let held: Vec<BlobId> = blobs.newly_held().copied().collect();
                        let _s = osis_base::costs::span("tx: store commit");
                        // add before, remove after: the ciphertext store's holds commit first,
                        // the engine's store records this transaction's sequence with its own
                        // commit, the releases follow it (`blobs::Cipher`)
                        let noted = blobs.noted();
                        // durable whatever the transaction's mode: settling reads it after a crash
                        let mode = txn.is_memory();
                        txn.set_memory(false);
                        let seq = if noted { txn.put_local(records::BLOB_SEQ, &self.blob_seq.to_be_bytes(), Shred::No).map_err(Error::from) } else { Ok(()) };
                        txn.set_memory(mode);
                        let r = seq
                            .and_then(|()| blobs.commit())
                            .and_then(|()| txn.commit().map_err(Error::from));
                        match r {
                            Ok(()) => {
                                if noted {
                                    self.blob_seq += 1;
                                }
                                newly_held = held;
                                // a failure leaves the note: the next settle finishes it
                                self.blobs_unsettled |= blobs.after().is_err();
                                Ok(v)
                            }
                            Err(e) => {
                                self.blobs_unsettled = true;
                                Err(e)
                            }
                        }
                    }
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e.into()),
        };
        match r {
            Ok(v) => {
                undoable.end(false);
                self.core.committed();
                // the node closure is settled as of a committed transaction (a rolled-back one
                // undid its settle)
                #[cfg(debug_assertions)]
                {
                    self.last_tx_wall = Some(now);
                }
                #[cfg(debug_assertions)]
                assert_eq!(memo::unrecorded(|| Core::rollback_classes(&self.core)), outside, "a transaction changed what is set outside transactions (`Core::rollback_classes`)");
                // the blob waits wanting what it held are due (`apply::walks::Walks`)
                for b in &newly_held {
                    self.core.walks.held(b);
                }
                self.core.memory_tx = false;
                self.core.events.flush();
                #[cfg(debug_assertions)]
                {
                    self.index_unchecked |= changed;
                    self.verdicts_unchecked = true;
                    self.changed_since_whole += commits_changed;
                    self.pasts.get_mut().unwrap_or_else(std::sync::PoisonError::into_inner).current = None;
                }
                #[cfg(debug_assertions)]
                if durable && !self.loading && self.check_every_tx && !self.index_poked() {
                    self.check_index();
                }
                // no addendum trigger missed, at the end of every durable transaction (an
                // answer owed only mid-history escapes a check at the drop alone)
                #[cfg(debug_assertions)]
                if durable && !self.loading {
                    self.check_missed_wakes("after a transaction");
                    // no blob wait wants a blob held here unnoted (a lost wake)
                    if self.core.walks.any() {
                        let r = self.check_walks(false);
                        assert!(matches!(r, Ok(()) | Err(Error::Store(_))), "blob waits after a transaction: {:?}", r.err());
                    }
                }
                Ok(v)
            }
            Err(e) => {
                self.core.forget_reach_since(start.reached);
                let walked = start.walked;
                self.core.rollback_to(start);
                crate::apply::walks::rolled_back(&mut self.core, walked);
                // the store's work may have landed in part: only what went back by value is undone
                if committing {
                    undoable.end_values();
                } else {
                    undoable.end(true);
                }
                #[cfg(debug_assertions)]
                {
                    assert_eq!(memo::unrecorded(|| Core::rollback_classes(&self.core)), outside, "a rolled-back transaction changed what is set outside transactions (`Core::rollback_classes`)");
                    osis_base::trace::mark_since(trace_mark, " (rolled back)");
                    osis_base::trace::note(|| format!("tx rolled back at {}:{}: {e:?} ({e})", caller.file().rsplit("src/").next().unwrap_or(caller.file()), caller.line()));
                    // memory must be what the store loads: checked at the end of history, or
                    // before a reload replaces it (`check_before_reload`)
                    self.index_unchecked = true;
                    self.rolled_back = true;
                }
                #[cfg(debug_assertions)]
                if self.check_every_tx && !self.index_poked() && self.store.writes().unknown == self.failed_seen.1 {
                    self.check_before_reload();
                }
                Err(e)
            }
        }
    }

    /// A fresh `Core` loaded from the store (`rebuild`: ignoring the persisted index); whether
    /// it was rebuilt from the commit records.
    fn load_fresh(&mut self, rebuild: bool) -> Result<Option<Vec<(Tid, Ak)>>> {
        self.loads = self.loads.wrapping_add(1);
        let mut fresh = self.blank_core((self.wall().0, self.clock.mono()));
        fresh.events = std::mem::take(&mut self.core.events);
        fresh.link_keys = std::mem::take(&mut self.core.link_keys);
        fresh.held_link_keys = std::mem::take(&mut self.core.held_link_keys);
        // links followed are this session's, as the link keys they hold
        fresh.followed_links = std::mem::take(&mut self.core.followed_links);
        // the pass place never goes back: passes under way began at places below it
        fresh.place = self.core.place;
        fresh.redeliver = std::mem::take(&mut self.core.redeliver);
        fresh.waits = std::mem::take(&mut self.core.waits);
        // the trigger's estimates and due aspects (in memory, an open starts them empty): a write
        // that failed counted more than landed, which costs a weighing at most
        fresh.compaction = std::mem::take(&mut self.core.compaction);
        // memory snapshots owed (a superset is harmless; no open derives them)
        fresh.fallen = std::mem::take(&mut self.core.fallen);
        fresh.pulled_anew = self.core.pulled_anew.take();
        // the sync units' sources are the handle's, set between transactions (`set_sourced`)
        fresh.sourced_elsewhere = std::mem::take(&mut self.core.sourced_elsewhere);
        fresh.kept_at_readers = std::mem::take(&mut self.core.kept_at_readers);
        for t in fresh.kept_at_readers.iter().copied().collect::<Vec<_>>() {
            fresh.kept_scopes.fx.want(t);
        }
        fresh.found = std::mem::take(&mut self.core.found);
        // the passes in flight are sync's, stated between transactions
        fresh.flights = std::mem::take(&mut self.core.flights);
        // loose records are carried by sync's entries, with the table judging them
        fresh.loose = std::mem::take(&mut self.core.loose);
        fresh.loose_records = self.core.loose_records.take();
        fresh.node_root = self.core.node_root;
        // states loaded as stored: still unchecked
        #[cfg(debug_assertions)]
        {
            fresh.unchecked_states = std::mem::take(&mut self.core.unchecked_states);
            fresh.unchecked_rows.extend(std::mem::take(&mut self.core.unchecked_rows));
        }
        // and so is what the sync set's walk takes no path through: the fresh closure is built with the same things away
        fresh.ix.closure.set_away(None, self.core.ix.closure.away().iter().copied().collect())?;
        self.core = fresh;
        let r = {
            let txn = self.store.transaction(&mut self.store_rng)?;
            let mut tx = Tx { txn, blobs: blobs::Cipher::new(&*self.blobs, &self.blob_stamps, self.blob_seq), core: &mut self.core, rng: &mut *self.rng, bound: None, held_pages: Default::default(), publishing: Vec::new(), random: Vec::new() };
            crate::apply::load(&mut tx, rebuild)
        };
        crate::apply::load_waits(&mut self.core);
        #[cfg(debug_assertions)]
        self.core.rebuilt_perm.clear();
        self.core.committed();
        r
    }

    /// An empty `Core` begun at `at` (`Core::new`) with this one's identity, sessions and settings.
    fn blank_core(&self, at: (u64, osis_base::Mono)) -> Core {
        let mut fresh = Core::new(self.core.id.clone(), at, self.core.session, self.core.expiring, self.store.row_changes());
        fresh.later_sessions = self.core.later_sessions;
        fresh.hlc = Hlc::new(self.core.hlc.last());
        fresh.commits_watched = self.core.commits_watched;
        fresh.refs_watched = self.core.refs_watched;
        fresh.commit_listeners = self.core.commit_listeners.clone();
        fresh.skip_writer_rules = self.core.skip_writer_rules;
        #[cfg(test)]
        {
            fresh.check_ingest = self.core.check_ingest;
            fresh.whole_apply = self.core.whole_apply;
        }
        fresh
    }

    /// An open from the persisted index and a rebuild from the commit records each compute the
    /// indexes and role timelines this node holds (spec/validity.md §1.6: validity is
    /// a function of the held set), the open's load reading no blob (what a held
    /// record needs is in the store, whatever blobs expiry or a drop took; its sweep reads the
    /// `secrets.0` states whole, a paged one's pages too) and judging every part as held. Both load in a transaction that is dropped, so the store is as it was. Panics with the
    /// difference. Debug builds run it at the end of the engine's history (its drop), with the
    /// verdicts (`checked_verdicts`) and states (`checked_states`) left unchecked; tests call it
    /// where a reproducer's point is.
    #[doc(hidden)]
    pub fn check_index(&mut self) {
        let r = self.checked_index();
        assert!(r.is_ok(), "check_index: {:?}", r.err());
    }

    /// Debug builds: `check_index` after every transaction from now on (`check_every_tx`), so a
    /// test holds each step of an input to a fresh load, not only the input's end; nothing in
    /// release builds.
    #[doc(hidden)]
    pub fn check_every_tx(&mut self, on: bool) {
        #[cfg(debug_assertions)]
        {
            self.check_every_tx = on;
        }
        let _ = on;
    }

    /// Whether a test edited an index in memory past the store (`index_poked`).
    #[cfg(debug_assertions)]
    fn index_poked(&self) -> bool {
        #[cfg(test)]
        return self.index_poked;
        #[cfg(not(test))]
        false
    }

    /// `check_index`, a store failure returned (every other failure panics, naming the engine
    /// copy: `NamesCopy`).
    fn checked_index(&mut self) -> Result<()> {
        #[cfg(debug_assertions)]
        let _named = NamesCopy("index check");
        #[cfg(debug_assertions)]
        {
            self.checked_verdicts();
            // the walk reads every held commit as the index says now: an input moved untouched
            // leaves it behind for good
            let behind = self.core.walk_behind(self.core.ix.commits.keys());
            assert!(behind.is_none(), "check_index: the walk reads {behind:?} behind the index");
            self.checked_changed()?;
        }
        // link keys are derived: held exactly while `hold_link_key` or a followed link names them
        let named: BTreeSet<Tid> = self.core.held_link_keys.keys().chain(self.core.followed_links.all().values().filter_map(|l| l.as_ref())).copied().collect();
        assert_eq!(self.core.link_keys.keys().copied().collect::<BTreeSet<_>>(), named, "link keys: held or named by a followed link");
        // the node closure is as of the last transaction: a role ending at an `until` since moves
        // it at the next one (`Engine::tick`), and a walk afresh now reads the clock past it
        #[cfg(debug_assertions)]
        let settled = self.last_tx_wall.is_none_or(|w| w == self.wall().0);
        #[cfg(not(debug_assertions))]
        let settled = true;
        match if settled { self.checked_closure() } else { Ok(()) } {
            Err(e @ Error::Store(_)) => return Err(e),
            r => assert!(r.is_ok(), "node closure walked afresh: {:?}", r.err()),
        }
        // the index is as of the last transaction: a timer due since has not run
        #[cfg(debug_assertions)]
        let at = self.last_tx_wall.unwrap_or(self.core.time.now());
        #[cfg(not(debug_assertions))]
        let at = self.core.time.now();
        for rebuild in [false, true] {
            let mut fresh = self.blank_core((at, self.core.mono));
            // the store's records decoded as this node keeps them: a decode is a function of
            // the record's bytes, compared at each hit (`decoded`), so judging is all redone
            fresh.decoded = std::mem::take(&mut self.core.decoded);
            fresh.link_keys = self.core.link_keys.clone();
            // a link followed is synced, so its grants count (`rotation::role_here`)
            fresh.followed_links = self.core.followed_links.clone();
            let mut rng = SeededRng::from_u64(0);
            let mut store_rng = SeededRng::from_u64(0);
            let load = || -> Result<Option<u64>> {
                let txn = self.store.transaction(&mut store_rng)?;
                let mut tx = Tx { txn, blobs: blobs::Cipher::new(&*self.blobs, &self.blob_stamps, 0), core: &mut fresh, rng: &mut rng, bound: None, held_pages: Default::default(), publishing: Vec::new(), random: Vec::new() };
                // a transaction that left the index stale (`index::invalidate`: commit records
                // changed outside the in-memory indexes) is followed by a reload
                if !index::current(&mut tx)? {
                    return Ok(None);
                }
                crate::apply::load(&mut tx, rebuild)?;
                // what the load read of blobs: none but a rebuild's
                let loaded = tx.blobs.reads;
                // then the open's sweep (`Engine::load`; a rebuild's load runs it): every
                // `secrets.0` state and pending commit's boxes read whole again, so a live index
                // lacking what they give now fails here, not only after a restart; a state
                // stored as a paged part reads its pages, held with the part
                if !rebuild {
                    crate::flows::reopen_all(&mut tx)?;
                }
                // the persisted grants rows are what the role commits' records read, one each
                #[cfg(debug_assertions)]
                if rebuild {
                    let mut rows = index::load_perm(&mut tx)?;
                    for (id, parts) in std::mem::take(&mut tx.core.rebuilt_perm) {
                        assert_eq!(rows.remove(&id), Some(parts), "node/perm row of {id:?} is stale");
                    }
                    assert!(rows.is_empty(), "node/perm rows without a role commit: {:?}", rows.keys().collect::<Vec<_>>());
                }
                Ok(Some(loaded))
            };
            // its work is not the measured code's (scale checks count work)
            let r = osis_base::costs::paused(|| osis_perm::uncounted(load));
            // what it decoded is the store's as well (the load's transaction is dropped: a
            // record it wrote moved its stamp, so nothing it kept matches)
            self.core.decoded = std::mem::take(&mut fresh.decoded);
            let at = if rebuild { "rebuilt from the commit records" } else { "opened from the persisted index" };
            if let Err(e @ Error::Store(_)) = r {
                return Err(e);
            }
            assert!(r.is_ok(), "{at}: {:?}", r.err());
            let Ok(Some(reads)) = r else { return Ok(()) };
            assert!(rebuild || reads == 0, "{at}: {reads} blob reads");
            // compared typed; the digests' text only for the message
            if !self.core.same_index(&fresh) {
                let d = self.core.index_digest().first_diff(&fresh.index_digest());
                assert!(d.is_none(), "{at} (want: this node's live index, got: its store loaded afresh), the {}", d.unwrap_or_default());
                assert_eq!(fresh.perm_digest(false), self.core.perm_digest(false), "{at}: role timelines");
            }
            // the secrets each pending commit awaits, kept as its reads go (`apply::keys::reread_pending`),
            // are what reading every pending commit afresh finds not held: none held is missed
            for (c, live) in self.core.ix.pend_awaited.iter() {
                if fresh.ix.pending.contains_key(c) {
                    assert_eq!(Some(live), fresh.ix.pend_awaited.get(c), "{at}: the secrets pending {c:?} awaits");
                }
            }
            for (c, got) in fresh.ix.pend_awaited.iter() {
                if self.core.ix.pending.contains_key(c) {
                    assert_eq!(self.core.ix.pend_awaited.get(c), Some(got), "{at}: the secrets pending {c:?} awaits");
                }
            }
            if !rebuild {
                // Interim (issues/perm-eval-cost.md): an open reads every header to
                // give the walk its delta facts (`validity::reading`), until the walk's store is
                // the engine's index; then: no header of an unlinked commit is decoded
                assert_eq!(crate::apply::validity::misjudged(&fresh), None, "{at}: judged anew");
            }
        }
        #[cfg(debug_assertions)]
        self.checked_whole();
        Ok(())
    }

    /// Debug builds: what changed since the end checks last ran, checked in proportion to it:
    /// each aspect a transaction joined or dropped into holds its bodies' join
    /// (`checked_states`), and each aspect whose rows a transaction wrote or should have has a
    /// row for every held part and no other (`leaving::rows_exact`).
    #[cfg(debug_assertions)]
    fn checked_changed(&mut self) -> Result<()> {
        self.checked_states()?;
        let rows = std::mem::take(&mut self.core.unchecked_rows);
        osis_base::costs::paused(|| osis_perm::uncounted(|| memo::unrecorded(|| self.read(|tx| crate::retention::leaving::rows_exact(tx, &rows)))))?;
        self.index_unchecked = false;
        Ok(())
    }

    /// Debug builds: the whole index check ran, so this engine's history and every past shared
    /// with its copies is checked (`whole_check_due`).
    #[cfg(debug_assertions)]
    fn checked_whole(&mut self) {
        self.changed_since_whole = 0;
        self.rolled_back = false;
        let pasts = std::mem::take(self.pasts.get_mut().unwrap_or_else(std::sync::PoisonError::into_inner));
        for p in pasts.all.iter().chain(&pasts.current) {
            p.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Debug builds: whether the end checks run the whole index check (`check_index`, O(the
    /// history held)), so its cost stays in proportion to this engine's own work: where its
    /// transactions changed at least as many commits as it holds since the check last ran, where
    /// one rolled back (only the whole check compares memory with the store), or where a past it
    /// shares with a copy is not checked yet (a copied world's history, checked by the first of
    /// its copies to end). Otherwise only what changed is checked (`checked_changed`). Not
    /// caught but by the whole check: an index row derived wrongly from records other than those
    /// a transaction changed (one the incremental path should have rewritten when another record
    /// arrived), and memory left unlike the store where nothing rolled back.
    #[cfg(debug_assertions)]
    fn whole_check_due(&self) -> bool {
        let pasts = self.pasts.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.rolled_back || pasts.all.iter().any(|p| !p.load(std::sync::atomic::Ordering::Relaxed)) || self.changed_since_whole > 0 && self.changed_since_whole >= self.core.ix.commits.len() as u64
    }

    /// Debug builds: the pasts a copy of this engine starts with: this one's and, where its
    /// history is not wholly checked, the past up to now, shared with every copy taken since its
    /// last transaction.
    #[cfg(debug_assertions)]
    pub(crate) fn pasts_for_copy(&self) -> std::sync::Mutex<Pasts> {
        let mut mine = self.pasts.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        mine.all.retain(|p| !p.load(std::sync::atomic::Ordering::Relaxed));
        let mut all = mine.all.clone();
        if mine.current.is_none() && (self.changed_since_whole > 0 || self.rolled_back || self.index_unchecked) {
            let p = Arc::new(std::sync::atomic::AtomicBool::new(false));
            mine.all.push(p.clone());
            mine.current = Some(p);
        }
        all.extend(mine.current.clone());
        std::sync::Mutex::new(Pasts { all, current: None })
    }

    /// Debug builds: the whole verdict checks, run at the end of the history (not per
    /// transaction: each costs O(everything held)) when a transaction ran since they last did.
    /// Every held commit's flags are what judging it now gives (`validity::misjudged`: what was
    /// not re-judged has not changed). Panics with the first difference.
    #[cfg(debug_assertions)]
    fn checked_verdicts(&mut self) {
        if !std::mem::take(&mut self.verdicts_unchecked) {
            return;
        }
        let core = &self.core;
        osis_base::costs::paused(|| {
            osis_perm::uncounted(|| {
                memo::unrecorded(|| {
                    let d = crate::apply::validity::misjudged(core);
                    assert!(d.is_none(), "end of history: {} changed outside the re-judged set", d.unwrap_or_default());
                })
            })
        });
    }

    /// Debug builds: each aspect valid joins or covered drops changed since the rebuild check
    /// last read it (`Core::unchecked_states`) holds exactly the join of its held bodies
    /// (`apply::check_states`), read in a transaction dropped after. Panics with the difference; a failing read returned.
    #[cfg(debug_assertions)]
    fn checked_states(&mut self) -> Result<()> {
        let aspects = std::mem::take(&mut self.core.unchecked_states);
        if aspects.is_empty() {
            return Ok(());
        }
        osis_base::costs::paused(|| osis_perm::uncounted(|| memo::unrecorded(|| self.read(|tx| crate::apply::check_states(tx, aspects)))))
    }

    /// Rebuilds every in-memory cache and index from the store (keeps identity, clock and
    /// subscribers; tests call it for what an open reads).
    #[doc(hidden)]
    pub fn reload(&mut self) -> Result<()> {
        let rebuilt = match self.load_fresh(false) {
            Ok(r) => r,
            // a persisted index that does not decode is rebuilt from the commit records
            Err(Error::Corrupt(_)) => self.load_fresh(true)?,
            Err(e) => return Err(e),
        };
        if let Some(stale) = rebuilt {
            // states judged by other rules re-joined, then the index persisted for the next open
            self.run(|tx| {
                for (tid, ak) in &stale {
                    crate::apply::rejoin(tx, tid, ak)?;
                }
                index::write_all(tx)
            })?;
        } else {
            // the node closure walked afresh (`sync::units::settle`), and walks evaluated or
            // continued at open saved for the next
            self.run(|_| Ok(()))?;
        }
        self.start_detection();
        Ok(())
    }

    /// Dispute detection on, once the store is loaded (`crate::sides`): what arrives from here
    /// on may raise one.
    fn start_detection(&mut self) {
        self.core.detect = true;
    }
}

/// Debug builds: the end of the engine's history checks what its transactions left unchecked
/// (`check_index`, `checked_states`), unless a panic is already unwinding.
#[cfg(debug_assertions)]
impl Drop for Engine {
    fn drop(&mut self) {
        // nor on a half-loaded core, nor when a write's outcome is unknown (the next transaction
        // would load the store again)
        if std::thread::panicking() || self.loading || self.store.writes().unknown != self.failed_seen.1 {
            return;
        }
        // a by-hand replay inspecting a failing world (`OSIS_NO_END_CHECKS=1`)
        if !osis_base::testenv::end_checks() {
            return;
        }
        #[cfg(test)]
        if self.index_poked {
            return;
        }
        let r = self.end_checks();
        // a store that fails (a crash test's) has nothing to check
        assert!(matches!(r, Ok(()) | Err(Error::Store(_))), "end of history: {:?}", r.err());
        if r.is_ok() {
            self.check_missed_wakes("end of history");
            let r = self.check_walks(true);
            assert!(matches!(r, Ok(()) | Err(Error::Store(_))), "blob waits at the end of history: {:?}", r.err());
            // every held blob with a seal is made again byte for byte (notes/slim-design.md B)
            let (_, failed) = self.check_seals();
            assert!(failed.is_empty(), "held blobs not made again from their seals at the end of history:\n{}", failed.join("\n"));
            // every strip due is written in the transaction that makes it due
            let unwritten = self.unwritten_strips();
            assert!(unwritten.is_empty(), "strips due and not written at the end of history: {unwritten:?}");
        }
    }
}

/// Debug builds: the stretches of history an engine shares with its copies, each set once one
/// of the engines sharing it ran the whole index check, which read it (`whole_check_due`): a
/// copied world's history is checked once, by the first of its copies to end.
#[cfg(debug_assertions)]
#[derive(Default)]
pub(crate) struct Pasts {
    /// Every past not known checked: those this engine was copied with and those it gave copies.
    all: Vec<Arc<std::sync::atomic::AtomicBool>>,
    /// The past up to now, given to copies taken since this engine's last transaction.
    current: Option<Arc<std::sync::atomic::AtomicBool>>,
}

/// Debug builds: a check failing past it prints which engine copy it failed in
/// (`osis_base::trace::copy()`), as the panic unwinds: copies of one node (a world played twice, a
/// shrink's candidates, the reference twins) share its tid and session.
#[cfg(debug_assertions)]
struct NamesCopy(&'static str);

#[cfg(debug_assertions)]
impl Drop for NamesCopy {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("{} failed in engine copy {}", self.0, osis_base::trace::copy());
        }
    }
}

#[cfg(debug_assertions)]
impl Engine {
    /// Debug builds, before a reload replaces memory (a write failed, or work taken outside a
    /// transaction that failed): memory is what the store loads (`check_index`: an open and a
    /// rebuild of it), so a field a rolled-back transaction left changed fails before the reload
    /// hides it. Every other rollback is checked at the end of history (the drop). Skipped as the
    /// drop's check is.
    fn check_before_reload(&mut self) {
        if std::thread::panicking() || self.loading || !osis_base::testenv::end_checks() {
            return;
        }
        #[cfg(test)]
        if self.index_poked {
            return;
        }
        // what the check's loads decode is not the history's (tests count decodes)
        let decoded = self.core.decoded.clone();
        let r = self.end_checks();
        self.core.decoded = decoded;
        assert!(matches!(r, Ok(()) | Err(Error::Store(_))), "before a reload: {:?}", r.err());
    }

    /// Debug builds: the end of the history's index checks: the whole check where due
    /// (`whole_check_due`), else what changed (`checked_changed`).
    fn end_checks(&mut self) -> Result<()> {
        if self.whole_check_due() {
            self.checked_index()
        } else if self.index_unchecked {
            self.checked_changed()
        } else {
            Ok(())
        }
    }

    /// Debug builds: no addendum trigger missed (`flows::addenda::missed`), and no
    /// waiting split path a fresh attempt opens (`apply::paths::missed`), counting nothing.
    fn check_missed_wakes(&mut self, when: &str) {
        let m = osis_base::costs::paused(|| osis_perm::uncounted(|| memo::unrecorded(|| self.read(crate::flows::addenda::missed))));
        assert!(matches!(m, Ok(None) | Err(Error::Store(_))), "{when}: an addenda trigger missed: {m:?}");
        let p = osis_base::costs::paused(|| osis_perm::uncounted(|| memo::unrecorded(|| self.read(crate::apply::paths::missed))));
        assert!(matches!(p, Ok(None) | Err(Error::Store(_))), "{when}: a split path's wake missed: {p:?}");
    }
}


#[cfg(test)]
mod tests {
    use crate::local_peer::{LocalPeer, Peer};
    use crate::Mutation;
    use osis_base::{Ak, Role, Tid, Value, Time};
    use std::collections::BTreeSet;

    // spec/history.md §8 (Dropping a body): what each part state answers. One state per part, so
    // no part is both held and dropped or missing, and only a held one is a whole replace.
    #[test]
    fn each_part_state_answers_alone() {
        use super::{Dropped, Hold, Missing};
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let a = lp.peers[0].engine.tid();
        let mut m = Mutation::new();
        lp.peers[0].engine.new_thing(&mut m, a);
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        let mut meta = lp.peers[0].engine.core.ix.commits.get(&id).unwrap().clone();
        meta = super::Meta::of(meta.view.clone(), meta.header.clone(), meta.received, meta.origin, None, meta.signed(), vec![true], vec![Hold::Body { whole: true }]);
        // (holds, body gone, leftover, own live, bare, whole, dropped, missing)
        let answers = |m: &super::Meta| (m.holds(0), m.body_gone(0), m.stripped(0), m.own_live(0), m.own_gone(0), m.whole(0), m.is_dropped(0), m.missing(0));
        let cases = [
            (Hold::Body { whole: true }, (true, false, false, false, false, true, false, false)),
            (Hold::Body { whole: false }, (true, false, false, false, false, false, false, false)),
            (Hold::Leftover { whole: true, own_live: true }, (true, true, true, true, false, true, false, false)),
            (Hold::Leftover { whole: false, own_live: false }, (true, true, true, false, true, false, false, false)),
            (Hold::Dropped(Dropped::default()), (false, true, false, false, false, false, true, false)),
            (Hold::Missing(Missing::ToFetch), (false, false, false, false, false, false, false, true)),
        ];
        for (h, want) in cases {
            meta.set_hold(0, h.clone());
            assert_eq!(answers(&meta), want, "{h:?}");
        }
        // marking a part not held a whole replace changes nothing
        meta.set_hold(0, Hold::Missing(Missing::Plain));
        meta.set_whole(0);
        assert_eq!(meta.hold_all()[0], Hold::Missing(Missing::Plain));
        // no such part: nothing held, nothing set
        meta.set_hold(1, Hold::Body { whole: true });
        assert!(meta.parts() == 1 && !meta.holds(1) && !meta.missing(1));
    }

    fn digest(p: &Peer) -> String {
        format!("{}\n{}", p.engine.core.ix.contents(), p.engine.perm_digest(false))
    }

    /// Runs `f` with the store's next write failing and checks that every index is as
    /// it was and equals a fresh open's (`check_index`; counting the failures in `failed`), then
    /// runs `f` again on the same engine: the store recovered in place.
    fn failing<T>(p: &mut Peer, failed: &mut usize, mut f: impl FnMut(&mut super::Engine) -> crate::Result<T>) -> T {
        let before = digest(p);
        p.backend.faults().at(0, osis_store::Fault::Fail);
        let r = f(&mut p.engine);
        p.backend.faults().revive();
        match r {
            Ok(v) => v,
            Err(_) => {
                *failed += 1;
                assert_eq!(digest(p), before, "a failed transaction changed the indexes");
                p.engine.check_index();
                f(&mut p.engine).unwrap()
            }
        }
    }

    use crate::rotation::tests::grant;

    fn write(m: &mut Mutation, t: Tid, v: &str) {
        m.set(t, &Ak::new("t:reg.0").unwrap(), &Value::Str(v.into())).unwrap();
    }

    // spec: none (engine internals). A read changes nothing (`Engine::read`): one that writes is
    // caught (debug builds) rather than undone at every call.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "Engine::read changed")]
    fn a_read_that_writes_is_caught() {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let p = &mut lp.peers[0];
        let a = p.engine.tid();
        let mut m = Mutation::new();
        let t = p.engine.new_thing(&mut m, a);
        p.engine.commit(m).unwrap();
        let _ = p.engine.read(|tx| {
            let mut m = Mutation::new();
            write(&mut m, t, "read");
            super::Engine::commit_tx(tx, m)
        });
    }

    // spec/commits.md §4 (applies in one storage transaction): a transaction whose store commit
    // fails leaves every index (`Indexes`) and the timelines as they were, for local
    // commits and for received ones, applied or pending.
    #[test]
    fn failed_transaction_restores_indexes() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, b, c) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let mut failed = 0;
        let new_thing = |e: &mut super::Engine, admin: Tid, actor: bool| {
            let mut m = Mutation::new();
            let t = if actor { e.new_actor_in(&mut m, admin) } else { e.new_thing(&mut m, admin) };
            write(&mut m, t, "new");
            e.commit(m).map(|_| t)
        };
        let g = failing(&mut lp.peers[0], &mut failed, |e| new_thing(e, a, true));
        lp.hold(g);
        failing(&mut lp.peers[0], &mut failed, |e| e.grant(&g, &b, &grant(Role::Write)));
        failing(&mut lp.peers[0], &mut failed, |e| e.grant(&g, &c, &grant(Role::Admin)));
        lp.sync(0, 1).unwrap();
        lp.advance(1_000);
        failing(&mut lp.peers[1], &mut failed, |e| {
            let mut m = Mutation::new();
            write(&mut m, g, "b");
            e.commit(m)
        });
        lp.sync(1, 0).unwrap();
        lp.advance(1_000);
        failing(&mut lp.peers[0], &mut failed, |e| new_thing(e, g, false));
        failing(&mut lp.peers[0], &mut failed, |e| e.lower(&g, &crate::flows::Lowering { holder: b, new: None, retain: None }));
        // received in reverse: most wait for what they depend on, then apply together
        // what g's unit carries
        let mut pks = lp.packages_of(0, &g).unwrap();
        pks.retain(|p| !lp.peers[2].engine.core.ix.commits.contains_key(&p.id));
        pks.reverse();
        for pk in &pks {
            failing(&mut lp.peers[2], &mut failed, |e| e.ingest(&pk.bytes, pk.blobs.clone()));
        }
        // what waited comes again, as node-sync fetches it
        for pk in pks.iter().rev() {
            failing(&mut lp.peers[2], &mut failed, |e| e.ingest(&pk.bytes, pk.blobs.clone()));
        }
        assert!(failed >= 6 + pks.len() / 2, "{failed} of {} failed", 6 + pks.len());
        lp.sync(0, 2).unwrap();
        // every commit on g applied (what waited came again, then as node-sync fetches what it
        // lacks); beside them only peer 2's own (its addendum to the removal)
        let own = [c, lp.peers[2].engine.tid()];
        let others = |p: &Peer| p.engine.core.ix.commits.iter().filter(|(_, m)| !own.contains(&m.view.author) && m.view.aspects.iter().any(|a| a.tid == g)).map(|(id, _)| *id).collect::<BTreeSet<_>>();
        assert_eq!(others(&lp.peers[2]), others(&lp.peers[0]));
        assert!(lp.peers[2].engine.core.ix.pending.is_empty());
    }

    // spec/commits.md §4: a commit whose store write's sync fails may have landed (the memory
    // goes back, the store may not): the next transaction reads the store again, and memory
    // equals what an open finds, after a restart too, and after a power cut drops the write.
    #[test]
    fn a_commit_of_unknown_outcome_leaves_memory_as_an_open_finds_it() {
        for cut in [false, true] {
            for n in 0.. {
                let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
                let p = &mut lp.peers[0];
                let a = p.engine.tid();
                let mut m = Mutation::new();
                let t = p.engine.new_thing(&mut m, a);
                p.engine.commit(m).unwrap();
                p.backend.faults().at(n, osis_store::Fault::Unsynced);
                let mut m = Mutation::new();
                write(&mut m, t, "maybe");
                let r = p.engine.commit(m);
                p.backend.faults().revive();
                if p.backend.faults().writes() <= n {
                    assert!(r.is_ok());
                    break;
                }
                assert!(r.is_err());
                if cut {
                    p.backend.power_cut();
                    p.root.power_cut();
                    p.restart(n).unwrap();
                }
                let mut m = Mutation::new();
                write(&mut m, t, "after");
                p.engine.commit(m).unwrap();
                p.engine.check_index();
                p.restart(n + 100).unwrap();
                p.engine.check_index();
            }
        }
    }

    // spec/commits.md §4, spec/history.md §5: the same for compaction, purge-on-replace covers and expiry by `tick`,
    // and a commit received a part at a time.
    #[test]
    fn failed_transaction_restores_indexes_retention() {
        use osis_schema::{PurgeBy};
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, b) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
        let (reg, kept) = (Ak::new("t:reg.0").unwrap(), Ak::new("t:kept.0").unwrap());
        let mut failed = 0;
        let g = failing(&mut lp.peers[0], &mut failed, |e| {
            let mut m = Mutation::new();
            let t = e.new_thing(&mut m, a);
            write(&mut m, t, "new");
            // `kept` purged on replace
            m.set(t, &osis_schema::core_types::RETENTION, &osis_schema::core_types::RetentionSetting::of(kept.clone(), osis_schema::History::PurgeOnReplace)).unwrap();
            e.commit(m).map(|_| t)
        });
        lp.hold(g);
        let c = lp.peers[2].engine.tid();
        failing(&mut lp.peers[0], &mut failed, |e| e.grant(&g, &b, &grant(Role::Write)));
        failing(&mut lp.peers[0], &mut failed, |e| e.grant(&g, &c, &grant(Role::Read)));
        lp.sync(0, 1).unwrap();
        lp.sync(0, 2).unwrap();
        lp.advance(10);
        // an older write by 1, delivered last
        let mut m = Mutation::new();
        m.set(g, &kept, &Value::Str("v".into())).unwrap();
        let v = lp.peers[1].commit(m).unwrap().unwrap();
        lp.advance(10);
        let keep0 = PurgeBy::Writer;
        let now = lp.peers[0].engine.wall();
        let two = failing(&mut lp.peers[0], &mut failed, |e| {
            // two aspects: received a part at a time below; both expire (one expiry per commit)
            let mut m = Mutation::new();
            m.purge_by(g, &kept, keep0).unwrap();
            m.set(g, &kept, &Value::Str("w".into())).unwrap();
            write(&mut m, g, "w");
            m.expires(g, &reg, Time(now.0 + 60_000)).unwrap();
            m.expires(g, &kept, Time(now.0 + 60_000)).unwrap();
            e.commit(m).map(Option::unwrap)
        });
        lp.advance(10);
        failing(&mut lp.peers[0], &mut failed, |e| {
            let mut m = Mutation::new();
            m.set(g, &kept, &Value::Str("y".into())).unwrap();
            e.commit(m)
        });
        failing(&mut lp.peers[0], &mut failed, |e| e.snapshot(&g, &reg));
        let vpk = lp.packages_for(1, 0).unwrap().into_iter().find(|p| p.id == v).unwrap();
        failing(&mut lp.peers[0], &mut failed, |e| e.ingest(&vpk.bytes, vpk.blobs.clone()));
        // peer 2: what g's unit carries, the two-aspect commit's parts one at a time
        let pks = lp.packages_of(0, &g).unwrap();
        let tpk = pks.iter().find(|p| p.id == two).unwrap().clone();
        let blob = osis_commit::CommitBlob::decode(&tpk.bytes).unwrap();
        let first = osis_commit::rewrite(&blob, |ai| ai != 0).encode();
        for pk in pks.iter().filter(|p| p.id != two) {
            failing(&mut lp.peers[2], &mut failed, |e| e.ingest(&pk.bytes, pk.blobs.clone()));
        }
        failing(&mut lp.peers[2], &mut failed, |e| e.ingest(&first, tpk.blobs.clone()));
        failing(&mut lp.peers[2], &mut failed, |e| e.ingest(&tpk.bytes, tpk.blobs.clone()));
        failing(&mut lp.peers[2], &mut failed, |e| e.ingest(&vpk.bytes, vpk.blobs.clone()));
        // past the expiry: drops and expiry run on both
        lp.advance(2 * 3_600_000);
        for i in [0, 2] {
            failing(&mut lp.peers[i], &mut failed, |e| e.tick());
        }
        let s = failing(&mut lp.peers[0], &mut failed, |e| e.snapshot(&g, &kept)).unwrap();
        let spk = lp.peers[0].engine.package(&s).unwrap().unwrap();
        failing(&mut lp.peers[2], &mut failed, |e| e.ingest(&spk.bytes, spk.blobs.clone()));
        assert!(failed >= 12, "{failed} failed");
        assert_eq!(lp.peers[2].engine.get(&g, &kept).unwrap(), lp.peers[0].engine.get(&g, &kept).unwrap());
        assert!(lp.peers[2].engine.core.ix.pending.is_empty());
    }

    // spec: none (the local schema of an app AK, notes/data-model.md AKs): the highest
    // version registered or written with types it, also after a restart; a stale registration
    // never downgrades it; an equal version registered again replaces it.
    #[test]
    fn local_schema_keeps_highest_version() {
        let parse = |rev: u64, ty: &str| std::sync::Arc::new(osis_schema::parse("t.osis", &format!("revision {rev};\naspect t:a.0: {ty};\n")).unwrap());
        let rev = |p: &Peer| p.engine.core.schemas.get("t:a.0").map(|s| (s.revision, s.aspects["t:a.0"].ty.clone()));
        let mut p = Peer::new(0, Time(1_700_000_000_000)).unwrap();
        let (v2, v1, v2b) = (parse(2, "int"), parse(1, "string"), parse(2, "bool"));
        p.engine.register_schema(v2.clone()).unwrap();
        p.engine.register_schema(v1).unwrap();
        assert_eq!(rev(&p), Some((2, v2.aspects["t:a.0"].ty.clone())), "a lower version never replaces");
        p.restart(0).unwrap();
        assert_eq!(rev(&p), Some((2, v2.aspects["t:a.0"].ty.clone())), "kept in the store");
        p.engine.register_schema(v2b.clone()).unwrap();
        p.restart(0).unwrap();
        assert_eq!(rev(&p), Some((2, v2b.aspects["t:a.0"].ty.clone())), "an equal version registered again replaces");
        // a failed transaction's registration goes with its record, and a later one keeps it
        let v3 = parse(3, "int");
        let r: crate::Result<()> = p.engine.run(|tx| {
            crate::engine::write::keep_schema(tx, &v3, true)?;
            Err(crate::Error::Misuse("fails after registering"))
        });
        assert!(r.is_err());
        assert_eq!(rev(&p).map(|r| r.0), Some(2), "rolled back");
        p.engine.register_schema(v3).unwrap();
        p.restart(0).unwrap();
        assert_eq!(rev(&p).map(|r| r.0), Some(3), "registered again after a failed transaction");
    }
}
