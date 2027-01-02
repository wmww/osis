//! Status (spec/sync-status.md) on a fake ground: streams' caught up, full and refusals, opens'
//! records, read's verdicts, the store's own entries and the engine's
//! own commits, self-revokes and wanted passes, each a stamped value, so `Status` follows them
//! as in a node. Sources come and go as opens' would (`join`, `left`).

use osis_base::memo::{Feed, Stamped, StampedSet};
use osis_base::{BlobId, CommitId, Tid, Time};
use osis_blob::Unit;
use osis_engine::sync::{BodyId, Holding};
use osis_proto::limits::PASS_WAIT_MS;
use osis_sync::Result;
use osis_sync::read::Verdict;
use osis_sync::status::{Ground, Net, State, Status};
use osis_sync::store::Source;
use osis_sync::types::{ConnId, RecordId, Scope, Waiting};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const S: Unit = Unit::Thing(Tid::from_bytes([1; 24]));
const A: ConnId = ConnId(1);
const B: ConnId = ConnId(2);
const RA: RecordId = [0xa; 16];
const RB: RecordId = [0xb; 16];

fn blob(i: u8) -> BlobId {
    BlobId([i; 32])
}

fn cid(i: u8) -> CommitId {
    CommitId([i; 32])
}

fn sid(i: u32) -> Unit {
    Unit::Thing(sid_tid(i))
}

/// The kept unit of `sid(i)`'s thing.
fn kid(i: u32) -> Unit {
    Unit::Kept(sid_tid(i))
}

fn sid_tid(i: u32) -> Tid {
    let mut b = [0u8; 24];
    b[..4].copy_from_slice(&i.to_le_bytes());
    b[23] = 0x77;
    Tid::from_bytes(b)
}

fn tid(i: u8) -> Tid {
    Tid::from_bytes([i; 24])
}

#[derive(Default)]
struct Fake {
    /// The monotonic clock, and the wall clock but where `wall` reads otherwise.
    now: u64,
    /// The wall clock where it is not `now` (frozen, set back).
    wall: Option<u64>,
    /// The sources sharing each unit, and the connection each is on.
    members: Stamped<Unit, BTreeSet<Source>>,
    up: Stamped<Source, ConnId>,
    set: BTreeMap<Unit, Holding>,
    /// Every unit ever in `set`.
    ever: BTreeSet<Unit>,
    caught: Stamped<(ConnId, Unit), Time>,
    full: StampedSet<(ConnId, Unit)>,
    refused: StampedSet<(Source, Unit, BlobId)>,
    knows: StampedSet<(Source, Unit, BlobId)>,
    records: Stamped<Unit, BTreeSet<RecordId>>,
    own: StampedSet<(Unit, CommitId)>,
    revokes: Stamped<(), Arc<BTreeSet<CommitId>>>,
    verdicts: Stamped<(Unit, CommitId), Verdict>,
    entries: Stamped<(Unit, CommitId), Vec<BlobId>>,
    /// When a commit's second body under a unit ends, and the entries of it there.
    second: Stamped<(Unit, CommitId), Time>,
    second_entries: Stamped<(Unit, CommitId), Vec<BlobId>>,
    /// Blobs holding a commit's body under a unit that it holds no entry of (`other_bodies`).
    others: Stamped<(Unit, CommitId), Vec<BlobId>>,
    elsewhere: StampedSet<(Unit, BlobId)>,
    /// Units some peer other than this account's own nodes is to be waited for on (opens'
    /// `waited`).
    shared: StampedSet<Unit>,
    /// Units a connected peer was named and has not answered for.
    naming: StampedSet<Unit>,
    /// Per unit, the connections of the peers leaving by a self-revoke under it that share it.
    leavers: Stamped<Unit, BTreeSet<ConnId>>,
    told_held: Vec<CommitId>,
    /// The units carrying a unit's thing with it (`beside`).
    beside: Stamped<Unit, Vec<Unit>>,
    /// (unit, commit) whose body no other node may hold there (`others_hold` false).
    unheld_by_others: StampedSet<(Unit, CommitId)>,
    /// The engine's wants, by pass place; the fake's places are its ms (`begin_pass`).
    wanted: Stamped<(), Arc<BTreeMap<Unit, u64>>>,
    /// Leave's waits, by pass place (`leave_passes`).
    leave: Stamped<(), Arc<BTreeMap<Unit, u64>>>,
    passes: Vec<(Unit, u64)>,
    /// The pass starts kept durably (`set_pass_begun`): what a restart keeps.
    begun: BTreeMap<Unit, Time>,
    /// The engine's `stranded` per read S.
    strandings: Stamped<Unit, BTreeSet<osis_base::ActorId>>,
    /// Each S this node became stranded on (`stranded_now`: a notification).
    stranded_told: Vec<Unit>,
}

impl Net for Fake {
    fn sources(&self, s: &Unit) -> BTreeMap<ConnId, Source> {
        self.members.get(s).into_iter().flatten().filter_map(|at| Some((*self.up.get(at)?, *at))).collect()
    }
    fn shared(&self) -> Vec<Unit> {
        self.members.keys().copied().collect()
    }
    fn waited(&self, s: &Unit) -> bool {
        self.shared.contains(s)
    }
    fn caught_since(&self, conn: ConnId, s: &Unit) -> Option<u64> {
        self.caught.get(&(conn, *s)).map(|t| t.0)
    }
    /// The fake places a Pull by when it was sent, one per millisecond at most: one sent in the
    /// millisecond a pass begins counts as after it.
    fn pull_seq(&self) -> u64 {
        self.now.saturating_sub(1)
    }
    fn full(&self, conn: ConnId, s: &Unit) -> bool {
        self.full.contains(&(conn, *s))
    }
    fn refusing(&self, at: Source, s: &Unit) -> bool {
        self.refused.iter().any(|(a, x, _)| *a == at && x == s)
    }
}

impl Ground for Fake {
    fn net(&self) -> &impl Net {
        self
    }
    fn mono(&self) -> osis_base::Mono {
        osis_base::Mono(self.now)
    }
    fn now(&self) -> Time {
        Time(self.wall.unwrap_or(self.now))
    }
    fn passes_begun(&mut self) -> Result<BTreeMap<Unit, Time>> {
        Ok(self.begun.clone())
    }
    fn set_pass_begun(&mut self, s: &Unit, at: Option<Time>) -> Result<()> {
        match at {
            Some(at) => self.begun.insert(*s, at),
            None => self.begun.remove(s),
        };
        Ok(())
    }
    fn synced_moved(&mut self, _: &mut Option<Feed<Unit>>) -> Vec<Unit> {
        self.ever.extend(self.set.keys());
        self.ever.iter().copied().collect()
    }
    fn synced(&mut self, s: &Unit) -> Option<Holding> {
        self.set.get(s).copied()
    }
    fn knows(&self, at: Source, _conn: ConnId, s: &Unit, b: &BlobId) -> bool {
        self.knows.contains(&(at, *s, *b))
    }
    fn records_holding(&mut self, s: &Unit) -> Result<BTreeSet<RecordId>> {
        Ok(self.records.get(s).cloned().unwrap_or_default())
    }
    fn own_commits(&mut self, s: &Unit) -> Result<Arc<BTreeSet<CommitId>>> {
        Ok(Arc::new(self.own.iter().filter(|x| x.0 == *s).map(|x| x.1).collect()))
    }
    fn own_feed(&mut self) -> osis_engine::sync::OwnFeed {
        (self.own.feed(), self.own.removals())
    }
    fn follow_own(&mut self) -> Result<()> {
        Ok(())
    }
    fn own_has(&mut self, s: &Unit, c: &CommitId) -> bool {
        self.own.contains(&(*s, *c))
    }
    fn self_revokes(&mut self) -> Arc<BTreeSet<CommitId>> {
        self.revokes.get(&()).cloned().unwrap_or_default()
    }
    fn bodies(&mut self, s: &Unit, c: &CommitId) -> Result<Vec<BodyId>> {
        let also = self.second.get(&(*s, *c)).map(|t| BodyId { ends: Some(*t), ..BodyId::first(*c) });
        Ok(std::iter::once(BodyId::first(*c)).chain(also).collect())
    }
    fn verdict(&self, s: &Unit, c: &BodyId) -> Option<Verdict> {
        self.verdicts.get(&(*s, c.commit)).cloned()
    }
    fn body_entries(&mut self, s: &Unit, c: &BodyId) -> Result<Vec<BlobId>> {
        Ok(match c.ends {
            None => self.entries.get(&(*s, c.commit)).cloned().unwrap_or_default(),
            Some(_) => self.second_entries.get(&(*s, c.commit)).cloned().unwrap_or_default(),
        })
    }
    fn other_bodies(&mut self, s: &Unit, c: &BodyId) -> Result<Vec<BlobId>> {
        Ok(self.others.get(&(*s, c.commit)).filter(|_| c.ends.is_none()).cloned().unwrap_or_default())
    }
    fn elsewhere(&mut self, s: &Unit, b: &BlobId) -> Result<bool> {
        Ok(self.elsewhere.contains(&(*s, *b)))
    }
    fn set_elsewhere(&mut self, s: &Unit, b: &BlobId) -> Result<()> {
        self.elsewhere.insert((*s, *b));
        Ok(())
    }
    fn naming(&mut self, s: &Unit) -> bool {
        self.naming.contains(s)
    }
    fn beside(&mut self, s: &Unit) -> Result<Vec<Unit>> {
        Ok(self.beside.get(s).cloned().unwrap_or_default())
    }
    fn leavers(&mut self, s: &Unit) -> Vec<ConnId> {
        self.leavers.get(s).into_iter().flatten().copied().collect()
    }
    fn others_hold(&mut self, s: &Unit, c: &CommitId) -> bool {
        !self.unheld_by_others.contains(&(*s, *c))
    }
    fn revoke_done(&mut self, c: &CommitId) -> Result<()> {
        self.told_held.push(*c);
        let mut r = self.revokes.get(&()).map(|x| (**x).clone()).unwrap_or_default();
        r.remove(c);
        self.revokes.insert((), Arc::new(r));
        Ok(())
    }
    fn pass_wanted(&mut self, s: &Unit) -> Option<u64> {
        self.wanted.get(&()).and_then(|m| m.get(s).copied())
    }
    fn begin_pass(&mut self) -> u64 {
        self.now
    }
    fn leave_passes(&mut self) -> Arc<BTreeMap<Unit, u64>> {
        self.leave.get(&()).cloned().unwrap_or_default()
    }
    fn stranding(&mut self, s: &Unit) -> Option<BTreeSet<osis_base::ActorId>> {
        self.strandings.get(s).cloned()
    }
    /// The fake's places are its ms: a pass begun in this one counts for what happened in it.
    fn place(&mut self) -> u64 {
        self.now - 1
    }
    fn stranded_now(&mut self, s: &Unit, _: &BTreeSet<osis_base::ActorId>) {
        self.stranded_told.push(*s);
    }
    fn note_complete_pass(&mut self, s: &Unit, began: u64) -> Result<()> {
        self.passes.push((*s, began));
        let mut w = self.wanted.get(&()).map(|x| (**x).clone()).unwrap_or_default();
        if w.get(s).is_some_and(|t| *t < began) {
            w.remove(s);
            self.wanted.insert((), Arc::new(w));
        }
        Ok(())
    }
}

struct T {
    st: Status,
    g: Fake,
    pulls: Vec<ConnId>,
}

impl T {
    /// A node holding `ids` (read, or kept in a blind store).
    fn new(ids: &[(Unit, Holding)]) -> T {
        let mut g = Fake::default();
        g.set.extend(ids.iter().copied());
        let mut t = T { st: Status::default(), g, pulls: Vec::new() };
        t.settle();
        t
    }

    fn settle(&mut self) {
        for _ in 0..16 {
            if !self.st.settle_on(&mut self.g, &mut self.pulls).unwrap() {
                return;
            }
        }
        panic!("status's settle does not end");
    }

    fn at(&mut self, now: u64) {
        self.g.now = now;
        self.settle();
    }

    /// `conn` holds the record at `at`, which shares S.
    fn join(&mut self, s: Unit, conn: ConnId, at: Source) {
        self.g.up.insert(at, conn);
        self.g.members.update(s, |m| { let mut m = m.unwrap_or_default(); m.insert(at); Some(m) });
        self.settle();
    }

    /// `conn` lets its record go: it keeps what it shares.
    fn release(&mut self, conn: ConnId) {
        if let Some(at) = self.g.up.iter().find(|x| *x.1 == conn).map(|x| *x.0) {
            self.g.up.remove(&at);
        }
    }

    /// S is shared no more with `at`, on `conn`.
    fn left(&mut self, s: Unit, conn: ConnId, at: Source) {
        self.g.members.update(s, |m| m.map(|mut m| { m.remove(&at); m }));
        self.st.left(s, conn, at);
    }

    fn caught(&mut self, conn: ConnId, s: Unit, since: u64) {
        self.g.caught.insert((conn, s), Time(since));
        self.settle();
    }

    fn heard_out(&self, s: Unit) -> bool {
        self.st.heard_out(&s, &self.g)
    }

    fn wait(&self, s: Unit) -> bool {
        self.st.of(&s, &self.g).is_some_and(|x| x.synced())
    }

    /// Whether own commit `c` is held elsewhere under S.
    fn held(&self, c: CommitId) -> bool {
        self.st.held_under(&S, &c)
    }

    /// The source at record `r` shows blob `b` under `s`.
    fn shows(&mut self, r: RecordId, s: Unit, b: BlobId) {
        self.g.knows.insert((Source::Record(r), s, b));
        self.settle();
    }

    /// Own commit `c` under S, must-hold, logged as `b`.
    fn own(&mut self, s: Unit, c: CommitId, b: BlobId) {
        self.g.verdicts.insert((s, c), Verdict::Must);
        self.g.entries.insert((s, c), vec![b]);
        self.g.own.insert((s, c));
        self.settle();
    }
}

// spec/sync-status.md §1 (unconnected): with no source S is unconnected, one state, never synced;
// a unit in a blind store has its row too (§3).
#[test]
fn unconnected_is_never_synced() {
    let u = kid(2);
    let t = T::new(&[(S, Holding::Read), (u, Holding::Kept)]);
    let st = t.st.of(&S, &t.g).unwrap();
    assert!(st.sources.is_empty() && !st.heard_out() && !st.synced());
    let ku = t.st.of(&u, &t.g).unwrap();
    assert_eq!(ku.holding, Some(Holding::Kept));
    assert!(ku.sources.is_empty() && !ku.synced());
    assert_eq!(t.st.all(&t.g).len(), 2);
}

// spec/sync-status.md §1 (heard out): S is heard out when every source is caught up.
#[test]
fn heard_out_when_every_source_caught_up() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.join(S, A, Source::Record(RA));
    t.join(S, B, Source::Record(RB));
    assert!(!t.heard_out(S));
    t.caught(A, S, 0);
    assert!(!t.heard_out(S), "one source not caught up");
    t.caught(B, S, 0);
    assert!(t.heard_out(S));
    t.release(A);
    t.release(B);
    t.settle();
    assert!(!t.heard_out(S), "nobody connected: not heard out");
}

// spec/sync-status.md §1 (full or refusing): a full or refusing source is named and not waited
// on.
#[test]
fn full_or_refusing_source_named_not_waited_on() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.join(S, A, Source::Record(RA));
    t.join(S, B, Source::Record(RB));
    t.caught(A, S, 0);
    assert!(!t.heard_out(S));
    t.g.full.insert((B, S));
    t.settle();
    assert!(t.heard_out(S), "a full source is not waited on");
    let st = t.st.of(&S, &t.g).unwrap();
    assert!(st.sources[&B].full && !st.sources[&B].caught_up);
    t.g.full.remove(&(B, S));
    t.g.refused.insert((Source::Record(RB), S, blob(1)));
    t.settle();
    assert!(t.heard_out(S) && t.st.of(&S, &t.g).unwrap().sources[&B].refusing);
    // with only sources that do not take S, nothing is heard out
    t.release(A);
    t.settle();
    assert!(!t.heard_out(S), "only a refusing source");
}

// spec/sync-status.md §2 (held elsewhere): what a source showed counts though it closes S in the same step, as a
// peer applying this node's self-revoke does; nothing it shows counts after.
#[test]
fn what_a_source_showed_counts_as_it_leaves() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.join(S, A, Source::Record(RA));
    t.own(S, cid(1), blob(1));
    t.own(S, cid(2), blob(2));
    t.g.knows.insert((Source::Record(RA), S, blob(1)));
    t.left(S, A, Source::Record(RA));
    t.settle();
    assert!(t.held(cid(1)) && !t.held(cid(2)));
    t.shows(RA, S, blob(2));
    assert!(!t.held(cid(2)), "no source any more");
}

// spec/sync-status.md §3 (wait_synced: each of this node's own commits under S held elsewhere):
// an own commit that came under S and left it between two settles counts nothing.
#[test]
fn an_own_commit_come_and_gone_between_settles_counts_nothing() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.join(S, A, Source::Record(RA));
    t.caught(A, S, 0);
    t.own(S, cid(1), blob(1));
    t.g.own.insert((S, cid(2)));
    t.g.own.remove(&(S, cid(2)));
    t.settle();
    assert_eq!(t.st.of(&S, &t.g).unwrap().unheld, Some(1));
}

// spec/sync-status.md §2 (held elsewhere): an own commit is held elsewhere once a source shows its entry, a
// reader or a store alike, and not by being caught up; it is recorded on the entry and outlives the connection.
#[test]
fn own_commit_held_elsewhere_once_shown() {
    for (r, src) in [(RA, Source::Record(RA)), (RB, Source::Record(RB))] {
        let mut t = T::new(&[(S, Holding::Read)]);
        t.join(S, A, src);
        t.caught(A, S, 0);
        t.own(S, cid(1), blob(1));
        assert_eq!(t.st.of(&S, &t.g).unwrap().unheld, Some(1));
        assert!(!t.wait(S) && !t.held(cid(1)), "heard out, but its own commit is only here");
        t.shows(r, S, blob(1));
        assert!(t.held(cid(1)) && t.wait(S));
        assert!(t.g.elsewhere.contains(&(S, blob(1))), "recorded on the entry");
        t.release(A);
        t.g.knows.remove(&(Source::Record(r), S, blob(1)));
        t.settle();
        assert!(t.held(cid(1)), "the record outlives the source");
    }
}

// spec/sync-status.md §2, spec/sync-judgement.md §1 Bodies: a commit whose deltas end at two times is
// held elsewhere once each of its bodies is, each recorded on its own entry.
#[test]
fn a_commit_of_two_bodies_is_held_once_both_are() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.join(S, A, Source::Record(RA));
    t.caught(A, S, 0);
    t.g.second.insert((S, cid(1)), Time(9_000));
    t.g.second_entries.insert((S, cid(1)), vec![blob(2)]);
    t.own(S, cid(1), blob(1));
    t.g.knows.insert((Source::Record(RA), S, blob(1)));
    t.settle();
    assert!(!t.held(cid(1)), "the other body is only here");
    t.g.knows.insert((Source::Record(RA), S, blob(2)));
    t.settle();
    assert!(t.held(cid(1)) && [1, 2].iter().all(|b| t.g.elsewhere.contains(&(S, blob(*b)))));
}

// spec/sync-status.md §2 (what no other node may hold): an own commit's body under S that no
// other node may hold waits on none, though S has a source; one
// may again (a reader granted) and it waits.
#[test]
fn a_body_no_other_node_may_hold_is_held() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.join(S, B, Source::Record(RB));
    t.caught(B, S, 0);
    t.own(S, cid(1), blob(1));
    t.settle();
    assert!(!t.held(cid(1)) && !t.wait(S), "it never shows it");
    t.g.unheld_by_others.insert((S, cid(1)));
    t.settle();
    assert!(t.held(cid(1)) && t.wait(S), "nobody else may hold it");
    assert!(!t.g.elsewhere.contains(&(S, blob(1))), "no source holds it: nothing is recorded");
    t.g.unheld_by_others.remove(&(S, cid(1)));
    t.settle();
    assert!(!t.held(cid(1)) && !t.wait(S), "a reader may hold it again");
}

// spec/sync-status.md §3 (`wait_synced`: each own commit under S held elsewhere): S's class here
// moves from read to kept and back (lowered, then granted again) with an own commit held
// elsewhere: its own commits are taken afresh and each counts once, so S is synced. Fails with
// the commits counted again over the count kept: the wait never ends.
#[test]
fn own_commits_taken_afresh_count_once() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.join(S, A, Source::Record(RA));
    t.caught(A, S, 0);
    t.own(S, cid(1), blob(1));
    t.g.knows.insert((Source::Record(RA), S, blob(1)));
    t.settle();
    assert!(t.wait(S), "held elsewhere");
    for h in [Holding::Kept, Holding::Read] {
        t.g.set.insert(S, h);
        t.settle();
        assert_eq!(t.st.of(&S, &t.g).and_then(|x| x.unheld), Some(0), "as {h:?}: the one commit, held, counts for none");
    }
    assert!(t.wait(S));
}

// spec/sync-status.md §2 (must hold): only what S must hold of the commit waits.
#[test]
fn nothing_to_hold_is_held() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.own(S, cid(1), blob(1));
    assert!(!t.held(cid(1)));
    t.g.verdicts.insert((S, cid(1)), Verdict::May);
    t.settle();
    assert!(t.held(cid(1)));
}

// spec/sync-status.md §2: an own commit S need not hold counts held for status at once, but its entry is recorded
// held elsewhere, which a leave reads, only once a source shows it.
#[test]
fn may_hold_commit_recorded_only_by_a_source_holding_it() {
    for v in [Verdict::May, Verdict::MustNot(osis_sync::read::Why::OutsideRequired)] {
        let mut t = T::new(&[(S, Holding::Read)]);
        t.join(S, A, Source::Record(RA));
        t.caught(A, S, 0);
        t.own(S, cid(1), blob(1));
        t.g.verdicts.insert((S, cid(1)), v.clone());
        t.settle();
        assert!(t.held(cid(1)), "{v:?}: nothing S must hold");
        assert!(t.g.elsewhere.is_empty(), "{v:?}: recorded with no source holding it");
        t.shows(RA, S, blob(1));
        assert!(t.g.elsewhere.contains(&(S, blob(1))), "{v:?}: a source shows it");
    }
}

/// The engine wants a pass of S begun at or after ms `since` (after place `since - 1`: what it
/// waits on arrived before a pass begun in that ms).
fn want(t: &mut T, s: Unit, since: u64) {
    let mut w = t.g.wanted.get(&()).map(|x| (**x).clone()).unwrap_or_default();
    w.insert(s, since.saturating_sub(1));
    t.g.wanted.insert((), Arc::new(w));
    t.settle();
}

// spec/sync-status.md §1 (complete pass): a pass ends once every source's stream was read to its
// end from a Pull sent after it began (one is asked at each), and each peer whose record holds
// S was read at its next connection; caught up from an earlier Pull counts for nothing.
#[test]
fn complete_pass_needs_fresh_pulls_and_recorded_peers() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.join(S, A, Source::Record(RA));
    t.caught(A, S, 0);
    t.g.records.insert(S, [RA, RB].into());
    t.at(100);
    want(&mut t, S, 100);
    assert_eq!(t.pulls, vec![A], "a fresh Pull at each source");
    assert_eq!(t.st.of(&S, &t.g).unwrap().pass_waits, Some([RA, RB].into()));
    assert!(t.g.passes.is_empty(), "caught up from a Pull before the pass");
    t.caught(A, S, 100);
    assert_eq!(t.st.of(&S, &t.g).unwrap().pass_waits, Some([RB].into()), "RA read since");
    assert!(t.g.passes.is_empty(), "RB not read since");
    t.join(S, B, Source::Record(RB));
    t.caught(B, S, 120);
    assert_eq!(t.g.passes, vec![(S, 100)]);
    assert_eq!(t.st.of(&S, &t.g).unwrap().pass_waits, None);
}

// spec/sync-set.md §3 (Release): a leave waits for the pass in flight with the connected sources
// only: a fresh Pull at each, ended once each is caught up from it, while a complete pass of S
// begun before the leave still waits for a recorded peer that is not connected (it would hold
// the leave for PASS_WAIT_MS, then for another pass after it).
#[test]
fn a_leave_waits_for_the_connected_sources_only() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.join(S, A, Source::Record(RA));
    t.caught(A, S, 0);
    t.g.records.insert(S, [RA, RB].into());
    t.at(100);
    want(&mut t, S, 100);
    t.pulls.clear();
    t.at(200);
    t.g.leave.insert((), Arc::new(BTreeMap::from([(S, 150)])));
    t.settle();
    assert_eq!(t.pulls, vec![A], "a fresh Pull at the connected source");
    assert!(!t.st.heard_since(&S, 150), "caught up from a Pull before the leave");
    t.caught(A, S, 200);
    assert!(t.st.heard_since(&S, 150), "the connected source caught up since: RB not waited for");
    assert_eq!(t.st.of(&S, &t.g).unwrap().pass_waits, Some([RB].into()), "the complete pass still waits for RB");
    assert!(!t.st.passed_since(&S, 150));
}

// spec/sync-set.md §3 (Release), spec/sync-status.md §1: a hearing counts for a leave only when
// begun above the leave's place; one begun at that very place (the leave took the place a pass
// had just begun at) began before it, so the leave gets a fresh Pull of its own.
#[test]
fn a_hearing_begun_at_a_leaves_place_does_not_count_for_it() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.join(S, A, Source::Record(RA));
    t.caught(A, S, 0);
    t.at(150);
    t.g.leave.insert((), Arc::new(BTreeMap::from([(S, 100)])));
    t.settle();
    assert_eq!(t.pulls, vec![A], "a hearing for the first leave, begun at 150");
    t.pulls.clear();
    t.g.leave.insert((), Arc::new(BTreeMap::from([(S, 150)])));
    t.settle();
    assert_eq!(t.pulls, vec![A], "a fresh Pull for the leave at 150");
}

// spec/sync-status.md §1 (complete pass): with no source and no peer to be waited for on S, a pass ends at once.
#[test]
fn complete_pass_with_nobody_ends_at_once() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.at(7);
    want(&mut t, S, 7);
    assert_eq!(t.g.passes, vec![(S, 7)]);
}

// spec/sync-status.md §1 (complete pass): with no source, a
// peer to be waited for (an own node counts) holds the pass until it is no more, or a source
// catches up, or PASS_WAIT_MS.
#[test]
fn complete_pass_with_no_source_waits_for_a_peer_to_be_waited_for() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.g.shared.insert(S);
    t.at(7);
    want(&mut t, S, 7);
    assert!(t.g.passes.is_empty(), "an own node to be waited for");
    t.g.shared.remove(&S);
    t.settle();
    assert_eq!(t.g.passes, vec![(S, 7)], "none left to wait for");
    t.g.shared.insert(S);
    t.at(20);
    want(&mut t, S, 20);
    assert!(t.g.passes[1..].is_empty());
    t.join(S, A, Source::Record(RA));
    t.caught(A, S, 20);
    assert_eq!(t.g.passes, vec![(S, 7), (S, 20)], "a source caught up since");
    t.release(A);
    t.at(30);
    want(&mut t, S, 30);
    t.at(30 + PASS_WAIT_MS);
    assert_eq!(t.g.passes, vec![(S, 7), (S, 20), (S, 30)], "PASS_WAIT_MS");
}

/// S read, its record of peer B away, a pass wanted at monotonic 10 (the wall clock at `wall`).
fn away_pass(wall: Option<u64>) -> T {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.g.records.insert(S, [RB].into());
    t.g.wall = wall;
    t.at(10);
    want(&mut t, S, 10);
    t
}

// spec/sync-status.md §1 (PASS_WAIT_MS; the wait runs on the monotonic clock): a recorded peer
// away holds a pass no longer than PASS_WAIT_MS, a wall clock frozen while the node runs
// included; the node wakes for it.
#[test]
fn complete_pass_gives_up_on_away_peer() {
    let mut t = away_pass(Some(10));
    assert!(t.g.passes.is_empty());
    assert_eq!(t.st.next_wake(), Some(osis_base::Mono(10 + PASS_WAIT_MS)));
    t.at(10 + PASS_WAIT_MS - 1);
    assert!(t.g.passes.is_empty());
    t.at(10 + PASS_WAIT_MS);
    assert_eq!(t.g.passes, vec![(S, 10)]);
}

// spec/sync-status.md §1 (PASS_WAIT_MS: a pass's start is dated durably, outliving a restart): a
// node restarting more often than PASS_WAIT_MS with a recorded peer away begins the pass under way
// at the stop again from when it began, so it ends PASS_WAIT_MS after that, and its row goes.
// Fails with a pass's deadline counted from each start.
#[test]
fn a_pass_under_way_at_a_restart_ends_by_its_first_start() {
    let mut t = away_pass(None);
    assert_eq!(t.g.begun, [(S, Time(10))].into(), "its start is kept");
    for k in 1..4 {
        t.st = Status::default();
        t.at(10 + k * PASS_WAIT_MS / 4);
        assert!(t.g.passes.is_empty(), "restart {k}: under way");
        assert_eq!(t.st.of(&S, &t.g).unwrap().pass_waits, Some([RB].into()), "restart {k}: begun again");
        assert_eq!(t.st.next_wake(), Some(osis_base::Mono(10 + PASS_WAIT_MS)), "restart {k}");
    }
    t.at(10 + PASS_WAIT_MS);
    assert_eq!(t.g.passes.len(), 1, "ended at its first start's deadline");
    assert!(t.g.begun.is_empty(), "its row goes with it");
}

// spec/sync-status.md §1 (PASS_WAIT_MS: a pass's start is dated durably): a unit leaving the
// sync set takes its pass under way and its start row with it, at once (none left: no row left).
#[test]
fn a_unit_leaving_takes_its_pass_and_row() {
    let mut t = away_pass(None);
    assert!(t.st.of(&S, &t.g).unwrap().pass_waits.is_some());
    t.g.set.clear();
    t.settle();
    assert!(t.g.begun.is_empty(), "no row left");
    t.at(10 + PASS_WAIT_MS);
    assert!(t.g.passes.is_empty() && t.g.begun.is_empty(), "no pass left to end");
}

// spec/sync-status.md §1 (PASS_WAIT_MS: a pass begun again having waited what the wall clock
// shows): the wall clock set back at every restart, a quarter of PASS_WAIT_MS apart. Set back past
// the row, it counts as now and the row is rewritten so; set back by less than a run, the wait
// credited adds up, and the run after the restart crediting 3/4 of PASS_WAIT_MS ends the pass.
// Each run waits at most PASS_WAIT_MS on the monotonic clock. Fails with the row not rewritten.
#[test]
fn a_wall_clock_set_back_at_each_restart_still_ends_a_pass() {
    const Q: u64 = PASS_WAIT_MS / 4;
    let w0 = 10 * PASS_WAIT_MS;
    let mut t = away_pass(Some(w0));
    assert_eq!(t.g.begun, [(S, Time(w0))].into());
    // the run waits a quarter; the clock is set back a half across the restart: ahead of the row
    let mut wall = w0 + Q - 2 * Q;
    let mut mono = 10 + Q;
    t.st = Status::default();
    t.g.wall = Some(wall);
    t.at(mono);
    assert_eq!(t.g.begun, [(S, Time(wall))].into(), "a row ahead of the wall clock counts as now");
    assert_eq!(t.st.next_wake(), Some(osis_base::Mono(mono + PASS_WAIT_MS)), "nothing credited");
    // then each run a quarter on both clocks, the clock set back an eighth at each restart: an
    // eighth more credited per restart, so the run after the 6th ends it
    for k in 1..=7u64 {
        mono += Q;
        wall += Q;
        t.g.wall = Some(wall);
        t.at(mono);
        assert_eq!(t.g.passes.len(), usize::from(k == 7), "run {k}");
        if k == 7 {
            break;
        }
        wall -= Q / 2;
        t.st = Status::default();
        t.g.wall = Some(wall);
        t.at(mono);
        assert_eq!(t.st.next_wake(), Some(osis_base::Mono(mono + PASS_WAIT_MS - k * Q / 2)), "restart {k}: credited");
    }
    assert!(t.g.begun.is_empty(), "its row goes with it");
}

// spec/sync-status.md §1 (complete pass, spec/sync-status.md §1): a pass under way
// that began before the moment the engine wants one after ends nothing for it: another begins
// when it ends.
#[test]
fn pass_begun_before_the_moment_counts_for_nothing() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.join(S, A, Source::Record(RA));
    t.at(10);
    want(&mut t, S, 10);
    t.at(20);
    want(&mut t, S, 20);
    t.pulls.clear();
    t.caught(A, S, 10);
    assert_eq!(t.g.passes, vec![(S, 10)]);
    assert_eq!(t.pulls, vec![A], "the next pass asks again");
    // a third moment while the second pass is under way queues one pass, not one per moment
    t.at(30);
    want(&mut t, S, 30);
    t.at(40);
    want(&mut t, S, 40);
    t.caught(A, S, 20);
    assert_eq!(t.g.passes, vec![(S, 10), (S, 20)]);
    t.caught(A, S, 40);
    assert_eq!(t.g.passes, vec![(S, 10), (S, 20), (S, 40)], "one pass for both");
    assert!(t.g.wanted.get(&()).unwrap().is_empty());
}

// spec/sync-status.md §2 (held elsewhere): a peer counts for a self-revoke only where a thing it proved holds a role on
// the thing left with the leave applied. The account's other node, leaving by the same commit,
// shows it and counts nothing; a staying reader's showing does. Roles-model leave, control
// `-any-source`.
#[test]
fn a_leave_held_only_by_a_leaving_peer_is_not_held_elsewhere() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.g.leavers.insert(S, [A].into());
    t.join(S, A, Source::Record(RA));
    t.join(S, B, Source::Record(RB));
    t.caught(A, S, 0);
    t.caught(B, S, 0);
    t.own(S, cid(1), blob(1));
    t.shows(RA, S, blob(1));
    assert!(!t.held(cid(1)), "the leaving peer holds nothing for those who stay");
    t.shows(RB, S, blob(1));
    assert!(t.held(cid(1)), "a staying peer's does");
}
// spec/sync-status.md §3 (wait): `wait` ends when every unit in scope is heard out with its own
// commits held elsewhere, or shared by no peer; never while one a peer shares is unconnected.
#[test]
fn wait_all_follows_every_unit() {
    let mut t = T::new(&[(S, Holding::Read), (kid(3), Holding::Kept)]);
    let wait = |t: &T| t.st.wait(&t.g, Scope::All, |t| Ok(Some(BTreeSet::from([Unit::Thing(*t)]))), |s| t.g.shared.contains(s));
    assert_eq!(wait(&t), Waiting::Done, "nobody else holds either: nothing to wait for");
    t.g.shared.insert(S);
    t.g.shared.insert(kid(3));
    assert_eq!(wait(&t), Waiting::Pending);
    t.join(S, A, Source::Record(RA));
    t.caught(A, S, 0);
    assert_eq!(wait(&t), Waiting::Pending, "the unread one is unconnected");
    t.join(kid(3), B, Source::Record(RB));
    t.caught(B, kid(3), 0);
    assert_eq!(wait(&t), Waiting::Done);
}

// spec/sync-status.md §3 (several units): with a source of another unit carrying a thing alone, the thing is synced
// once that source holds each own commit on it, and never by a unit that owes one nothing there (this node may not
// log it under a unit of a thing it only reads), though the unit itself is synced.
#[test]
fn a_thing_is_synced_by_another_unit_only_where_that_holds_its_commits() {
    let (k, far) = (Unit::Kept(tid(1)), kid(3));
    let state = |t: &T, other: Unit| {
        let units = [S, other].map(|u| (u, t.st.of(&u, &t.g).unwrap()));
        osis_sync::status::stands(&S, units.iter().map(|(u, s)| (u, s)))
    };
    for (other, owes) in [(k, true), (far, false)] {
        let mut t = T::new(&[(S, Holding::Read), (other, Holding::Read)]);
        t.g.beside.insert(S, vec![other]);
        t.own(S, cid(1), blob(1));
        t.own(other, cid(1), blob(1));
        if !owes {
            t.g.verdicts.insert((other, cid(1)), Verdict::May);
            t.settle();
        }
        assert_eq!(state(&t, other), State::Unconnected);
        t.join(other, B, Source::Record(RB));
        t.caught(B, other, 0);
        assert_eq!(state(&t, other), State::Syncing, "no source holds the commit");
        assert_eq!(t.wait(other), !owes);
        if owes {
            t.shows(RB, other, blob(1));
            assert_eq!(state(&t, other), State::Synced);
            assert!(!t.held(cid(1)), "under S itself nobody holds it");
        }
    }
}

// spec/sync-status.md §3 (stranded), notes/api-design.md (a wait on Stranded fails, though it is
// not sure never to finish): a wait whose scope holds a stranded unit fails naming it; one on a thing
// carried elsewhere waits on.
#[test]
fn a_wait_on_a_stranded_unit_fails() {
    let u = sid(2);
    let mut t = T::new(&[(S, Holding::Read), (u, Holding::Read)]);
    t.at(1);
    t.g.strandings.insert(S, stranding());
    t.g.shared.insert(u);
    t.settle();
    t.join(S, A, Source::Record(RA));
    settle_pass(&mut t, 10);
    assert_eq!(t.st.wait(&t.g, Scope::All, |_| Ok(None), |s| t.g.shared.contains(s)), Waiting::Stranded(vec![S]));
    assert_eq!(t.st.wait(&t.g, Scope::Thing(tid(1)), |_| Ok(Some([S].into())), |s| t.g.shared.contains(s)), Waiting::Stranded(vec![S]));
    assert_eq!(t.st.wait(&t.g, Scope::Thing(sid_tid(2)), |_| Ok(Some([u].into())), |s| t.g.shared.contains(s)), Waiting::Pending, "not stranded: unconnected");
}

/// Own commits judged as one source shows one, at `n` units each with a source and an
/// own commit not held.
fn work_for_one_shown(n: u32) -> u64 {
    osis_base::costs::take();
    let ids: Vec<(Unit, Holding)> = (0..n).map(|i| (sid(i), Holding::Read)).collect();
    let mut t = T::new(&ids);
    for (i, (s, _)) in ids.iter().enumerate() {
        let mut r = [0x50; 16];
        r[..8].copy_from_slice(&(i as u64).to_le_bytes());
        t.join(*s, ConnId(100 + i as u64), Source::Record(r));
        t.own(*s, cid(1 + (i % 200) as u8), blob(i as u8));
    }
    let before = t.st.work();
    t.at(50);
    assert_eq!(t.st.work(), before, "nothing per unit while idle");
    let mut r = [0x50; 16];
    r[..8].copy_from_slice(&0u64.to_le_bytes());
    t.shows(r, sid(0), blob(0));
    t.st.work().commits - before.commits
}

// spec/sync-status.md §2: work follows change: one entry shown judges the commits that read it, at n
// and at 10n units alike, and nothing moves while idle.
#[test]
fn work_follows_change() {
    osis_base::memo::check_effects(false);
    let (c1, c10) = (work_for_one_shown(10), work_for_one_shown(100));
    assert_eq!(c1, c10);
    assert!((1..=2).contains(&c1), "{c1}");
}

/// Own commits judged for held elsewhere when a second source of S joins and leaves, with `n`
/// own commits under S held elsewhere and one not.
fn work_for_a_source_flip(n: u8) -> u64 {
    osis_base::costs::take();
    let mut t = T::new(&[(S, Holding::Read)]);
    t.join(S, A, Source::Record(RA));
    for i in 0..n {
        t.own(S, cid(1 + i), blob(1 + i));
        t.g.elsewhere.insert((S, blob(1 + i)));
    }
    t.own(S, cid(200), blob(200));
    t.settle();
    assert_eq!(t.st.of(&S, &t.g).unwrap().unheld, Some(1));
    let before = t.st.work().commits;
    t.join(S, ConnId(7), Source::Record(RB));
    t.release(ConnId(7));
    t.settle();
    t.st.work().commits - before
}

// spec/sync-status.md §2, spec/sync.md §2 (work in proportion to change): a source joining or
// leaving judges again only the own commits not recorded held elsewhere: at n and 10n held ones
// alike.
#[test]
fn a_source_flip_judges_only_the_unheld() {
    osis_base::memo::check_effects(false);
    let (a, b) = (work_for_a_source_flip(10), work_for_a_source_flip(100));
    assert_eq!(a, b, "own commits judged per source flip grow with those held elsewhere");
    assert!(a >= 1, "the unheld commit is judged again");
}

/// A node reading `ids` with self-revoke `c` under each, logged as blob 1.
fn revoke_under(ids: &[Unit], c: CommitId) -> T {
    let mut t = T::new(&ids.iter().map(|s| (*s, Holding::Read)).collect::<Vec<_>>());
    t.g.revokes.insert((), Arc::new([c].into()));
    for s in ids {
        t.g.verdicts.insert((*s, c), Verdict::Must);
        t.g.entries.insert((*s, c), vec![blob(1)]);
        t.g.own.insert((*s, c));
    }
    t
}

// spec/keys.md §12 (By its own self-revoke): a self-revoke waits only while a peer shares it; with no
// peer sharing S, the engine is told at once, whatever is held elsewhere.
#[test]
fn self_revoke_no_peer_shares_done_at_once() {
    let mut t = revoke_under(&[S], cid(1));
    t.settle();
    assert!(!t.held(cid(1)), "held nowhere");
    assert_eq!(t.g.told_held, vec![cid(1)]);
}

// spec/keys.md §12 (By its own self-revoke): a self-revoke with a body under
// no read unit here is done at once: nothing here could hand it to a peer.
#[test]
fn self_revoke_under_no_unit_done_at_once() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.g.shared.insert(S);
    t.g.revokes.insert((), Arc::new([cid(1)].into()));
    t.settle();
    assert_eq!(t.g.told_held, vec![cid(1)]);
}

// spec/keys.md §12 (By its own self-revoke): a kept record of another
// account holding S keeps the self-revoke waiting until that peer takes it, or the record goes.
#[test]
fn self_revoke_waits_while_a_peer_shares() {
    // the peer connects and takes it
    let mut t = revoke_under(&[S], cid(1));
    t.g.shared.insert(S);
    t.settle();
    t.at(1_000_000);
    assert!(t.g.told_held.is_empty(), "waits for the away peer, however long");
    t.join(S, B, Source::Record(RB));
    t.shows(RB, S, blob(1));
    assert_eq!(t.g.told_held, vec![cid(1)]);
    // the record goes: nobody left to take it
    let mut t = revoke_under(&[S], cid(1));
    t.g.shared.insert(S);
    t.settle();
    assert!(t.g.told_held.is_empty());
    t.g.shared.remove(&S);
    t.settle();
    assert_eq!(t.g.told_held, vec![cid(1)]);
}

// spec/keys.md §12 (By its own self-revoke), spec/sync-set.md §3 (To be waited for): a peer leaving by
// the self-revoke (the account's other node) that shares S keeps it waiting until it was told, held
// elsewhere by a staying reader or not: no staying node shares S with it once it holds the revoke.
#[test]
fn self_revoke_waits_for_a_leaving_peer_to_be_told() {
    let mut t = revoke_under(&[S], cid(1));
    t.g.leavers.insert(S, [A].into());
    t.join(S, A, Source::Record(RA));
    t.join(S, B, Source::Record(RB));
    t.shows(RB, S, blob(1));
    assert!(t.held(cid(1)), "held at the staying reader");
    assert!(t.g.told_held.is_empty(), "the leaving peer was not told yet");
    t.g.leavers.insert(S, BTreeSet::new());
    t.settle();
    assert_eq!(t.g.told_held, vec![cid(1)], "the leaving peer was told");
}

// spec/sync-status.md §2 (held elsewhere: the parts S must hold in an entry at a source): a
// source holding the body in another entry (its stamped log, where this node keeps its own
// unstamped one) holds it once its stream shows that entry, and nothing is recorded, as this node holds no entry of it.
#[test]
fn a_self_revoke_held_in_another_entry_is_held_elsewhere() {
    let mut t = revoke_under(&[S], cid(1));
    t.g.shared.insert(S);
    t.g.others.insert((S, cid(1)), vec![blob(2)]);
    t.join(S, B, Source::Record(RB));
    t.settle();
    assert!(t.g.told_held.is_empty(), "the other entry is not shown");
    t.g.knows.insert((Source::Record(RB), S, blob(2)));
    t.settle();
    assert_eq!(t.g.told_held, vec![cid(1)], "the source's stream shows the other entry");
    assert!(t.g.elsewhere.is_empty(), "no entry here to record it on");
}

// spec/keys.md §12 (By its own self-revoke): done once, under each, it is
// held elsewhere or no peer shares that unit; one shared and not held keeps it waiting.
#[test]
fn self_revoke_judged_per_unit() {
    let u = sid(2);
    let mut t = revoke_under(&[S, u], cid(1));
    t.g.shared.insert(S);
    t.g.shared.insert(u);
    t.join(S, A, Source::Record(RA));
    t.shows(RA, S, blob(1));
    assert!(t.g.told_held.is_empty(), "held under S, u shared and not held");
    t.g.shared.remove(&u);
    t.settle();
    assert_eq!(t.g.told_held, vec![cid(1)], "u shared by nobody");
}

// spec/keys.md §12 (By its own self-revoke): a self-revoke is judged when what it reads moves, never
// on an idle settle.
#[test]
fn self_revoke_judged_only_on_change() {
    // (a thread that counts has no kept value compared with a fresh one, which would count too)
    osis_base::costs::take();
    let mut t = revoke_under(&[S], cid(1));
    t.g.shared.insert(S);
    t.settle();
    let n = t.st.work().revokes;
    t.at(5);
    t.at(10);
    assert_eq!(t.st.work().revokes, n, "nothing moved");
    t.g.shared.remove(&S);
    t.settle();
    assert_eq!(t.st.work().revokes, n + 1);
}

fn stranding() -> BTreeSet<osis_base::ActorId> {
    BTreeSet::new()
}

// spec/sync-status.md §4 (stranded): a read S whose engine opens no current key of its thing settles
// once a complete pass begun after ends with it still so: only then is it stranded in status, a wait on
// it fails, and it is told (a `stranded` notification), once; a key arriving ends it, and stranded again
// is told again. One kept in a blind store opens none by design and is never so.
#[test]
fn a_read_unit_is_stranded_once_settled() {
    let u = kid(2);
    let mut t = T::new(&[(S, Holding::Read), (u, Holding::Kept)]);
    t.at(1);
    t.g.strandings.insert(S, stranding());
    t.g.strandings.insert(u, stranding());
    t.join(S, A, Source::Record(RA));
    t.caught(A, S, 0);
    assert!(!t.st.of(&u, &t.g).unwrap().settling, "only the read S");
    let st = t.st.of(&S, &t.g).unwrap();
    assert!(st.stranded.is_none() && st.settling && !st.synced(), "judged, not settled");
    assert_eq!(t.st.wait(&t.g, Scope::All, |_| Ok(None), |_| true), Waiting::Pending);
    assert!(t.g.stranded_told.is_empty(), "not told before the pass");
    settle_pass(&mut t, 10);
    assert!(t.st.of(&S, &t.g).unwrap().stranded.is_some());
    assert_eq!(t.st.wait(&t.g, Scope::All, |_| Ok(None), |_| true), Waiting::Stranded(vec![S]));
    t.settle();
    assert_eq!(t.g.stranded_told, vec![S], "told once");
    t.g.strandings.remove(&S);
    t.settle();
    let st = t.st.of(&S, &t.g).unwrap();
    assert!(st.stranded.is_none() && !st.settling, "a current key opened");
    t.g.strandings.insert(S, stranding());
    t.settle();
    settle_pass(&mut t, 20);
    assert_eq!(t.g.stranded_told, vec![S, S], "stranded again: told again");
}

// spec/sync-status.md §4: a node stranded on a thing stays so, and a wait on it fails, though it comes to hold the thing's kept unit
// for a store after; one not told yet waits for a pass of that unit too, and no longer.
#[test]
fn a_kept_unit_that_comes_ends_no_stranding() {
    for told in [true, false] {
        let mut t = T::new(&[(S, Holding::Read)]);
        t.at(1);
        t.g.strandings.insert(S, stranding());
        t.join(S, A, Source::Record(RA));
        if told {
            settle_pass(&mut t, 10);
        }
        t.g.set.insert(Unit::Kept(S.tid().unwrap()), Holding::Read);
        t.at(20);
        assert_eq!(t.st.of(&S, &t.g).unwrap().stranded.is_some(), told);
        settle_pass(&mut t, 30);
        t.settle();
        assert_eq!(t.g.stranded_told, vec![S], "told before: {told}");
        assert!(t.st.of(&S, &t.g).unwrap().stranded.is_some());
    }
}

// spec/sync-status.md §1 (complete pass): a connected peer named S that has not answered may bring what no source of
// it has, as the key of a side just taken: no pass ends before it did.
#[test]
fn a_pass_waits_for_a_peers_answer() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.at(1);
    t.join(S, A, Source::Record(RA));
    t.caught(A, S, 0);
    t.g.naming.insert(S);
    t.g.strandings.insert(S, stranding());
    t.settle();
    settle_pass(&mut t, 10);
    assert!(t.g.stranded_told.is_empty(), "the peer may have the key");
    t.g.naming.remove(&S);
    t.settle();
    assert_eq!(t.g.stranded_told, vec![S]);
}

// spec/sync-status.md §1, §4: with nobody sharing S, as on a side just taken, a pass of it hears nobody, so a
// node opening no current key of S is told nothing before a source came and gave none, or `PASS_WAIT_MS` passed.
#[test]
fn nobody_heard_strands_nobody_yet() {
    for heard in [true, false] {
        let mut t = T::new(&[(S, Holding::Read), (Unit::Kept(S.tid().unwrap()), Holding::Read)]);
        t.at(1);
        t.g.strandings.insert(S, stranding());
        t.settle();
        t.at(PASS_WAIT_MS);
        assert!(t.g.stranded_told.is_empty() && t.st.of(&S, &t.g).unwrap().settling, "nobody was asked");
        if heard {
            t.join(S, A, Source::Record(RA));
            assert!(t.g.stranded_told.is_empty(), "not heard yet");
            settle_pass(&mut t, PASS_WAIT_MS);
        } else {
            t.at(PASS_WAIT_MS + 1);
        }
        assert_eq!(t.g.stranded_told, vec![S], "a source came: {heard}");
    }
}

/// At `now`, S's source A catches up from a fresh Pull: the complete pass under way ends.
fn settle_pass(t: &mut T, now: u64) {
    t.at(now);
    t.caught(A, S, now);
}

// spec/sync-status.md §4: a stranding a re-seal ends within the complete pass after it
// was judged is told nothing, and never shows stranded.
#[test]
fn a_stranding_resealed_in_its_pass_tells_nothing() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.at(1);
    t.g.strandings.insert(S, stranding());
    t.join(S, A, Source::Record(RA));
    t.caught(A, S, 0);
    assert!(t.st.of(&S, &t.g).unwrap().settling);
    t.g.strandings.remove(&S);
    t.settle();
    settle_pass(&mut t, 10);
    let st = t.st.of(&S, &t.g).unwrap();
    assert!(st.stranded.is_none() && !st.settling && st.heard_out());
    assert!(t.g.stranded_told.is_empty());
}

// spec/sync-status.md §1 (caught up): on the connection S is open on, caught up stays per
// connection: a record taken by a new connection is no source caught up until that connection's
// stream says so, whatever the last one did.
#[test]
fn a_taken_record_is_caught_up_per_connection() {
    let mut t = T::new(&[(S, Holding::Read)]);
    t.join(S, B, Source::Record(RB));
    t.caught(B, S, 0);
    assert!(t.heard_out(S));
    t.release(B);
    t.g.up.insert(Source::Record(RB), ConnId(3));
    t.settle();
    assert!(!t.heard_out(S), "the new connection's stream has said nothing yet");
    t.caught(ConnId(3), S, 0);
    assert!(t.heard_out(S));
}
