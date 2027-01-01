//! Status (spec/sync-status.md): sources and caught up, the complete pass, own commits held
//! elsewhere, and what `status` and `wait` say per unit.
//!
//! **Principle:** status says only what is true now, per unit, of the sources connected now;
//! nothing is synced with nobody connected, and no word of a peer counts until its stream showed
//! it (a source is caught
//! up once this side applied its stream to the end and it applied everything served to it).
//!
//! S's sources are opens' (`Opens::up`), and what each is caught up on, full or refusing streams', all stamped: so a
//! unit's status is read when asked, from its sources: O(sources of S), nothing per unit while idle and nothing on a push
//! that changes no answer someone asked for. Status itself keeps what needs acting on, each an `Effects` key over stamped
//! values:
//! - per own commit under a read S: held elsewhere (§2), recorded on the entry durably
//!   (`Store::set_elsewhere`);
//! - per self-revoke the engine waits on: whether it is out (spec/keys.md §12 By its own self-revoke,
//!   `revoke_done`). Told to the engine (`Engine::revoke_done`);
//! - complete passes (spec/sync-status.md §1) of each unit the engine wants one of, a fresh Pull at each source,
//!   ended by every source caught up since and every recorded peer read at its next connection,
//!   or `PASS_WAIT_MS` on the monotonic clock; each end told to the engine
//!   (`note_complete_pass`). Its start is also a wall-dated row (`Ground::set_pass_begun`), kept
//!   while it is under way and only to say how much was waited before a restart: a start begins
//!   each pass under way at the stop again, its wait cut by the wall time since the row, between
//!   0 and `PASS_WAIT_MS`; a row ahead of the wall clock (set back across a restart) counts as
//!   now and is rewritten so, so each run waits at most `PASS_WAIT_MS` and what the wall clock
//!   shows waited across restarts adds up;
//! - passes over the sources connected now, of each S leave waits on (spec/sync-set.md §3
//!   Release): a fresh Pull at each source, ended by every source caught up since, waiting for
//!   no recorded peer and no clock (`heard_since`); nothing durable, as leave's wait is not;
//! - per thing read, whether this node is stranded there (spec/sync-status.md §4): the engine's word (it opens
//!   no current key) for as long as a complete pass begun since takes to end. Nothing is asked of anyone.
//!
//! Only `handle` makes outputs: reading status or a wait changes nothing.

mod live;
mod standing;

pub use live::{Connected, Live};
pub use standing::{Everything, Standing};
pub(crate) use standing::Counted;

use crate::opens::Opens;
use crate::read::{Read, Verdict};
use crate::store::Source;
use crate::streams::Streams;
use crate::types::{ConnId, Cx, Holding, RecordId, Result, Scope, Unit, Waiting};
use osis_base::memo::{Clock, Effects, Feed, Stamped, StampedSet};
use osis_base::{ActorId, BlobId, CommitId, Mono, Time};
use osis_engine::sync::BodyId;
use osis_proto::limits::PASS_WAIT_MS;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// One source's state for S (spec/sync-status.md §3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceStatus {
    pub at: Source,
    pub caught_up: bool,
    pub full: bool,
    pub refusing: bool,
}

impl SourceStatus {
    /// A full or refusing source is named, not waited on (§1).
    pub fn waited(&self) -> bool {
        !self.full && !self.refusing
    }
}

/// How S stands here now (spec/sync-status.md §3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncStatus {
    /// How this node holds S (none: S is no longer in the sync set, a source still sharing it).
    pub holding: Option<Holding>,
    /// Its sources, by connection: none is unconnected.
    pub sources: BTreeMap<ConnId, SourceStatus>,
    /// Read with no current key opened, and a complete pass begun since it was found so is under way: what
    /// opens one may still come. Not synced.
    pub settling: bool,
    /// Stranded here (spec/sync-status.md §4): whose writes left it so, as it sees, whom an admin may revoke
    /// where one was hostile.
    pub stranded: Option<BTreeSet<ActorId>>,
    /// While a complete pass of S waits: the recorded peers it waits for.
    pub pass_waits: Option<BTreeSet<RecordId>>,
    /// This node's own commits under S not held elsewhere yet (none: not known yet).
    pub unheld: Option<usize>,
    /// Those of them that no source of another unit carrying S's thing holds either.
    pub only_here: Option<usize>,
}

/// How a thing stands here, over the units carrying it (spec/sync-status.md §3), best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Synced,
    Syncing,
    Unconnected,
    Stranded,
}

impl SyncStatus {
    /// Every source caught up but those named full or refusing, and one such at least (§1).
    pub fn heard_out(&self) -> bool {
        heard_out(self.sources.values().map(|x| (x.waited(), x.caught_up)))
    }

    /// What `wait` waits for: heard out, every own commit under S held elsewhere (§3), and no
    /// stranding settling.
    pub fn synced(&self) -> bool {
        self.heard_out() && self.unheld == Some(0) && !self.settling
    }
}

/// How a thing stands by `units`, those carrying it, each as it stands (§3); `own` its own unit: its thing unit
/// where it is read, else its kept unit.
///
/// Invariant: synced only where each own commit on the thing is held elsewhere under one of `units`. The own unit
/// holds every such commit, so with no source it still says which are held nowhere; another with none says nothing.
pub fn stands<'a>(own: &Unit, units: impl Iterator<Item = (&'a Unit, &'a SyncStatus)> + Clone) -> State {
    if units.clone().any(|(_, u)| u.stranded.is_some()) {
        return State::Stranded;
    }
    if units.clone().all(|(_, u)| u.sources.is_empty()) {
        return State::Unconnected;
    }
    let done = |s: &Unit, u: &SyncStatus| match u.sources.is_empty() {
        false => u.synced(),
        true => s != own || (u.only_here == Some(0) && !u.settling),
    };
    match units.clone().all(|(s, u)| done(s, u)) {
        true => State::Synced,
        false => State::Syncing,
    }
}

/// The own unit of the thing that `units` carry (`stands`).
pub fn own_unit(t: osis_base::Tid, units: &BTreeSet<Unit>) -> Unit {
    if units.contains(&Unit::Thing(t)) { Unit::Thing(t) } else { Unit::Kept(t) }
}

/// Over (waited, caught up) per source: a source full or refusing is not waited on, and only
/// such sources is no more heard out than none (§1).
fn heard_out(sources: impl Iterator<Item = (bool, bool)>) -> bool {
    let mut any = false;
    for (waited, caught_up) in sources {
        if waited {
            if !caught_up {
                return false;
            }
            any = true;
        }
    }
    any
}

/// What status reads of opens and streams when asked (all stamped reads, memo-safe).
pub trait Net {
    /// S's sources now (`Opens::up`).
    fn sources(&self, s: &Unit) -> BTreeMap<ConnId, Source>;
    /// Every unit shared with somebody, connected or not.
    fn shared(&self) -> Vec<Unit>;
    /// Some peer is to be waited for on S (`Opens::waited`): none the grants give nothing.
    fn waited(&self, s: &Unit) -> bool;
    /// The place of the Pull whose answer S's stream on `conn` is caught up by (none: not caught
    /// up, both ways: spec/sync-status.md §1), among `pull_seq`'s.
    fn caught_since(&self, conn: ConnId, s: &Unit) -> Option<u64>;
    /// The Pulls sent so far (`Streams::pull_seq`): a pass begun now counts only a Pull sent
    /// after it, whatever the clock reads.
    fn pull_seq(&self) -> u64;
    /// The peer on `conn` told on it that it is full for S (spec/sync-streams.md §4 Full).
    fn full(&self, conn: ConnId, s: &Unit) -> bool;
    fn refusing(&self, at: Source, s: &Unit) -> bool;
}

/// What status reads and does at a settle besides `Net` (the product's is `Live`; a test's a
/// fake). Reads are stamped.
pub trait Ground {
    fn net(&self) -> &impl Net;
    /// The monotonic clock (a pass's `PASS_WAIT_MS` runs on it).
    fn mono(&self) -> Mono;
    /// The latest wall reading: dates a pass's start row, which says only how much a pass begun
    /// again at a start waited already.
    fn now(&self) -> Time;
    /// The start of each pass under way, kept durably: one row per S, written as it begins.
    fn passes_begun(&mut self) -> Result<BTreeMap<Unit, Time>>;
    /// Writes S's pass start (`Some`, as it begins) or drops it (`None`, as it ends).
    fn set_pass_begun(&mut self, s: &Unit, at: Option<Time>) -> Result<()>;
    /// The units this node syncs whose entry moved since `f`'s last read (`Store::holding`: the sync set, and
    /// each leaving one while it waits); its first gives every one.
    fn synced_moved(&mut self, f: &mut Option<Feed<Unit>>) -> Vec<Unit>;
    fn synced(&mut self, s: &Unit) -> Option<Holding>;
    /// Whether the source at `at`, held by `conn`, shows `b` present under S (`Streams::knows`).
    fn knows(&self, at: Source, conn: ConnId, s: &Unit, b: &BlobId) -> bool;
    /// The records holding S as a member (opens).
    fn records_holding(&mut self, s: &Unit) -> Result<BTreeSet<RecordId>>;
    /// This node's commits and self-revokes with a body under S (engine), whole: what a sync
    /// ID read afresh starts from.
    fn own_commits(&mut self, s: &Unit) -> Result<Arc<BTreeSet<CommitId>>>;
    /// Cursors over the (S, own commit) pairs `own_commits` gains and loses from now on (engine).
    fn own_feed(&mut self) -> osis_engine::sync::OwnFeed;
    /// Brings what `own_feed` gives up to date (engine).
    fn follow_own(&mut self) -> Result<()>;
    /// Whether `c` is among `own_commits(s)` now (engine).
    fn own_has(&mut self, s: &Unit, c: &CommitId) -> bool;
    /// The self-revokes whose secrets wait on being held elsewhere (engine).
    fn self_revokes(&mut self) -> Arc<BTreeSet<CommitId>>;
    /// `c`'s bodies under S (engine): one per time its deltas end.
    fn bodies(&mut self, s: &Unit, c: &CommitId) -> Result<Vec<BodyId>>;
    /// Read's verdict on body `c` under S.
    fn verdict(&self, s: &Unit, c: &BodyId) -> Option<Verdict>;
    /// The entries of S here holding a blob of body `c` (the engine's `commit_blobs`, the store's
    /// entries: both stamped).
    fn body_entries(&mut self, s: &Unit, c: &BodyId) -> Result<Vec<BlobId>>;
    /// The other blobs holding body `c` (the engine's `holds_entry`) that S holds no entry of
    /// here: another node's log of it, shown at a source.
    fn other_bodies(&mut self, s: &Unit, c: &BodyId) -> Result<Vec<BlobId>>;
    /// Whether a source was recorded holding entry `b` of S, durably.
    fn elsewhere(&mut self, s: &Unit, b: &BlobId) -> Result<bool>;
    fn set_elsewhere(&mut self, s: &Unit, b: &BlobId) -> Result<()>;
    /// Whether some other node may hold `c`'s body under S (spec/sync-status.md §2): a kept
    /// unit's, any; a role commit, where another may hold S's thing at all; any other's only
    /// where one may read it (`Engine::others_may`).
    fn others_hold(&mut self, s: &Unit, c: &CommitId) -> bool;
    /// A connected peer was named S and did not answer yet (`Opens::naming`). Stamped.
    fn naming(&mut self, s: &Unit) -> bool;
    /// The other units carrying S's thing here (the engine's `carrying`). Stamped.
    fn beside(&mut self, s: &Unit) -> Result<Vec<Unit>>;
    /// The connections whose peer shares S by a role that ended, as a sibling's by the self-revoke of what
    /// both hold it through (`Opens::leavers`). Stamped.
    fn leavers(&mut self, s: &Unit) -> Vec<ConnId>;
    /// Whether self-revoke `c` reached one with a role on its thing by a Show, or else whether one is to have it so
    /// (`Opens::end_out`). Stamped.
    fn shown(&mut self, _c: &CommitId) -> Option<bool> {
        None
    }
    /// Tells the engine sync is done waiting for a self-revoke (what it lost is lost now).
    fn revoke_done(&mut self, c: &CommitId) -> Result<()>;
    /// Whether the engine wants a complete pass of S, and the pass place the pass must begin
    /// after (`Engine::pass_wanted`).
    fn pass_wanted(&mut self, s: &Unit) -> Option<u64>;
    /// Begins a pass: the next pass place (`Engine::begin_pass`), one count with role arrivals and
    /// leaves, so a pass counts for a want only when begun above its place.
    fn begin_pass(&mut self) -> u64;
    /// A complete pass of S begun at place `began` ended (the engine drops S from
    /// `pass_wanted` once `began` is above its place).
    fn note_complete_pass(&mut self, s: &Unit, began: u64) -> Result<()>;
    /// The passes in flight now, by the place each began (`begin_pass`; `Engine::passes_in_flight`).
    fn passes_in_flight(&mut self, _at: &BTreeSet<u64>) -> Result<()> {
        Ok(())
    }
    /// Whose writes left this node with no current key it opens of the thing of read S; none where it opens
    /// one (`Engine::stranded`).
    fn stranding(&mut self, s: &Unit) -> Option<BTreeSet<ActorId>>;
    /// The pass place now (`Engine::pass_place`).
    fn place(&mut self) -> u64;
    /// The complete passes read wants, each after its judgements outside S's required set
    /// (`Read::passes_wanted`).
    fn module_passes(&mut self) -> Arc<BTreeMap<Unit, u64>> {
        Arc::default()
    }
    /// The passes over the sources connected now leave waits on, each after the place a sync
    /// ID or a thing it carried left at (`Leave::passes_wanted`, spec/sync-set.md §3 Release).
    fn leave_passes(&mut self) -> Arc<BTreeMap<Unit, u64>> {
        Arc::default()
    }
    /// This node became stranded on read S (a `stranded` notification), by `by`.
    fn stranded_now(&mut self, s: &Unit, by: &BTreeSet<ActorId>);
}

/// A complete pass of S under way (§1).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pass {
    /// When it gives up on the recorded peers, on the monotonic clock: `PASS_WAIT_MS` after it
    /// began, less what it waited before a restart.
    deadline: Mono,
    /// Its pass place (`Ground::begin_pass`): what the engine is told, and what the engine's
    /// and leave's wants are compared with.
    noted: u64,
    /// The recorded peers not read since it began.
    waits: BTreeSet<RecordId>,
    /// The Pulls sent before it began (`Net::pull_seq`): a source is fresh by a later one.
    pulled: u64,
}

/// A pass of S over the sources connected now under way (spec/sync-set.md §3 Release, what a
/// leave waits for): it ends once every source but those full or refusing is caught up from a
/// Pull sent after it began; no recorded peer and no clock is waited for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hearing {
    /// Its pass place (`Ground::begin_pass`): what leave's wants are compared with.
    noted: u64,
    /// The Pulls sent before it began (`Net::pull_seq`): a source is fresh by a later one.
    pulled: u64,
}

/// A thing unit read with no current key opened.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Stranding {
    /// Whose writes left it so.
    by: BTreeSet<ActorId>,
    /// The pass place it was found so at.
    since: u64,
    /// Stranded, and told: a complete pass begun after that ended with it still so (spec/sync-status.md §4).
    told: bool,
}

/// One own commit under S: held elsewhere, and by which entry (to record it).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Held {
    #[default]
    No,
    /// Not under S, but a source of another unit carrying S's thing holds it.
    Beside,
    /// Nobody need hold it under S, or a body of it; the entries of the others.
    Moot(Vec<BlobId>),
    Yes(Vec<BlobId>),
}

impl Held {
    /// Whether S waits for it no more.
    fn done(&self) -> bool {
        matches!(self, Held::Moot(_) | Held::Yes(_))
    }
}

/// A pass's state as its sources now stand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct PassNow {
    /// Recorded peers read since it began.
    read: BTreeSet<RecordId>,
    done: bool,
}

/// Work done, counted (tests: scaling by counting work).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Source states read (status asked, passes judged).
    pub sources: u64,
    /// Own commits judged for held elsewhere.
    pub commits: u64,
    /// Self-revokes judged for done.
    pub revokes: u64,
}

#[derive(Clone)]
pub struct Status {
    clock: Clock,
    set: Option<Feed<Unit>>,
    holding: Stamped<Unit, Holding>,
    /// The (S, own commit) pairs gained and lost since the last settle (`Ground::own_feed`).
    own_feed: Option<osis_engine::sync::OwnFeed>,
    /// Read units whose own commits are to be taken whole (followed afresh).
    own_new: BTreeSet<Unit>,
    held_fx: Effects<(Unit, CommitId), Held>,
    /// Each own commit under a read S held elsewhere there.
    held_pairs: StampedSet<(Unit, CommitId)>,
    /// Those of them that a source holds (not `Held::Moot`).
    at_source: StampedSet<(Unit, CommitId)>,
    /// Per read S whose own commits are known: how many are not held elsewhere.
    unheld: Stamped<Unit, usize>,
    /// The pairs held elsewhere beside S alone (`Held::Beside`), and how many each S has.
    beside: Stamped<Unit, Arc<BTreeSet<CommitId>>>,
    /// The read units each own commit has a body under.
    by_commit: BTreeMap<CommitId, BTreeSet<Unit>>,
    /// Per read S, its own commits as `by_commit` holds them.
    own: BTreeMap<Unit, BTreeSet<CommitId>>,
    revokes_fx: Effects<(), Arc<BTreeSet<CommitId>>>,
    revokes: StampedSet<CommitId>,
    /// Per self-revoke: sync is done waiting for it (held, or not shared, under each read S).
    release_fx: Effects<CommitId, bool>,
    wanted_fx: Effects<Unit, Option<u64>>,
    passes: Stamped<Unit, Pass>,
    pass_fx: Effects<Unit, PassNow>,
    /// Per thing unit read: whose writes left it with no current key opened.
    stranding_fx: Effects<Unit, Option<BTreeSet<ActorId>>>,
    /// Those so.
    strandings: Stamped<Unit, Stranding>,
    /// Per S held, the place (`Engine::pass_place`) of its last complete pass here: what read
    /// waits on. Goes with S.
    done: Stamped<Unit, u64>,
    /// The passes read wants (`Ground::module_passes`), whole.
    modules_fx: Effects<(), Arc<BTreeMap<Unit, u64>>>,
    /// The passes over the connected sources leave waits on (`Ground::leave_passes`), whole.
    leave_fx: Effects<(), Arc<BTreeMap<Unit, u64>>>,
    /// Per S, its pass over the connected sources under way.
    hearings: Stamped<Unit, Hearing>,
    hearing_fx: Effects<Unit, bool>,
    /// Per S, the place of its last pass over the connected sources ended: what a leave waits
    /// on (crate::leave; a complete pass's end counts too, `heard_since`). Goes with S.
    heard: Stamped<Unit, u64>,
    /// S owes another pass once the one under way ends.
    again: BTreeSet<Unit>,
    /// The passes under way at the stop are begun again (at the first settle).
    resumed: bool,
    /// Sources that left since the last settle: what their streams showed still counts for held
    /// elsewhere at that settle (a source closing S in the step that showed an entry, as a peer applying this
    /// node's self-revoke does).
    leaving: BTreeMap<Unit, BTreeMap<ConnId, Source>>,
    work: Work,
}

impl Default for Status {
    fn default() -> Self {
        Status {
            clock: Clock::default(),
            set: None,
            holding: Stamped::default(),
            own_feed: None,
            own_new: BTreeSet::new(),
            held_fx: Effects::new("status: held elsewhere"),
            held_pairs: StampedSet::default(),
            at_source: StampedSet::default(),
            unheld: Stamped::default(),
            beside: Stamped::default(),
            by_commit: BTreeMap::new(),
            own: BTreeMap::new(),
            revokes_fx: Effects::new("status: self-revokes"),
            revokes: StampedSet::default(),
            release_fx: Effects::new("status: self-revoke done"),
            wanted_fx: Effects::new("status: passes wanted"),
            passes: Stamped::default(),
            pass_fx: Effects::new("status: pass"),
            stranding_fx: Effects::new("status: stranded"),
            strandings: Stamped::default(),
            done: Stamped::default(),
            modules_fx: Effects::new("status: passes modules want"),
            leave_fx: Effects::new("status: passes leave waits on"),
            hearings: Stamped::default(),
            hearing_fx: Effects::new("status: pass over the connected sources"),
            heard: Stamped::default(),
            again: BTreeSet::new(),
            resumed: false,
            leaving: BTreeMap::new(),
            work: Work::default(),
        }
    }
}

impl std::fmt::Debug for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Status").field("passes", &self.passes.len()).finish_non_exhaustive()
    }
}

impl Status {
    // ---- the product's entry points ----

    /// The product's settle: over the engine, the store, opens, streams and read.
    /// `pulls`: the connections streams is to Pull again on for a pass (`Streams::again`).
    #[allow(clippy::too_many_arguments)]
    pub fn settle(&mut self, cx: &mut Cx, opens: &Opens, streams: &Streams, read: &Read, leave: &crate::leave::Leave, pulls: &mut Vec<ConnId>) -> Result<bool> {
        self.settle_on(&mut Live { cx, net: Connected { opens, streams }, read, leave }, pulls)
    }

    // ---- the core ----

    /// S is shared no more on `conn` with the source at `at`: what that showed counts for held elsewhere at the next
    /// settle still (what it showed and its close come in one step).
    pub fn left(&mut self, s: Unit, conn: ConnId, at: Source) {
        self.leaving.entry(s).or_default().insert(conn, at);
    }

    /// One settle over `g`: whether anything another module reads changed. `pulls`: the
    /// connections a pass wants a fresh Pull on.
    pub fn settle_on(&mut self, g: &mut impl Ground, pulls: &mut Vec<ConnId>) -> Result<bool> {
        self.clock.set(g.mono().0);
        let mut acted = false;
        self.sync_set(g)?;
        acted |= self.held_elsewhere(g)?;
        self.leaving.clear();
        acted |= self.passes(g, pulls)?;
        // what arrived or lost a need is judged as passes end (spec/history.md §12 What a held
        // thing needs)
        g.passes_in_flight(&self.passes.values().map(|p| p.noted).collect())?;
        acted |= self.strand(g, pulls)?;
        Ok(acted)
    }

    /// The projection of the units this node syncs: a row per S held, read or kept in a blind store (§3), and own commits
    /// followed per read S. A unit leaving the set takes its pass and its row with it, unless
    /// another module still wants that pass.
    fn sync_set(&mut self, g: &mut impl Ground) -> Result<()> {
        let (moved, gone): (Vec<_>, Vec<_>) = g.synced_moved(&mut self.set).into_iter().map(|s| (s, g.synced(&s))).partition(|x| x.1.is_some());
        let gone: Vec<Unit> = gone.into_iter().map(|x| x.0).filter(|s| self.holding.contains_key(s)).collect();
        let (wanted, leave) = if gone.is_empty() { (Arc::default(), Arc::default()) } else { (g.module_passes(), g.leave_passes()) };
        for s in gone {
            self.holding.remove(&s);
            self.done.remove(&s);
            self.heard.remove(&s);
            if !leave.contains_key(&s) && self.hearings.remove(&s).is_some() {
                self.hearing_fx.unwant(&s);
            }
            self.wanted_fx.unwant(&s);
            self.forget_own(&s);
            self.unstrand(&s);
            // its pass goes with it, but where read still wants it
            if !wanted.contains_key(&s) && self.passes.remove(&s).is_some() {
                self.pass_fx.unwant(&s);
                self.again.remove(&s);
                g.set_pass_begun(&s, None)?;
            }
        }
        for (s, h) in moved.into_iter().filter_map(|(s, h)| Some((s, h?))) {
            if self.holding.insert(s, h) == Some(h) {
                continue;
            }
            // what a node makes it makes under its thing's own units; a store's own are role commits
            match h {
                Holding::Read | Holding::Kept => drop(self.own_new.insert(s)),
                Holding::Open | Holding::Wanted => self.forget_own(&s),
            }
            match crate::types::opens(h) {
                true => self.wanted_fx.want(s),
                false => self.wanted_fx.unwant(&s),
            }
            match h == Holding::Read && !s.is_kept() {
                true => self.stranding_fx.want(s),
                false => self.unstrand(&s),
            }
        }
        Ok(())
    }

    fn unstrand(&mut self, s: &Unit) {
        self.stranding_fx.unwant(s);
        self.strandings.remove(s);
    }

    /// Per thing unit read, whether this node is stranded there: it opens no current key, and a complete pass of S
    /// begun since it found so ended with it still so. One that a seal ends meanwhile tells nothing. Whether anything
    /// acted. O(keys moved).
    fn strand(&mut self, g: &mut impl Ground, pulls: &mut Vec<ConnId>) -> Result<bool> {
        let mut acted = false;
        for s in self.stranding_fx.due() {
            let Some((_, now)) = self.stranding_fx.settle(&s, || g.stranding(&s)) else { continue };
            match now {
                Some(by) => {
                    let was = self.strandings.get(&s);
                    acted |= was.is_none();
                    let (since, told) = was.map_or_else(|| (g.place(), false), |x| (x.since, x.told));
                    self.strandings.insert(s, Stranding { by, since, told });
                }
                None => drop(self.strandings.remove(&s)),
            }
        }
        let settling: Vec<(Unit, Stranding)> = self.strandings.iter().filter(|x| !x.1.told).map(|(s, x)| (*s, x.clone())).collect();
        for (s, x) in settling {
            // (its kept unit may come to be held here while the pass of the other is under way)
            let left: Vec<Unit> = self.both(&s).into_iter().filter(|u| !self.passed_since(u, x.since)).collect();
            if left.is_empty() {
                g.stranded_now(&s, &x.by);
                self.strandings.insert(s, Stranding { told: true, ..x });
                acted = true;
            }
            for u in left {
                self.want_pass(g, u, x.since, pulls)?;
            }
        }
        Ok(acted)
    }

    /// Whose writes stranded this node on S, where it is (`strand`): until it opens a current key, whatever it comes to hold.
    pub fn stranded(&self, s: &Unit) -> Option<&BTreeSet<ActorId>> {
        self.strandings.get(s).filter(|x| x.told).map(|x| &x.by)
    }

    /// Thing unit S, and its thing's kept unit where this node holds that as a reader: a blind store may be the
    /// one source of either.
    fn both(&self, s: &Unit) -> Vec<Unit> {
        let kept = s.tid().map(Unit::Kept).filter(|k| self.holding.get(k) == Some(&Holding::Read));
        std::iter::once(*s).chain(kept).collect()
    }

    fn forget_own(&mut self, s: &Unit) {
        self.own_new.remove(s);
        let Some(commits) = self.own.remove(s) else { return };
        self.unheld.remove(s);
        self.beside.remove(s);
        for c in commits {
            self.held_fx.unwant(&(*s, c));
            self.held_pairs.remove(&(*s, c));
            self.at_source.remove(&(*s, c));
            self.untrack(s, &c);
        }
    }

    /// Own commit `c` came under followed S (`add`) or left it: one pair, whatever S holds.
    fn own_moved(&mut self, s: Unit, c: CommitId, add: bool) {
        let Some(own) = self.own.get_mut(&s) else { return };
        osis_base::costs::count("status: own commits taken", 1);
        let mut n = self.unheld.get(&s).copied().unwrap_or(0);
        if add {
            if !own.insert(c) {
                return;
            }
            self.by_commit.entry(c).or_default().insert(s);
            self.held_fx.want((s, c));
            n += 1;
        } else {
            if !own.remove(&c) {
                return;
            }
            self.held_fx.unwant(&(s, c));
            if !self.held_pairs.remove(&(s, c)) {
                n = n.saturating_sub(1);
            }
            self.at_source.remove(&(s, c));
            self.note_beside(s, c, false);
            self.untrack(&s, &c);
        }
        self.unheld.insert(s, n);
    }

    fn note_beside(&mut self, s: Unit, c: CommitId, now: bool) {
        if self.beside.get(&s).is_some_and(|cs| cs.contains(&c)) == now {
            return;
        }
        self.beside.update(s, |cs| {
            let mut cs = cs.unwrap_or_default();
            let all = Arc::make_mut(&mut cs);
            if now {
                all.insert(c);
            } else {
                all.remove(&c);
            }
            (!cs.is_empty()).then_some(cs)
        });
    }

    /// Own commits under each read S, held elsewhere (§2); a self-revoke sync is done waiting
    /// for is told to the engine.
    fn held_elsewhere(&mut self, g: &mut impl Ground) -> Result<bool> {
        let mut acted = false;
        self.revokes_fx.want(());
        if !self.revokes_fx.due().is_empty()
            && let Some(now) = whole(&mut self.revokes_fx, || g.self_revokes())
        {
            let gone: Vec<CommitId> = self.revokes.iter().filter(|c| !now.contains(*c)).copied().collect();
            for c in gone {
                self.revokes.remove(&c);
                self.release_fx.unwant(&c);
            }
            for c in now.iter() {
                if self.revokes.insert(*c) {
                    self.release_fx.want(*c);
                }
            }
        }
        // the pairs that came or went since, each as it stands now, then the units followed
        // afresh, whole: a pair both give is taken once
        let feed = match self.own_feed.as_mut() {
            Some(f) => f,
            None => self.own_feed.insert(g.own_feed()),
        };
        g.follow_own()?;
        let touched: BTreeSet<(Unit, CommitId)> = feed.0.added().into_iter().chain(feed.1.removed()).collect();
        for (s, c) in touched {
            if self.own.contains_key(&s) {
                let now = g.own_has(&s, &c);
                self.own_moved(s, c, now);
            }
        }
        for s in std::mem::take(&mut self.own_new) {
            let now = g.own_commits(&s)?;
            // Invariant: `unheld` of S is its own commits not in `held_pairs`. One followed
            // already (its class moved) is forgotten first, pairs and
            // count together: taken over what was counted, each commit counts twice and S is
            // never synced again.
            self.forget_own(&s);
            self.own.insert(s, BTreeSet::new());
            self.unheld.insert(s, 0);
            for c in now.iter() {
                self.own_moved(s, *c, true);
            }
        }
        for (s, c) in self.held_fx.due() {
            self.work.commits += 1;
            let (left, at_source) = (self.leaving.get(&s), &self.at_source);
            let r = self.held_fx.try_settle(&(s, c), || {
                match held_at(g, &s, &c, left)? {
                    Held::No if g.beside(&s)?.into_iter().any(|u| at_source.contains(&(u, c))) => Ok::<_, crate::types::Error>(Held::Beside),
                    x => Ok(x),
                }
            });
            let Some((_, now)) = r? else { continue };
            let no = !now.done();
            self.note_beside(s, c, now == Held::Beside);
            // what another unit's judgement reads (`Held::Beside`): judged again at the next settle
            acted |= match now {
                Held::Yes(_) => self.at_source.insert((s, c)),
                _ => self.at_source.remove(&(s, c)),
            };
            if let Held::Yes(bs) | Held::Moot(bs) = now {
                for b in bs {
                    g.set_elsewhere(&s, &b)?;
                    acted = true;
                }
            }
            let changed = if no { self.held_pairs.remove(&(s, c)) } else { self.held_pairs.insert((s, c)) };
            if changed {
                let n = self.unheld.get(&s).copied().unwrap_or(0);
                self.unheld.insert(s, if no { n + 1 } else { n.saturating_sub(1) });
            }
        }
        // `by_commit` is no stamped read, but each change of a pair in it writes that pair of
        // `held_pairs` or leaves it absent, which the judgement reads (a unit added after a
        // judgement can only keep it waiting)
        for c in self.release_fx.due() {
            self.work.revokes += 1;
            let (by_commit, held) = (&self.by_commit, &self.held_pairs);
            let r = self.release_fx.try_settle(&c, || revoke_done(g, &c, by_commit.get(&c).into_iter().flatten(), held));
            if let Some((_, true)) = r? {
                g.revoke_done(&c)?;
                acted = true;
            }
        }
        Ok(acted)
    }

    fn untrack(&mut self, s: &Unit, c: &CommitId) {
        if let Some(ids) = self.by_commit.get_mut(c) {
            ids.remove(s);
            if ids.is_empty() {
                self.by_commit.remove(c);
            }
        }
    }

    /// Complete passes (§1): begun for each unit the
    /// engine wants one of, each pass's end told.
    fn passes(&mut self, g: &mut impl Ground, pulls: &mut Vec<ConnId>) -> Result<bool> {
        let mut acted = false;
        // a pass under way at the stop is begun again, having waited what the wall clock shows
        // since its row, between 0 and PASS_WAIT_MS (spec/sync-status.md §1); a row ahead of the
        // wall clock counts as now, rewritten so: what is waited from here counts at a later start
        if !self.resumed {
            let (wall, mono) = (g.now(), g.mono());
            let wanted = g.module_passes();
            for (s, at) in g.passes_begun()? {
                // a unit out of the sync set no module wants a pass of takes its row with it
                if !self.holding.contains_key(&s) && !wanted.contains_key(&s) {
                    g.set_pass_begun(&s, None)?;
                    continue;
                }
                if at > wall {
                    g.set_pass_begun(&s, Some(wall))?;
                }
                let waited = wall.0.saturating_sub(at.0).min(PASS_WAIT_MS);
                self.begin_at(g, s, mono.after(PASS_WAIT_MS - waited), pulls)?;
            }
            self.resumed = true;
        }
        // per read S: whether the engine wants a pass, moved only when its want does
        for s in self.wanted_fx.due() {
            let Some((_, Some(since))) = self.wanted_fx.settle(&s, || g.pass_wanted(&s)) else { continue };
            self.want_pass(g, s, since, pulls)?;
        }
        acted |= self.hearings(g, pulls)?;
        // a pass of each S read wants, begun after its place
        self.modules_fx.want(());
        if !self.modules_fx.due().is_empty()
            && let Some(wanted) = whole(&mut self.modules_fx, || g.module_passes())
        {
            for (s, since) in wanted.iter() {
                if !self.done.get(s).is_some_and(|d| d > since) {
                    self.want_pass(g, *s, *since, pulls)?;
                }
            }
        }
        for s in self.pass_fx.due() {
            let Some(p) = self.passes.get(&s).cloned() else {
                self.pass_fx.unwant(&s);
                continue;
            };
            let (passes, clock, work, strandings) = (&self.passes, &self.clock, &mut self.work, &self.strandings);
            // with no current key opened, a pass that heard nobody says nothing: whoever has the key may be dialed yet
            let keyless = |net: &dyn Net| s.tid().is_some_and(|t| strandings.contains_key(&Unit::Thing(t)) && [Unit::Thing(t), Unit::Kept(t)].iter().all(|u| net.sources(u).is_empty()));
            let Some((_, now)) = self.pass_fx.try_settle(&s, || match passes.get(&s) {
                Some(p) => pass_now(&mut *g, clock, work, &s, p, keyless),
                None => Ok(PassNow::default()),
            })?
            else {
                continue;
            };
            if now.done {
                self.passes.remove(&s);
                self.pass_fx.unwant(&s);
                g.set_pass_begun(&s, None)?;
                self.done.insert(s, p.noted);
                // the engine is told of a pass's end only while it wants one of S: what its end
                // decides (rotations, seals, history) runs on the engine's causes,
                // not on a pass only leave or read wanted
                if g.pass_wanted(&s).is_some() {
                    g.note_complete_pass(&s, p.noted)?;
                }
                acted = true;
                if self.again.remove(&s) {
                    self.begin(g, s, pulls)?;
                }
            } else if !now.read.is_empty() {
                let waits = p.waits.difference(&now.read).copied().collect();
                self.passes.insert(s, Pass { waits, ..p });
            }
        }
        Ok(acted)
    }

    /// Passes over the sources connected now (`Hearing`): one begun for each S leave waits on
    /// with none begun after its place ended or under way, each end noted (`heard`).
    fn hearings(&mut self, g: &mut impl Ground, pulls: &mut Vec<ConnId>) -> Result<bool> {
        let mut acted = false;
        self.leave_fx.want(());
        if !self.leave_fx.due().is_empty()
            && let Some(wanted) = whole(&mut self.leave_fx, || g.leave_passes())
        {
            for (s, since) in wanted.iter() {
                if self.heard_since(s, *since) || self.hearings.get(s).is_some_and(|h| h.noted > *since) {
                    continue;
                }
                let noted = g.begin_pass();
                self.hearings.insert(*s, Hearing { noted, pulled: g.net().pull_seq() });
                pulls.extend(g.net().sources(s).into_keys());
                self.hearing_fx.want(*s);
            }
        }
        for s in self.hearing_fx.due() {
            let Some(h) = self.hearings.get(&s).copied() else {
                self.hearing_fx.unwant(&s);
                continue;
            };
            let (net, work) = (g.net(), &mut self.work);
            let Some((_, true)) = self.hearing_fx.settle(&s, || fresh_all(net, work, &s, h.pulled, &net.sources(&s))) else { continue };
            self.hearings.remove(&s);
            self.hearing_fx.unwant(&s);
            if self.heard.get(&s).is_none_or(|x| *x < h.noted) {
                self.heard.insert(s, h.noted);
            }
            acted = true;
        }
        Ok(acted)
    }

    /// A pass of S begun after place `since` is wanted: one under way begun after it serves; one
    /// begun before it (a Pull sent before the moment ends no pass after it) is followed by one
    /// more once it ends; else one begins now.
    fn want_pass(&mut self, g: &mut impl Ground, s: Unit, since: u64, pulls: &mut Vec<ConnId>) -> Result<()> {
        match self.passes.get(&s) {
            Some(p) if p.noted > since => {}
            Some(_) => {
                self.again.insert(s);
            }
            None => self.begin(g, s, pulls)?,
        }
        Ok(())
    }

    /// Begins a pass of S now, its start kept durably while it is under way.
    fn begin(&mut self, g: &mut impl Ground, s: Unit, pulls: &mut Vec<ConnId>) -> Result<()> {
        let at = g.now();
        g.set_pass_begun(&s, Some(at))?;
        self.begin_at(g, s, g.mono().after(PASS_WAIT_MS), pulls)
    }

    /// Begins a pass of S giving up at `deadline`: a fresh Pull at each source, the recorded
    /// peers to wait for, and a new pass place (one begun again at a start counts for what
    /// wants a pass after a moment before the start).
    fn begin_at(&mut self, g: &mut impl Ground, s: Unit, deadline: Mono, pulls: &mut Vec<ConnId>) -> Result<()> {
        let noted = g.begin_pass();
        let waits = g.records_holding(&s)?;
        pulls.extend(g.net().sources(&s).into_keys());
        self.passes.insert(s, Pass { deadline, noted, waits, pulled: g.net().pull_seq() });
        self.pass_fx.want(s);
        Ok(())
    }

    // ---- reads (stamped: memo-safe; none makes an output) ----

    /// Whether a complete pass of S begun after pass place `seq` (`Engine::pass_place`) ended,
    /// while S is held.
    pub fn passed_since(&self, s: &Unit, seq: u64) -> bool {
        self.done.get(s).is_some_and(|d| *d > seq)
    }

    /// Whether a pass of S over the sources connected then, begun after pass place `seq`, ended
    /// while S is held (a complete pass's too): what a leave waits on (spec/sync-set.md §3
    /// Release).
    pub fn heard_since(&self, s: &Unit, seq: u64) -> bool {
        self.heard.get(s).is_some_and(|d| *d > seq) || self.passed_since(s, seq)
    }

    /// How S stands now: O(sources of S). None for a unit neither held nor shared.
    pub fn of(&self, s: &Unit, net: &impl Net) -> Option<SyncStatus> {
        let holding = self.holding.get(s).copied();
        let srcs = net.sources(s);
        if holding.is_none() && srcs.is_empty() {
            return None;
        }
        let sources = srcs
            .iter()
            .map(|(c, at)| (*c, SourceStatus { at: *at, caught_up: net.caught_since(*c, s).is_some(), full: net.full(*c, s), refusing: net.refusing(*at, s) }))
            .collect();
        let unheld = match holding {
            Some(Holding::Read | Holding::Kept) => self.unheld.get(s).copied(),
            _ => Some(0),
        };
        let only_here = unheld.map(|n| n.saturating_sub(self.beside.get(s).map_or(0, |cs| cs.len())));
        let pass_waits = self.passes.get(s).map(|p| p.waits.clone());
        let stranded = self.stranded(s).cloned();
        Some(SyncStatus { holding, sources, settling: stranded.is_none() && self.strandings.contains_key(s), stranded, pass_waits, unheld, only_here })
    }

    /// Every unit held or shared, as `of` says each: O(units × their sources).
    pub fn all(&self, net: &impl Net) -> BTreeMap<Unit, SyncStatus> {
        let ids: BTreeSet<Unit> = self.holding.keys().copied().chain(net.shared()).collect();
        ids.into_iter().filter_map(|s| Some((s, self.of(&s, net)?))).collect()
    }

    /// S heard out (§1): every source caught up but those full or refusing, and one such at
    /// least.
    /// O(sources of S).
    pub fn heard_out(&self, s: &Unit, net: &impl Net) -> bool {
        heard_out(net.sources(s).iter().map(|(c, at)| (!net.full(*c, s) && !net.refusing(*at, s), net.caught_since(*c, s).is_some())))
    }

    /// S heard out for what waits on it (read's repairs and store deletes, spec/sync-store.md §6):
    /// at once when no peer is to be waited for on it (`Opens::waited`), so a node alone waits for none; else
    /// `heard_out`.
    pub fn heard_out_or_alone(&self, s: &Unit, net: &impl Net) -> bool {
        !net.waited(s) || self.heard_out(s, net)
    }

    /// Whether own commit `c` is held elsewhere under read unit `s` (§2); false while it has
    /// no body under `s` here. Stamped: the pair is held only while `by_commit` holds it.
    pub fn held_under(&self, s: &Unit, c: &CommitId) -> bool {
        self.held_pairs.contains(&(*s, *c))
    }

    /// Where a wait on `scope` stands (§3): done once each thing in it is synced by the units another node may hold;
    /// failed `Stranded` while one is stranded here (notes/api-design.md). Reads only.
    /// `carrying`: the units carrying a thing that another node may hold, none for a thing not held; `others`:
    /// whether another node may hold S.
    pub fn wait(&self, net: &impl Net, scope: Scope, mut carrying: impl FnMut(&osis_base::Tid) -> Result<Option<BTreeSet<Unit>>>, mut others: impl FnMut(&Unit) -> bool) -> Waiting {
        let in_scope = |s: &Unit| match scope {
            Scope::All => true,
            Scope::Thing(t) => s.tid() == Some(t),
        };
        let stranded: Vec<Unit> = self.strandings.keys().filter(|s| in_scope(s) && self.stranded(s).is_some()).copied().collect();
        if !stranded.is_empty() {
            return Waiting::Stranded(stranded);
        }
        let done = match scope {
            Scope::Thing(t) => self.thing_synced(net, &t, &mut carrying),
            Scope::All => self.holding.keys().all(|s| !self.waits(net, s, &mut carrying, &mut others)),
        };
        if done { Waiting::Done } else { Waiting::Pending }
    }

    /// Whether `t` is synced by the units `carrying` gives; not one that is not held: one that never arrives runs to
    /// the caller's timeout (§3).
    pub(crate) fn thing_synced(&self, net: &impl Net, t: &osis_base::Tid, carrying: &mut impl FnMut(&osis_base::Tid) -> Result<Option<BTreeSet<Unit>>>) -> bool {
        let Ok(Some(units)) = carrying(t) else { return false };
        let of: BTreeMap<Unit, SyncStatus> = units.iter().filter_map(|u| Some((*u, self.of(u, net)?))).collect();
        of.len() == units.len() && (units.is_empty() || stands(&own_unit(*t, &units), of.iter()) == State::Synced)
    }

    /// Whether a wait on everything waits for S: another node may hold it, and it is not synced. One with no source
    /// stands as its thing does.
    pub(crate) fn waits(&self, net: &impl Net, s: &Unit, carrying: &mut impl FnMut(&osis_base::Tid) -> Result<Option<BTreeSet<Unit>>>, others: &mut impl FnMut(&Unit) -> bool) -> bool {
        let done = |st: SyncStatus| st.synced() || (st.sources.is_empty() && s.tid().is_some_and(|t| self.thing_synced(net, &t, carrying)));
        others(s) && !self.of(s, net).is_some_and(done)
    }

    /// When the earliest pass waiting on a recorded peer gives up (`PASS_WAIT_MS`).
    pub fn next_wake(&mut self) -> Option<Mono> {
        self.clock.next_wake().map(Mono)
    }

    /// Tests only: the work counted so far.
    #[doc(hidden)]
    pub fn work(&self) -> Work {
        self.work
    }
}

/// Whether each of own commit `c`'s bodies under S is held at a source (§2), with the entries to
/// record as held: an entry recorded held, or one a source holds present (`known`); else nothing S must hold (by
/// read's verdict). A source holding it is
/// recorded whatever the verdict: one that is may-hold only as this node may not log it (it lost
/// access) still counts as held only there, for what reads the recorded mark (a leave). `left`: the sources that left
/// since the last settle, which count too. Sources are asked only past the recorded check (a commit held elsewhere moves at
/// no source joining or leaving).
fn held_at(g: &mut impl Ground, s: &Unit, c: &CommitId, left: Option<&BTreeMap<ConnId, Source>>) -> Result<Held> {
    let mut srcs = None;
    let (mut marks, mut moot) = (Vec::new(), false);
    let mut bodies = g.bodies(s, c)?;
    if bodies.is_empty() {
        bodies.push(BodyId::first(*c));
    }
    for id in bodies {
        match body_held_at(g, s, &id, left, &mut srcs)? {
            Held::No | Held::Beside => return Ok(Held::No),
            Held::Moot(_) => moot = true,
            Held::Yes(b) => marks.extend(b),
        }
    }
    Ok(if moot { Held::Moot(marks) } else { Held::Yes(marks) })
}

/// `held_at` of one body; `srcs`: the sources, once asked.
fn body_held_at(g: &mut impl Ground, s: &Unit, id: &BodyId, left: Option<&BTreeMap<ConnId, Source>>, srcs: &mut Option<Vec<(ConnId, Source)>>) -> Result<Held> {
    let must = match g.verdict(s, id) {
        Some(Verdict::Must) => true,
        Some(Verdict::May | Verdict::MustNot(_)) => false,
        Some(Verdict::Unjudged) | None => return Ok(Held::No),
    };
    // the blobs that hold the body: this node's entries of it, then those it keeps no entry of (a source's own
    // log of it)
    let own = g.body_entries(s, id)?.into_iter().map(|b| (b, true));
    let other = g.other_bodies(s, id)?.into_iter().map(|b| (b, false));
    for (b, own) in own.chain(other).collect::<Vec<_>>() {
        if own && g.elsewhere(s, &b)? {
            return Ok(Held::Yes(Vec::new()));
        }
        let srcs = srcs.get_or_insert_with(|| g.net().sources(s).into_iter().chain(left.into_iter().flatten().map(|(c, at)| (*c, *at))).collect());
        // a peer the grants give nothing, as one that leaves by the same self-revoke, holds nothing for those
        // who stay
        // (asked last: it moves with every connection)
        for (conn, at) in srcs.iter() {
            if g.knows(*at, *conn, s, &b) && !g.leavers(s).contains(conn) {
                return Ok(Held::Yes(own.then_some(b).into_iter().collect()));
            }
        }
    }
    // what no other node may hold waits on none: a thing unit's entries past its role entries
    // are held only by a node reading its thing
    Ok(if must && g.others_hold(s, &id.commit) { Held::No } else { Held::Moot(Vec::new()) })
}

/// Whether self-revoke `c` is out (spec/keys.md §12 By its own self-revoke): under each S it has a body under
/// (`ids`), held elsewhere or no peer to be waited for (`Opens::waited`); or shown to one with a role on its thing. One
/// that is still to be shown waits.
///
/// Invariant (convergence): a peer leaving by `c` learns of it only from a node still sharing S with it, as those
/// staying share S with it no more once they hold `c`: so this node keeps S until each such peer connected was
/// told, however `c` is held elsewhere.
fn revoke_done<'a>(g: &mut impl Ground, c: &CommitId, ids: impl Iterator<Item = &'a Unit>, held_pairs: &StampedSet<(Unit, CommitId)>) -> Result<bool> {
    let shown = g.shown(c);
    let mut held = false;
    for s in ids {
        let has = held_pairs.contains(&(*s, *c));
        held |= has;
        if !has && shown != Some(true) && g.net().waited(s) || !g.leavers(s).is_empty() {
            return Ok(false);
        }
    }
    Ok(held || shown != Some(false))
}

/// A pass of S as its sources stand: every source waited on caught up from a Pull sent since it
/// began, each recorded peer read at a connection since, or `PASS_WAIT_MS` past. With no source,
/// not while some peer is to be waited for on S (`Opens::waited`: a unit just joined waits for
/// the others holding it as a leave does), nor while `keyless`. Nor while a connected peer is to say whether it shares
/// S, as one this node comes to share S with by a side it took.
fn pass_now(g: &mut impl Ground, clock: &Clock, work: &mut Work, s: &Unit, p: &Pass, keyless: impl Fn(&dyn Net) -> bool) -> Result<PassNow> {
    let sources = g.net().sources(s);
    let mut read = BTreeSet::new();
    for (conn, at) in &sources {
        if g.net().caught_since(*conn, s).is_some_and(|t| t > p.pulled)
            && let Source::Record(r) = at
            && p.waits.contains(r)
        {
            read.insert(*r);
        }
    }
    let fresh_all = fresh_all(g.net(), work, s, p.pulled, &sources);
    let deadline = p.deadline.0;
    let timed_out = clock.reached(deadline);
    // a record that no longer holds S has nothing of S left to read
    let holding = g.records_holding(s)?;
    let records = p.waits.iter().all(|r| read.contains(r) || !holding.contains(r));
    let done = timed_out || (fresh_all && records && !g.naming(s) && !(sources.is_empty() && (g.net().waited(s) || keyless(g.net()))));
    Ok(PassNow { read, done })
}

/// Every source of S but those full or refusing caught up from a Pull sent after `pulled`
/// (none such: at once).
fn fresh_all(g: &impl Net, work: &mut Work, s: &Unit, pulled: u64, sources: &BTreeMap<ConnId, Source>) -> bool {
    sources.iter().all(|(conn, at)| {
        work.sources += 1;
        g.caught_since(*conn, s).is_some_and(|t| t > pulled) || g.full(*conn, s) || g.refusing(*at, s)
    })
}

fn whole<T: Default + PartialEq + std::fmt::Debug>(fx: &mut Effects<(), Arc<T>>, f: impl FnOnce() -> Arc<T>) -> Option<Arc<T>> {
    fx.settle(&(), f).map(|(_, now)| now)
}
