//! What `read` stands on (`Ground`): the engine's judgement of what S carries, read per (S,
//! commit) as memo values; the own store's entries of S per commit; each source's stream of S
//! (`known`, per commit and source); and the acts read does. Every value read is a memo or a
//! stamped read, so `Effects` follows it, and each feed (`*_added`) is a cursor over an index's
//! own log; `Live` is the product's, a test's ground is a table of stamped values.
//!
//! A unit is judged here where this node opens it (`reads`: read, or an actor's key unit), and, kept in a blind
//! store, its role entries alone: the ground names no other body of one.

use crate::session::RequestId;
use crate::store::{Source, Stand};
use crate::types::{ConnId, Entry, Result, Unit};
use osis_base::{BlobId, CommitId, Role, Tid, Time, Ts};
use osis_engine::sync::{Bodies, BodyFacts, BodyId, Entry as Body, Loss, PartSet, PieceLink, RecordId, SealedSet, Strip};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// One source of S (spec/sync-opens.md §4): a member S of a record in memory, connected or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SrcView {
    /// Where its rows live: its record, else the connection.
    pub at: Source,
    /// It keeps S in a blind store (a store source); else it reads S.
    pub store: bool,
}

/// What a source holds of one commit's entries under S (`known`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// Present there and not removed since.
    pub present: BTreeSet<BlobId>,
    /// Deleted there as this node saw (a deletion event, or a refusal as tombstoned), within
    /// `TOMBSTONE_LIFETIME`.
    pub deleted: BTreeSet<BlobId>,
}

/// What the node holds of one blob (spec/sync-compaction.md §1 Duplicates): `None` while its
/// bytes are not held (an entry without bytes is no duplicate).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobInfo {
    /// The parts this node opened (or sealed) of it.
    pub parts: PartSet,
    /// The sections it holds that this node did not open, by digest: compared by bytes alone.
    pub sealed: SealedSet,
    /// A per-unit copy (spec/sync-judgement.md §1).
    pub copy: bool,
}

/// What read stands on and what it does.
pub trait Ground {
    /// Commits the engine came to hold since the last call (all of them at the first: a start).
    fn commits_added(&mut self) -> Vec<CommitId>;
    /// Entries of a read S in the own store whose commit this node holds, since the last call (all
    /// of them at the first: a start): an entry added or changed, its blob coming to name a
    /// commit (opened or sealed here), or that commit coming to be held. Each is judged under S
    /// whether or not S carries a body of it (spec/sync-judgement.md §3: one it carries none of is
    /// outside the required set). An entry of a commit not held (pending, parked) is not judged:
    /// unjudged blobs are kept within the pending bounds (§1 Unjudged blobs).
    fn entries_added(&mut self) -> Result<Vec<(Unit, BodyId)>>;
    /// Of the entries `entries_added` went over since the last call, those of a read S in the
    /// own store whose commit pends whole (`unjudged`).
    fn unjudged_added(&mut self) -> Result<Vec<(Unit, BlobId)>> {
        Ok(Vec::new())
    }
    /// Whether the own store holds entry `b` of read S and its commit pends whole, not parked
    /// (`Engine::pends_unjudged`; spec/sync-judgement.md §1 Unjudged blobs).
    fn unjudged(&mut self, s: &Unit, b: &BlobId) -> Result<bool> {
        let _ = (s, b);
        Ok(false)
    }
    /// Whether every pass in flight as blob `b`'s commit came to pend has ended
    /// (`Engine::pend_passes_ended`; a stamped read): an unjudged entry of it leaves then.
    fn unjudged_over(&mut self, b: &BlobId) -> bool {
        let _ = b;
        true
    }
    /// The pass place now (`Engine::pass_place`): a complete pass of S counts for what happened
    /// here only when begun after it (spec/sync-status.md §1).
    fn place(&mut self) -> u64;
    /// A complete pass of S begun after pass place `since` ended (`Status::passed_since`; a
    /// stamped read).
    fn passed(&mut self, s: &Unit, since: u64) -> bool;
    /// Entry `b` of S leaves the own store with no tombstone (judged outside S's required set
    /// here: judged so wrongly, it is logged or pulled again once required).
    fn unlog(&mut self, s: &Unit, b: &BlobId) -> Result<()>;
    /// `c`'s bodies under S (`Engine::unit_bodies`).
    fn bodies(&mut self, s: &Unit, c: &CommitId) -> Result<Bodies>;
    /// The units held here under which `c` has a body (`Engine::body_units`).
    fn units(&mut self, c: &CommitId) -> Result<Arc<BTreeSet<Unit>>>;
    fn facts(&mut self, s: &Unit, c: &BodyId) -> Result<BodyFacts>;
    /// `c`'s body under S taken as covered: per delta needing a carrier (holding a live write,
    /// kept, or dropped as covered and not purged), the commits whose entries under S would
    /// carry it (spec/sync-compaction.md §1 Carriers, `Engine::carriers`): one of each set must
    /// be held where the body leaves. Empty: none needed. Asked only where an entry of the body
    /// would leave: it moves with every snapshot extending the body's chain of covers.
    fn carriers(&mut self, s: &Unit, c: &BodyId) -> Result<Vec<BTreeSet<BodyId>>>;
    /// `c`'s judgement under S went idle: what `facts` keeps of it may go (`Engine::unfollow_facts`).
    fn unfollow_facts(&mut self, s: &Unit, c: &BodyId) {
        let _ = (s, c);
    }
    /// Brings the ground's rows kept per key up to date before judging (a judgement depends on a
    /// row as last refreshed).
    fn refresh(&mut self) -> Result<()> {
        Ok(())
    }
    /// The ground mark of `c`'s body here (`Engine::body_ground_mark`): it moves with any move of
    /// what its verdict reads (spec/sync-judgement.md §5).
    fn ground_mark(&mut self, s: &Unit, c: &BodyId) -> u64;
    /// Source `at`'s stream shows an entry of S this node wants and lacks (`Streams::shows_wanted`):
    /// a delete or a logging again there waits (spec/sync-judgement.md §4 Inputs first).
    fn shows_wanted(&mut self, s: &Unit, at: &Source) -> bool;
    /// Whether this node writes S's thing now, so stamps and deletes there (`Engine::writes`).
    fn writes(&mut self, s: &Unit) -> bool;
    /// This node opens S, or keeps it in a blind store and judges its role entries (`Store::holding`): read
    /// judges nothing else.
    fn reads(&mut self, s: &Unit) -> bool;
    /// Whether body `c` of S is what every node holding S opens (`Engine::role_entry`), so no stamp vouches for
    /// it and no store takes a delete of it.
    fn role_entry(&mut self, s: &Unit, c: &BodyId) -> bool {
        let _ = (s, c);
        false
    }
    /// The key units by which a stamp or delete on S is judged beside its own role entries (`Engine::keys_of`).
    fn keys(&mut self, s: &Unit) -> Vec<Unit> {
        let _ = s;
        Vec::new()
    }
    /// Units whose holding moved since the last call (every one at the first): one coming to be read judges its bodies, which a judgement while it was not read
    /// left unfollowed.
    fn holdings_moved(&mut self) -> Vec<Unit>;
    /// No thing of S's sync unit holds a part that may hold a strong as a header only
    /// (spec/sync-judgement.md §3 outside the required set): until then
    /// nothing is judged outside it.
    fn unit_settled(&mut self, s: &Unit) -> Result<bool>;
    /// A reader can pull S from here: this node publishes a `dial.0` entry, or a connection shares S
    /// (spec/sync-judgement.md §4 Own store).
    fn pullable(&mut self, s: &Unit) -> Result<bool>;
    /// S's first sync here ended (`Store::first_synced`, spec/sync-streams.md §5; a stamped read),
    /// or S's thing was minted here (nothing to sync first).
    fn first_synced(&mut self, s: &Unit) -> Result<bool>;
    /// This node may log `c`'s body under S now (`Engine::may_log`, spec/sync-judgement.md §3
    /// Loggable): must-hold only while it may.
    fn may_log(&mut self, s: &Unit, c: &BodyId) -> Result<bool>;
    /// The time (not followed: `Read` follows it through its clock).
    fn now(&self) -> Time;

    /// The entries of `c` in this node's own store of S.
    fn own(&mut self, s: &Unit, c: &BodyId) -> Result<Vec<Entry>>;
    /// Whether a store of S would take the stamp `e` bears (`Engine::stamp_taken`); none borne: not.
    fn stamp_taken(&mut self, s: &Unit, e: &Entry) -> bool;
    /// Whether blob `b` is a log of S's body `body` (`Engine::holds_entry`).
    fn holds_body(&mut self, body: &Body, b: &BlobId) -> bool {
        let _ = (body, b);
        true
    }
    /// Whether entry `e`'s wrap is one for S here (`Engine::wrap_for`): one under a key that counts no more is
    /// no log of a body.
    fn wrap_for(&mut self, s: &Unit, e: &Entry) -> bool {
        let _ = (s, e);
        true
    }
    /// Stamps entry `b` of S in place: the same blob and wrap.
    fn stamp(&mut self, s: &Unit, b: &BlobId) -> Result<()>;
    /// This node's own tombstones of `c`'s entries under S.
    fn own_tombstones(&mut self, s: &Unit, c: &BodyId) -> Result<Vec<BlobId>>;
    fn blob(&mut self, b: &BlobId) -> Result<Option<BlobInfo>>;
    /// Held blob `b` carries a part that strips here (purged, past its bounds, destroyed, dropped
    /// as covered by a snapshot reaching it; `Engine::strip_of`): must-not-hold wherever it is logged
    /// (spec/sync-judgement.md §3 per blob), with what a delete of it at a peer waits for.
    fn gone(&mut self, b: &BlobId) -> Option<Strip>;
    /// Held blob `b` of `body` loses to `o`, another held blob of it (`Engine::blob_loses`,
    /// spec/sync-judgement.md §3 Per blob); `stands`: whether each may stand as the body's log.
    fn loses(&mut self, body: &Body, b: &BlobId, o: &BlobId, stands: (bool, bool)) -> Result<Option<Loss>>;
    /// Blob `b`, as opened here, carries a part counting as never received here
    /// (`Engine::blob_gives_missing`): fetched, it gives that part.
    fn gives_missing(&mut self, b: &BlobId) -> bool;
    /// `there`, the blobs of `c` held at a place, carry what only a blob carries of its body and
    /// no purge request reopens it (`Engine::neither`, spec/sync-judgement.md §4 Neither): a delete
    /// of it there stands, and nothing of it is relayed there.
    fn neither(&mut self, s: &Unit, c: &BodyId, there: &BTreeSet<BlobId>) -> Result<bool>;

    /// The sources of S, up or away: a member S of each record in memory (a take or a release
    /// moves none).
    fn sources(&mut self, s: &Unit) -> Arc<Vec<SrcView>>;
    /// One source of S (read per source, so a source's change moves its rows alone).
    fn source(&mut self, s: &Unit, at: &Source) -> Option<SrcView>;
    /// The connection holding `at`'s record, once it runs: where what is owed there
    /// goes (`read/owed.rs`).
    fn connected(&mut self, at: &Source) -> Option<ConnId>;
    /// Whether an actor of this side on `conn` may sign a Delete under S. Stamped.
    fn may_sign(&mut self, conn: ConnId, s: &Unit) -> bool;
    /// Source `at` told on the connection it is on now that it is full for S (spec/sync-streams.md §4 Full).
    fn told_full(&mut self, at: &Source, s: &Unit) -> bool;
    /// Commit `c` is held here (applied or judged): one that is not is not judged (spec/sync-judgement.md
    /// §1 Unjudged blobs).
    fn holds(&mut self, c: &CommitId) -> bool;
    /// Commit `c` pends here whole (`Engine::pends_unjudged`): none of its entries is judged, at a source no more than here.
    fn pends(&mut self, c: &CommitId) -> bool;
    /// The sources, up now or away, whose stream shows an entry of `c` under S present (one
    /// showing it deleted only is never idle there, so its verdict moving judges it again).
    fn shown_at(&mut self, s: &Unit, c: &BodyId) -> Result<BTreeSet<Source>>;
    /// Sources of S whose view was written (joined or changed) since the last call.
    fn sources_added(&mut self) -> Vec<(Unit, Source)>;
    fn seen(&mut self, at: &Source, s: &Unit, c: &BodyId) -> Result<Seen>;
    /// `known` rows written since the last call (a source holds an entry of the commit,
    /// or its removal); at the first call (a start) every one present.
    fn seen_added(&mut self) -> Result<Vec<(Source, Unit, BodyId)>>;
    /// Some source's stream shows an entry of `c` under S present.
    fn present_anywhere(&mut self, s: &Unit, c: &BodyId) -> Result<bool>;
    /// Every source of S heard out (spec/sync-status.md §1), at once with no peer to wait for on S
    /// (`Status::heard_out_or_alone`).
    fn heard_out(&mut self, s: &Unit) -> Result<bool>;
    fn stand(&mut self, at: &Source, s: &Unit, c: &BodyId) -> Result<Option<Stand>>;

    /// Held commit `c`'s `ts` (`Engine::commit_ts`): what is logged together goes in this order.
    fn ts(&mut self, c: &CommitId) -> Option<Ts>;
    /// Logs `c`'s body under S in the own store; its blob, or `None` when it cannot be logged here.
    /// Not `fresh`: a held blob of it not tombstoned under S, verbatim under a wrap for S, else a
    /// fresh encryption. `fresh` (logged again once, spec/sync-judgement.md §5): always a fresh encryption. A fresh
    /// encryption is `Engine::seal_body`'s alone, given every held blob of the commit
    /// (spec/keys.md §10 Passing on: refused while it may not be made).
    /// `skip`: entries it replaces, never logged verbatim.
    fn log_own(&mut self, s: &Unit, c: &BodyId, fresh: bool, skip: &[BlobId]) -> Result<Option<BlobId>>;
    /// The entry leaves the own log, its tombstone noting `c`.
    fn drop_own(&mut self, s: &Unit, b: &BlobId, c: &BodyId) -> Result<()>;
    fn lift(&mut self, s: &Unit, b: &BlobId) -> Result<()>;
    /// Entry `b` of S fetched on `conn` (streams' Fetch, spec/sync-judgement.md §4 Dropped
    /// bodies): a body counting missing again.
    fn fetch(&mut self, conn: ConnId, s: &Unit, b: &BlobId) -> Result<()>;
    /// Commit `c`'s body under S asked for by ID on `conn` (streams' Want, spec/sync-judgement.md
    /// §4 Asked by ID): a body counting missing.
    fn want(&mut self, conn: ConnId, s: &Unit, c: &BodyId) -> Result<()>;
    /// A Delete of entry `b` of S on `conn`, signed as whom this node writes S's thing, naming piece salt `salt` where
    /// it is a freed link's: the request, if one went.
    fn delete(&mut self, conn: ConnId, s: &Unit, b: &BlobId, salt: Option<[u8; 16]>) -> Result<Option<RequestId>>;
    fn set_stand(&mut self, at: &Source, s: &Unit, c: &BodyId, stand: &Stand) -> Result<()>;

    /// The records S carries, those in the clear (`open`) or the sealed ones
    /// (`Engine::unit_records`).
    fn record_needs(&mut self, s: &Unit, open: bool) -> Result<BTreeSet<RecordId>> {
        let _ = (s, open);
        Ok(BTreeSet::new())
    }
    /// The record blobs of that kind known here under S, in the own store or at a source.
    fn record_blobs(&mut self, s: &Unit, open: bool) -> Result<BTreeMap<BlobId, RecordBlob>> {
        let _ = (s, open);
        Ok(BTreeMap::new())
    }
    /// Whether this node may log a record blob of that kind under S now.
    fn may_log_records(&mut self, s: &Unit, open: bool) -> bool {
        let _ = (s, open);
        true
    }
    /// Logs record `r`, of that kind, under S in the own store, a fresh encryption where its blob
    /// is deleted here or at a source of S.
    fn log_record(&mut self, s: &Unit, r: &RecordId, open: bool) -> Result<()> {
        let _ = (s, r, open);
        Ok(())
    }
    /// The links of `c`'s body of `parts`, where its pieces start (`Engine::piece_roots`;
    /// spec/sync-judgement.md §1).
    fn piece_roots(&mut self, c: &CommitId, parts: &osis_engine::sync::PartSet) -> Result<Arc<Vec<PieceLink>>> {
        let _ = (c, parts);
        Ok(Arc::default())
    }
    /// What lies one step below piece `p`: `None` while it is not held (`Engine::piece_below`).
    fn piece_below(&mut self, p: &PieceLink) -> Result<Option<Arc<Vec<PieceLink>>>> {
        let _ = p;
        Ok(None)
    }
    /// What the own store has of piece `b` under S.
    fn piece(&mut self, s: &Unit, b: &BlobId) -> Result<PieceAt> {
        let _ = (s, b);
        Ok(PieceAt::Absent)
    }
    /// The source's stream shows blob `b` under S present (a piece, a freed link, a record
    /// blob).
    fn blob_shown(&mut self, at: &Source, s: &Unit, b: &BlobId) -> bool {
        let _ = (at, s, b);
        false
    }
    /// Whether it shows `b` as a role entry, which no store takes a delete of.
    fn role_shown(&mut self, at: &Source, s: &Unit, b: &BlobId) -> bool {
        let _ = (at, s, b);
        false
    }
    /// The source's stream showed blob `b` under S deleted (a Deleted event, or a refusal as
    /// tombstoned).
    fn blob_deleted(&mut self, at: &Source, s: &Unit, b: &BlobId) -> Result<bool> {
        let _ = (at, s, b);
        Ok(false)
    }
    /// Logs held piece `p` under S in the own store, its wrap open where a role entry links it, else filler.
    fn log_piece(&mut self, s: &Unit, p: &PieceLink) -> Result<()> {
        let _ = (s, p);
        Ok(())
    }
    /// The engine opens entry `b` of S again from the store (its body counts missing again).
    fn take(&mut self, s: &Unit, b: &BlobId) -> Result<()> {
        let _ = (s, b);
        Ok(())
    }
    /// The engine takes piece `b` from the store's entry of it under S (`Engine::take_piece`).
    fn take_piece(&mut self, s: &Unit, b: &BlobId) -> Result<()> {
        let _ = (s, b);
        Ok(())
    }
    /// The role by which this node may write a value linking `p` again now, if it may (`Engine::repairs`).
    fn repairs(&mut self, p: &PieceLink) -> Option<Role> {
        let _ = p;
        None
    }
    /// Repairs pieces `b` of own commit `c` in one commit (spec/sync-store.md §1 Repair,
    /// `Engine::relink`).
    fn repair(&mut self, c: &CommitId, b: &BTreeSet<BlobId>) -> Result<()> {
        let _ = (c, b);
        Ok(())
    }
    /// Freed links judged freed since the last call (all of them at the first: a start).
    fn freed_added(&mut self) -> Vec<(BlobId, Tid)> {
        Vec::new()
    }
    /// Freed link `b` of thing `t`, by its piece salt, while it is in the set and no bytes of `b` held here deny
    /// it is `t`'s piece (`Engine::freed_link`).
    fn freed_link(&mut self, b: &BlobId, t: &Tid) -> Result<Option<[u8; 16]>> {
        let _ = (b, t);
        Ok(None)
    }
    /// The units read here carrying thing `t` (`Engine::carrying`).
    fn carrying(&mut self, t: &Tid) -> Result<BTreeSet<Unit>> {
        let _ = t;
        Ok(BTreeSet::new())
    }
    /// The own store's entry `b` under S, of a blob naming no commit, leaves, a tombstone kept:
    /// a freed link's piece.
    fn drop_blob(&mut self, s: &Unit, b: &BlobId) -> Result<()> {
        let _ = (s, b);
        Ok(())
    }
    /// Freed link `b` of `t` leaves the set: no entry of it is known here.
    fn freed_done(&mut self, b: &BlobId, t: &Tid) -> Result<()> {
        let _ = (b, t);
        Ok(())
    }
    /// Commit `c` as the engine judges it for forgetting (spec/history.md §12 Forgetting,
    /// `Engine::forgettable`): `None` once it is not held, else whether the engine would forget
    /// it once no entry of it is known.
    fn forgettable(&mut self, c: &CommitId) -> Result<Option<bool>> {
        let _ = c;
        Ok(Some(false))
    }
    /// `c` left read (no longer held): what `forgettable` and `covered_drops` keep of it may go
    /// (`Engine::unfollow_commit`).
    fn unfollow_fate(&mut self, c: &CommitId) {
        let _ = c;
    }
    /// Each blob of `c` as a body (`Engine::blob_body`) under each unit where an entry or a
    /// tombstone of it is held here (`Store::naming`, `Store::tombstoned_under`) and under each
    /// of `at`, whatever units carry a body of it now.
    fn known_under(&mut self, c: &CommitId, at: &BTreeSet<Unit>) -> Result<BTreeSet<(Unit, BodyId)>> {
        let _ = (c, at);
        Ok(BTreeSet::new())
    }
    /// The held parts of `c` that drop as covered now (`Engine::covered_drops`).
    fn covered_drops(&mut self, c: &CommitId) -> Result<Vec<(Tid, osis_base::Ak)>> {
        let _ = c;
        Ok(Vec::new())
    }
    /// Drops part `(t, ak)` of `c` as covered (`Engine::drop_body`).
    fn drop_body(&mut self, c: &CommitId, t: &Tid, ak: &osis_base::Ak) -> Result<()> {
        let _ = (c, t, ak);
        Ok(())
    }
    /// Forgets commits `cs`, IDs included (`Engine::forget_commits`).
    fn forget_commits(&mut self, cs: &[CommitId]) -> Result<()> {
        let _ = cs;
        Ok(())
    }
}

/// What the own store has of a piece under S (`Ground::piece`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PieceAt {
    Absent,
    Held(Entry),
    /// Tombstoned: never logged again under that blob ID.
    Tombstoned,
}

/// One record blob under S.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordBlob {
    pub id: RecordId,
    /// The own store's entry of it.
    pub own: Option<Entry>,
    /// The own store holds its tombstone.
    pub tombstoned: bool,
    /// The sources whose streams show it.
    pub shown: BTreeSet<Source>,
    /// Those that showed it deleted.
    pub deleted: BTreeSet<Source>,
    /// Something here awaits its record.
    pub awaited: bool,
}
