//! The judgement of what a unit holds (spec/sync-judgement.md §1-§5, spec/sync-compaction.md §1,
//! spec/sync-set.md §3).
//!
//! Principle: a reader's store of S holds what its own judgement says S needs; a body leaves it
//! only for a reason every holder sees after one exchange; a node acts at a peer only over what
//! that peer's stream showed (`known`), deletes there only by a Delete its roster takes, and
//! every delete and every logging again is bounded by a move of the body's verdict inputs here.
//! A node keeping S in a blind store judges its role entries so, and nothing else of it.
//!
//! Per (S, body) a judgement (`judge::body`) gives the body's `Verdict` (must-hold, may-hold,
//! must-not-hold, unjudged) and what the own store calls for: it logs what S must hold and drops
//! what is must-not-hold or covered and dropped, whoever may write S. Per (S, body, source)
//! keeping S in a blind store a second judgement (`judge::toward`) gives what that source calls for:
//! a stamp on what it lacks, deletes (carriers in its `known`, role entries first), or logging again
//! once past a delete, its stand durable in the source's record. Between readers nothing but
//! streams. The creation records S carries are judged together, per kind (`judge::records`).
//!
//! Work follows change: each judgement is an `Effects` key over the ground's per-key memo
//! values, stamped rows and read's clock (`Ground`), and read acts only on what a new value adds,
//! once judging reached its fixpoint; nothing re-judges every commit of S per step. A source is
//! judged by what it is known to hold (`seen_added`), and by every must-hold body as it joins.
//! State: the effects, the clock and stamped maps (verdicts, the role entries S must hold);
//! nothing durable of its own (stands live in the store's
//! record rows), so a start judges every held commit once.

pub mod ground;
mod judge;
mod live;
mod owed;
mod pieces;

pub use ground::{BlobInfo, Ground, PieceAt, RecordBlob, Seen, SrcView};
pub use live::Live;

use crate::opens::Opens;
use crate::types::Unit;
use crate::session::{Incoming, Sessions};
use crate::store::{Source, Stand};
use crate::streams::Streams;
use crate::types::{Ask, ConnId, Cx, Result};
use judge::{Act, Judged, Mine, RecordsJudged, Toward};
use osis_base::memo::{Clock, Effects, Stamped};
use osis_base::{BlobId, CommitId, Tid, Time};
use osis_engine::sync::{Bodies, BodyId, Entry as Body};
use osis_proto::Msg;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A body's verdict at S (spec/sync-judgement.md §3).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    Must,
    May,
    MustNot(Why),
    Unjudged,
}

/// What an own entry of a commit pending whole calls for (spec/sync-judgement.md §1 Unjudged
/// blobs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unjudged {
    /// Its commit is held now, or the entry is gone: judged as any.
    No,
    /// Kept until the passes in flight as its commit came to pend end.
    Waits,
    /// Still pending after them: it leaves with no tombstone.
    Leaves,
}

/// Why a body is must-not-hold (spec/sync-judgement.md §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    Purged,
    Expired,
    OutsideRequired,
}

#[derive(Clone)]
pub struct Read {
    /// The time as judgements read it: an answer valid until `t` moves when the clock reaches it.
    clock: Clock,
    /// Per held commit, the units it has a body under (`Ground::units`).
    units: Effects<CommitId, Arc<BTreeSet<Unit>>>,
    /// Per (S, commit) followed, the commit's bodies under S (`Ground::bodies`).
    bodies: Effects<(Unit, CommitId), Bodies>,
    /// Per held commit, the units of its pairs `bodies` follows.
    pairs: BTreeMap<CommitId, BTreeSet<Unit>>,
    /// Each body S carries as `bodies` last settled it: what a judgement reads (`Mine::carried`),
    /// so a body coming or going at one unit moves the judgements of that pair alone.
    carried: Stamped<(Unit, BodyId), Body>,
    judged: Effects<(Unit, BodyId), Judged>,
    toward: Effects<(Unit, BodyId, Source), Toward>,
    /// Per S and kind (in the clear or not), what its record blobs call for (`judge::records`).
    records: Effects<(Unit, bool), RecordsJudged>,
    /// Per S and kind, the things whose records S carries.
    record_needs: Effects<(Unit, bool), BTreeSet<Tid>>,
    /// Per S, the pass place the records S carries last moved: a record blob of this
    /// node's own waits for a pass begun after it, unless S's first sync here ended.
    records_moved: Stamped<Unit, u64>,
    /// Per freed link (blob, thing), what it calls for under each S carrying its thing, and
    /// whether an entry of it is still known (spec/sync-compaction.md §1 Freed links).
    freed: Effects<(BlobId, Tid), judge::Freed>,
    /// The pieces the must-hold bodies link, per (S, piece) (spec/sync-judgement.md §1).
    pieces: pieces::Pieces,
    /// Per held commit, what it calls for in the engine: covered parts dropped, then forgotten
    /// (spec/history.md §5 Covered, Forgetting; `judge::local`).
    local: Effects<CommitId, judge::Local>,
    verdicts: Stamped<(Unit, BodyId), Verdict>,
    /// The role entries S must hold here (§4 Role entries first: what a delete and a logging again wait for).
    roles: Stamped<Unit, BTreeSet<BodyId>>,
    /// Per (S, body), the pass place an entry of it last came into the own store of S; per
    /// (S, body), the pass place what it reads of its body last moved; per (S, body), the pass place its
    /// verdicts' grounds last moved (`judge::Grounds`); per S, the newest place a judgement waits
    /// a complete pass after (outside S's required set, an act resting on a verdict; status runs
    /// it: `passes_wanted`).
    arrived: Stamped<(Unit, BodyId), u64>,
    /// Per own entry of a commit pending whole, what it calls for (`Unjudged`).
    unjudged: Effects<(Unit, BlobId), Unjudged>,
    moved: Stamped<(Unit, BodyId), u64>,
    decided: Stamped<(Unit, BodyId), u64>,
    waits: Stamped<Unit, u64>,
    /// The acts owed each source, carried out on its record's connection (`read/owed.rs`).
    owed: owed::Owed,
    /// Cursors over streams' `known` rows and opens' sources, from the first settle (`Live`).
    feeds: live::Feeds,
}

impl Default for Read {
    fn default() -> Self {
        Read {
            clock: Clock::default(),
            units: Effects::new("read: units"),
            bodies: Effects::new("read: bodies"),
            pairs: BTreeMap::new(),
            carried: Stamped::default(),
            judged: Effects::new("read: judged"),
            toward: Effects::new("read: toward"),
            records: Effects::new("read: records"),
            record_needs: Effects::new("read: records carried"),
            records_moved: Stamped::default(),
            freed: Effects::new("read: freed"),
            pieces: pieces::Pieces::default(),
            local: Effects::new("read: local"),
            verdicts: Stamped::default(),
            roles: Stamped::default(),
            arrived: Stamped::default(),
            unjudged: Effects::new("read: unjudged entries"),
            moved: Stamped::default(),
            decided: Stamped::default(),
            waits: Stamped::default(),
            owed: owed::Owed::default(),
            feeds: live::Feeds::default(),
        }
    }
}

impl std::fmt::Debug for Read {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Read").field("verdicts", &self.verdicts.len()).finish_non_exhaustive()
    }
}

/// The first value a settle saw for each key it moved, and the last: acts go on the difference
/// once the judgements reach their fixpoint.
type Moved<K, V> = BTreeMap<K, (Option<V>, V)>;

fn note<K: Ord, V>(moved: &mut Moved<K, V>, k: K, was: Option<V>, now: V) {
    match moved.get_mut(&k) {
        Some(m) => m.1 = now,
        None => {
            moved.insert(k, (was, now));
        }
    }
}

impl Read {
    /// The reads its per-commit and per-body followers hold (`Effects::reads_held`), for counts
    /// of what following a held commit costs (issues/memory-per-commit.md).
    pub fn reads_held(&self) -> usize {
        self.units.reads_held() + self.bodies.reads_held() + self.judged.reads_held() + self.toward.reads_held() + self.freed.reads_held() + self.local.reads_held()
    }

    /// `reads_held`'s reads per followed key, by container (`Effects::held_reads`), for by-hand
    /// probes of what a held commit keeps.
    pub fn held_reads(&self) -> Vec<osis_base::memo::HeldReads> {
        [self.units.held_reads(), self.bodies.held_reads(), self.judged.held_reads(), self.toward.held_reads(), self.freed.held_reads(), self.local.held_reads()].into_iter().flatten().collect()
    }

    /// The product's step: over the engine, store, opens' members and streams' `known`. What to ask sources for
    /// (a body counting missing again) goes to `asks`, for streams.
    #[allow(clippy::too_many_arguments)]
    pub fn settle(&mut self, cx: &mut Cx, sessions: &mut Sessions, opens: &Opens, streams: &Streams, status: &crate::status::Status, asks: &mut Vec<(ConnId, Unit, Ask)>) -> Result<bool> {
        let mut feeds = std::mem::take(&mut self.feeds);
        let r = osis_base::costs::scoped("read", || self.settle_on(&mut Live { cx, sessions, opens, streams, status, feeds: &mut feeds, asks }));
        self.feeds = feeds;
        r
    }

    /// `conn` ended: what it carried unanswered goes on its record's next connection.
    pub fn closed(&mut self, conn: ConnId) {
        self.owed.closed(conn);
    }

    /// Tests: the acts owed sources and not done (`read/owed.rs`).
    #[doc(hidden)]
    pub fn owed_pending(&self) -> usize {
        self.owed.pending()
    }

    /// One settle over `g`: whether anything acted. Judging runs to a fixpoint (a verdict moving
    /// the own role commits re-judges what waits on them) before anything acts, so the order the
    /// keys come in (a start judges every one) never lets an act skip a rule.
    pub fn settle_on(&mut self, g: &mut impl Ground) -> Result<bool> {
        g.refresh()?;
        let added = g.commits_added();
        self.clock.set(g.now().0);
        for c in added {
            self.units.want(c);
            self.local.want(c);
        }
        let place = g.place();
        // a wait a complete pass ended is over (the judgements waiting read the pass themselves)
        let waits: Vec<(Unit, u64)> = self.waits.iter().map(|(s, w)| (*s, *w)).collect();
        for (s, w) in waits {
            if g.passed(&s, w) {
                self.waits.remove(&s);
            }
        }
        for c in self.units.due() {
            let Some((_, now)) = self.units.try_settle(&c, || g.units(&c))? else { continue };
            let p = self.pairs.entry(c).or_default();
            for s in now.iter() {
                p.insert(*s);
                self.bodies.want((*s, c));
            }
        }
        for (s, c) in self.bodies.due() {
            let Some((was, now)) = self.bodies.try_settle(&(s, c), || g.bodies(&s, &c))? else { continue };
            let was = was.unwrap_or_default();
            // what a body under S reads moved: its judgement there waits a pass begun after now (a
            // body read again unchanged moves nothing, so a commit on k things moving one body
            // judges that one again, not k)
            let changed: Vec<BodyId> = was.iter().map(Body::id).filter(|id| now.get(id).is_none()).chain(now.iter().filter(|b| was.get(&b.id()) != Some(*b)).map(Body::id)).collect();
            for id in changed {
                self.moved.insert((s, id), place);
                match now.get(&id) {
                    Some(b) => drop(self.carried.insert((s, id), b.clone())),
                    None => drop(self.carried.remove(&(s, id))),
                }
                self.judged.want((s, id));
            }
            // a unit no longer carrying it stays followed until nothing of it is left there
        }
        // every entry held under S is judged under S, a body there or not (spec/sync-judgement.md
        // §3: one of a commit S carries no body of is outside the required set)
        // and every entry a source's stream shows (spec/sync-judgement.md §4 What a source
        // holds): what it calls for there is that source's (`toward`), and its own judgement
        // keeps it (a start replays every row, so what is owed at a source away is owed again)
        let seen: Vec<(Source, Unit, BodyId)> = g.seen_added()?;
        let mut shown = Vec::new();
        for (_, s, c) in &seen {
            if g.holds(&c.commit) {
                shown.push((*s, *c));
            }
        }
        for k in g.entries_added()?.into_iter().chain(shown) {
            self.arrived.insert(k, place);
            self.judged.want(k);
        }
        for (at, s, c) in seen {
            self.toward.want((s, c, at));
        }
        // a unit coming to be read: a judgement while it was not (it joined the engine's sync
        // set before the store's holdings) left its keys unfollowed
        for s in g.holdings_moved() {
            if !g.reads(&s) {
                continue;
            }
            for (k, _) in self.carried.range((s, BodyId::first(CommitId([0; 32])))..).take_while(|(k, _)| k.0 == s) {
                self.judged.want(*k);
            }
            for k in [(s, true), (s, false)] {
                self.record_needs.want(k);
                self.records.want(k);
            }
        }
        let mut acted = false;
        let mut unread = BTreeSet::new();
        // an entry of a commit pending whole leaves the own store with no tombstone once the
        // passes in flight as its commit came to pend end with it still pending
        // (spec/sync-judgement.md §1 Unjudged blobs); the engine keeps the pending copy while a
        // source shows a blob of it (`store::follow`'s `Carriers`), so what it awaits still
        // brings it, and readers holding it pending do not pass it round
        for k in g.unjudged_added()? {
            self.unjudged.want(k);
        }
        for k in self.unjudged.due() {
            let Some((_, now)) = self.unjudged.try_settle(&k, || -> Result<Unjudged> {
                if !g.unjudged(&k.0, &k.1)? {
                    return Ok(Unjudged::No);
                }
                Ok(if g.unjudged_over(&k.1) { Unjudged::Leaves } else { Unjudged::Waits })
            })?
            else {
                continue;
            };
            match now {
                Unjudged::Waits => {}
                Unjudged::Leaves => {
                    g.unlog(&k.0, &k.1)?;
                    acted = true;
                    self.unjudged.unwant(&k);
                }
                Unjudged::No => self.unjudged.unwant(&k),
            }
        }
        // the own judgement of each body, to its fixpoint, then its acts; again while acting on
        // the own store moved what a judgement reads, so each value kept is judged after its own
        // acts (an own entry logged and then dropped by another module before the next settle,
        // a forgotten commit's, reads as the same value and would never be logged again).
        // Bounded (`LoopGuard`): a round runs again only for a judgement whose
        // value its acts moved, each moving once for what came in and once after its own acts, so
        // at most twice the judgements moved and one more; at infinity two judgements undoing each
        // other's acts hang the node with no settle round to catch it
        let mut guard = osis_base::loop_guard::LoopGuard::new("read: judgements and their acts (Read::settle_on)");
        let mut keys = BTreeSet::new();
        loop {
            let mut judged: Moved<(Unit, BodyId), Judged> = BTreeMap::new();
            // a judgement moves once for what came in and once for another's that moved after it
            let mut inner = osis_base::loop_guard::LoopGuard::new("read: judgements (Read::settle_on)");
            let mut met = BTreeSet::new();
            let mut rests = true;
            loop {
                g.refresh()?;
                let due = self.judged.due();
                if due.is_empty() {
                    break;
                }
                met.extend(due.iter().copied());
                if let Err(e) = inner.round(due.len(), || (2 * met.len() as u64 + 2, format!("{} judgements", met.len()))) {
                    crate::types::restless(e);
                    rests = false;
                    break;
                }
                for k in due {
                    let (s, c) = k;
                    let mine = Mine { verdicts: &self.verdicts, roles: &self.roles, clock: &self.clock, carried: &self.carried, arrived: &self.arrived, moved: &self.moved, decided: &self.decided };
                    let Some((was, now)) = self.judged.try_settle(&k, || judge::body(g, &mine, &s, &c))? else { continue };
                    if self.verdicts.get(&k) != Some(&now.verdict) {
                        #[cfg(debug_assertions)]
                        osis_base::trace::note(|| format!("verdict {s:?} {c:?}: {:?} -> {:?} ({})", self.verdicts.get(&k).unwrap_or(&Verdict::Unjudged), now.verdict, judge::last_why()));
                        self.verdicts.insert(k, now.verdict.clone());
                        // what it calls for at each source whose stream shows it, up now or away (a
                        // start judges every body: what the sources showed before is judged then)
                        for at in g.shown_at(&s, &c)? {
                            self.toward.want((s, c, at));
                        }
                        // a must-hold body given to each store source lacking it
                        if now.verdict == Verdict::Must {
                            for at in g.sources(&s).iter().filter(|x| x.store) {
                                self.toward.want((s, c, at.at));
                            }
                        }
                    }
                    // its grounds moved: an act resting on its verdicts waits a pass begun after
                    // now, at each source too
                    if was.as_ref().is_none_or(|w| w.grounds != now.grounds) {
                        self.decided.insert(k, place);
                        self.judged.want(k);
                        for at in g.shown_at(&s, &c)? {
                            self.toward.want((s, c, at));
                        }
                    }
                    set_in(&mut self.roles, &s, &c, now.role && !now.idle);
                    if let Some(w) = now.wait {
                        wait_pass(&mut self.waits, s, w);
                    }
                    if now.idle {
                        if !g.reads(&s) {
                            unread.insert(s);
                        }
                        self.judged.unwant(&k);
                        g.unfollow_facts(&s, &c);
                        self.verdicts.remove(&k);
                        self.arrived.remove(&k);
                        self.decided.remove(&k);
                    }
                    let links = |j: &Judged| (j.roots.to_vec(), j.repairs);
                    let (old, new) = (was.as_ref().map(links).unwrap_or_default(), links(&now));
                    self.pieces.body(&s, &c, (&old.0, old.1), (&new.0, new.1), &now.fresh);
                    note(&mut judged, k, was, now);
                }
            }
            // each piece the must-hold bodies link, to its fixpoint (a node judged held follows what
            // lies below it)
            loop {
                let due = self.pieces.judged.due();
                if due.is_empty() {
                    break;
                }
                for k in due {
                    let Some(p) = self.pieces.link_of(&k) else { continue };
                    let Some((_, now)) = self.pieces.judged.try_settle(&k, || judge::piece(g, &k.0, &p))? else { continue };
                    self.pieces.settled(&k, now);
                }
            }
            if judged.is_empty() {
                break;
            }
            // what is logged together goes in its commits' `ts` order, so the own ones in the order
            // they were made (spec/sync-judgement.md §4 Own store: a removal before what was
            // written after it)
            let mut judged: Vec<_> = judged.into_iter().collect();
            judged.sort_by_cached_key(|((s, c), _)| (g.ts(&c.commit), *s, *c));
            let moved: Vec<(Unit, BodyId)> = judged.iter().map(|(k, _)| *k).take(4).collect();
            keys.extend(judged.iter().map(|(k, _)| *k));
            for ((s, c), (was, now)) in judged {
                acted = true;
                self.react(g, &s, c, &was.map(|w| w.acts).unwrap_or_default(), &now.acts)?;
            }
            let n = keys.len() as u64;
            if let Err(e) = guard.round(moved, || (2 * n + 1, format!("{n} judgements moved"))) {
                crate::types::restless(e);
                break;
            }
            if !rests {
                break;
            }
        }
        // what the pieces newly call for, and no longer; a lost one is repaired in the own bodies
        // over it, each body's in one commit
        let (acts, gone, repairs) = self.pieces.acts();
        for ((s, _), a) in gone {
            self.owed.remove(&(s, None, a));
        }
        for ((s, _), a) in acts {
            acted = true;
            self.act(g, &s, None, a)?;
        }
        for (c, b) in repairs {
            acted = true;
            g.repair(&c, &b)?;
        }
        // the record blobs of each S, after the bodies that decide what they are for; their moves dated first, so a
        // log held back for one is held back in the same settle
        for k in self.record_needs.due() {
            if self.record_needs.try_settle(&k, || g.record_needs(&k.0, k.1))?.is_some() {
                self.records_moved.insert(k.0, place);
            }
        }
        for k in self.records.due() {
            let (s, open) = k;
            if !g.reads(&s) {
                self.records.unwant(&k);
                self.record_needs.unwant(&k);
                self.records_moved.remove(&s);
                unread.insert(s);
                continue;
            }
            // read inside, so a move of it makes the key due
            let moved = &self.records_moved;
            let Some((was, (acts, wait))) = self.records.try_settle(&k, || judge::records(g, &s, open, moved.get(&s).copied().unwrap_or(0)))? else { continue };
            if let Some(w) = wait {
                wait_pass(&mut self.waits, s, w);
            }
            let before = was.map(|x| x.0).unwrap_or_default();
            for a in before.difference(&acts).filter(|a| a.toward().is_some()) {
                self.owed.remove(&(s, None, a.clone()));
            }
            for a in acts.difference(&before).cloned().collect::<Vec<_>>() {
                acted = true;
                self.act(g, &s, None, a)?;
            }
        }
        // what each body calls for at each source keeping S in a blind store: the rows a source's stream
        // wrote, and every must-hold body as a source joins
        for (s, at) in g.sources_added() {
            if !g.source(&s, &at).is_some_and(|x| x.store) {
                continue;
            }
            let must: Vec<BodyId> = self.verdicts.range((s, BodyId::first(CommitId([0; 32])))..).take_while(|(k, _)| k.0 == s).filter(|(_, v)| **v == Verdict::Must).map(|((_, c), _)| *c).collect();
            for c in must {
                self.toward.want((s, c, at));
            }
        }
        let mut toward: Moved<(Unit, BodyId, Source), Toward> = BTreeMap::new();
        loop {
            let due = self.toward.due();
            if due.is_empty() {
                break;
            }
            for k in due {
                let (s, c, at) = k;
                let mine = Mine { verdicts: &self.verdicts, roles: &self.roles, clock: &self.clock, carried: &self.carried, arrived: &self.arrived, moved: &self.moved, decided: &self.decided };
                let Some((was, now)) = self.toward.try_settle(&k, || judge::toward(g, &mine, &s, &c, &at))? else { continue };
                if now.idle {
                    self.toward.unwant(&k);
                }
                if let Some(w) = now.wait {
                    wait_pass(&mut self.waits, s, w);
                }
                note(&mut toward, k, was, now);
            }
        }
        for ((s, c, _), (was, now)) in toward {
            acted = true;
            self.react(g, &s, c, &was.map(|w| w.acts).unwrap_or_default(), &now.acts)?;
        }
        // freed links: dropped here and deleted at the sources keeping S in a blind store that show them,
        // until no entry of them is known
        for k in g.freed_added() {
            self.freed.want(k);
        }
        for k in self.freed.due() {
            let Some((was, (acts, known))) = self.freed.try_settle(&k, || judge::freed(g, &k.0, &k.1))? else { continue };
            acted = true;
            let before = was.map(|w| w.0).unwrap_or_default();
            for (s, a) in before.difference(&acts) {
                self.owed.remove(&(*s, None, a.clone()));
            }
            for (s, a) in acts.difference(&before).cloned().collect::<Vec<_>>() {
                self.act(g, &s, None, a)?;
            }
            if !known {
                self.freed.unwant(&k);
                g.freed_done(&k.0, &k.1)?;
            }
        }
        // covered parts dropped; commits forgotten once no entry of them is known here, in one
        // engine transaction; a commit no longer held leaves read
        let mut forget = Vec::new();
        for c in self.local.due() {
            let (pairs, bodies) = (&self.pairs, &self.bodies);
            // its bodies as last settled, read only where it may be forgotten
            let at = || -> Vec<(Unit, BodyId)> { pairs.get(&c).into_iter().flatten().flat_map(|s| bodies.value(&(*s, c)).into_iter().flat_map(move |b| b.iter().map(move |b| (*s, b.id())).collect::<Vec<_>>())).collect() };
            let Some((_, now)) = self.local.try_settle(&c, || judge::local(g, &c, at))? else { continue };
            match now {
                judge::Local::Gone => {
                    self.local.unwant(&c);
                    self.units.unwant(&c);
                    g.unfollow_fate(&c);
                    for s in self.pairs.remove(&c).unwrap_or_default() {
                        let was = self.bodies.value(&(s, c)).unwrap_or_default();
                        self.bodies.unwant(&(s, c));
                        for id in was.iter().map(Body::id) {
                            self.carried.remove(&(s, id));
                            self.moved.remove(&(s, id));
                        }
                    }
                }
                judge::Local::Drop(parts) => {
                    for (t, ak) in parts.iter() {
                        g.drop_body(&c, t, ak)?;
                    }
                    acted = true;
                }
                judge::Local::Forget => forget.push(c),
                judge::Local::Kept => {}
            }
        }
        if !forget.is_empty() {
            g.forget_commits(&forget)?;
            acted = true;
        }
        for s in unread {
            self.owed.forget(&s);
        }
        // what is owed each source goes on its record's connection: its acts, or a take,
        // agreement or `full` moving where it goes
        for at in self.owed.due() {
            acted |= self.deliver(g, at)?;
        }
        Ok(acted)
    }

    /// Body `c`'s acts at S moved from `before` to `now`: those toward a source no longer
    /// called for are owed no more, the new ones carried out.
    fn react(&mut self, g: &mut impl Ground, s: &Unit, c: BodyId, before: &BTreeSet<Act>, now: &BTreeSet<Act>) -> Result<()> {
        for a in before.difference(now).filter(|a| a.toward().is_some()) {
            self.owed.remove(&(*s, Some(c), a.clone()));
        }
        for a in now.difference(before) {
            self.act(g, s, Some(&c), a.clone())?;
        }
        Ok(())
    }

    /// Carries out what is owed `at` and not done on the connection its record is on now, once
    /// its digests agreed; one owed only while full only where the source told so there.
    fn deliver(&mut self, g: &mut impl Ground, at: Source) -> Result<bool> {
        if !self.owed.by.contains_key(&at) {
            return Ok(false);
        }
        let mut on: owed::On = (None, Arc::default());
        let (wanted, by) = (&self.owed.wanted_full, &self.owed.by);
        self.owed.on.try_settle(&at, || {
            // its acts read: an act coming to be owed makes `at` due
            by.get(&at);
            let conn = g.connected(&at);
            let full = conn.map(|c| wanted.get(&at).into_iter().flatten().copied().filter(|s| g.told_full(c, s)).collect()).unwrap_or_default();
            on = (conn, Arc::new(full));
            Ok::<_, crate::types::Error>(on.clone())
        })?;
        let (Some(conn), full) = on else { return Ok(false) };
        let state = &self.owed.state;
        let todo: Vec<owed::Key> = self.owed.by.get(&at).into_iter().flatten().filter(|k| state.get(*k).is_some_and(|st| *st != owed::State::Done && *st != owed::State::Sent(conn)) && (!k.2.needs_full() || full.contains(&k.0))).cloned().collect();
        let mut acted = false;
        for k in todo {
            osis_base::costs::count("read: acts", 1);
            let st = self.carry(g, conn, at, &k)?;
            self.owed.set(at, &k, st);
            acted = true;
        }
        Ok(acted)
    }

    /// Act `k` owed `at`, carried out on `conn`: where it stands after.
    fn carry(&mut self, g: &mut impl Ground, conn: ConnId, at: Source, k: &owed::Key) -> Result<owed::State> {
        let (s, c, a) = k;
        // a Delete it cannot sign now goes nowhere: tried again on the next connection, as one refused
        let sent = |id: Option<crate::session::RequestId>, owed: &mut owed::Owed| {
            if let Some(id) = id {
                owed.sent(conn, id, at, k.clone());
            }
            owed::State::Sent(conn)
        };
        Ok(match (a, c) {
            (Act::Fetch { blob, .. }, _) => {
                g.fetch(conn, s, blob)?;
                owed::State::Sent(conn)
            }
            (Act::Want { .. }, Some(c)) => {
                g.want(conn, s, c)?;
                owed::State::Sent(conn)
            }
            (Act::Delete { blob, .. }, _) => {
                let id = g.delete(conn, s, blob, None)?;
                sent(id, &mut self.owed)
            }
            // named by its piece salt: a store deletes only a blob that is this thing's piece
            (Act::DeleteFreed { blob, thing, .. }, _) => {
                let id = match g.freed_link(blob, thing)? {
                    Some(salt) => g.delete(conn, s, blob, Some(salt))?,
                    None => None,
                };
                sent(id, &mut self.owed)
            }
            (Act::LogRecord { tid, open, again: Some((_, ground)) }, _) => {
                g.set_stand(&at, s, &judge::record_stand(tid), &Stand { at: g.now(), logged: BlobId([0; 32]), ground: *ground })?;
                g.log_record(s, tid, *open)?;
                owed::State::Done
            }
            (Act::Again { ground, old, .. }, Some(c)) => {
                // a fresh encryption under this unit alone; its stand first, durably
                if let Some(logged) = g.log_own(s, c, true, &[])? {
                    g.set_stand(&at, s, c, &Stand { at: g.now(), logged, ground: *ground })?;
                    for b in old {
                        g.drop_own(s, b, c)?;
                    }
                }
                owed::State::Done
            }
            _ => owed::State::Done,
        })
    }

    /// A peer's Delete, answered (spec/sync-store.md §6), and answers to its own requests: one taken (its one item answered 0) is done; refused,
    /// whatever the code, it goes again on the source's next connection (the codes reach `known`
    /// through the source's stream, so nothing else is taken from them here).
    pub fn on_message(&mut self, cx: &mut Cx, sessions: &mut Sessions, opens: &Opens, conn: ConnId, m: Incoming) -> Result<()> {
        match m {
            Incoming::Request(id, Msg::Delete { unit, items, .. }) => live::take_delete(cx, sessions, opens, conn, id, &unit, &items)?,
            Incoming::Reply(_, id, reply) => {
                let taken = matches!(&reply, Msg::Status { codes, .. } if !codes.is_empty() && codes.iter().all(|c| c.0 == 0));
                self.answered(conn, id, taken);
            }
            _ => {}
        }
        Ok(())
    }

    /// The answer to read's request `id` on `conn` came, taken or refused (`on_message`).
    pub fn answered(&mut self, conn: ConnId, id: crate::session::RequestId, taken: bool) {
        self.owed.answered(conn, id, taken);
    }

    /// Per S, the pass place a complete pass must begin after for a judgement outside S's
    /// required set to be final (`judge::outside`): status runs it. A stamped read, whole.
    pub fn passes_wanted(&self) -> BTreeMap<Unit, u64> {
        self.waits.iter().map(|(s, w)| (*s, *w)).collect()
    }

    /// The verdict of body `c` under `s`: a stamped read.
    pub fn verdict(&self, s: &Unit, c: &BodyId) -> Option<Verdict> {
        self.verdicts.get(&(*s, *c)).cloned()
    }

    /// Tests: the bodies judged must-hold, by S (unstamped).
    #[doc(hidden)]
    pub fn must_bodies(&self) -> Vec<(Unit, BodyId)> {
        self.verdicts.iter().filter(|(_, v)| **v == Verdict::Must).map(|(k, _)| *k).collect()
    }

    /// Tests: the pieces followed, acting or dormant (spec/sync-judgement.md §1).
    #[doc(hidden)]
    pub fn pieces_followed(&self) -> usize {
        self.pieces.followed()
    }

    /// When a judgement read up to a time (an expiry) moves next.
    pub fn next_wake(&mut self) -> Option<Time> {
        self.clock.next_wake().map(Time)
    }


    /// Act `a` of a judgement under S: on the own store or the engine at once; toward a source,
    /// owed it (`deliver`).
    fn act(&mut self, g: &mut impl Ground, s: &Unit, c: Option<&BodyId>, a: Act) -> Result<()> {
        if a.toward().is_some() {
            self.owed.add((*s, c.copied(), a));
            return Ok(());
        }
        osis_base::costs::count("read: acts", 1);
        match (a, c) {
            (Act::Log, Some(c)) => {
                g.log_own(s, c, false, &[])?;
            }
            (Act::Rewrite { strips, unlike }, Some(c)) => {
                let old: Vec<BlobId> = strips.iter().chain(&unlike).copied().collect();
                let logged = g.log_own(s, c, false, &old)?.is_some();
                for b in strips.iter().chain(unlike.iter().filter(|_| logged)) {
                    g.drop_own(s, b, c)?;
                }
            }
            (Act::Stamp(b), _) => g.stamp(s, &b)?,
            (Act::DropOwn(b), Some(c)) => g.drop_own(s, &b, c)?,
            (Act::Unlog(b), _) => g.unlog(s, &b)?,
            (Act::Lift(b), _) => g.lift(s, &b)?,
            (Act::Take(b), _) => g.take(s, &b)?,
            (Act::LogPiece(p), _) => g.log_piece(s, &p)?,
            (Act::TakePiece(b), _) => g.take_piece(s, &b)?,
            (Act::Repair(_), _) => {}
            (Act::DropBlob(b), _) => g.drop_blob(s, &b)?,
            (Act::LogRecord { tid, open, .. }, _) => g.log_record(s, &tid, open)?,
            (Act::Fetch { .. } | Act::Want { .. } | Act::Delete { .. } | Act::Again { .. } | Act::DeleteFreed { .. }, _) | (_, None) => {}
        }
        Ok(())
    }
}

/// Body `c` in or out of `set`'s bodies of S.
fn set_in(set: &mut Stamped<Unit, BTreeSet<BodyId>>, s: &Unit, c: &BodyId, on: bool) {
    let has = set.get(s).is_some_and(|r| r.contains(c));
    if has == on {
        return;
    }
    let mut r = set.get(s).cloned().unwrap_or_default();
    if on {
        r.insert(*c);
    } else {
        r.remove(c);
    }
    if r.is_empty() {
        set.remove(s);
    } else {
        set.insert(*s, r);
    }
}

/// S's judgements outside its required set wait for a complete pass begun after place `w`: the
/// newest such place is kept (`passes_wanted`).
fn wait_pass(waits: &mut Stamped<Unit, u64>, s: Unit, w: u64) {
    if waits.get(&s).is_none_or(|x| *x < w) {
        waits.insert(s, w);
    }
}
