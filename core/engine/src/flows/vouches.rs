//! Vouches (spec/validity.md §1.7 Words, §1.8): a node's word for what fell to a lowering though it had it in time, written
//! unasked by one state rule: on each thing of its node closure where it may write, whenever some of that would count by
//! its word and does not.
//!
//! - What fell is a verdict table over the held commits (`Table`): the things on which a part of each fell to a lowering
//!   in whose window this node received it (`window`), needs a word against a succession, or is hidden by one nobody answers.
//! - What is owed on a thing (`owed`) is followed (`Owed`): settled again where this node's role there, the grants its
//!   path and theirs rest on, or what fell there moves. osis-perm says what of it would count, and that it opens no fork
//!   (`Perm::owed`).
//!
//! Invariant: what is owed is a function of the held set, the receipts and the trust set, never of what this node wrote
//! before, so an open derives it anew and nothing about it is durable.
//!
//! Who writes each input: the lowerings and what fell are their authors' word, at any date. What this node vouches for it had
//! received before it heard of the lowering, so a revoked party makes it name nothing made up after that.

use crate::Mutation;
use crate::engine::write::{MayWrite, may_write_on};
use crate::engine::{Core, Engine, State, Step, Tx};
use crate::error::{Error, Result};
use osis_base::{SuccessionId, ActorId, Tid, CommitId, Role};
use osis_perm::Word;
use osis_schema::core_types as ct;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The table's place in the fixed order (`memo::Verdicts`): with the flows.
pub(crate) const STRATUM: u8 = 6;

/// Per held commit, the things on which a part of it fell to a lowering in whose window it was received.
pub(crate) type Table = osis_base::memo::Verdicts<CommitId, Arc<BTreeSet<Tid>>>;

/// The same per held succession, of what it takes by its date (spec/actors.md §4.2).
pub(crate) type Dates = osis_base::memo::Verdicts<SuccessionId, Arc<BTreeSet<Tid>>>;

pub(crate) fn dates(st: &State) -> Dates {
    osis_base::memo::Verdicts::new("vouches: struck dates", STRATUM, st.ix.successions.feed(), st.ix.successions.removals()).with(st.ix.successions.keys().copied())
}

pub(crate) fn table(commits: &crate::engine::Commits) -> Table {
    osis_base::memo::Verdicts::new("vouches: fallen", STRATUM, commits.feed(), commits.removals())
}

/// Whether commit `c` was received in lowering `r`'s window (spec/validity.md §1.8): by its `ts`, and at an earlier
/// millisecond than it, both by the wall clock: a revoker's fast clock lengthens nothing. Both facts of theirs never change
/// while they are held.
fn window(st: &State, c: &CommitId, r: &CommitId) -> bool {
    osis_base::memo::unrecorded(|| {
        let (Some(c), Some(r)) = (st.ix.commits.get(c), st.ix.commits.get(r)) else { return false };
        c.received.0 <= r.view.ts.wall_ms().0 && c.received.0 < r.received.0
    })
}

/// Whether who wrote `c`, an actor's this node is behind, is in (spec/actors.md §6).
fn wrote_in(st: &State, c: &CommitId) -> bool {
    let admin = st.ix.commits.get(c).is_some_and(|m| m.view.aspects.iter().any(|a| crate::engine::write::required_role(a.ak.as_str()) == Role::Admin));
    st.inner_author_in(c, if admin { Role::Admin } else { Role::Write })
}

/// Whether this node would speak for `h`, content by replaced keys (spec/actors.md §4.3, §5.5): it signs as the author now, and opens
/// that who wrote it is in, by the grants and keys behind the author.
/// Invariant (security): a replaced key alone never comes in so: who is in signed the second signature, by keys current there.
pub(crate) fn speaks_for(st: &State, h: &osis_commit::Header, sigs: &osis_commit::Sigs) -> bool {
    st.signs(&h.author()) >= Some(Role::Write) && crate::keys::seeds::inner_author(st, h, sigs).is_some_and(|m| st.read_inner_author_in(&m, Role::Write))
}

fn fallen(st: &State, c: &CommitId) -> Arc<BTreeSet<Tid>> {
    osis_base::costs::count("vouches: judged", 1);
    // (a creation record rests on no grant, and the walk holds nothing of one alone)
    let Some(m) = st.ix.commits.get(c).filter(|m| m.view.aspects.iter().any(|a| a.ak.as_str() != "created.0")) else { return Arc::default() };
    let perm = st.perm().words_for(c, &m.view.by.actor);
    let fell = perm.fell_to(c).into_iter().filter(|(_, rs)| rs.iter().any(|r| window(st, c, r))).map(|x| x.0);
    let things: BTreeSet<Tid> = m.view.aspects.iter().map(|a| a.tid).collect();
    let unsaid = things.into_iter().filter(|t| !perm.unsaid(c, t, || wrote_in(st, c)).is_empty() || perm.lacks_answer(c, t));
    Arc::new(fell.chain(unsaid).collect())
}

/// What fell on each thing, and what is owed there, followed.
#[derive(Clone)]
pub(crate) struct Owed {
    fx: osis_base::memo::Effects<Tid, Arc<Vec<Said>>>,
    on: BTreeMap<Tid, BTreeSet<CommitId>>,
    of: BTreeMap<CommitId, Arc<BTreeSet<Tid>>>,
    /// This node's own commits that a succession hides, until its word gives them back or none is to come
    /// (`own_hidden`). Of this run: one open at the stop is not told of later.
    own: osis_base::memo::Effects<CommitId, Own>,
}

/// What became of an own commit that a succession hid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Own {
    /// This node is behind its author still, by what it heard so far: it says so once the new keys come.
    Waits,
    Counts,
    Lost,
}

impl Default for Owed {
    fn default() -> Self {
        Owed { fx: osis_base::memo::Effects::new("vouches: owed"), on: BTreeMap::new(), of: BTreeMap::new(), own: osis_base::memo::Effects::new("vouches: own hidden") }
    }
}

impl Owed {
    /// Whether something waits to be settled (`write_owed`).
    pub(crate) fn may_be_due(&self) -> bool {
        self.fx.may_be_due()
    }

    /// Own commit `c` is hidden as of now (spec/actors.md §4.3): its user is told once that is for good.
    pub(crate) fn own_hidden(&mut self, c: CommitId) {
        self.own.want(c);
    }

    /// `c` fell on `things` now.
    fn set(&mut self, core: &Core, c: CommitId, things: Arc<BTreeSet<Tid>>) {
        let was = if things.is_empty() { self.of.remove(&c) } else { self.of.insert(c, things.clone()) };
        for t in was.iter().flat_map(|w| w.iter()).chain(things.iter()) {
            let on = self.on.entry(*t).or_default();
            if things.contains(t) { on.insert(c) } else { on.remove(&c) };
            // asked anew
            self.fx.unwant(t);
            if on.is_empty() {
                self.on.remove(t);
                core.flows.own_roles.unfollow(t);
            } else {
                self.fx.want(*t);
            }
        }
    }
}

/// Writes every vouch owed, those on each thing in a step of its own (`Tx::step`): one that fails leaves nothing, is
/// reported (an `uncommitted` notification) and is settled again at the next call.
pub(crate) fn write_owed(tx: &mut Tx<'_>) -> Result<()> {
    let mut o = std::mem::take(&mut tx.core.vouches);
    let mut failed = BTreeSet::new();
    let mut wrote: Vec<(Tid, Arc<Vec<Said>>)> = Vec::new();
    let mut guard = osis_base::loop_guard::LoopGuard::new("flows::vouches (what a vouch gives back striking more)");
    let out = loop {
        fall(tx, &mut o);
        // partway through an input what is owed waits for its end (`engine::own`)
        if !tx.core.writes_own(o.fx.may_be_due()) {
            break Ok(());
        }
        let Ok(_) = osis_base::memo::Cutoff::refresh_in(tx.core, |c| &c.flows.own_roles, own_role_now);
        let due: Vec<Tid> = o.fx.due().into_iter().filter(|t| !failed.contains(t)).collect();
        if due.is_empty() {
            break Ok(());
        }
        // each round follows a vouch written, naming what fell
        if let Err(e) = guard.round(due.len() as u64, || (2 * tx.core.ix.commits.len() as u64 + 4, format!("{} things", due.len()))) {
            break Err(e.into());
        }
        for t in due {
            let on = o.on.get(&t).cloned().unwrap_or_default();
            let mut owes = None;
            let r = o.fx.try_settle(&t, || {
                let w = Arc::new(owed(tx, t, &on)?);
                owes = Some(w.clone());
                Ok::<_, Error>(w)
            });
            let r = r.and_then(|_| match owes {
                Some(w) if !w.is_empty() && !wrote.contains(&(t, w.clone())) => {
                    wrote.push((t, w.clone()));
                    tx.step(Step::Vouches, |tx| write(tx, t, &w))
                }
                Some(w) if !w.is_empty() => Err(Error::Misuse("a vouch written here gives nothing back")),
                _ => Ok(()),
            });
            if let Err(e) = r {
                tx.core.events.notify(crate::Note::uncommitted(Vec::new(), format!("vouching on {t}: {e}")), tx.core.mono);
                failed.insert(t);
            }
        }
    };
    for t in failed {
        o.fx.unwant(&t);
        o.fx.want(t);
    }
    if !tx.core.work.own_wait {
        for c in o.own.due() {
            match o.own.settle(&c, || own_now(&tx.core.st, &c)).map(|x| x.1) {
                None | Some(Own::Waits) => {}
                Some(now) => {
                    o.own.unwant(&c);
                    if now == Own::Lost {
                        tx.core.events.notify(crate::Note::own_write_invalid(c, own_things(&tx.core.st, &c)), tx.core.mono);
                    }
                }
            }
        }
    }
    tx.core.vouches = o;
    out
}

/// Whether a part of held commit `c` is hidden.
pub(crate) fn hides(st: &State, c: &CommitId) -> bool {
    !own_things(st, c).is_empty()
}

/// The things of held commit `c` on which a part of it is hidden.
fn own_things(st: &State, c: &CommitId) -> Vec<Tid> {
    let parts = st.ix.commits.get(c).into_iter().flat_map(|m| m.view.aspects.iter().enumerate());
    parts.filter(|(ai, _)| crate::retention::hidden(st, c, *ai)).map(|(_, a)| a.tid).collect::<BTreeSet<_>>().into_iter().collect()
}

fn own_now(st: &State, c: &CommitId) -> Own {
    let Some(author) = st.ix.commits.get(c).map(|m| m.view.by.actor).filter(|_| hides(st, c)) else { return Own::Counts };
    let heard = st.things_of(&author).iter().all(|a| st.complete_pass(a));
    if st.node_actors().contains_key(&author) && !heard { Own::Waits } else { Own::Lost }
}

/// Takes in what fell, or came to count again, as the table judges it.
fn fall(tx: &mut Tx<'_>, o: &mut Owed) {
    // one no longer held is no subject: nothing of it is owed
    let gone = std::cell::RefCell::new(Vec::new());
    let present = |held: bool, c: CommitId| {
        if !held {
            gone.borrow_mut().push(c);
        }
        held
    };
    let was = |c: &CommitId, v: &Arc<BTreeSet<Tid>>| o.of.get(c).map_or(v.is_empty(), |was| was == v);
    let mut due = crate::engine::tables::judged(tx, |c| &mut c.tables.fallen, |tx, c| present(tx.core.ix.commits.contains_key(c), *c), |tx, c| fallen(crate::engine::judge::Judge::of(tx).st(), c), |_, c, v| was(c, v));
    let struck = crate::engine::tables::judged(tx, |c| &mut c.tables.struck_dates, |tx, s| present(tx.core.ix.successions.contains_key(s), (*s).into()), |tx, s| Arc::new(tx.core.perm().dates(s).struck_dates(s)), |_, s, v| was(&(*s).into(), v));
    due.extend(struck.into_iter().map(|(s, v)| (s.into(), v)));
    for (c, v) in due {
        o.set(tx.core, c, v);
    }
    for c in gone.into_inner() {
        o.set(tx.core, c, Arc::default());
    }
}

/// `flows::Kept::own_roles`' derivation.
fn own_role_now(core: &mut Core, n: &Tid) -> std::result::Result<Option<Role>, std::convert::Infallible> {
    Ok(core.node_role(n))
}

/// A word this node has to say, as whom and at which level.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Said {
    by: ActorId,
    level: Role,
    word: Word,
}

/// What this node vouches for on `t` now, `on` having fallen there: per lowering what it received in its window. What a
/// lowering among that strikes once it counts again falls then, and is owed next.
///
/// Invariant (security): that who wrote a commit is in is known behind its author alone, so it is said as that one, never as another
/// of this node's actors: that would show those outside that the two have somebody in common.
fn owed(tx: &mut Tx<'_>, t: Tid, on: &BTreeSet<CommitId>) -> Result<Vec<Said>> {
    osis_base::costs::count("vouches: owed asked", 1);
    let Ok(role) = osis_base::memo::Cutoff::get_in(tx.core, |c| &c.flows.own_roles, &t, own_role_now);
    if role < Some(Role::Write) || !tx.core.ix.closure.holds(&t) || may_write_on(&tx.core.st, &t) != MayWrite::Yes {
        return Ok(Vec::new());
    }
    let st = &tx.core.st;
    let Some(first) = tx.core.writer(&[(t, role.unwrap_or(Role::Write))], None) else { return Ok(Vec::new()) };
    let author = |c: &CommitId| st.ix.commits.get(c).map(|m| m.view.by.actor);
    let others: BTreeSet<ActorId> = on.iter().filter_map(author).filter(|a| *a != first).collect();
    for who in std::iter::once(first).chain(others) {
        let of: BTreeSet<CommitId> = if who == first { on.clone() } else { on.iter().filter(|c| author(c) == Some(who)).copied().collect() };
        let said = says(tx.core, t, who, &of);
        // (what one says may be all there is to say)
        if !said.is_empty() {
            return Ok(said);
        }
    }
    Ok(Vec::new())
}

/// What this node has to say as `who` of commits `on` on `t`.
fn says(core: &Core, t: Tid, who: ActorId, on: &BTreeSet<CommitId>) -> Vec<Said> {
    let st = &core.st;
    let level = core.role_now(&who, &t).min(st.signs(&who));
    let Some((level, by)) = level.filter(|l| *l >= Role::Write).and_then(|l| Some((l, vouch_of(core, t, who, l)?))) else { return Vec::new() };
    // (who was let in again does not undo their own revoke)
    let own = |r: &CommitId| st.ix.held.grants(r).is_some_and(|g| g.on == t && g.ops.iter().any(|(_, o)| o.actor == by.author));
    let of: BTreeSet<CommitId> = on.iter().filter(|c| {
        let Some(m) = st.ix.commits.get(c) else { return false };
        let fell = st.perm().words_for(c, &m.view.by.actor).fell_to(c).remove(&t).unwrap_or_default();
        fell.is_empty() || fell.iter().any(|r| window(st, c, r) && !own(r))
    }).copied().collect();
    let words = st.perm().on(&t).owed(&by, &t, &of, &|c| st.ix.commits.get(c).is_some_and(|m| m.view.by.actor == who) && wrote_in(st, c));
    words.into_iter().filter_map(|mut word| {
        word.against.retain(|r| !own(r));
        (!word.against.is_empty()).then_some(Said { by: who, level, word })
    }).collect()
}

/// Of the commits the list of `c` names, those held whose words are asked for as other words fall (spec/validity.md §1.7): role
/// commits, but vouches, and purge requests.
pub(crate) fn asking_named<'a>(st: &'a State, c: &CommitId) -> impl Iterator<Item = CommitId> + use<'a> {
    let list = st.ix.commits.get(c).and_then(|m| m.view.list.clone());
    let ids = list.map(|l| l.commits().to_vec()).unwrap_or_default();
    ids.into_iter().filter(|x| st.ix.commits.get(x).is_some_and(|m| m.view.purges || m.view.kind.is_role() && m.view.aspects.iter().all(|a| a.ak.as_str() != "vouches.0")))
}

/// A vouch of this node's on `t` stamped now, by `author` at `level`, that names nothing yet.
fn vouch_of(core: &Core, t: Tid, author: ActorId, level: Role) -> Option<osis_perm::Commit> {
    let signed = core.acting_keys(&author, level)?.by().keys().to_vec();
    Some(osis_perm::Commit { id: CommitId([0; 32]), ts: core.peek_ts(author, [t]), received: core.now().0, author, signed, word: None, parts: Vec::new() })
}

/// Writes `all` on `t`, each in a vouch of its own, and more where a list has no room.
fn write(tx: &mut Tx<'_>, t: Tid, all: &[Said]) -> Result<()> {
    let max = tx.core.faults.list_bound.unwrap_or(osis_commit::MAX_LIST_BYTES);
    // (a list's own bytes, and 34 an ID)
    let room = (max.saturating_sub(16) / 34).max(1);
    for said in all {
        // (one that names nothing answers)
        let names = said.word.names.commits();
        let none = names.is_empty().then_some(names);
        for some in names.chunks(room).chain(none) {
            let acting_keys = tx.core.acting_keys(&said.by, said.level).ok_or(Error::Permission { tid: t, needs: Role::Write })?;
            let mut m = Mutation::new();
            let now = tx.core.now();
            m.set(t, &ct::VOUCHES, &now)?;
            m.list(osis_perm::CommitList::new(some.iter().copied()));
            m.author(said.by);
            m.signed(acting_keys, said.level);
            m.against = said.word.against.clone();
            Engine::commit_tx(tx, m)?;
        }
    }
    Ok(())
}
