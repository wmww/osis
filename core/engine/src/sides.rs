//! Forks at this node (spec/validity.md §5, notes/forks.md), of things and of actors' keys: what it trusts, moved after each
//! batch and by each choice (`State::perm` holds it; what of it must be kept is the record `records::SIDES`), the forks it
//! lists and tells of, and what it holds pending.

use crate::engine::rec::Rec;
use crate::engine::{records, Core, State, Tx};
use crate::error::{Error, Result};
use crate::events::Origin;
use osis_base::{SuccessionId, ActorId, CommitId, Role, Tid, Value, Weak};
use osis_perm::{Changed, GrantWrite, Kept as Trusted, PartKind, Side, WriteId};
use osis_schema::core_types::{ForkFound, KeyFork, NotificationKind};
use std::collections::{BTreeMap, BTreeSet};

/// One party of a fork as the engine reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taking {
    pub commit: CommitId,
    /// The forked thing, or the actor whose keys are.
    pub thing: Option<Tid>,
    pub author: ActorId,
    /// Whom it takes a grant from; none for a succession.
    pub actor: Option<ActorId>,
    /// It stands here: the node trusts it.
    pub stands: bool,
    /// Who would hold a grant on `thing` were it chosen, with its role.
    pub roles: BTreeMap<ActorId, Role>,
}

/// What this node keeps on disk of its trust, and what it told its user.
#[derive(Clone, Default)]
pub(crate) struct Kept {
    /// The record as written.
    trusted: Trusted,
    /// The parties of open forks told of; an open tells of none it finds.
    told: BTreeSet<(CommitId, u32)>,
}

fn written(k: &Trusted) -> Value {
    let ids = |s: &BTreeSet<CommitId>| s.to();
    let takings: BTreeSet<(CommitId, u32)> = k.takings.iter().map(|w| (w.0, w.1)).collect();
    Value::List(vec![takings.to(), k.successions.to(), k.out.to(), k.read.to(), ids(&k.taken)])
}

fn read(v: &Value) -> Option<Trusted> {
    let Value::List(x) = v else { return None };
    let [takings, successions, out, read, taken] = x.as_slice() else { return None };
    let takings: BTreeSet<(CommitId, u32)> = Rec::from(takings)?;
    Some(Trusted { takings: takings.into_iter().map(|(c, i)| WriteId(c, i)).collect(), successions: Rec::from(successions)?, out: Rec::from(out)?, read: Rec::from(read)?, taken: Rec::from(taken)? })
}

/// Gives perm what the record holds, before anything held is given it.
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    let b = tx.txn.get_local(records::SIDES)?;
    let kept = b.map(|b| Value::from_bytes(&b).as_ref().and_then(read).ok_or(Error::Corrupt("trust set"))).transpose()?.unwrap_or_default();
    tx.core.trusted.trusted = kept.clone();
    tx.core.change_perm(|p| {
        p.resume(kept);
        Changed::default()
    });
    Ok(())
}

/// Writes the record where what must be kept moved.
pub(crate) fn persist(tx: &mut Tx<'_>) -> Result<()> {
    let now = tx.core.perm.peek().kept();
    if now != tx.core.trusted.trusted {
        tx.txn.put_local(records::SIDES, &written(&now).to_bytes(), osis_store::Shred::No)?;
        tx.core.trusted.trusted = now;
    }
    Ok(())
}

/// The takings in a commit this node made are chosen by making it, all as one choice (spec/validity.md §5.2 Its own); `ids`: the
/// commits perm was just given that it did not hold.
/// Invariant: only `apply::apply_local` (a commit this engine built) gives `Local`, kept in the commit's record: a copy
/// reaching it from outside is another party's.
pub(crate) fn after_update(core: &mut Core, ids: &BTreeSet<CommitId>) {
    if core.perm.peek().resuming() {
        return;
    }
    let own: Vec<CommitId> = ids.iter().filter(|s| core.ix.commits.get(s).is_some_and(|m| m.origin == Origin::Local)).copied().collect();
    for id in own {
        let p = core.perm.peek();
        let picks = p.takings(&id);
        if picks.iter().any(|w| p.taken(w) == Some(false)) {
            core.change_perm(|p| p.choose(&picks));
        }
    }
}

impl Core {
    /// Every party of an open fork this node shows its user, with what is told of it.
    fn open_parties(&self) -> BTreeMap<(CommitId, u32), NotificationKind> {
        let perm = self.perm.peek();
        let takings = perm.open_forks().iter().flatten().filter_map(|w| {
            let t = self.taking(w)?;
            let thing = t.thing.filter(|t| self.shows_fork(t))?;
            Some(((w.0, w.1), NotificationKind::Fork(ForkFound { thing: Weak(thing), author: t.author, actor: t.actor, commit: t.commit })))
        });
        let keys = perm.actors().forks().into_iter().flat_map(|f| f.rivals.into_iter().map(move |s| ((s.into(), 0), NotificationKind::KeyFork(KeyFork { actor: f.actor, succession: s.into() }))));
        takings.chain(keys).collect()
    }

    /// All this node held is given again: it trusts what stands, before anything that waited is taken in (that is new to
    /// it), and tells of no fork it held, whether it shows that or not: what it reads is not worked out yet.
    pub(crate) fn resumed(&mut self) {
        self.change_perm(|p| p.end_batch());
        let perm = self.perm.peek();
        let keys = perm.actors().forks().into_iter().flat_map(|f| f.rivals).map(|s| (s.into(), 0));
        self.trusted.told = perm.open_forks().iter().flatten().map(|w| (w.0, w.1)).chain(keys).collect();
    }

    /// The end of a batch (spec/validity.md §5.1, spec/actors.md §3.3): this node trusts what stands and goes by, and tells of each
    /// party come into an open fork. Whether the record is to be written again.
    pub(crate) fn batch_ends(&mut self) -> bool {
        self.change_perm(|p| p.end_batch());
        let open = self.open_parties();
        for (_, f) in open.iter().filter(|(w, _)| !self.trusted.told.contains(*w)) {
            let note = match f.clone() {
                NotificationKind::KeyFork(x) => crate::Note::key_fork(x),
                NotificationKind::Fork(x) => crate::Note::fork(x),
                _ => continue,
            };
            self.events.notify(note, self.mono);
        }
        self.trusted.told = open.into_keys().collect();
        self.events.flush();
        self.perm.peek().kept() != self.trusted.trusted
    }
}

impl State {
    /// Held grant write `w`, or what a succession takes by its date (spec/actors.md §4.2), as it is reported.
    fn taking(&self, w: &WriteId) -> Option<Taking> {
        let perm = self.perm().peek();
        let stands = perm.taken(w) == Some(true);
        if let Some((s, thing)) = perm.dated(w) {
            return Some(Taking { commit: s.into(), thing: Some(thing), author: self.succession(&s)?.actor, actor: None, stands, roles: BTreeMap::new() });
        }
        let g = self.ix.held.grants(&w.0)?;
        g.ops.iter().find(|o| o.0 == w.1).map(|o| Taking { commit: w.0, thing: Some(g.on), author: g.author, actor: Some(o.1.actor), stands, roles: BTreeMap::new() })
    }

    /// The takings of fork `f` that `t` reports: one, or all of a succession there.
    fn picks(&self, f: &BTreeSet<WriteId>, t: &Taking) -> BTreeSet<WriteId> {
        f.iter().filter(|w| self.taking(w).is_some_and(|x| (x.commit, x.thing, x.actor) == (t.commit, t.thing, t.actor))).copied().collect()
    }

    /// The role every actor may have on `a` now (spec/validity.md §5.3): what a store answers by.
    pub(crate) fn roles_may(&self, a: &Tid) -> BTreeMap<ActorId, Role> {
        match self.perm().unsettled() {
            None => self.roles_in(a),
            Some(_) => self.perm().grants(a, Side::May).into_iter().map(|(x, g)| (x, g.role)).collect(),
        }
    }

    /// Whether this node holds `a` pending (spec/validity.md §5.4). It keeps `a` as one kept in a blind store
    /// (`closure::class_of`), writes nothing there and the API reads nothing of it.
    /// Invariant: its own node root and links excepted: no other admin takes anything from the node that it reads through them.
    pub fn fork_pending(&self, a: &Tid) -> bool {
        self.perm().pending().contains(a) && *a != self.root()
    }

    /// Whether this node shows a fork on `t`: it reads `t`, or may. Another's grants are not its to show.
    pub fn shows_fork(&self, t: &Tid) -> bool {
        self.role_by(Side::May, t) >= Some(Role::Read)
    }

    /// The forks held, those open and those its trust settled, each its parties; at most `max` parties, and how many are
    /// left out. `shown`: those on what this node shows alone. Whoever signs any number hides nobody else's: each author's
    /// first comes before anyone's second.
    pub(crate) fn forks(&self, max: usize, shown: bool) -> (Vec<Vec<Taking>>, usize) {
        let perm = self.perm();
        let forks = perm.forks();
        let of = |f: &BTreeSet<WriteId>| {
            let mut seen = BTreeSet::new();
            let all = f.iter().filter_map(|w| self.taking(w)).filter(|t| seen.insert((t.commit, t.thing, t.actor))).collect::<Vec<_>>();
            all.into_iter().map(|t| (Some(self.picks(f, &t)), t)).collect::<Vec<_>>()
        };
        let things = forks.open.iter().chain(&forks.settled).map(of).filter(|f| !shown || f.iter().any(|t| t.1.thing.is_some_and(|t| self.shows_fork(&t))));
        let keys = forks.keys.iter().map(|f| f.rivals.iter().map(|c| (None, Taking { commit: (*c).into(), thing: None, author: f.actor, actor: None, stands: f.by.contains(c), roles: BTreeMap::new() })).collect());
        // a hidden role commit that matters stands beside the successions that hide it (spec/actors.md §5.4)
        let hides = perm.matters().into_iter().filter(|x| !shown || self.shows_fork(&x.0)).flat_map(|(t, cs)| cs.into_iter().map(move |c| (t, c))).map(|(t, c)| self.hidden_beside(&t, &c));
        let (mut left, mut over, mut out) = (max, 0, Vec::new());
        for f in things.chain(keys).chain(hides) {
            let mut nth: BTreeMap<ActorId, usize> = BTreeMap::new();
            let mut order = BTreeMap::new();
            for (w, t) in f {
                let n = nth.entry(t.author).or_default();
                order.insert((*n, t.commit, t.actor), (w, t));
                *n += 1;
            }
            over += order.len().saturating_sub(left);
            let listed: Vec<Taking> = order.into_values().take(left).map(|(w, mut t)| {
                if let Some(w) = w {
                    let mut on = perm.peek().clone();
                    on.choose(&w);
                    t.roles = t.thing.map(|x| on.grants(&x, Side::Own)).into_iter().flatten().filter_map(|(a, v)| Some((a, v.first()?.role))).collect();
                }
                t
            }).collect();
            left -= listed.len();
            if !listed.is_empty() {
                out.push(listed);
            }
        }
        (out, over)
    }
}

impl State {
    /// Hidden role commit `c` of `t`, a taking for each grant it writes, beside each succession that hides it, which stands.
    fn hidden_beside(&self, t: &Tid, c: &CommitId) -> Vec<(Option<BTreeSet<WriteId>>, Taking)> {
        let Some(m) = self.ix.commits.get(c) else { return Vec::new() };
        let by = &m.view.by;
        let mut on = osis_perm::Perm::clone(self.perm());
        on.take_as_authored(*c);
        let roles: BTreeMap<ActorId, Role> = on.grants(t, Side::Own).into_iter().filter_map(|(a, v)| Some((a, v.first()?.role))).collect();
        let writes = self.ix.held.grants(c).into_iter().flat_map(|g| g.ops.iter().map(|(_, o)| o.actor).collect::<Vec<_>>());
        let taking = |commit, thing, actor, stands, roles| (None, Taking { commit, thing, author: by.actor, actor, stands, roles });
        let hiding = self.perm().keys(&by.actor).actors().against(&by.actor, by.keys(), Role::Admin, m.received.0);
        writes.map(|a| taking(*c, Some(*t), Some(a), false, roles.clone())).chain(hiding.into_keys().map(|s| taking(s.into(), None, None, true, BTreeMap::new()))).collect()
    }

    /// The things on which hidden role commits matter, with those of them that `commit` is, or, a succession, hides.
    fn hides(&self, commit: &CommitId) -> Vec<(Tid, CommitId)> {
        let on = |t: &Tid, c: &CommitId| c == commit || self.hidden_beside(t, c).iter().any(|x| x.1.commit == *commit);
        self.perm().matters().into_iter().flat_map(|(t, cs)| cs.into_iter().map(move |c| (t, c))).filter(|(t, c)| on(t, c)).collect()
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

    /// Chooses the taking from `actor`, or the succession (none), in `commit`, one of a fork held (spec/validity.md §5.2), or of what
    /// `forks` lists for a hidden role commit: that is taken as authored, or its thing read without it;
    /// `UnknownCommit` where there is none.
    pub fn choose(&mut self, commit: CommitId, actor: Option<ActorId>) -> Result<()> {
        let forks = self.core.perm().forks();
        let hidden = self.core.hides(&commit);
        if let Some((t, _)) = hidden.iter().find(|x| x.1 == commit) {
            return self.choose_hidden(*t, Some(commit));
        }
        let picks: BTreeSet<WriteId> = forks.open.iter().chain(&forks.settled).flatten().filter(|w| self.core.taking(w).is_some_and(|t| t.commit == commit && t.actor == actor)).copied().collect();
        let s = SuccessionId(commit.0);
        if actor.is_none() && forks.keys.iter().any(|f| f.rivals.contains(&s)) {
            return self.run(|tx| {
                tx.core.change_perm(|p| p.choose_keys(&s));
                crate::apply::take_in(tx)
            });
        }
        if picks.is_empty() {
            // a succession may hide what matters: each thing is read without that
            if actor.is_some() || hidden.is_empty() {
                return Err(Error::UnknownCommit(commit));
            }
            return hidden.into_iter().try_for_each(|(t, _)| self.choose_hidden(t, None));
        }
        self.give_way(&picks)?;
        // one input move: every judgement letting a part in is judged again in this transaction (`apply::take_in`), so it
        // leaves the node reading the side it chose
        self.run(|tx| {
            tx.core.change_perm(|p| p.choose(&picks));
            crate::apply::take_in(tx)
        })
    }

    /// The user's choice of a thing pending on hidden role commits (spec/actors.md §5.4): to take `commit` as authored, or
    /// (none) to read `t` without them.
    pub fn choose_hidden(&mut self, t: Tid, commit: Option<CommitId>) -> Result<()> {
        self.run(|tx| {
            tx.core.change_perm(|p| match commit {
                Some(c) => p.take_as_authored(c),
                None => {
                    p.read_without(t);
                    Changed::default()
                }
            });
            crate::apply::take_in(tx)
        })
    }

    /// Where taking `picks`, of a fork held, takes the grant that this node's own takings there rest on, makes those fall at
    /// every node: by a self-revoke of that grant whose list lacks them, so that no side can hold them (spec/validity.md §1.5, 3,
    /// §1.8 Giving way). Nothing is written where one of them would not fall with nothing trusted: such a one ends no fork,
    /// and would leave whoever stood on this node's side with none.
    fn give_way(&mut self, picks: &BTreeSet<WriteId>) -> Result<()> {
        let forks = self.core.perm().forks();
        let Some(fork) = forks.open.iter().chain(&forks.settled).find(|f| !f.is_disjoint(picks)) else { return Ok(()) };
        let Some((me, target)) = picks.iter().find_map(|w| self.core.taking(w)).and_then(|t| Some((t.actor?, t.thing?))) else { return Ok(()) };
        let Some(acting_keys) = self.core.acting_keys(&me, Role::Admin) else { return Ok(()) };
        let mine: Vec<WriteId> = fork.iter().filter(|w| !picks.contains(*w)).filter(|w| self.core.ix.commits.get(&w.0).is_some_and(|m| m.view.author == me)).copied().collect();
        if mine.is_empty() {
            return Ok(());
        }
        let (list, _) = self.lowering_list(me, target, &[me])?;
        let list = osis_perm::CommitList::new(list.iter().flat_map(|l| l.commits()).filter(|c| !mine.iter().any(|m| m.0 == **c)).copied());
        let kind = PartKind::Grant(GrantWrite { actor: me, value: None, list: Some(list.clone()) });
        let leave = osis_perm::Commit { id: CommitId([0; 32]), ts: self.core.peek_ts(), received: self.core.now().0, author: me, signed: acting_keys.by().keys().to_vec(), word: None, parts: vec![osis_perm::Part { on: target, kind }] };
        let mut then = osis_perm::Perm::clone(self.core.perm());
        then.add(&[leave]);
        if mine.iter().any(|m| then.applies_as(m, Side::May)) {
            return Ok(());
        }
        let mut m = crate::Mutation::new();
        m.author(me);
        m.unchecked();
        m.list(list);
        self.leaving_adminless(|e| e.run(|tx| {
            crate::flows::grants::revoke(tx, &mut m, target, me)?;
            crate::engine::Engine::commit_tx(tx, m).map(drop)
        }))
    }

    /// `f` of this node's state, all of it undone after: the transaction rolls back, and what
    /// `apply::take_in` took from the waits and the held set's queues is put back.
    pub(crate) fn undone<T>(&mut self, f: impl FnOnce(&mut Tx<'_>) -> Result<T>) -> Result<T> {
        let pend = self.core.applying.pend.clone();
        let drops = self.core.tables.drops.clone();
        let queues = self.core.ix.held.queues();
        let mut out = None;
        let r = self.run(|tx| {
            out = Some(f(tx));
            // rolled back
            Err::<(), _>(Error::Misuse("trial"))
        });
        self.core.applying.pend = pend;
        self.core.tables.drops = drops;
        self.core.ix.held.requeue(queues);
        match (out, r) {
            (Some(v), Err(e)) if !e.is_store() => v,
            // it never ran, or a read it made failed
            (_, r) => r.and(Err(Error::Misuse("trial"))),
        }
    }
}
