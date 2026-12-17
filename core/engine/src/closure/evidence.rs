//! What a role or content commit rests on, and whom a role commit's grants show (spec/validity.md §3 Evidence;
//! spec/sync-judgement.md §2 Evidence): the one rule by which a unit carries the `roles.0` part of a grant write,
//! a node that does not hold its thing keeps it, and one it lacks is asked for.
//!
//! Principle: a grant is shown where it is used. A commit on a thing T rests on the grants of the path it states
//! for T (and a finalize on the grant it ends), so T's units show who writes those grants and nobody else's;
//! everywhere else a role commit is its header, which marks whom it grants for those shown one of their grants.

use crate::engine::{Core, Meta, State, Tx};
use crate::engine::maps::{JMap, JSetMap};
use crate::error::Result;
use crate::keys::read::sure;
use osis_base::memo::{Cutoff, Verdicts};
use osis_base::{Actor, CommitId, Tid};
use osis_commit::retention::ROLES;
use osis_commit::Header;
use std::collections::BTreeSet;
use std::sync::Arc;

/// A grant: its actor and the thing it is on.
pub(crate) type Hop = (Actor, Tid);

/// What kind of commit rests on a grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum By {
    /// A held role commit that gives: every unit of its thing carries it, its log too.
    Role,
    /// A held statement that gives: the units of its thing carry it, and its log does not (`State::unlogged`), as it
    /// says nothing of the thing's keys. Invariant: so one that only has an actor, and states so to its holders, is shown to no follower.
    States,
    /// Content whose body is held: the units of its thing carry it for their readers.
    Body,
    /// A held role commit that gives nothing as read now, which a grant part not held may be why of.
    Idle,
    /// A pending commit, or a part of a held one that waits.
    Waits,
}

impl By {
    /// What a reader of a thing judges on it.
    pub(crate) const READERS: [By; 3] = [By::Role, By::States, By::Body];
}

/// What one commit rests on, per thing it writes.
pub(crate) type Rests = Arc<Vec<(Tid, By, Vec<Hop>)>>;

crate::engine::group::indexes! {
/// Which grants the commits held and pending on each thing rest on, kept by edits: a commit stating a path another
/// states moves nothing.
pub struct Acts {
    /// Per commit, as held and, apart, as a copy of it waits.
    of: JMap<(CommitId, bool), Rests> = apart,
    counts: JMap<(Tid, Hop, By), u32> = apart,
    /// The grant parts that came on things not held, each with when it is judged (`retention::needed::Since`): the
    /// entries a unit judges come ahead of what rests on them.
    came: JMap<CommitId, crate::retention::needed::Since> = session,
    on: JSetMap<Tid, (Hop, By)> = apart,
    /// The leaves held of each thing.
    leaves: JSetMap<Tid, CommitId>,
    by: JSetMap<Hop, (Tid, By)> = apart,
}
}

impl Acts {
    /// Commit `c`, as held or as it waits, rests on `now`.
    fn set(&mut self, c: &(CommitId, bool), now: Rests) {
        let was = self.of.get(c).cloned().unwrap_or_default();
        if was == now {
            return;
        }
        match now.is_empty() {
            true => drop(self.of.remove(c)),
            false => drop(self.of.insert(*c, now.clone())),
        }
        let each = |r: &Rests| r.iter().flat_map(|(t, by, hs)| hs.iter().map(|h| (*t, *h, *by))).collect::<Vec<_>>();
        for k in each(&now) {
            let n = self.counts.get(&k).copied().unwrap_or(0);
            self.counts.insert(k, n + 1);
            if n == 0 {
                self.on.insert(k.0, (k.1, k.2));
                self.by.insert(k.1, (k.0, k.2));
            }
        }
        for k in each(&was) {
            match self.counts.get(&k).copied().unwrap_or(0) {
                0 | 1 => {
                    self.counts.remove(&k);
                    self.on.remove(&k.0, &(k.1, k.2));
                    self.by.remove(&k.1, &(k.0, k.2));
                }
                n => drop(self.counts.insert(k, n - 1)),
            }
        }
    }
}

/// A role commit's `roles.0` part as evidence: the thing it is on, its place, whether it is held, and whose grants
/// it is known here to write.
struct Grants {
    on: Tid,
    ai: usize,
    held: bool,
    of: BTreeSet<Actor>,
}

impl State {
    /// The grants that what commit `h` writes on `t` along `along` rests on (spec/validity.md §3): those of its
    /// path, and the grant a finalize ends, which its `until` judges. Whom another end ends is no evidence: a
    /// removed party is its ID and nothing else.
    fn rests_on(&self, h: &Header, t: &Tid, along: &[Tid], direct: osis_base::format::PathMarks) -> Vec<Hop> {
        let record = |t: &Tid| self.created(t).cloned();
        let key = h.key.or_else(|| record(&h.author).and_then(|r| r.key_actor().map(osis_base::ActorKeys::id)));
        let mint = crate::apply::validity::chains([h.author, *t].into_iter().chain(along.iter().copied()), &record);
        let end = along.last().copied().unwrap_or(h.author);
        let ends = h.role.as_ref().map_or(&[][..], |r| &r.ends);
        let leaves = |a: &&Actor| **a == Actor::Thing(end) || along.is_empty() && h.author == *t && a.thing().is_none() && Some(**a) == key.map(Actor::Key);
        let leaver = ends.iter().find(leaves).copied();
        let no_key = osis_base::KeyActorId([0; 32]);
        let mut out = osis_perm::paths::hops(&mint, key.unwrap_or(no_key), h.author, along, direct, *t, leaver, h.role.is_some());
        if key.is_none() {
            out.retain(|x| x.0 != Actor::Key(no_key));
        }
        // a leave is judged by what it opens and shows nobody what its actor held (spec/commits.md §2 Opens); one
        // that leaves itself a grant is judged by that grant
        if h.role.as_ref().is_some_and(|r| r.opens.is_none()) {
            out.extend(leaver.map(|a| (a, *t)));
        }
        if h.frontier.is_none() {
            out.extend(ends.iter().filter(|a| Some(**a) != leaver).map(|a| (*a, *t)));
        }
        out.sort();
        out.dedup();
        out
    }

    /// What held commit `m` rests on now.
    fn rests_by(&self, id: &CommitId, m: &Meta, was: Option<&Rests>) -> Rests {
        let states = self.unlogged(id);
        let role = m.view.kind.is_role();
        let live = |t: &Tid| m.view.aspects.iter().enumerate().any(|(ai, a)| a.tid == *t && m.holds(ai));
        let by = |t: &Tid| match role {
            true => Some(if !m.gives() { By::Idle } else if states { By::States } else { By::Role }),
            false => live(t).then_some(By::Body),
        };
        let mut out = Vec::new();
        for t in m.header.things() {
            let Some(by) = by(&t) else { continue };
            // a path is fixed by the header and the records it names: read once
            let hops = match was.and_then(|w| w.iter().find(|x| x.0 == t)).filter(|_| m.view.paths.is_none()) {
                Some(x) => x.2.clone(),
                None => match crate::apply::validity::stated(&m.header, &m.view, &t) {
                    Some((along, direct, _)) => self.rests_on(&m.header, &t, &along, direct),
                    None => continue,
                },
            };
            out.push((t, by, hops));
        }
        Arc::new(out)
    }

    /// The role commits before `at` that a leave naming `names` reaches by what each names and that carry a mark `opens`
    /// opens for `actor` (spec/commits.md §2 Opens), latest first: none where one of its secrets opens nothing there.
    ///
    /// Invariant: a leave that gives hands them on with what it names, so whoever holds the leave holds them. And a
    /// secret made up costs whoever reads it one look at what is named, however many more follow.
    pub(crate) fn find_opened(&self, names: &[CommitId], opens: &osis_commit::Opens, actor: &Actor, at: &osis_perm::paths::Key) -> Arc<Vec<(osis_perm::paths::Key, CommitId)>> {
        osis_base::costs::count("evidence: leaves opened", 1);
        let (mut seen, mut go, mut marked) = (BTreeSet::new(), names.to_vec(), Vec::new());
        while let Some(c) = go.pop() {
            let Some(m) = self.ix.commits.get(&c).filter(|_| seen.insert(c)) else { continue };
            go.extend(m.view.names.iter().copied());
            let key = osis_perm::timeline::key_of(osis_perm::Point { ts: m.header.ts, node: m.header.author, commit: c });
            marked.extend(m.header.role.as_ref().filter(|r| key < *at && !r.marks.is_empty()).map(|r| (key, c, r, &m.header.blind)));
        }
        let mut out = BTreeSet::new();
        for s in &opens.secrets {
            let before = out.len();
            out.extend(marked.iter().filter(|x| x.2.marks.binary_search(&osis_commit::grant_mark(s, x.3, actor)).is_ok()).map(|x| (x.0, x.1)));
            if out.len() == before {
                return Arc::default();
            }
        }
        Arc::new(out.into_iter().rev().collect())
    }

    /// The commits that held leave `c` opens a mark of (`find_opened`), each with its place.
    fn grants_left(&self, c: &CommitId) -> Arc<Vec<(osis_perm::paths::Key, CommitId)>> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.left, c, |s, c| Ok(s.read_grants_left(c))))
    }

    fn read_grants_left(&self, c: &CommitId) -> Arc<Vec<(osis_perm::paths::Key, CommitId)>> {
        let find = || {
            let m = self.ix.commits.get(c)?;
            let r = m.header.role.as_ref()?;
            let at = osis_perm::timeline::key_of(osis_perm::Point { ts: m.header.ts, node: m.header.author, commit: *c });
            Some(self.find_opened(&m.view.names, r.opens.as_ref()?, r.ends.first()?, &at)).filter(|x| !x.is_empty())
        };
        // what it names is held before it and fixed: found, it stays so
        osis_base::memo::unrecorded(find).or_else(find).unwrap_or_default()
    }

    /// Whether the path commit `c` of `t` states lets grant, in reading `tl`, and nothing that ended it since left `c`
    /// out: as far as its header says, it may have put the grants it marks.
    fn may_put(&self, tl: &osis_perm::Timeline, t: &Tid, c: &CommitId, at: &osis_perm::paths::Key) -> bool {
        let Some(m) = self.ix.commits.get(c) else { return false };
        let h = &m.header;
        let osis_commit::Paths::One(p) = &h.path else { return false };
        let hops = self.rests_on(h, t, p.to(t), p.direct);
        if !tl.lets_grant(&hops, at) {
            return false;
        }
        let needs = if tl.admin_along(&hops, at) { osis_base::Role::Admin } else { osis_base::Role::Sync };
        crate::apply::validity::stands_along(self, tl, c, h, &m.view, t, needs)
    }

    /// Whether leave `c` of `t` stands in reading `tl` (spec/commits.md §2 Basis, Opens), and whether it gives: judged by
    /// the headers held alone, and a thing's by the path it states. Two leaves of one grant both stand, and one gives.
    /// None of any other commit.
    ///
    /// Invariant: so a holder of `t` and who follows it read a leave alike, and one leave gives per grant written to
    /// a party: whoever was never granted one, or left already, adds nothing to what others must hold.
    pub(crate) fn leave(&self, tl: &osis_perm::Timeline, t: &Tid, c: &CommitId) -> Option<(bool, bool)> {
        let h = &self.ix.commits.get(c)?.header;
        let r = h.role.as_ref()?;
        r.opens.as_ref()?;
        let [actor] = r.ends.as_slice() else { return Some((false, false)) };
        let at = osis_perm::timeline::key_of(osis_perm::Point { ts: h.ts, node: h.author, commit: *c });
        let osis_commit::Paths::One(p) = &h.path else { return Some((false, false)) };
        let path = self.rests_on(h, t, p.to(t), p.direct);
        let dropped = tl.status(&osis_perm::WriteId(*c, 0)) == Some(osis_perm::paths::Status::Dropped);
        let left = self.grants_left(c);
        let Some((put, by)) = left.iter().filter(|_| !dropped && tl.admin_along(&path, &at)).find(|(k, p)| self.may_put(tl, t, p, k)) else { return Some((false, false)) };
        let ends = |x: &CommitId| self.ix.commits.get(x).is_some_and(|m| m.header.role.as_ref().is_some_and(|r| r.ends.contains(actor)));
        let ended = self.ix.held.writes_on(*actor, t, None).any(|x| (*put..at).contains(&osis_perm::timeline::key_of(*x)) && x.commit != *by && ends(&x.commit));
        Some((true, !ended))
    }

    /// The held leaves whose verdict (`leave`) may turn on the grants `hops`: those of their actor, and those of every
    /// thing something on which rests on one, as what they open may.
    pub(crate) fn leaves_by(&self, hops: &BTreeSet<Hop>) -> BTreeSet<CommitId> {
        let on: BTreeSet<Tid> = hops.iter().flat_map(|h| self.ix.acts.by.get(h).into_iter().flatten().map(|x| x.0).chain([h.1])).collect();
        on.iter().filter_map(|t| self.ix.acts.leaves.get(t)).flatten().copied().collect()
    }

    /// The grant that role commit `id` of header `h` rests on as a whole and that has not arrived, on the thing it
    /// is signed as or the one it writes (spec/commits.md §4 Unjudgeable): its key hop, or the grant a self-removal
    /// lowers, which a leave shows by what it opens and any other by a write of it held.
    pub(crate) fn grant_wait(&self, id: &CommitId, h: &Header) -> bool {
        let (Some(r), Some(t), osis_commit::Paths::One(p)) = (&h.role, h.aspects.first().map(|a| a.tid), &h.path) else { return false };
        let at = osis_perm::Point { ts: h.ts, node: h.author, commit: *id };
        let along = p.to(&t);
        let end = Actor::Thing(along.last().copied().unwrap_or(h.author));
        let key = h.key.map(Actor::Key);
        let itself = |a: &&Actor| **a == end || Some(**a) == key && along.is_empty() && h.author == t;
        let record = |a: &Actor, t: &Tid| self.created(t).is_some_and(|r| r.actor() == *a);
        let written = |a: &Actor, t: &Tid| record(a, t) || crate::apply::validity::grant_before(self, a, t, &at);
        let leaves = r.ends.iter().find(itself);
        let names = |r: &osis_commit::RoleHead| r.names().copied().collect::<Vec<_>>();
        match (leaves, &r.opens) {
            (Some(a), Some(o)) if !record(a, &t) => self.find_opened(&names(r), o, a, &osis_perm::timeline::key_of(at)).is_empty(),
            (Some(a), _) => !written(a, &t),
            (None, _) => key.is_some_and(|k| !written(&k, &h.author)),
        }
    }

    /// Whether held role commit `c` is a statement (spec/commits.md §2) that its thing's log leaves out: it adds nothing,
    /// and no role commit that gives names it. Invariant: else who follows the thing waits for good for what a hostile
    /// writer named, while who holds it goes by that one's keys.
    pub(crate) fn unlogged(&self, c: &CommitId) -> bool {
        let states = self.ix.said.get(c).is_some_and(|p| p.states && !p.keyed());
        states && !self.ix.read_by.get(c).into_iter().flatten().any(|y| self.ix.commits.get(y).is_some_and(|m| m.gives()))
    }

    /// The `roles.0` part of role commit `c`, where its header is held and has one.
    ///
    /// Invariant: whose grant a part not held writes is known by a mark of a secret held, or as a copy of it opened
    /// here said: never by its sender's word, as what the copy says is checked when it is taken.
    fn grants(&self, c: &CommitId) -> Option<Grants> {
        let m = self.ix.commits.get(c)?;
        let on = m.view.aspects.first()?.tid;
        let ai = m.view.aspect(&on, ROLES)?;
        let held = m.holds(ai);
        let mut of: BTreeSet<Actor> = m.header.role.iter().flat_map(|r| r.ends.iter().copied()).collect();
        match held {
            true => of.extend(self.ix.held.grant_commit(c).into_iter().flat_map(|r| r.ops.iter().map(|o| o.actor))),
            false => {
                of.extend(self.marked(c).iter());
                of.extend(self.ix.blob_parts.by().get(c).into_iter().flatten().filter_map(|b| self.ix.blob_parts.get(b)).flat_map(|r| r.grants.iter().copied()));
            }
        }
        Some(Grants { on, ai, held, of })
    }

    /// Whose grants held role commit `c` puts, by the marks its header carries of the secrets held here.
    pub(crate) fn marked(&self, c: &CommitId) -> Arc<BTreeSet<Actor>> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.marked, c, |s, c| Ok(Arc::new(s.read_marked(c)))))
    }

    pub(crate) fn read_marked(&self, c: &CommitId) -> BTreeSet<Actor> {
        let Some((m, r)) = self.ix.commits.get(c).and_then(|m| Some((m, m.header.role.as_ref()?))) else { return BTreeSet::new() };
        let Some(t) = m.view.aspects.first().map(|a| a.tid).filter(|_| !r.marks.is_empty()) else { return BTreeSet::new() };
        osis_base::costs::count("evidence: marks read", 1);
        self.ix.held.secrets_on(&t).filter(|(a, s)| r.marks.binary_search(&osis_commit::grant_mark(s, &m.header.blind, a)).is_ok()).map(|x| x.0).collect()
    }

    /// Whether something on `t`, of a kind in `by`, rests on a grant role commit `c` writes, and the part of `c`
    /// that writes it: its index and whether it is held.
    pub(crate) fn shown_on(&self, t: &Tid, by: &[By], c: &CommitId) -> Option<(usize, bool)> {
        let g = self.grants(c)?;
        g.of.iter().any(|a| by.iter().any(|b| self.ix.acts.on.contains(t, &((*a, g.on), *b)))).then_some((g.ai, g.held))
    }

    /// The things something on which rests on a grant that role commit `c` writes, each with what kind.
    pub(crate) fn shown_at(&self, c: &CommitId) -> BTreeSet<(Tid, By)> {
        let Some(g) = self.grants(c) else { return BTreeSet::new() };
        g.of.iter().filter_map(|a| self.ix.acts.by.get(&(*a, g.on))).flatten().copied().collect()
    }

    /// The things whose records the paths of what is on `t`, of the kinds in `by`, are judged by, with those up their
    /// chains, but for `t`'s own chain: that has a log, which brings them (spec/sync-judgement.md §2 Logs).
    ///
    /// Invariant: whoever a path runs through may be shown by nothing else, its grants held as headers. The records
    /// of `t`'s chain would come ahead of their logs, and let this node judge `t` before it can tell who else holds it:
    /// it would share `t` with none of them.
    pub(crate) fn records_on(&self, t: &Tid, by: &[By]) -> BTreeSet<Tid> {
        let chain = |x: &Tid| std::iter::successors(self.mint_admin(x), |m| self.mint_admin(m));
        let own: BTreeSet<Tid> = chain(t).chain([*t]).collect();
        let hops = self.ix.acts.on.get(t).into_iter().flatten().filter(|x| by.contains(&x.1)).flat_map(|((a, x), _)| a.thing().into_iter().chain([*x]));
        let on: BTreeSet<Tid> = hops.filter(|x| !x.is_public()).collect();
        on.iter().flat_map(|x| chain(x).chain([*x])).filter(|x| !own.contains(x)).collect()
    }

    /// Whether what `a` is granted is, or was, this node's: it acts as `a`, or a write it holds names it, or an actor so
    /// its own, on `a`. A grant it lost says how it was lost, to itself and to those it tells (spec/sync-opens.md §6).
    pub(super) fn its_own(&self, a: &Actor) -> bool {
        let (mut seen, mut go) = (BTreeSet::from([*a]), vec![*a]);
        while let Some(a) = go.pop() {
            if a == Actor::PUBLIC || self.acts_as(&a) || a.thing().is_some_and(|t| self.role_there(&t).is_some()) {
                return true;
            }
            go.extend(a.thing().filter(|t| !t.is_public()).iter().flat_map(|t| self.ix.held.actors_of(t)).filter(|x| seen.insert(**x)).copied());
        }
        false
    }

    /// Whether a node keeps the `roles.0` part of held role commit `c`: it holds or wants its thing, the grant is one it
    /// has its own roles by, or something held or pending here rests on it.
    fn keeps_grants(&self, c: &CommitId) -> bool {
        // one wanted has its roster come in the passes under way, and gives a role by it or is none of this node's
        self.grants(c).is_none_or(|g| !g.held || self.keeps(&g.on, &g.of) || self.brings_logs(&g.on) && !self.flights.none() || self.ix.acts.came.get(c).is_some_and(|s| !self.flights.over(s)))
    }

    /// Whether the `roles.0` part of a copy of role commit `h` held here without it, which carries `parts`, is one this
    /// node would keep.
    pub(crate) fn takes_grants(&self, h: &Header, id: &CommitId, parts: &[osis_commit::Part]) -> bool {
        h.aspects.first().is_some_and(|a| self.keeps(&a.tid, &said(self, h, id, parts)))
    }

    /// `keeps_grants` of a commit on `on` writing the grants of `of`.
    fn keeps(&self, on: &Tid, of: &BTreeSet<Actor>) -> bool {
        let cl = &self.ix.closure;
        if cl.holds(on) || self.followed.contains(on) || cl.left().contains_key(on) || crate::retention::forget::is_copy(self, on) || self.ix.needed.since(on).is_some() || crate::waits::held::waits_on(self, on) {
            return true;
        }
        // what gives this node its own roles, through an actor it does not hold; and what judges a thing it holds, or
        // whose log it follows
        let rests = |a: &Actor| self.ix.acts.by.get(&(*a, *on)).into_iter().flatten().any(|(t, by)| !matches!(by, By::States | By::Body) || cl.holds(t) || cl.left().contains_key(t));
        of.iter().any(|a| self.its_own(a) || rests(a))
    }
}

impl Core {
    /// Commit `id`, held as `m` (`None`: no more), rests on what its path states.
    pub(crate) fn note_rests(&mut self, id: &CommitId, m: Option<&Meta>) {
        let was = self.ix.acts.of.get(&(*id, false)).cloned();
        let now = m.map(|m| self.st.rests_by(id, m, was.as_ref())).unwrap_or_default();
        if let Some(t) = now.first().or_else(|| was.as_ref()?.first()).map(|x| x.0) {
            match m.is_some_and(|m| m.header.role.as_ref().is_some_and(|r| r.opens.is_some())) {
                true => drop(self.st.ix.acts.leaves.insert(t, *id)),
                false => drop(self.st.ix.acts.leaves.remove(&t, id)),
            }
        }
        self.st.ix.acts.set(&(*id, false), now);
        if m.is_none() {
            self.st.ix.acts.came.remove(id);
        }
    }

    /// Changes held commit `id`'s meta in place by `f`: what it rests on and what it names follow whether it gives.
    pub(crate) fn change_meta(&mut self, id: &CommitId, f: impl FnOnce(&mut Meta)) {
        let gave = self.ix.commits.get(id).map(Meta::parts_give);
        self.ix.commits.update(id, f);
        let m = self.ix.commits.get(id).cloned();
        self.note_rests(id, m.as_ref());
        if let Some(m) = m.filter(|m| gave != Some(m.parts_give())) {
            self.judge_gives(m.view.names.iter().copied());
        }
    }

    /// The `roles.0` part of role commit `id`, on `t`, came.
    pub(crate) fn note_grants_came(&mut self, id: &CommitId, t: &Tid) {
        if !self.ix.closure.holds(t) {
            let since = self.st.flights.since_arrival(self.place);
            self.st.ix.acts.came.insert(*id, since);
        }
    }

    /// The record of `t` came: the paths through `t` and to it are read by it.
    pub(crate) fn note_record_paths(&mut self, t: &Tid) {
        for c in self.on_thing(t).collect::<Vec<_>>() {
            self.st.ix.acts.set(&(c, false), Rests::default());
            let m = self.ix.commits.get(&c).cloned();
            self.note_rests(&c, m.as_ref());
        }
    }

    /// Copy `id` of header `h`, its paths `stated`, pends (`None`: no more): what it awaits may be a grant it rests
    /// on.
    pub(crate) fn note_waits(&mut self, id: &CommitId, waits: Option<Vec<(Tid, Vec<Hop>)>>) {
        let now = waits.into_iter().flatten().map(|(t, hs)| (t, By::Waits, hs)).collect();
        self.st.ix.acts.set(&(*id, true), Arc::new(now));
    }
}

/// What pending copy `copy` rests on, as far as its paths and the records here tell.
pub(crate) fn rests_pending(st: &State, copy: &osis_commit::CommitBlob) -> Vec<(Tid, Vec<Hop>)> {
    let path = |t: &Tid| if let Some(osis_commit::ThingPath::Known(p)) = copy.path(t) { Some((p.to(t).to_vec(), p.direct)) } else { None };
    copy.header.things().into_iter().filter_map(|t| path(&t).map(|(along, direct)| (t, st.rests_on(&copy.header, &t, &along, direct)))).collect()
}

/// The table of which grant parts stay (`State::keeps_grants`), its subjects the held commits.
pub(crate) type Table = Verdicts<CommitId, bool>;

/// Its place in the fixed order (`memo::Verdicts`): after what is needed is judged.
const STRATUM: u8 = 5;

pub(crate) fn table(st: &State) -> Table {
    Verdicts::new("evidence: grant parts kept", STRATUM, st.ix.commits.feed(), st.ix.commits.removals())
}

/// Drops each grant part nothing here rests on any more.
///
/// Invariant: so who acted on a thing once is shown to those who hold nothing it did there no longer than they hold
/// it, and a peer's copies of grants nothing rests on fill nothing.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    sure(Cutoff::refresh_in(&mut &tx.core.st, |s| &s.keys.marked, |s, c| Ok(Arc::new(s.read_marked(c)))));
    let Some(mut t) = tx.core.tables.evidence.take() else { return Ok(()) };
    let role = |tx: &mut Tx<'_>, c: &CommitId| tx.core.ix.commits.get(c).is_some_and(|m| m.view.kind.is_role());
    let due = t.due(tx, role, |tx, c| tx.core.st.keeps_grants(c), |_, _, keeps| *keeps);
    tx.core.tables.evidence = Some(t);
    for c in due {
        osis_base::costs::count("evidence: grant parts dropped", 1);
        tx.core.ix.acts.came.remove(&c);
        crate::retention::forget::grants(tx, &c)?;
    }
    Ok(())
}

/// Whose grants the `roles.0` part among `parts` of role commit `id` writes, where its thing is not held: noted with
/// the blob it came in, so a part let go is taken again once something rests on one of them.
pub(crate) fn said(st: &State, h: &Header, id: &CommitId, parts: &[osis_commit::Part]) -> BTreeSet<Actor> {
    let of = |p: &&osis_commit::Part| h.aspects.get(p.ai).is_some_and(|a| a.ak.as_str() == ROLES && !st.ix.closure.holds(&a.tid));
    let Some(p) = parts.iter().find(of).filter(|_| h.role.is_some()) else { return BTreeSet::new() };
    let Some(r) = h.aspects.get(p.ai).and_then(|a| st.created(&a.tid)) else { return BTreeSet::new() };
    let d = osis_commit::verify_part(h, id, p, &osis_crypto::dedup_secret(r.nonce()), &mut osis_crdt::Interner::new(), None);
    d.map(|d| crate::apply::validity::PermParts::of(h, &[(p.ai, d)]).grants.iter().flat_map(|g| g.1.iter().filter_map(|e| e.1)).collect()).unwrap_or_default()
}
