//! Forks at this node (spec/validity.md §5, notes/forks.md): its trust set, moved after each batch and by each choice
//! (`State::timelines` holds it; what of it must be kept is the record `records::SIDES`), the forks it lists and tells
//! of, what it holds pending, and the roles that may stand on some side.

use crate::engine::rec::Rec;
use crate::engine::{records, Core, State, Tx};
use crate::error::{Error, Result};
use crate::events::Origin;
use osis_base::memo::Memo;
use osis_base::{Actor, CommitId, Role, Tid, Value, Weak};
use osis_perm::paths::{Commit, GrantWrite, Part, PartKind, Side};
use osis_perm::{At, WriteId};
use osis_schema::core_types::ForkFound;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

crate::engine::declare::derived! {
shared
/// What is derived of the forks held.
pub(crate) struct Views {
    /// `State::roles_may`.
    roles: Memo<Tid, Arc<BTreeMap<Actor, Role>>> = "roles on some side",
    /// The things this node holds pending (`State::fork_pending`).
    pending: Memo<(), Arc<BTreeSet<Tid>>> = "fork pending",
}
}

/// A taking of a fork as the engine reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taking {
    pub commit: CommitId,
    pub thing: Tid,
    pub author: Tid,
    /// Whom it takes a grant from; none for a close.
    pub actor: Option<Actor>,
    /// It stands here: the node trusts it.
    pub stands: bool,
    /// Who would hold a grant on `thing` were it chosen, with its role.
    pub roles: BTreeMap<Actor, Role>,
}

/// What this node keeps on disk of its trust set, and what it told its user.
#[derive(Clone, Default)]
pub(crate) struct Kept {
    /// The record as written (`Paths::answers`).
    answers: Arc<BTreeSet<WriteId>>,
    /// The takings of open forks told of; an open tells of none it finds.
    told: BTreeSet<WriteId>,
}

/// Gives the timeline what the record holds, before anything held is given it.
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    let bad = || Error::Corrupt("trust set");
    let mut answers = BTreeSet::new();
    if let Some(b) = tx.txn.get_local(records::SIDES)? {
        let kept: BTreeSet<(CommitId, u32)> = Value::from_bytes(&b).as_ref().and_then(Rec::from).ok_or_else(bad)?;
        answers.extend(kept.into_iter().map(|(c, i)| WriteId(c, i)));
    }
    tx.core.trusted.answers = Arc::new(answers.clone());
    tx.core.timelines_mut().change(|t| t.resume(answers));
    Ok(())
}

/// Writes the record where what must be kept moved.
pub(crate) fn persist(tx: &mut Tx<'_>) -> Result<()> {
    let now = tx.core.timelines.answers();
    if now == *tx.core.trusted.answers {
        return Ok(());
    }
    match now.is_empty() {
        true => drop(tx.txn.remove_local(records::SIDES, osis_store::Shred::No)?),
        false => {
            let kept: BTreeSet<(CommitId, u32)> = now.iter().map(|w| (w.0, w.1)).collect();
            tx.txn.put_local(records::SIDES, &kept.to().to_bytes(), osis_store::Shred::No)?;
        }
    }
    tx.core.trusted.answers = Arc::new(now);
    Ok(())
}

/// The takings in a commit this node made are chosen by making it, all as one choice (spec/validity.md §5.2 Its own).
/// Invariant: only `apply::apply_local` (a commit this engine built) gives `Local`, kept in the commit's record: a copy
/// reaching it from outside is another party's.
pub(crate) fn after_update(core: &mut Core, c: &osis_perm::Changed) {
    let paths = core.timelines.paths();
    if paths.resuming() {
        return;
    }
    for id in c.fresh.iter().filter(|s| core.ix.commits.get(s).is_some_and(|m| m.origin == Origin::Local)).copied().collect::<Vec<_>>() {
        let picks = core.timelines.paths().takings(&id);
        if picks.iter().any(|w| core.timelines.paths().taken(w) == Some(false)) {
            choose(core, &picks);
        }
    }
}

fn choose(core: &mut Core, picks: &BTreeSet<WriteId>) {
    let changed = core.timelines_mut().change(|t| t.choose(picks));
    core.timelines_changed(changed);
}

/// Chooses the takings `picks` as one input move: every judgement letting a part in is judged again in this transaction
/// (`apply::take_in`), so it leaves the node reading the side it chose.
pub(crate) fn choose_in(tx: &mut Tx<'_>, picks: &BTreeSet<WriteId>) -> Result<()> {
    choose(tx.core, picks);
    crate::apply::take_in(tx)
}

impl Core {
    /// All this node held is given again: it trusts what stands, before anything that waited is taken in (that is new to
    /// it), and tells of no fork it held.
    pub(crate) fn resumed(&mut self) {
        self.timelines_mut().trust_what_stands();
        self.trusted.told = self.timelines.paths().open_forks().iter().flatten().copied().collect();
    }

    /// The end of a batch (spec/validity.md §5.1): this node trusts the takings that stand, and tells of each taking come
    /// into an open fork on what it shows. Whether the record is to be written again.
    pub(crate) fn batch_ends(&mut self) -> bool {
        self.timelines_mut().trust_what_stands();
        let open: BTreeSet<WriteId> = self.timelines.paths().open_forks().iter().filter(|f| self.shows(f)).flatten().copied().collect();
        for w in open.iter().filter(|w| !self.trusted.told.contains(w)) {
            if let Some((author, actor, thing)) = self.timelines.taking(w) {
                let n = crate::Note::fork(ForkFound { thing: Weak(thing), author: Weak(author), actor, commit: w.0 });
                self.events.notify(n, self.mono);
            }
        }
        self.trusted.told = open;
        self.events.flush();
        self.timelines.answers() != *self.trusted.answers
    }
}

impl State {
    /// The role every actor may have on `a` now (spec/validity.md §5.3): what a store answers by.
    pub(crate) fn roles_may(&self, a: &Tid) -> Arc<BTreeMap<Actor, Role>> {
        if self.timelines().unsettled().is_none() {
            return self.roles_in(a);
        }
        self.fork_views.roles.get(a, || {
            self.time.at(|now| self.timelines().unsettled().map_or((Arc::default(), 0..u64::MAX), |tl| tl.roles_on_now(a, crate::flows::ts_at(now), Side::May)))
        })
    }

    /// `actor`'s grant on `t` now, read as `side`.
    pub(crate) fn grant_by(&self, side: Side, t: &Tid, actor: &Actor) -> Option<osis_perm::Grant> {
        match self.timelines().unsettled().filter(|_| side != Side::Own) {
            None => self.grant_held(t, actor),
            Some(tl) => tl.grant_as(actor, t, side).filter(|_| !self.expired(actor)),
        }
    }

    /// Whether this node holds `a` pending (spec/validity.md §5.4). It keeps `a` as one kept in a blind store
    /// (`closure::class_of`), writes nothing there (`write::check_role`, `State::node_role`) and the API reads nothing of it.
    pub fn fork_pending(&self, a: &Tid) -> bool {
        if self.timelines().unsettled().is_none() {
            return false;
        }
        self.fork_views.pending.get(&(), || {
            // Invariant: another admin of these takes nothing from the node that it reads through them. Never told by its
            // key actors' grants, as any admin of a forked thing may give them one there
            let own = |t: &Tid| *t == self.tid() || self.followed.link_actors().any(|k| k == t);
            let mut out = BTreeSet::new();
            let mut stack: Vec<Tid> = self.timelines().unsettled().map(|tl| tl.paths().undecided()).unwrap_or_default().into_iter().filter(|t| self.shows_fork(t)).collect();
            while let Some(x) = stack.pop() {
                if !own(&x) && out.insert(x) {
                    let next: Vec<Tid> = self.ix.held.mint_admin_of(&x).chain(self.ix.held.named_on(&x)).copied().collect();
                    stack.extend(next.into_iter().filter(|y| !out.contains(y) && self.roles_may(y).contains_key(&Actor::Thing(x))));
                }
            }
            Arc::new(out)
        }).contains(a)
    }

    /// Whether this node shows a fork on `t`: it reads `t`, or may. Another's grants are not its to show.
    pub fn shows_fork(&self, t: &Tid) -> bool {
        self.role_here_by(&self.roles_may(t), t) >= Some(Role::Read)
    }

    fn shows(&self, fork: &BTreeSet<WriteId>) -> bool {
        fork.iter().filter_map(|w| self.timelines().taking(w)).any(|(_, _, t)| self.shows_fork(&t))
    }

    /// The forks held, those open and those its trust settled, each its takings; at most `max` takings, and how many are
    /// left out. `shown`: those on what this node shows alone. Whoever signs any number hides nobody else's: each author's first comes before
    /// anyone's second.
    fn forks(&self, max: usize, shown: bool) -> (Vec<Vec<Taking>>, usize) {
        let forks = self.timelines().forks();
        let ts = crate::flows::ts_at(self.time.now());
        let (mut left, mut over, mut out) = (max, 0, Vec::new());
        for f in forks.open.into_iter().chain(forks.settled).filter(|f| !shown || self.shows(f)) {
            let mut nth: BTreeMap<Tid, usize> = BTreeMap::new();
            // a commit's closing parts are one taking, as an answer names it
            let mut of = BTreeMap::new();
            let mut seen = BTreeSet::new();
            for w in &f {
                let Some((author, actor, thing)) = self.timelines().taking(w) else { continue };
                if !seen.insert((w.0, actor)) {
                    continue;
                }
                let n = nth.entry(author).or_default();
                of.insert((*n, w.0, actor), (author, thing, self.timelines().paths().taken(w) == Some(true)));
                *n += 1;
            }
            over += of.len().saturating_sub(left);
            let listed: Vec<Taking> = of.into_iter().take(left).map(|((_, commit, actor), (author, thing, stands))| {
                let mut on: osis_perm::Timeline = (**self.timelines()).clone();
                on.choose(&on.takings_from(&commit, actor));
                let roles = on.grants(&thing, At::now(ts)).into_iter().map(|(a, g)| (a, g.role)).collect();
                Taking { commit, thing, author, actor, stands, roles }
            }).collect();
            left -= listed.len();
            if !listed.is_empty() {
                out.push(listed);
            }
        }
        (out, over)
    }

}

impl Core {
    /// The path by which `author` holds admin on `target` once a lowering of `grants` it makes at `ts` is chosen, where its
    /// reading gives it none (it answers its own revoke): read without what the lowering takes out, the takings that
    /// rest on `grants`.
    pub(crate) fn trusting_path(&self, author: Tid, target: Tid, grants: &[(Actor, Tid)], ts: osis_base::Ts) -> Option<crate::engine::write::Found> {
        struct Without<'a>(&'a Core, BTreeSet<CommitId>);
        impl osis_perm::HeldSet for Without<'_> {
            fn created(&self, t: &Tid) -> Option<osis_base::CreationRecord> {
                osis_perm::HeldSet::created(self.0, t)
            }
            fn signed_as(&self, author: &Tid) -> Vec<CommitId> {
                osis_perm::HeldSet::signed_as(self.0, author)
            }
            fn commit(&self, id: &CommitId) -> Option<osis_perm::Held> {
                (!self.1.contains(id)).then(|| osis_perm::HeldSet::commit(self.0, id)).flatten()
            }
        }
        let tl = self.timelines();
        let out: BTreeSet<CommitId> = grants.iter().flat_map(|(a, t)| tl.paths().resting(a, t)).filter(|c| !tl.paths().takings(c).is_empty()).collect();
        let mut trial: osis_perm::Timeline = (**tl).clone();
        trial.update(&Without(self, out.clone()), &out, &BTreeSet::new());
        let (ways, _) = trial.ways_now(&target, osis_perm::Need::Role(Role::Admin), ts);
        ways.path(trial.records(), &author)
    }
}

impl crate::engine::Engine {
    /// The forks this node shows its user (`State::forks`).
    pub fn forks(&self, max: usize) -> (Vec<Vec<Taking>>, usize) {
        self.core.forks(max, true)
    }

    /// Every fork held, shown to its user or not (tests).
    #[doc(hidden)]
    pub fn forks_held(&self) -> Vec<Vec<Taking>> {
        self.core.forks(usize::MAX, false).0
    }

    /// Chooses the taking from `actor` (none: the close) in `commit`, one of a fork held (spec/validity.md §5.2);
    /// `UnknownCommit` where there is none.
    pub fn choose(&mut self, commit: CommitId, actor: Option<Actor>) -> Result<()> {
        let tl = self.core.timelines();
        let picks = tl.takings_from(&commit, actor);
        let forks = tl.forks();
        if !forks.open.iter().chain(&forks.settled).any(|f| !f.is_disjoint(&picks)) {
            return Err(Error::UnknownCommit(commit));
        }
        self.give_way(&picks)?;
        self.run(|tx| choose_in(tx, &picks))
    }

    /// Where taking `picks`, of a fork held, takes the grant that this node's own takings there rest on, makes those fall at
    /// every node: by a leave of that grant dated just before them, so that no side can hold them (spec/validity.md §1.5, 3,
    /// §1.8 Giving way). Nothing is written where one of them would not fall with nothing trusted: such a leave ends no fork,
    /// and would leave whoever stood on this node's side with none.
    fn give_way(&mut self, picks: &BTreeSet<WriteId>) -> Result<()> {
        let me = self.core.tid();
        let tl = self.core.timelines();
        let forks = tl.forks();
        let Some(fork) = forks.open.iter().chain(&forks.settled).find(|f| !f.is_disjoint(picks)) else { return Ok(()) };
        let Some((_, Some(actor), target)) = picks.iter().find_map(|w| tl.taking(w)) else { return Ok(()) };
        let mine: Vec<(WriteId, osis_base::Ts)> = fork.iter().filter(|w| !picks.contains(*w)).filter_map(|w| Some((*w, self.core.ix.commits.get(&w.0).filter(|m| m.view.author == me)?.view.ts))).collect();
        let Some(ts) = mine.iter().map(|m| m.1).min().and_then(|t| osis_base::Ts::from_u64(t.to_u64().checked_sub(1)?)) else { return Ok(()) };
        // along the way to the actor, as any leave
        let (Actor::Thing(a), Actor::Key(key)) = (actor, self.core.key_actor_of(None)?) else { return Ok(()) };
        let Some((mut things, direct, _)) = crate::engine::write::path_with(&self.core, me, &|_| None, &a, osis_perm::Need::Role(Role::Admin), self.core.peek_ts()) else { return Ok(()) };
        things.extend((a != me).then_some(a));
        let kind = PartKind::Grant(GrantWrite { actor, value: None, frontier: None });
        // (first of its `ts`: that one ends the least)
        let leave = Commit { id: CommitId([0; 32]), ts, author: me, key, parts: vec![Part { on: target, path: things.clone(), direct, kind }] };
        let mut then = tl.paths().clone();
        then.add(&[leave]);
        if mine.iter().any(|m| then.applies_as(&m.0, Side::May)) {
            return Ok(());
        }
        let mut m = crate::Mutation::new();
        m.path = Some(osis_commit::Path { purge: 0, things, direct });
        m.unchecked();
        m.dated(ts);
        self.leaving_adminless(|e| e.run(|tx| {
            crate::flows::grants::revoke(tx, &mut m, target, actor)?;
            crate::engine::Engine::commit_tx(tx, m).map(drop)
        }))
    }

    /// `f` of this node's state, all of it undone after: the transaction rolls back, and what
    /// `apply::take_in` took from the waits and the held set's queues is put back.
    pub(crate) fn undone<T>(&mut self, f: impl FnOnce(&mut Tx<'_>) -> Result<T>) -> Result<T> {
        let pend = self.core.pend.clone();
        let drops = self.core.tables.drops.clone();
        let queues = self.core.ix.held.queues();
        let mut out = None;
        let r = self.run(|tx| {
            out = Some(f(tx));
            // rolled back
            Err::<(), _>(Error::Misuse("trial"))
        });
        self.core.pend = pend;
        self.core.tables.drops = drops;
        self.core.ix.held.requeue(queues);
        match (out, r) {
            (Some(v), Err(e)) if !e.is_store() => v,
            // it never ran, or a read it made failed
            (_, r) => r.and(Err(Error::Misuse("trial"))),
        }
    }
}
