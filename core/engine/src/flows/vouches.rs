//! Vouches (spec/validity.md §1.7 Words, §1.8): a node's word for what fell to a lowering though it had it in time, written
//! unasked by one state rule: on each thing of its node closure where it may write, whenever some of that would count by
//! its word and does not.
//!
//! - What fell is a verdict table over the held commits (`Table`): the things on which a part of each fell to a lowering
//!   in whose window this node received it (`window`).
//! - What is owed on a thing (`owed`) is followed (`Owed`): settled again where this node's role there, the grants its
//!   path and theirs rest on, or what fell there moves. osis-perm says what of it would count, and that it opens no fork
//!   (`Paths::vouching`).
//!
//! Invariant: what is owed is a function of the held set, the receipts and the trust set, never of what this node wrote
//! before, so an open derives it anew and nothing about it is durable.
//!
//! Who writes each input: the lowerings and what fell are their authors' word, at any date. What this node vouches for it had
//! received before it heard of the lowering, so a revoked party makes it name nothing made up after that.

use crate::Mutation;
use crate::engine::write::{MayWrite, may_write_on, path_with};
use crate::engine::{Core, Engine, State, Step, Tx};
use crate::error::{Error, Result};
use osis_base::{Actor, CommitId, Role, Tid, Ts, Value};
use osis_crdt::{Op, PathOp};
use osis_perm::paths::{Delta, DeltaClass, Part, PartKind, Words};
use osis_schema::core_types as ct;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The table's place in the fixed order (`memo::Verdicts`): with the flows.
pub(crate) const STRATUM: u8 = 6;

/// Per held commit, the things on which a part of it fell to a lowering in whose window it was received.
pub(crate) type Table = osis_base::memo::Verdicts<CommitId, Arc<BTreeSet<Tid>>>;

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

fn fallen(st: &State, c: &CommitId) -> Arc<BTreeSet<Tid>> {
    osis_base::costs::count("vouches: judged", 1);
    // (a creation record rests on no grant, and the walk holds nothing of one alone)
    if st.ix.commits.get(c).is_none_or(|m| m.view.aspects.iter().all(|a| a.ak.as_str() == "created.0")) {
        return Arc::default();
    }
    let fell = st.timelines().verdicts(c).paths().fell_to(c);
    Arc::new(fell.into_iter().filter(|(_, rs)| rs.iter().any(|r| window(st, c, r))).map(|x| x.0).collect())
}

/// What fell on each thing, and what is owed there, followed.
#[derive(Clone)]
pub(crate) struct Owed {
    fx: osis_base::memo::Effects<Tid, Arc<Words>>,
    on: BTreeMap<Tid, BTreeSet<CommitId>>,
    of: BTreeMap<CommitId, Arc<BTreeSet<Tid>>>,
}

impl Default for Owed {
    fn default() -> Self {
        Owed { fx: osis_base::memo::Effects::new("vouches: owed"), on: BTreeMap::new(), of: BTreeMap::new() }
    }
}

impl Owed {
    /// Whether something waits to be settled (`write_owed`).
    pub(crate) fn may_be_due(&self) -> bool {
        self.fx.may_be_due()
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
    let mut wrote: BTreeSet<(Tid, Arc<Words>)> = BTreeSet::new();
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
                Some(w) if !w.is_empty() && wrote.insert((t, w.clone())) => tx.step(Step::Vouches, |tx| write(tx, t, &w)),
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
    tx.core.vouches = o;
    out
}

/// Takes in what fell, or came to count again, as the table judges it.
fn fall(tx: &mut Tx<'_>, o: &mut Owed) {
    // one no longer held is no subject: nothing of it is owed
    let gone = std::cell::RefCell::new(Vec::new());
    let present = |tx: &mut Tx<'_>, c: &CommitId| {
        let held = tx.core.ix.commits.contains_key(c);
        if !held {
            gone.borrow_mut().push(*c);
        }
        held
    };
    let due = crate::engine::tables::judged(tx, |c| &mut c.tables.fallen, present, |tx, c| fallen(crate::engine::judge::Judge::of(tx).st(), c), |_, c, v| match o.of.get(c) {
        Some(was) => was == v,
        None => v.is_empty(),
    });
    for (c, v) in due {
        o.set(tx.core, c, v);
    }
    for c in gone.into_inner() {
        o.set(tx.core, c, Arc::default());
    }
}

/// `flows::Kept::own_roles`' derivation.
fn own_role_now(core: &mut Core, n: &Tid) -> std::result::Result<Option<Role>, std::convert::Infallible> {
    Ok(core.role_now(core.tid(), n))
}

/// What this node vouches for on `t` now, `on` having fallen there: per lowering what it received in its window. What a
/// lowering among that strikes once it counts again falls then, and is owed next.
fn owed(tx: &mut Tx<'_>, t: Tid, on: &BTreeSet<CommitId>) -> Result<Words> {
    osis_base::costs::count("vouches: owed asked", 1);
    let Ok(role) = osis_base::memo::Cutoff::get_in(tx.core, |c| &c.flows.own_roles, &t, own_role_now);
    if role < Some(Role::Write) || !tx.core.ix.closure.holds(&t) || may_write_on(tx, &t)? != MayWrite::Yes {
        return Ok(Words::new());
    }
    let st = &tx.core.st;
    let Some(by) = vouch_of(tx.core, t, role) else { return Ok(Words::new()) };
    let own = by.parts.iter().filter_map(|p| st.timelines().path_hops(by.key, by.author, &p.path, p.direct, t)).flatten().collect::<BTreeSet<_>>();
    // (who was let in again does not undo their own revoke)
    let own = |r: &CommitId| st.ix.held.grant_commit(r).is_some_and(|c| c.ops.iter().any(|o| own.contains(&(o.actor, o.target))));
    let (mut words, mut read) = (Words::new(), BTreeSet::from([t]));
    for c in on {
        let Some(m) = st.ix.commits.get(c) else { continue };
        read.extend(crate::apply::validity::chain(&m.header, &m.view, &t).into_iter().flatten());
        for r in st.timelines().verdicts(c).paths().fell_to(c).remove(&t).unwrap_or_default().into_iter().filter(|r| window(st, c, r) && !own(r)) {
            words.entry(r).or_default().insert(*c);
        }
    }
    read.extend(by.parts.iter().flat_map(|p| p.path.iter().copied()));
    // what would count is read of the grants these rest on
    read.iter().filter_map(|t| st.timelines().on(t)).for_each(|on| _ = on.timeline());
    Ok(osis_base::memo::unrecorded(|| st.timelines().paths().vouching(&by, words)))
}

/// Of the commits the list of `c` names, those held whose words are asked for as other words fall (spec/validity.md §1.7): role
/// commits, but vouches, and purge requests.
pub(crate) fn asking_named<'a>(st: &'a State, c: &CommitId) -> impl Iterator<Item = CommitId> + use<'a> {
    let list = st.ix.commits.get(c).and_then(|m| m.view.frontier.clone());
    let ids = list.map(|l| l.commits().to_vec()).unwrap_or_default();
    ids.into_iter().filter(|x| st.ix.commits.get(x).is_some_and(|m| m.view.purges || m.view.kind.is_role() && st.ix.said.get(x).is_none_or(|p| p.against.is_none())))
}

/// A vouch of this node's on `t` stamped now, along its path of `role` there, whatever it names.
fn vouch_of(core: &Core, t: Tid, role: Option<Role>) -> Option<osis_perm::paths::Commit> {
    let (me, ts): (Tid, Ts) = (core.tid(), core.peek_ts());
    let (path, direct, _) = path_with(core, me, &|_| None, &t, osis_perm::Need::Role(role?), ts)?;
    let Actor::Key(key) = core.key_actor_of(None).ok()? else { return None };
    let kind = PartKind::Delta(Delta { aspect: super::ak(osis_commit::retention::VOUCHES).ok()?, needs: Role::Write, purge_author: 0, class: DeltaClass::Vouch { of: CommitId([0; 32]), list: Default::default() } });
    Some(osis_perm::paths::Commit { id: CommitId([0; 32]), ts, author: me, key, parts: vec![Part { on: t, path, direct, kind }] })
}

/// Writes `words` on `t`: a vouch per lowering, and more where a list has no room.
fn write(tx: &mut Tx<'_>, t: Tid, words: &Words) -> Result<()> {
    let role = tx.core.role_now(tx.core.tid(), &t);
    let max = tx.core.faults.list_bound.unwrap_or(osis_commit::MAX_LIST_BYTES);
    // (a list's own bytes, and 34 an ID)
    let room = (max.saturating_sub(16) / 34).max(1);
    for (r, list) in words {
        for some in list.iter().copied().collect::<Vec<_>>().chunks(room) {
            let by = vouch_of(tx.core, t, role).ok_or(Error::Permission { tid: t, needs: Role::Write })?;
            let mut m = Mutation::new();
            m.op(t, &ct::VOUCHES, PathOp { path: vec![], op: Op::Add(Value::bytes(&r.0)) })?;
            m.frontier(osis_perm::Frontier::new(some.iter().copied()));
            m.path = by.parts.into_iter().next().map(|p| osis_commit::Path { purge: 0, things: p.path, direct: p.direct });
            Engine::commit_tx(tx, m)?;
        }
    }
    Ok(())
}
