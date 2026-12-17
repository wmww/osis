//! The judgement of one body at S (`body`), of what it calls for at one source keeping S in a blind store
//! (`toward`), of the record blobs S carries (`records`) and of pieces, from the ground's values alone. Pure
//! reads: `Read` runs these inside its effects and acts on what a new value adds.

use super::ground::{BlobInfo, Ground, PieceAt, Seen};
use super::{Verdict, Why};
use crate::store::{Source, Stand};
use crate::types::{Entry, Result, Unit};
use osis_base::format::MAX_DRIFT_MS;
use osis_base::memo::{Clock, Stamped};
use osis_base::{BlobId, CommitId, Tid};
use osis_engine::sync::{BodyFacts, BodyId, Dup, Entry as Body, Loss, PieceLink};
use std::collections::BTreeSet;
use std::sync::Arc;

/// One thing read does (spec/sync-judgement.md §4-§5).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Act {
    /// The body into the own store (spec/sync-judgement.md §4 Own store).
    Log,
    /// The body into the own store as a rewrite of entries that are no log of it, which then
    /// leave the own log: `strips` (spec/sync-judgement.md §3 Per blob) whether or not it was
    /// logged, `unlike` (wraps no wrap for S here, spec/sync-judgement.md §4 The log) only once it was.
    Rewrite { strips: Vec<BlobId>, unlike: Vec<BlobId> },
    /// The entry stamped in place, for a store source that lacks it (spec/sync-judgement.md §4 Stamped).
    Stamp(BlobId),
    /// The entry leaves the own log (spec/sync-judgement.md §4 Own store: must-not-hold, or covered and dropped).
    DropOwn(BlobId),
    /// The entry leaves the own log with no tombstone: judged outside S's required set
    /// (`outside`), a judgement the node may make wrongly while what it reads moves, or a body
    /// judged invalid here (`BodyFacts::invalid`: valid again, it is logged or pulled again).
    Unlog(BlobId),
    /// The body counts missing again: its own tombstone ends (spec/sync-judgement.md §5, §4 Dropped bodies).
    Lift(BlobId),
    /// The body counts missing again: an entry of it held here is opened again from the store
    /// (spec/sync-judgement.md §4 Dropped bodies: a body whose cover fell before its entry left, a purge's leftover).
    Take(BlobId),
    /// The body counts missing again: an entry of it a source's stream shows present is fetched
    /// there (spec/sync-judgement.md §4 Dropped bodies), by streams.
    Fetch { at: Source, blob: BlobId },
    /// The body counts missing: asked for by commit ID from a source reading S, whatever that
    /// source's stream shows (spec/sync-judgement.md §4 Asked by ID), by streams.
    Want { at: Source },
    /// A Delete at a source keeping S in a blind store (spec/sync-judgement.md §4 Deletes); `full`: owed
    /// only while the source is full for S (a carrier it lacks counted as held), so it goes only on a
    /// connection the source told so.
    Delete { at: Source, blob: BlobId, full: bool },
    /// Logged again once past a delete at the source (spec/sync-judgement.md §5), a fresh encryption: `old` leaves the
    /// own log; the stand records `ground`. `full`: as a Delete's.
    Again { at: Source, ground: u64, old: Vec<BlobId>, full: bool },
    /// A record blob of what S carries of one kind into the own store; `again`: as `Again`, past a delete at
    /// that source.
    LogRecords { open: bool, again: Option<(Source, u64)> },
    /// A held piece of a must-hold body into the own store (spec/sync-judgement.md §1: the same blob, a filler wrap).
    LogPiece(BlobId),
    /// A missing piece whose bytes the store holds (a peer's entry): taken by the engine.
    TakePiece(BlobId),
    /// A piece of an own body every source showing it deleted (spec/sync-store.md §1 Repair).
    Repair(BlobId),
    /// An own entry of a blob naming no commit leaves: a freed link's (spec/sync-compaction.md §1
    /// Freed links).
    DropBlob(BlobId),
    /// A freed link deleted at a source keeping S in a blind store whose stream shows it.
    DeleteFreed { at: Source, blob: BlobId, thing: Tid },
}

impl Act {
    /// The source an act is carried out toward, on its record's connection (`read/owed.rs`);
    /// `None`: an act on the own store or the engine, carried out at once.
    pub fn toward(&self) -> Option<Source> {
        match self {
            Act::LogRecords { again: Some((at, _)), .. } | Act::Fetch { at, .. } | Act::Want { at } | Act::Delete { at, .. } | Act::Again { at, .. } | Act::DeleteFreed { at, .. } => Some(*at),
            _ => None,
        }
    }

    /// Whether it goes only while the source is full for S.
    pub fn needs_full(&self) -> bool {
        matches!(self, Act::Delete { full: true, .. } | Act::Again { full: true, .. })
    }

    /// The same act owed only while the source is full.
    fn when_full(mut self) -> Act {
        if let Act::Delete { full, .. } | Act::Again { full, .. } = &mut self {
            *full = true;
        }
        self
    }
}

/// One body's judgement at S, and what it calls for in the own store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Judged {
    pub verdict: Verdict,
    /// A role entry S must hold (§4 Role entries first: what a delete or a logging again waits for).
    pub role: bool,
    pub acts: BTreeSet<Act>,
    /// Nothing of the body is under S here or at a source: no longer followed.
    pub idle: bool,
    /// A must-hold body's links (`Engine::piece_roots`): where its pieces start.
    pub roots: Arc<Vec<PieceLink>>,
    /// An own body: its pieces are repaired, but those it encrypted afresh as a repair
    /// (`fresh`; spec/sync-store.md §1).
    pub repairs: bool,
    pub fresh: Arc<BTreeSet<BlobId>>,
    /// A complete pass of S begun after this pass place is waited for: outside S's required set
    /// as judged now (`outside`, unjudged until one ends), or the log held back (`Read::settle_on`).
    pub wait: Option<u64>,
    /// The verdicts the acts resting on them read here (`Grounds`): `Read` dates their moves
    /// (`Mine::decided`).
    pub grounds: Grounds,
}

/// The verdicts a delete at a peer rests on (spec/commits.md §4 Acts on a verdict): the
/// body's must-not-hold, validity and coverage, and which of its entries known here strip. Such an act waits
/// for a complete pass of S begun after they last moved. Nothing else is in it: an input turning none of them
/// (a later snapshot not held, one judged invalid, which any peer can send) holds back no act.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Grounds {
    body: Option<BodyFacts>,
    strips: Vec<BlobId>,
}

impl Grounds {
    /// What of `f` decides a delete.
    fn of(f: &BodyFacts) -> BodyFacts {
        BodyFacts { own: false, repair_fresh: Arc::default(), later_unheld: Vec::new(), missing: false, asked: false, ..f.clone() }
    }
}

impl Default for Judged {
    fn default() -> Self {
        Judged { verdict: Verdict::Unjudged, role: false, acts: BTreeSet::new(), idle: false, roots: Arc::default(), repairs: false, fresh: Arc::default(), wait: None, grounds: Grounds::default() }
    }
}

/// One piece at S, linked by a must-hold body here: what it calls for, and what lies one step
/// below it (`Engine::piece_below`; nothing while it is missing).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PieceJudged {
    pub held: bool,
    pub acts: BTreeSet<Act>,
    pub kids: Arc<Vec<PieceLink>>,
}

/// What one body at S calls for at one source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Toward {
    pub acts: BTreeSet<Act>,
    /// Nothing to do there and nothing of it shown there: no longer followed.
    pub idle: bool,
    /// A delete resting on a verdict waits for a complete pass of S begun after this pass place
    /// (`verdict_since`).
    pub wait: Option<u64>,
}

/// What a judgement reads of read's own state.
pub(crate) struct Mine<'a> {
    pub verdicts: &'a Stamped<(Unit, BodyId), Verdict>,
    pub roles: &'a Stamped<Unit, BTreeSet<BodyId>>,
    pub clock: &'a Clock,
    /// Each body S carries, as `Read::bodies` last settled it.
    pub carried: &'a Stamped<(Unit, BodyId), Body>,
    /// Per (S, body), the pass place an entry of it last came into the own store of S.
    pub arrived: &'a Stamped<(Unit, BodyId), u64>,
    /// Per commit, the pass place what its bodies read (`Ground::bodies`) last moved.
    pub moved: &'a Stamped<(Unit, BodyId), u64>,
    /// Per (S, body), the pass place its `Grounds` last moved.
    pub decided: &'a Stamped<(Unit, BodyId), u64>,
}

impl Mine<'_> {
    /// Body `c` as `s` carries it, a read of that pair alone: a body coming or going at another unit moves no
    /// judgement here.
    fn carried(&self, s: &Unit, c: &BodyId) -> Option<&Body> {
        self.carried.get(&(*s, *c))
    }

    /// `t` has come (the answer moves when the clock reaches it).
    fn reached(&self, t: u64) -> bool {
        self.clock.reached(t)
    }
}

/// The pass place a complete pass of S must begin after for an act resting on body `c`'s
/// verdicts at S to be taken (spec/commits.md §4 Acts on a verdict: a verdict on partial evidence may
/// turn once the rest arrives; a pass of S begun after its grounds last moved brings what S's
/// sources held of them): the later of its bodies and its grounds moving.
fn verdict_since(mine: &Mine, s: &Unit, c: &BodyId) -> u64 {
    mine.decided.get(&(*s, *c)).copied().unwrap_or(0).max(mine.moved.get(&(*s, *c)).copied().unwrap_or(0))
}

/// Outside S's required set as this node judges it now (spec/sync-judgement.md §3): final only
/// past a complete pass of S begun after both an entry of it came and what its bodies read last
/// moved (§1 Unjudged blobs: what arrives in that pass may still put it inside), else unjudged,
/// with the place the wait runs from. The wait guards the acts the verdict takes, an own entry
/// leaving or a delete at a source keeping S in a blind store: with no own entry of it (`held`
/// false) and no such source showing it, it acts on nothing and is final at once, so a body this
/// node dropped is not unjudged again each time a source's entry of it goes.
fn outside(g: &mut impl Ground, mine: &Mine, s: &Unit, c: &BodyId, held: bool) -> Result<(Verdict, Option<u64>)> {
    if !held && !at_a_store(g, s, c)? {
        return Ok((Verdict::MustNot(Why::OutsideRequired), None));
    }
    let since = mine.arrived.get(&(*s, *c)).copied().unwrap_or(0).max(mine.moved.get(&(*s, *c)).copied().unwrap_or(0));
    Ok(match g.passed(s, since) {
        true => (Verdict::MustNot(Why::OutsideRequired), None),
        false => (Verdict::Unjudged, Some(since)),
    })
}

/// A source keeping S in a blind store shows an entry of `c`.
fn at_a_store(g: &mut impl Ground, s: &Unit, c: &BodyId) -> Result<bool> {
    for src in g.sources(s).iter().filter(|x| x.store) {
        if !g.seen(&src.at, s, c)?.present.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// spec/sync-judgement.md §3: what the body is at S, with the clause that decided it (a debug
/// trace's reason, `last_why`).
fn classify(mine: &Mine, f: &BodyFacts, c: &BodyId, body: &Body, later_held: bool) -> (Verdict, &'static str) {
    if f.purged {
        return (Verdict::MustNot(Why::Purged), "purged");
    }
    if c.ends.is_some_and(|e| mine.reached(e.0)) {
        return (Verdict::MustNot(Why::Expired), "expired");
    }
    // judged invalid here: kept by none of must-hold's clauses, never logged (spec/sync-judgement.md §4 Own store)
    if f.invalid {
        return (Verdict::May, "judged invalid here");
    }
    // a role commit giving nothing here (spec/validity.md §4 What gives): peers' entries kept as
    // they came, its own leaving the own store (spec/sync-judgement.md §4 Own store)
    if f.idle {
        return (Verdict::May, "a role commit giving nothing here");
    }
    // not held here (dropped): kept by none of must-hold's clauses
    if f.dropped.is_some() {
        return (Verdict::May, "dropped here");
    }
    if body.judges() {
        return (Verdict::Must, "judged by");
    }
    if c.header {
        return (Verdict::Must, "a lasting header");
    }
    // counting as never received and asked for through a complete pass unanswered (`asked` false;
    // what judges others is asked for as long as it is missing): no node it can reach holds it, so
    // it reads as at a node that never received it (spec/sync-judgement.md §4 Asked by ID), which
    // holds nothing of it to keep or wait on. Unjudged or must-hold here, an own commit lost so would
    // hold `wait_synced` for ever (spec/sync-status.md §2). A source showing an entry is still fetched.
    if f.missing && !f.asked {
        return (Verdict::May, "never received, asked for unanswered");
    }
    if f.kept {
        return (Verdict::Must, "kept by retention");
    }
    match f.covered {
        None => (Verdict::Unjudged, "coverage not settled"),
        Some(false) if !later_held => (Verdict::Must, "not covered, no later snapshot held"),
        Some(false) => (Verdict::May, "a later snapshot is held"),
        Some(true) => (Verdict::May, "covered by a held snapshot"),
    }
}

#[cfg(debug_assertions)]
thread_local! {
    static WHY: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") };
}

/// Debug builds: the reason the last `body` judged gave for its verdict.
#[cfg(debug_assertions)]
pub(crate) fn last_why() -> &'static str {
    WHY.with(std::cell::Cell::get)
}

/// Covered and dropped where `held` says which commits are held (spec/sync-judgement.md §4,
/// spec/sync-compaction.md §1 Carriers): a may-hold body a held valid snapshot covers, past its
/// keep-at-least bound, each delta needing a carrier having one held there. What judges others, and a
/// lasting header, is required whatever snapshot covers it: never dropped as covered.
fn covered_dropped<G: Ground>(g: &mut G, s: &Unit, c: &BodyId, v: &Verdict, f: &BodyFacts, mut held: impl FnMut(&mut G, &BodyId) -> Result<bool>) -> Result<bool> {
    if *v != Verdict::May || f.covered != Some(true) || f.kept {
        return Ok(false);
    }
    for alternatives in g.carriers(s, c)? {
        let mut any = false;
        for c in &alternatives {
            if held(g, c)? {
                any = true;
                break;
            }
        }
        if !any {
            return Ok(false);
        }
    }
    Ok(true)
}

/// One body at S: its verdict and what it calls for in the own store.
pub(crate) fn body(g: &mut impl Ground, mine: &Mine, s: &Unit, c: &BodyId) -> Result<Judged> {
    osis_base::costs::count("read: judged", 1);
    let mut j = Judged::default();
    if !g.reads(s) {
        #[cfg(debug_assertions)]
        WHY.with(|x| x.set("S is not judged here"));
        j.idle = true;
        return Ok(j);
    }
    let carried = mine.carried(s, c).cloned();
    let own = g.own(s, c)?;
    // per blob (spec/sync-judgement.md §3): an entry carrying a part that strips here is
    // must-not-hold, whatever the body's verdict, and one losing to another held entry of it
    // leaves too: as needed (another carries a part only a blob carries that it lacks: a strict
    // loss, must-not-hold), or as spare (fewer sections this node did not open, or the same under
    // a lower ID). The body counts as unlogged until the rest is logged as the strip's rewrite
    let mut stale: Vec<BlobId> = own.iter().map(|e| e.blob).filter(|b| g.gone(b).is_some()).collect();
    // an entry under a wrap that is none for S here (a key this node's reading does not count, as one made
    // on the other side of a fork) is no log of the body either: its readers here could not open it. Unlike a
    // strip it leaves only beside or as the body is logged again, or as the body's verdict says
    let mut unlike: Vec<BlobId> = own.iter().filter(|e| !stale.contains(&e.blob) && !g.wrap_for(s, e)).map(|e| e.blob).collect();
    let mut held: BTreeSet<BlobId> = own.iter().map(|e| e.blob).filter(|b| !stale.contains(b) && !unlike.contains(b)).collect();
    // only an entry that may stand as the body's log beats another as spare
    let stands: BTreeSet<BlobId> = carried.iter().flat_map(|x| held.iter().filter(|b| g.holds_body(x, b)).copied().collect::<Vec<_>>()).collect();
    let mut subsets = Vec::new();
    let mut spare = Vec::new();
    for b in &held {
        let Some(x) = &carried else { break };
        let mut lost = None;
        for o in held.iter().filter(|o| *o != b) {
            lost = lost.max(g.loses(x, b, o, (stands.contains(b), stands.contains(o)))?);
            if lost == Some(Loss::Needed) {
                break;
            }
        }
        // one carrying a part that counts as never received here loses to none: held unopened
        // (no secret opens it now), it stays to give that part once it opens. Invariant: an
        // entry `would_leave` lets be fetched is not dropped for losing while what let it be
        // fetched holds, or the two would fetch and drop it without end
        if lost.is_some() && g.gives_missing(b) {
            lost = None;
        }
        match lost {
            Some(Loss::Needed) => subsets.push(*b),
            Some(Loss::Spare) => spare.push(*b),
            None => {}
        }
    }
    stale.extend(spare);
    held.retain(|b| !stale.contains(b));
    let live: Vec<BlobId> = held.iter().copied().filter(|b| !subsets.contains(b)).collect();
    // beside another entry that may stand as the log, one whose wrap is none for S leaves at once
    if live.iter().any(|b| stands.contains(b)) {
        stale.append(&mut unlike);
    }
    // what leaves as the verdict says: the live entries and those whose wrap is none for S here
    let ruled: Vec<BlobId> = live.iter().chain(&unlike).copied().collect();
    #[allow(unused_assignments)]
    let mut why = "S carries no such body: its scope is not settled";
    let (f, verdict) = match &carried {
        None if !g.unit_settled(s)? => (None, Verdict::Unjudged),
        None => {
            let (v, wait) = outside(g, mine, s, c, !own.is_empty())?;
            why = if wait.is_some() { "outside S's required set, waiting for a complete pass" } else { "outside S's required set" };
            j.wait = wait;
            (None, v)
        }
        Some(body) => {
            let f = g.facts(s, c)?;
            let mut later_held = false;
            // one this node judged invalid does not count (never-quiet)
            for (snap, invalid) in &f.later_unheld {
                if !*invalid && (!g.own(s, snap)?.is_empty() || g.present_anywhere(s, snap)?) {
                    later_held = true;
                    break;
                }
            }
            let (mut v, w) = classify(mine, &f, c, body, later_held);
            why = w;
            // must-hold only what this node may log under S (spec/sync-judgement.md §3 Loggable): else may-hold, kept
            // if it arrives, never relayed or owed
            if v == Verdict::Must && !g.may_log(s, c)? {
                v = Verdict::May;
                why = "must-hold but not loggable here";
            }
            (Some(f), v)
        }
    };
    #[cfg(debug_assertions)]
    WHY.with(|x| x.set(why));
    #[cfg(not(debug_assertions))]
    let _ = why;
    j.grounds.body = f.as_ref().map(Grounds::of);
    j.grounds.strips = own.iter().map(|e| e.blob).filter(|b| g.gone(b).is_some()).collect();
    for b in g.own_tombstones(s, c)? {
        if g.gone(&b).is_some() {
            j.grounds.strips.push(b);
        }
    }
    let judges = carried.as_ref().is_some_and(Body::judges);
    let missing = f.as_ref().is_some_and(|f| f.missing);
    j.verdict = verdict.clone();
    j.role = verdict == Verdict::Must && g.role_entry(s, c);
    // a body counting missing again: its own tombstones end, an entry of it held here is taken
    // again, it is fetched again where a source shows another entry of it present, and asked
    // for by ID from each source reading S (spec/sync-judgement.md §4 Asked by ID; a source joining or showing one
    // judges it again). An entry opened here that would leave again at once on arrival (Per
    // blob: it strips here, or loses to a live entry held) and carries no part counting missing
    // here keeps its tombstone and is not fetched: it gives nothing, and fetching it would go
    // round and round
    if missing {
        let tombs = g.own_tombstones(s, c)?;
        let mut shown = Vec::new();
        for src in g.sources(s).iter() {
            let at = src.at;
            shown.extend(g.seen(&at, s, c)?.present.into_iter().filter(|b| !own.iter().any(|e| e.blob == *b)).map(|b| (at, b)));
            if !src.store && f.as_ref().is_some_and(|f| f.asked) {
                j.acts.insert(Act::Want { at });
            }
        }
        let mut leaves = BTreeSet::new();
        for b in tombs.iter().chain(shown.iter().map(|(_, b)| b)) {
            if !leaves.contains(b) && would_leave(g, carried.as_ref(), b, &live, &stands)? {
                leaves.insert(*b);
            }
        }
        // what judges others is held without its missing part: an entry of it lacking that gives nothing
        let gives = |g: &mut _, b: &BlobId| !judges || Ground::gives_missing(g, b);
        let lift: Vec<BlobId> = tombs.into_iter().filter(|b| !leaves.contains(b) && gives(g, b)).collect();
        j.acts.extend(lift.into_iter().map(Act::Lift));
        let take: Vec<BlobId> = own.iter().map(|e| e.blob).filter(|b| !stale.contains(b) && gives(g, b)).collect();
        j.acts.extend(take.into_iter().map(Act::Take));
        let fetch: Vec<(Source, BlobId)> = shown.into_iter().filter(|(_, b)| !leaves.contains(b) && gives(g, b)).collect();
        j.acts.extend(fetch.into_iter().map(|(at, blob)| Act::Fetch { at, blob }));
    }
    let present = g.present_anywhere(s, c)?;
    j.idle = carried.is_none() && own.is_empty() && !present;
    // a wait matters only where something of it is held here or at a source
    if live.is_empty() && !present {
        j.wait = None;
    }
    j.acts.extend(stale.iter().chain(&subsets).map(|b| Act::DropOwn(*b)));
    if verdict == Verdict::Unjudged {
        return Ok(j);
    }
    // own store (spec/sync-judgement.md §4 Own store): it follows this node's judgement alone, no write key needed;
    // carriers are read only where an entry would leave
    let dropped_here = match &f {
        Some(f) if !live.is_empty() => covered_dropped(g, s, c, &verdict, f, |g, x| Ok(!g.own(s, x)?.is_empty()))?,
        _ => false,
    };
    // judged invalid here, the body leaves the own store with no tombstone, so the node is no
    // refetch source of it and its commit becomes forgettable (spec/history.md §12 Forgetting);
    // valid again, it counts missing and is fetched where shown, or pulled when a holder logs it
    // again (the author keeps its own and logs it once valid: invariant, every honest holder
    // judging it invalid drops its entry only while every holder judging it valid keeps it)
    let invalid = f.as_ref().is_some_and(|f| f.invalid);
    if verdict == Verdict::MustNot(Why::OutsideRequired) || (verdict == Verdict::May && invalid) {
        j.acts.extend(ruled.iter().map(|b| Act::Unlog(*b)));
    } else if verdict == Verdict::May && f.as_ref().is_some_and(|f| f.idle) {
        j.acts.extend(own.iter().filter(|e| e.own && ruled.contains(&e.blob)).map(|e| Act::Unlog(e.blob)));
    } else if matches!(verdict, Verdict::MustNot(_)) || dropped_here {
        j.acts.extend(ruled.iter().map(|b| Act::DropOwn(*b)));
    }
    // a body counting missing is logged once it is held again; what judges others as it is held. Whether a
    // reader can pull S (`pullable`) is read last, only where there is something to log: a body standing reads
    // no source flip
    if verdict == Verdict::Must && (!missing || judges) && !live.iter().any(|b| stands.contains(b)) {
        let mut log = true;
        // another's body is logged here only once S's first sync here ended,
        // or a complete pass of S begun after what decides the body last moved did (none
        // connected to sync it from: at once): a source's entry of it, pulled, stands as the log
        // (spec/sync-judgement.md §4 Own store; spec/sync-streams.md §5), so a new reader logs no
        // copy of what its sources hold
        if !f.as_ref().is_some_and(|f| f.own) && !g.first_synced(s)? {
            let since = mine.arrived.get(&(*s, *c)).copied().unwrap_or(0).max(mine.moved.get(&(*s, *c)).copied().unwrap_or(0));
            if !g.passed(s, since) {
                #[cfg(debug_assertions)]
                osis_base::trace::note(|| format!("log held back {s:?} {c:?}: first sync, a pass after {since}"));
                log = false;
                j.wait = j.wait.max(Some(since));
            }
        }
        if log && g.pullable(s)? {
            j.acts.insert(Act::Log);
        }
    }
    // a rewrite is one act: the rest logged, then the entries it replaces leave (a log already
    // called for before the entries went stale is no new act)
    if !(stale.is_empty() && unlike.is_empty()) && j.acts.remove(&Act::Log) {
        for b in &stale {
            j.acts.remove(&Act::DropOwn(*b));
        }
        j.acts.insert(Act::Rewrite { strips: stale.clone(), unlike: unlike.clone() });
    }
    if verdict == Verdict::Must && let Some(body) = &carried {
        j.roots = g.piece_roots(&c.commit, &body.parts)?;
        j.repairs = f.as_ref().is_some_and(|f| f.own);
        j.fresh = f.as_ref().map(|f| f.repair_fresh.clone()).unwrap_or_default();
    }
    Ok(j)
}

/// Whether entry `b` of body `c` under S, not held here, would leave the own store again at once
/// on arrival (spec/sync-judgement.md §3 Per blob, judged on what its opening here noted): it strips here, or loses to
/// one of `live`, the entries held that stay (`stands`: those that may stand as the body's log).
/// One never opened here (no parts noted) leaves for neither; one carrying a part counting
/// missing here gives that part, whatever it does after.
fn would_leave(g: &mut impl Ground, carried: Option<&Body>, b: &BlobId, live: &[BlobId], stands: &BTreeSet<BlobId>) -> Result<bool> {
    if g.gives_missing(b) {
        return Ok(false);
    }
    if g.gone(b).is_some() {
        return Ok(true);
    }
    let Some(body) = carried else { return Ok(false) };
    let may_stand = g.holds_body(body, b);
    for o in live {
        if g.loses(body, b, o, (may_stand, stands.contains(o)))?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The stamp entry `e` of S calls for (spec/sync-judgement.md §4 Stamped): a writer's, where a store source
/// lacks it and it bears none that source would take.
fn stamped(g: &mut impl Ground, s: &Unit, e: &Entry) -> bool {
    !e.role() && !g.stamp_taken(s, e) && g.writes(s)
}

/// One piece of the must-hold bodies at S (spec/sync-judgement.md §1: their linked blobs go under S beside them): a held
/// one with no own entry is logged, a missing one is taken from a peer's entry here or fetched
/// where a source shows it. A held one some source shows deleted and none present is lost
/// (`Act::Repair`; spec/sync-store.md §1 Repair), judged once S's sources are heard out; read
/// repairs it in the own bodies linking it that a repair did not write.
pub(crate) fn piece(g: &mut impl Ground, s: &Unit, p: &PieceLink) -> Result<PieceJudged> {
    osis_base::costs::count("read: piece judged", 1);
    let b = p.blob();
    let mut j = PieceJudged::default();
    let here = g.piece(s, &b)?;
    let sources = g.sources(s);
    let Some(kids) = g.piece_below(p)? else {
        if matches!(here, PieceAt::Held(_)) {
            j.acts.insert(Act::TakePiece(b));
            return Ok(j);
        }
        for at in sources.iter().map(|x| x.at) {
            if g.blob_shown(&at, s, &b) {
                j.acts.insert(Act::Fetch { at, blob: b });
            }
        }
        return Ok(j);
    };
    j.held = true;
    j.kids = kids;
    match &here {
        PieceAt::Absent if g.pullable(s)? => drop(j.acts.insert(Act::LogPiece(b))),
        PieceAt::Held(e) if sources.iter().any(|x| x.store && !g.blob_shown(&x.at, s, &b)) && stamped(g, s, e) => drop(j.acts.insert(Act::Stamp(b))),
        _ => {}
    }
    // lost: some source reached now shows it deleted and none reached now shows it present, S's
    // sources heard out (every entry of S each can open applied; spec/sync-store.md §1 Repair).
    // Whether a source is reached is read only past a deletion seen, so a reconnect judges no
    // piece no source deleted
    let mut deleted = Vec::new();
    for at in sources.iter().map(|x| x.at) {
        if g.blob_deleted(&at, s, &b)? {
            deleted.push(at);
        }
    }
    if deleted.is_empty() {
        return Ok(j);
    }
    let up: Vec<Source> = sources.iter().map(|x| x.at).filter(|at| g.connected(at).is_some()).collect();
    if up.iter().any(|at| g.blob_shown(at, s, &b)) || !deleted.iter().any(|at| up.contains(at)) {
        return Ok(j);
    }
    if g.heard_out(s)? {
        j.acts.insert(Act::Repair(b));
    }
    Ok(j)
}

/// What the record blobs of one kind under S call for (spec/sync-judgement.md §2 Records), and the pass place a
/// complete pass of S must begin after for this node to log its own, where it waits for one: a source's blob,
/// pulled, may carry them.
pub(crate) type RecordsJudged = (BTreeSet<Act>, Option<u64>);

/// The records S carries of one kind (`open`): the own store converges on the winner of the blobs known here,
/// one it lacks fetched where shown, one that loses leaving; one is logged where none held carries them all. A
/// store source is given a sealed one as any body is; a writer deletes there each that loses to another there.
pub(crate) fn records(g: &mut impl Ground, s: &Unit, open: bool, since: u64) -> Result<RecordsJudged> {
    osis_base::costs::count("read: records judged", 1);
    let mut acts = BTreeSet::new();
    let mut wait = None;
    if !g.reads(s) {
        return Ok((acts, None));
    }
    let (needs, blobs) = (g.record_needs(s, open)?, g.record_blobs(s, open)?);
    let of = |b: &BlobId| blobs.get(b).map_or(0, |x| x.tids.intersection(&needs).count());
    let rank = |b: &BlobId| (of(b), std::cmp::Reverse(blobs.get(b).map_or(0, |x| x.tids.len())), std::cmp::Reverse(*b));
    let covers = |o: &BlobId, b: &BlobId| match (blobs.get(o), blobs.get(b)) {
        (Some(o), Some(b)) => b.tids.intersection(&needs).all(|t| o.tids.contains(t)),
        _ => false,
    };
    let beats = |o: &BlobId, b: &BlobId| o != b && covers(o, b) && rank(o) > rank(b);
    let whole = |b: &BlobId| of(b) == needs.len() && !needs.is_empty();
    let held: Vec<BlobId> = blobs.iter().filter(|(_, x)| x.own.is_some()).map(|x| *x.0).collect();
    for (b, x) in &blobs {
        let wins = x.awaited || of(b) > 0 && !held.iter().any(|o| beats(o, b));
        if x.own.is_some() {
            if !wins {
                acts.insert(Act::DropBlob(*b));
            } else if x.awaited {
                // opened here before what awaits its record did, or before the record was forgotten
                acts.insert(Act::Take(*b));
            }
        } else if wins && (x.awaited || !x.tombstoned) && !blobs.iter().any(|(o, y)| !x.awaited && !y.shown.is_empty() && !y.tombstoned && beats(o, b)) {
            if x.tombstoned && !x.shown.is_empty() {
                acts.insert(Act::Lift(*b));
            }
            acts.extend(x.shown.iter().map(|at| Act::Fetch { at: *at, blob: *b }));
        }
    }
    let logs = held.iter().copied().filter(|b| whole(b) && !held.iter().any(|o| beats(o, b))).min();
    // one a source shows that carries them all is on its way here
    let coming = blobs.iter().any(|(b, x)| whole(b) && !x.shown.is_empty() && !x.tombstoned);
    if logs.is_none() && !coming && !needs.is_empty() && g.may_log_records(s, open) && g.pullable(s)? {
        // logged here only once S's first sync here ended, or a complete pass of S begun after what they are
        // last moved did
        match g.first_synced(s)? || g.passed(s, since) {
            true => drop(acts.insert(Act::LogRecords { open, again: None })),
            false => wait = Some(since),
        }
    }
    // a store serves what it took of the clear ones to anyone, and judges them itself
    if open || !g.writes(s) {
        return Ok((acts, wait));
    }
    for src in g.sources(s).iter().filter(|x| x.store) {
        let there: Vec<BlobId> = blobs.iter().filter(|(_, x)| x.shown.contains(&src.at)).map(|x| *x.0).collect();
        let losing: Vec<BlobId> = there.iter().copied().filter(|b| there.iter().any(|o| beats(o, b))).collect();
        if !losing.is_empty() && g.heard_out(s)? {
            acts.extend(losing.into_iter().map(|blob| Act::Delete { at: src.at, blob, full: false }));
        }
        let Some(e) = logs.and_then(|b| blobs.get(&b)).and_then(|x| x.own.clone()).filter(|_| !there.iter().any(whole)) else { continue };
        if blobs.get(&e.blob).is_some_and(|x| x.deleted.contains(&src.at)) {
            let ids: Vec<u8> = needs.iter().flat_map(|t| *t.as_bytes()).collect();
            let ground = osis_base::hash::hash(&ids).first_chunk::<8>().map_or(0, |b| u64::from_be_bytes(*b));
            if g.stand(&src.at, s, &RECORDS)?.is_none_or(|st| st.ground != ground) {
                acts.insert(Act::LogRecords { open, again: Some((src.at, ground)) });
            }
        } else if stamped(g, s, &e) {
            acts.insert(Act::Stamp(e.blob));
        }
    }
    Ok((acts, wait))
}

/// What a source's stand of S's sealed records is kept by: no commit's ID.
pub(crate) const RECORDS: BodyId = BodyId { commit: CommitId([0; 32]), ends: None, header: true, grants: false };

/// A freed link's acts per unit, and whether an entry of it is still known here.
pub(crate) type Freed = (BTreeSet<(Unit, Act)>, bool);

/// What freed link `b` of thing `t` calls for (spec/sync-compaction.md §1 Freed links): under each
/// unit read here carrying `t`, its own entry leaves and it is deleted at each source keeping
/// S unread whose stream shows it. `true` with the acts: an entry of it is still known here (own,
/// or at such a source).
pub(crate) fn freed(g: &mut impl Ground, b: &BlobId, t: &Tid) -> Result<Freed> {
    osis_base::costs::count("read: freed", 1);
    let mut acts = BTreeSet::new();
    let mut known = false;
    if g.freed_link(b, t)?.is_none() {
        return Ok((acts, false));
    }
    for s in g.carrying(t)? {
        if !g.reads(&s) {
            continue;
        }
        if matches!(g.piece(&s, b)?, PieceAt::Held(_)) {
            known = true;
            acts.insert((s, Act::DropBlob(*b)));
        }
        for src in g.sources(&s).iter() {
            // a reader judges its own entries: only a store's count
            if !src.store || !g.blob_shown(&src.at, &s, b) {
                continue;
            }
            known = true;
            if g.writes(&s) {
                acts.insert((s, Act::DeleteFreed { at: src.at, blob: *b, thing: *t }));
            }
        }
    }
    Ok((acts, known))
}

/// What a body at S calls for at the source at `at` (spec/sync-judgement.md §4 At a source keeping S in a blind store; §5).
/// Between readers nothing but streams: a source reading S calls for nothing.
///
/// What it owes there is judged from what that source's stream shows (`known`, kept while it is
/// away), whether it is up now or not: a delete owed stays owed until its stream no longer shows
/// the entry. Only a body owing something reads whether the source is up (to carry it out on
/// that connection), so a source coming back judges again what is owed there, nothing else.
pub(crate) fn toward(g: &mut impl Ground, mine: &Mine, s: &Unit, c: &BodyId, at: &Source) -> Result<Toward> {
    osis_base::costs::count("read: toward", 1);
    let mut t = Toward::default();
    if !g.kept_at(s, at) || !g.reads(s) {
        t.idle = true;
        return Ok(t);
    }
    let seen = g.seen(at, s, c)?;
    let verdict = mine.verdicts.get(&(*s, *c)).cloned().unwrap_or(Verdict::Unjudged);
    t.idle = seen.present.is_empty() && seen.deleted.is_empty() && verdict != Verdict::Must;
    // unjudged calls for nothing yet but a strip's deletes: an entry gone here goes whatever the
    // body is judged (spec/sync-judgement.md §3 per blob)
    if verdict == Verdict::Unjudged && !seen.present.iter().any(|b| g.gone(b).is_some()) {
        return Ok(t);
    }
    // a store drops role entries by its own judgement: none is deleted there (spec/sync-store.md §6 Delete)
    let role = g.role_entry(s, c);
    let deletes_there = !role && !seen.present.is_empty() && g.writes(s);
    let f = match mine.carried(s, c).is_some() {
        true => Some(g.facts(s, c)?),
        false => None,
    };
    let calls = |g: &mut _, t: &mut Toward, at: Source, full: bool| -> Result<()> {
        if f.is_some() {
            at_source(g, mine, t, at, full, &seen, s, c, &verdict, role)?;
        }
        if deletes_there {
            deletes(g, mine, t, at, full, &seen, s, c, f.as_ref(), &verdict)?;
        }
        Ok(())
    };
    // owed there as if full (what full adds only lets more go): nothing owed reads nothing of
    // the source's membership
    let mut owed = Toward::default();
    calls(g, &mut owed, *at, true)?;
    t.wait = owed.wait;
    if owed.acts.is_empty() {
        return Ok(t);
    }
    // a source of S, up or away (its record keeps it): what it is owed goes once it is connected
    // (`read/owed.rs`); one no longer a source stays followed while its stream shows the body
    let Some(src) = g.source(s, at) else { return Ok(t) };
    if !src.store {
        t.idle = true;
        return Ok(t);
    }
    // what is owed only while the source is full goes only on a connection it told so
    calls(g, &mut t, *at, false)?;
    let mut full = Toward::default();
    calls(g, &mut full, *at, true)?;
    let more: Vec<Act> = full.acts.difference(&t.acts).cloned().collect();
    t.acts.extend(more.into_iter().map(Act::when_full));
    t.idle &= t.acts.is_empty();
    Ok(t)
}

/// spec/sync-judgement.md §4 Role entries first: the source, not full, lacks a role entry this node judges S, or
/// a log its thing reaches that the two share, must hold (not present there and not deleted there; one it refused
/// included), read from the own store and the source's stream, never from what was sent. So a body goes or comes
/// back there only once what the judgement rests on is there, and the store judges a delete by the roster it was
/// made by. `c` itself waits for no other copy of itself.
fn role_wait(g: &mut impl Ground, mine: &Mine, at: Source, full: bool, s: &Unit, c: &BodyId) -> Result<bool> {
    if full {
        return Ok(false);
    }
    let mut units = g.logs(s);
    units.retain(|u| g.source(u, &at).is_some());
    units.push(*s);
    for u in units {
        for r in mine.roles.get(&u).into_iter().flatten().filter(|r| u != *s || *r != c) {
            let seen = g.seen(&at, &u, r)?;
            if seen.present.is_empty() && !(!seen.deleted.is_empty() && g.own(&u, r)?.iter().any(|e| seen.deleted.contains(&e.blob))) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Deletes at a source keeping S in a blind store (spec/sync-judgement.md §4 Deletes, Agreement of grounds; spec/sync-compaction.md §1
/// Carriers, Duplicates), by a writer of S, while no role entry is lacking there and its stream
/// shows no entry this node wants and lacks (§4 Inputs first).
#[allow(clippy::too_many_arguments)]
fn deletes(g: &mut impl Ground, mine: &Mine, t: &mut Toward, at: Source, full: bool, seen: &Seen, s: &Unit, c: &BodyId, f: Option<&BodyFacts>, verdict: &Verdict) -> Result<()> {
    let why = match verdict {
        // an expired entry leaves every store by itself
        Verdict::MustNot(Why::Expired) => return Ok(()),
        Verdict::MustNot(_) => true,
        // a carrier it lacks counts as held at a full source: it takes it with the delete
        // and it waits `MAX_DRIFT` past its keep bound (spec/history.md §4 Keep
        // bound: every node's clock agrees it left history)
        _ => match f {
            Some(f) => covered_dropped(g, s, c, verdict, f, |g, x| Ok(full || !g.seen(&at, s, x)?.present.is_empty()))? && mine.reached(f.peer_delete_from),
            None => false,
        },
    };
    // a body judged invalid, or a role commit giving nothing here, is never deleted at a peer
    // (spec/history.md §10 Invalid; it may give at another node)
    if f.is_some_and(|f| f.invalid || f.idle || f.dropped == Some(osis_engine::engine::DropFor::Invalid)) {
        return Ok(());
    }
    // the deletes resting on a verdict (spec/sync-judgement.md §4 Deletes: a cover, a purge, a strip or a loss as needed
    // reading which snapshots are valid), as against a duplicate or a judgement outside S's
    // required set (`outside` waits a pass of its own)
    let mut resting = BTreeSet::new();
    let mut blobs: Vec<BlobId> = if why {
        if *verdict != Verdict::MustNot(Why::OutsideRequired) {
            resting.extend(seen.present.iter().copied());
        }
        seen.present.iter().copied().collect()
    } else {
        let carried = mine.carried(s, c).filter(|_| *verdict != Verdict::Unjudged);
        let mut out = match carried {
            Some(body) => duplicates(g, seen, body.copy())?,
            None => Vec::new(),
        };
        // losing as needed to another entry of it there (spec/sync-judgement.md §3 Per blob), which carries it there
        for (b, body) in seen.present.iter().filter_map(|b| Some((b, carried?))) {
            if out.contains(b) {
                continue;
            }
            for o in seen.present.iter().filter(|o| *o != b) {
                if g.loses(body, b, o, (true, true))? == Some(Loss::Needed) {
                    out.push(*b);
                    resting.insert(*b);
                    break;
                }
            }
        }
        // a strip (spec/sync-judgement.md §3 per blob): an entry carrying a part that strips here, once each part of it
        // held here has another entry there not gone carrying it, and each part it strips as
        // covered a snapshot reaching it there, `MAX_DRIFT` past its keep bound
        for b in &seen.present {
            if out.contains(b) {
                continue;
            }
            let Some(st) = g.gone(b) else { continue };
            if !mine.reached(st.from) {
                continue;
            }
            let mut carried = true;
            for alt in &st.covers {
                let mut any = full;
                for x in alt {
                    if any {
                        break;
                    }
                    any = !g.seen(&at, s, x)?.present.is_empty();
                }
                carried &= any;
            }
            for ai in &st.live {
                let mut any = full;
                for x in seen.present.iter().filter(|x| *x != b) {
                    if any {
                        break;
                    }
                    any = g.gone(x).is_none() && g.blob(x)?.is_some_and(|i| i.parts.contains(ai));
                }
                carried &= any;
            }
            if carried {
                out.push(*b);
                resting.insert(*b);
            }
        }
        out
    };
    // invariant (spec/commits.md §4 Acts on a verdict): a delete resting on a verdict goes only once a
    // complete pass of S begun after the verdict last turned has ended, so no evidence
    // S's sources held when it was formed can still turn it
    if !resting.is_empty() {
        let since = verdict_since(mine, s, c);
        if !g.passed(s, since) {
            t.wait = t.wait.max(Some(since));
            blobs.retain(|b| !resting.contains(b));
        }
    }
    if blobs.is_empty() || g.shows_wanted(s, &at) || role_wait(g, mine, at, full, s, c)? {
        return Ok(());
    }
    t.acts.extend(blobs.into_iter().map(|blob| Act::Delete { at, blob, full: false }));
    Ok(())
}

/// spec/sync-compaction.md §1 Duplicates: the entries there that are a duplicate of another
/// (`Dup::duplicate_of`); `copy_body`: S's body is a per-unit copy. An entry whose bytes are
/// not held is none.
fn duplicates(g: &mut impl Ground, seen: &Seen, copy_body: bool) -> Result<Vec<BlobId>> {
    if seen.present.len() < 2 {
        return Ok(Vec::new());
    }
    let mut infos = Vec::new();
    for b in &seen.present {
        if let Some(info) = g.blob(b)? {
            infos.push((*b, info));
        }
    }
    Ok(infos.iter().filter(|e| infos.iter().any(|o| dup(e).duplicate_of(&dup(o), copy_body))).map(|e| e.0).collect())
}

/// A held blob as duplicates compare it.
fn dup((b, x): &(BlobId, BlobInfo)) -> Dup<'_> {
    Dup { id: b, parts: &x.parts, sealed: &x.sealed, copy: x.copy }
}

/// A must-hold body the source lacks (spec/sync-judgement.md §4 Giving a body; §5 Logged again once).
///
/// Invariant (Giving a body: only one the source lacks): an entry there holding S's body, a duplicate of one held
/// here included, leaves nothing owed, so a duplicate deleted there in its favour is never logged again.
#[allow(clippy::too_many_arguments)]
fn at_source(g: &mut impl Ground, mine: &Mine, t: &mut Toward, at: Source, full: bool, seen: &Seen, s: &Unit, c: &BodyId, verdict: &Verdict, role: bool) -> Result<()> {
    let Some(body) = mine.carried(s, c).filter(|_| *verdict == Verdict::Must) else { return Ok(()) };
    // what the source holds of it carries the body (spec/sync-judgement.md §4 Neither): nothing to relay. A
    // blob carrying a part that strips here is none of it: the rest goes there, and then it is deleted
    let there: BTreeSet<BlobId> = seen.present.iter().copied().filter(|b| g.gone(b).is_none()).collect();
    if !there.is_empty() && (there.iter().any(|b| g.holds_body(body, b)) || g.neither(s, c, &there)?) {
        return Ok(());
    }
    let mut own = g.own(s, c)?;
    own.retain(|e| g.gone(&e.blob).is_none() && g.wrap_for(s, e));
    own.sort_by_key(|e| e.blob);
    // pulled as it is, a role entry on its own signature and any other by a stamp the source takes
    let gives: Vec<&Entry> = own.iter().filter(|e| !seen.deleted.contains(&e.blob) && !seen.present.contains(&e.blob) && g.holds_body(body, &e.blob)).collect();
    if let Some(e) = gives.first() {
        if !gives.iter().any(|e| e.role() || g.stamp_taken(s, e)) && stamped(g, s, e) {
            t.acts.insert(Act::Stamp(e.blob));
        }
        return Ok(());
    }
    // every own entry of it was deleted there or is there short of what only a blob carries: logged again once
    // per change of ground, where this node may vouch for a fresh one, but not a body expiring within MAX_DRIFT
    if !own.iter().any(|e| seen.deleted.contains(&e.blob)) || !role && !g.writes(s) || c.ends.is_some_and(|e| mine.reached(e.0.saturating_sub(MAX_DRIFT_MS))) {
        return Ok(());
    }
    let ground = g.ground_mark(s, c);
    if g.stand(&at, s, c)?.is_some_and(|st: Stand| st.ground == ground) {
        return Ok(());
    }
    if g.shows_wanted(s, &at) || role_wait(g, mine, at, full, s, c)? {
        return Ok(());
    }
    t.acts.insert(Act::Again { at, ground, old: own.iter().map(|e| e.blob).collect(), full: false });
    Ok(())
}

/// What a held commit calls for in the engine (spec/history.md §5 Covered, Forgetting).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Local {
    /// Not held: no longer followed.
    #[default]
    Gone,
    /// Kept as it is.
    Kept,
    /// Parts to drop as covered (`Engine::covered_drops`).
    Drop(Arc<Vec<(Tid, osis_base::Ak)>>),
    /// Forgotten now.
    Forget,
}

/// What held commit `c` calls for in the engine: its parts covered now drop (spec/history.md §5
/// Covered; spec/sync-compaction.md §1), and it is forgotten (spec/history.md §12 Forgetting) once
/// the engine would forget it (`Ground::forgettable`) and no entry of a blob of it is known here
/// under `at`, the bodies of it its units carry (dropped parts included: `Ground::bodies`), or
/// any other body an entry or tombstone of one is held as (`Ground::known_under`: a body whose
/// units moved): none in the own store, no own tombstone (it ends `TOMBSTONE_LIFETIME` after the
/// delete), none a source's stream shows.
pub(crate) fn local(g: &mut impl Ground, c: &CommitId, at: impl FnOnce() -> Vec<(Unit, BodyId)>) -> Result<Local> {
    osis_base::costs::count("read: local judged", 1);
    match g.forgettable(c)? {
        None => return Ok(Local::Gone),
        Some(true) => {}
        Some(false) => {
            let drops = g.covered_drops(c)?;
            return Ok(if drops.is_empty() { Local::Kept } else { Local::Drop(Arc::new(drops)) });
        }
    }
    let at = at();
    let mut under: BTreeSet<(Unit, BodyId)> = at.iter().copied().collect();
    let ids: BTreeSet<Unit> = at.iter().map(|x| x.0).collect();
    under.extend(g.known_under(c, &ids)?);
    for (s, c) in &under {
        if !g.own(s, c)?.is_empty() || !g.own_tombstones(s, c)?.is_empty() || g.present_anywhere(s, c)? {
            return Ok(Local::Kept);
        }
    }
    Ok(Local::Forget)
}
