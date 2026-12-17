//! What a role or content commit rests on, and whom a role commit's grants show (spec/validity.md §3 Evidence;
//! spec/sync-judgement.md §2 Evidence): the one rule by which a unit carries the `roles.0` part of a grant write,
//! a node that does not hold its thing keeps it, and one it lacks is asked for.
//!
//! Principle: a grant is shown where it is used. A commit on a thing T rests on the grants of the path it states
//! for T (and a finalize on the grant it ends), so T's units show who writes those grants and nobody else's;
//! everywhere else a role commit is its header, which marks whom it grants for those shown one of their grants.

use crate::apply::validity::{Along, Place, finalized, grant_before, leaver, may_put, place, key_signing};
use crate::engine::{Core, Meta, State, Tx};
use crate::engine::maps::{JMap, JSetMap};
use crate::error::Result;
use crate::keys::read::{stands, sure};
use osis_base::memo::{Cutoff, Verdicts};
use osis_base::{Actor, CommitId, Tid};
use osis_commit::retention::ROLES;
use osis_commit::Header;
use osis_blob::Along as Signed;
use std::collections::BTreeSet;
use std::sync::Arc;

/// A grant: its actor and the thing it is on.
pub(crate) type Hop = (Actor, Tid);

/// A stamp borne under a thing's units: its `Along::id`, its path, and the grants that rest it (none: a record awaited).
type StampRests = ([u8; 32], Arc<Signed>, Option<Vec<Hop>>);

/// What kind of commit rests on a grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum By {
    /// A held role commit that gives: every unit of its thing carries it, its log too.
    Role,
    /// Content whose body is held: the units of its thing carry it for their readers.
    Body,
    /// A stamp an entry of its thing's units bears, held or shown (sync's rows): those units carry it as role
    /// entries, a blind store's too (spec/sync-judgement.md §2 Evidence).
    Stamp,
    /// A held role commit that gives nothing as read now, which a grant part not held may be why of.
    Idle,
    /// A pending commit, or a part of a held one that waits.
    Waits,
}

impl By {
    /// What a reader of a thing judges on it.
    pub(crate) const READERS: [By; 2] = [By::Role, By::Body];
}

/// What one commit rests on, per thing it writes.
pub(crate) type Rests = Arc<Vec<(Tid, By, Vec<Hop>)>>;

/// Per thing a commit writes, how far the path it states for it can be judged.
pub(crate) type Cuts = Vec<(Tid, Along)>;

crate::engine::group::indexes! {
/// Which grants the commits held and pending on each thing rest on, kept by edits: a commit stating a path another
/// states moves nothing.
pub struct Acts {
    /// Per commit, as held and, apart, as a copy of it waits.
    of: JMap<(CommitId, bool), Rests> = apart,
    counts: JMap<(Tid, Hop, By), u32> = apart,
    /// Per held commit no part of which is valid, how far each path it states can be judged, where not whole (`cut`).
    cuts: JMap<CommitId, Arc<Cuts>> = apart,
    /// The grant parts that came on things not held, each with when it is judged (`retention::needed::Since`): the
    /// entries a unit judges come ahead of what rests on them.
    came: JMap<CommitId, crate::retention::needed::Since> = session,
    on: JSetMap<Tid, (Hop, By)> = apart,
    /// The leaves held of each thing.
    leaves: JSetMap<Tid, CommitId>,
    by: JSetMap<Hop, (Tid, By)> = apart,
    /// Per thing, the stamps its units' entries bear, by `Along::id`, each with the grants its path rests on: none
    /// where a record on the way is not held yet. As sync's rows gave them, so this run's alone.
    stamps: JMap<Tid, Arc<Vec<StampRests>>> = session,
    stamp_by: JSetMap<Hop, Tid> = session,
    /// The things whose stamps wait for the record of each thing named.
    stamp_waits: JSetMap<Tid, Tid> = session,
    /// Per thing, the role commits of other things opened under its units that pend here, each with the thing it
    /// is on, and the things each was opened under: what reach reads of them (spec/sync-judgement.md §2 Logs, Reach).
    pub(crate) opened: JSetMap<Tid, (CommitId, Tid)> = session,
    /// The same the other way: per thing a commit is on, the commit and the thing it was opened under.
    pub(crate) opened_at: JSetMap<Tid, (CommitId, Tid)> = session,
    opened_of: JSetMap<CommitId, Tid> = session,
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
    /// `grants_stated`, as far as `far` says the path is judged. One that ends on the way gives nothing whatever follows:
    /// its header says all, and is taken by the grant of the key that signs it.
    ///
    /// Invariant: so whoever states a path it has no role along is neither shown the rest of it nor has others shown.
    fn rests_on(&self, h: &Header, t: &Tid, along: &[Tid], direct: osis_base::format::PathMarks, far: Along) -> Vec<Hop> {
        let n = match far {
            Along::Whole => return self.grants_stated(h, t, along, direct),
            Along::Grant(n) if n > along.len() => return self.grants_stated(h, t, along, direct),
            Along::Ends(_) => 0,
            Along::Grant(n) | Along::Record(n, _) => n,
        };
        let record = |t: &Tid| self.created(t).cloned();
        let mint = crate::apply::validity::chains([h.author, *t].into_iter().chain(along.iter().copied()), &record);
        key_signing(self, h).map(|key| crate::apply::validity::hops_to(&mint, key, h.author, along, direct, n)).unwrap_or_default()
    }

    /// How far the path commit `id` of header `h` states for `t` can be judged.
    fn path_judged(&self, h: &Header, id: &CommitId, t: &Tid, along: &[Tid], direct: osis_base::format::PathMarks) -> Along {
        let p = osis_perm::Point { ts: h.ts, node: h.author, commit: *id };
        let role = h.role.is_some();
        let at = if role { Place::Write(p, None) } else { Place::Start(p) };
        crate::apply::validity::path_judged(self, h.author, h.key, along, direct, t, role, leaver(self, h, t, along).is_some(), at, &|t| self.created(t).cloned())
    }

    /// `Acts::cuts` of held commit `c`: none where a part of it other than a grant write is valid, as its path gives
    /// then; nor of a header alone on a thing this node does not hold, which its log shows by what it rests on.
    ///
    /// Invariant: a grant write's part reads valid whatever its path (the timeline judges it), so it says nothing of
    /// where the path ends: else one signed along a path through an actor its author was removed from rests on that
    /// actor's grants, and who holds the actor shows them with it.
    fn cut(&self, c: &CommitId) -> Arc<Cuts> {
        let Some(m) = self.ix.commits.get(c) else { return Arc::default() };
        let valid = m.view.aspects.iter().zip(m.valid()).any(|(a, v)| *v && !crate::apply::validity::grant_ak(a.ak.as_str()));
        if m.valid().is_empty() || valid || m.header.role.as_ref().is_some_and(|r| r.opens.is_some()) {
            return Arc::default();
        }
        let parts = (0..m.parts()).any(|ai| m.holds(ai));
        let on = m.header.things().into_iter().filter(|t| parts || self.ix.closure.holds(t));
        let far = |t: Tid| crate::apply::validity::stated(&m.header, &m.view, &t).map(|(along, direct, _)| (t, self.path_judged(&m.header, c, &t, &along, direct)));
        Arc::new(on.filter_map(far).filter(|x| x.1 != Along::Whole).collect())
    }

    fn far(&self, c: &CommitId, t: &Tid) -> Along {
        self.ix.acts.cuts.get(c).and_then(|x| x.iter().find(|x| x.0 == *t)).map_or(Along::Whole, |x| x.1)
    }

    /// Whether the path held commit `c` states for `t` gives nothing on the way there: it goes as its header alone.
    pub(crate) fn path_ends(&self, c: &CommitId, t: &Tid) -> bool {
        matches!(self.far(c, t), Along::Ends(_))
    }

    /// The grants that what commit `h` writes on `t` along `along` rests on (spec/validity.md §3): those of its
    /// path, and the grant a finalize ends, which its `until` judges. Whom another end ends is no evidence: a
    /// removed party is its ID and nothing else.
    fn grants_stated(&self, h: &Header, t: &Tid, along: &[Tid], direct: osis_base::format::PathMarks) -> Vec<Hop> {
        let record = |t: &Tid| self.created(t).cloned();
        let mint = crate::apply::validity::chains([h.author, *t].into_iter().chain(along.iter().copied()), &record);
        let (key, leaves) = (key_signing(self, h), leaver(self, h, t, along));
        let no_key = osis_base::KeyActorId([0; 32]);
        let mut out = osis_perm::paths::hops(&mint, key.unwrap_or(no_key), h.author, along, direct, *t, leaves, h.role.is_some());
        out.retain(|x| x.0 != Actor::Key(no_key));
        // a leave is judged by what it opens and shows nobody what its actor held (spec/commits.md §2 Opens); one
        // that leaves itself a grant is judged by that grant
        let lowered = leaves.filter(|_| h.role.as_ref().is_some_and(|r| r.opens.is_none()));
        out.extend(finalized(self, h, t).chain(lowered).map(|a| (a, *t)));
        out.sort();
        out.dedup();
        out
    }

    /// What held commit `m` rests on now.
    fn rests_by(&self, id: &CommitId, m: &Meta, was: Option<&Rests>) -> Rests {
        let role = m.view.kind.is_role();
        let live = |t: &Tid| m.view.aspects.iter().enumerate().any(|(ai, a)| a.tid == *t && m.holds(ai));
        let by = |t: &Tid| match role {
            true => Some(if !m.gives() { By::Idle } else { By::Role }),
            false => live(t).then_some(By::Body),
        };
        let mut out = Vec::new();
        for t in m.header.things() {
            let Some(by) = by(&t) else { continue };
            let far = self.far(id, &t);
            // a path is fixed by the header and the records it names: read once, while it is judged whole
            let hops = match was.and_then(|w| w.iter().find(|x| x.0 == t)).filter(|_| m.view.paths.is_none()) {
                Some(x) => x.2.clone(),
                None => match crate::apply::validity::stated(&m.header, &m.view, &t) {
                    Some((along, direct, _)) => self.rests_on(&m.header, &t, &along, direct, far),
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
            let key = place(&m.header, &c);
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
            let at = place(&m.header, c);
            Some(self.find_opened(&m.view.names, r.opens.as_ref()?, r.ends.first()?, &at)).filter(|x| !x.is_empty())
        };
        // what it names is held before it and fixed: found, it stays so
        osis_base::memo::unrecorded(find).or_else(find).unwrap_or_default()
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
        let at = place(h, c);
        let osis_commit::Paths::One(p) = &h.path else { return Some((false, false)) };
        let path = self.grants_stated(h, t, p.to(t), p.direct);
        let dropped = tl.status(&osis_perm::WriteId(*c, 0)) == Some(osis_perm::paths::Status::Dropped);
        let left = self.grants_left(c);
        let Some((put, by)) = left.iter().filter(|_| !dropped && tl.admin_along(&path, &at)).find(|(_, p)| self.ix.commits.get(p).is_some_and(|m| may_put(self, tl, p, m, t))) else { return Some((false, false)) };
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
        let record = |a: &Actor, t: &Tid| self.created(t).is_some_and(|r| r.actor() == *a);
        let written = |a: &Actor, t: &Tid| record(a, t) || grant_before(self, a, t, &at);
        match (leaver(self, h, &t, p.to(&t)), &r.opens) {
            (Some(a), Some(o)) if !record(&a, &t) => self.find_opened(&r.names().copied().collect::<Vec<_>>(), o, &a, &place(h, id)).is_empty(),
            (Some(a), _) => !written(&a, &t),
            (None, _) => h.key.is_some_and(|k| !written(&Actor::Key(k), &h.author)),
        }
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
        self.ix.held.secrets_on(&t).filter(|(a, s)| r.marks.binary_search(&osis_commit::grant_mark(&osis_commit::mark_secret(s), &m.header.blind, a)).is_ok()).map(|x| x.0).collect()
    }

    /// Whether something on `t`, of a kind in `by`, rests on a grant role commit `c` writes, and the part of `c`
    /// that writes it: its index and whether it is held.
    pub(crate) fn shown_on(&self, t: &Tid, by: &[By], c: &CommitId) -> Option<(usize, bool)> {
        let g = self.grants(c)?;
        let stamps = || by.contains(&By::Stamp) && g.of.iter().any(|a| self.ix.acts.stamp_by.contains(&(*a, g.on), t));
        (g.of.iter().any(|a| by.iter().any(|b| self.ix.acts.on.contains(t, &((*a, g.on), *b)))) || stamps()).then_some((g.ai, g.held))
    }

    /// The actors whose boxes at a key of `t` decide, in a reading held here, a side of a fork among them, that the
    /// key does not count or cannot be judged yet, or that it wrongly marks closed (spec/sync-judgement.md §2 Logs):
    /// `t`'s log shows their grants, so that who follows `t` names their boxes, follows their logs and counts `t`'s
    /// keys as a holder does.
    pub(crate) fn divides(&self, t: &Tid) -> Arc<BTreeSet<Actor>> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.divides, t, |s, t| Ok(Arc::new(s.read_divides(t)))))
    }

    /// The `roles.0` part of role commit `c`, as `shown_on` gives it, where it is held and writes the grant of an actor
    /// that divides the keys of its thing.
    pub(super) fn divides_shown(&self, c: &CommitId) -> Option<(usize, bool)> {
        let g = self.grants(c).filter(|g| g.held)?;
        self.divides(&g.on).iter().any(|a| g.of.contains(a)).then_some((g.ai, true))
    }

    /// Whether a box of `t`'s keys to one of `of` is sealed to a key not heard of while the log of its actor may still
    /// bring it: whether the box divides them shows then.
    fn may_divide(&self, t: &Tid, of: &BTreeSet<Actor>) -> bool {
        self.own_boxes(t).into_iter().any(|(m, to)| of.contains(&Actor::Thing(m)) && !self.complete_pass(&m) && { let k = self.thing_keys(&m); to.iter().any(|j| stands(&k, j) && !k.records.contains_key(j)) })
    }

    /// The things that read `t`, directly or through others, by the rosters held.
    pub(crate) fn read_through(&self, t: &Tid) -> Arc<BTreeSet<Tid>> {
        sure(Cutoff::get_in(&mut &*self, |s| &s.keys.reach, t, |s, t| Ok(Arc::new(s.reached_from([*t])))))
    }

    /// The grants that what is on `t` rests on, each with what kind rests on it.
    pub(super) fn acts_on(&self, t: &Tid) -> Vec<(Hop, By)> {
        let stamps = self.stamp_hops(t).into_iter().map(|h| (h, By::Stamp));
        self.ix.acts.on.get(t).into_iter().flatten().copied().chain(stamps).collect()
    }

    /// The grants the stamps borne under `t`'s units rest on.
    fn stamp_hops(&self, t: &Tid) -> BTreeSet<Hop> {
        self.ix.acts.stamps.get(t).into_iter().flat_map(|x| x.iter()).flat_map(|x| x.2.iter().flatten()).copied().collect()
    }

    /// The grants a stamp signed along `by` on `t` rests on (spec/validity.md §3 Of a signature): those of a commit
    /// stating its path. None while a record on the way is not held.
    fn stamp_rests(&self, t: &Tid, by: &Signed) -> std::result::Result<Vec<Hop>, BTreeSet<Tid>> {
        let path = by.path.to(t);
        let lacks: BTreeSet<Tid> = path.iter().chain([&by.author, t]).filter(|x| self.created(x).is_none()).copied().collect();
        if !lacks.is_empty() {
            return Err(lacks);
        }
        let record = |t: &Tid| self.created(t).cloned();
        let mint = crate::apply::validity::chains([by.author, *t].into_iter().chain(path.iter().copied()), &record);
        let key = by.key.or_else(|| self.created(&by.author)?.key_actor().map(|k| k.id()));
        let Some(key) = key else { return Err(BTreeSet::from([by.author])) };
        let mut out = osis_perm::paths::hops(&mint, key, by.author, path, by.path.direct, *t, None, false);
        out.sort();
        out.dedup();
        Ok(out)
    }

    /// The grants held commit `c` rests on.
    pub(crate) fn rests_of_commit(&self, c: &CommitId) -> BTreeSet<Hop> {
        self.ix.acts.of.get(&(*c, false)).into_iter().flat_map(|r| r.iter()).flat_map(|x| &x.2).copied().collect()
    }

    /// The things whose rings a grant to one of `of` on `on` lies on (spec/keys.md §6 Left out): each is read by `on`, and
    /// reads one of `of` or is it. Read without the grant itself, as one not held yet is asked for by it. Only a thing
    /// that reaches `on`: its readers are served the log of no other actor, so they have no key of it to box to.
    pub(crate) fn rings(&self, on: &Tid, of: &BTreeSet<Actor>) -> BTreeSet<Tid> {
        let reads: BTreeSet<Tid> = of.iter().filter_map(Actor::thing).filter(|a| !a.is_public() && a != on).flat_map(|a| self.read_through(&a).iter().copied().chain([a]).collect::<Vec<_>>()).collect();
        reads.into_iter().filter(|x| x != on && self.read_through(x).contains(on)).collect()
    }

    /// The things on whose rings role commit `c` writes a grant.
    pub(crate) fn rings_of(&self, c: &CommitId) -> BTreeSet<Tid> {
        self.grants(c).map(|g| self.rings(&g.on, &g.of)).unwrap_or_default()
    }

    /// The `roles.0` part of role commit `c`, as `shown_on` gives it, where it writes a grant on a ring through `x`, on
    /// another thing (spec/sync-judgement.md §2 Evidence).
    ///
    /// Invariant: so a writer of `x` that holds no other thing of the ring names the boxes its keys lead back by, and
    /// boxes none whose current keys a party removed from `x` still opens.
    pub(crate) fn ring_shown(&self, x: &Tid, c: &CommitId) -> Option<(usize, bool)> {
        let g = self.grants(c)?;
        self.rings(&g.on, &g.of).contains(x).then_some((g.ai, g.held))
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
        let acts = self.acts_on(t);
        let hops = acts.iter().filter(|x| by.contains(&x.1)).flat_map(|((a, x), _)| a.thing().into_iter().chain([*x]));
        let on: BTreeSet<Tid> = hops.filter(|x| !x.is_public()).collect();
        let chain = |x: &Tid| std::iter::successors(self.mint_admin(x), |m| self.mint_admin(m));
        let own: BTreeSet<Tid> = chain(t).chain([*t]).collect();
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

    /// Whether a node keeps the `roles.0` part of held role commit `c`: it holds or wants its thing or is not done with it, the
    /// part came in a pass under way, the grant is one it has its own roles by, something held or pending rests on it, or a
    /// peer showed it of itself on a connection up.
    fn keeps_grants(&self, c: &CommitId) -> bool {
        self.shown_grants.contains_key(c) || self.grants(c).is_none_or(|g| !g.held || self.keeps(&g.on, &g.of) || self.ix.acts.came.get(c).is_some_and(|s| !self.flights.over(s)))
    }

    /// Whether the `roles.0` part of a copy of role commit `h` held here without it, which carries `parts`, is one this
    /// node would keep.
    pub(crate) fn takes_grants(&self, h: &Header, id: &CommitId, parts: &[osis_commit::Part]) -> bool {
        self.shown_grants.contains_key(id) || h.aspects.first().is_some_and(|a| self.keeps(&a.tid, &said(self, h, id, parts)))
    }

    /// `keeps_grants` of a commit on `on` writing the grants of `of`.
    fn keeps(&self, on: &Tid, of: &BTreeSet<Actor>) -> bool {
        let cl = &self.ix.closure;
        if cl.holds(on) || self.followed.contains(on) || cl.left().contains_key(on) || crate::retention::forget::is_copy(self, on) || self.ix.needed.since(on).is_some() || crate::waits::held::waits_on(self, on) {
            return true;
        }
        // Invariant (spec/sync-set.md §2): the roster of a thing wanted, and of an actor wanted for what it gives, stays
        // until it shows the node a role of its own, held or ended: the actors it names are what the node asks for
        // next, in a later pass, and one that gives it a role there is found by no other way. A grant it lost names
        // its own actor, so a removed node keeps none of it.
        if (cl.wants(on) || self.on_way(on)) && !self.had_by(on) {
            return true;
        }
        // what gives this node its own roles, through an actor it does not hold; and what judges a thing it holds, or
        // whose log it follows
        let rests = |a: &Actor| self.ix.acts.by.get(&(*a, *on)).into_iter().flatten().any(|(t, by)| *by != By::Body || cl.holds(t) || cl.left().contains_key(t)) || self.ix.acts.stamp_by.get(&(*a, *on)).is_some_and(|x| !x.is_empty());
        // the grants on a ring through a thing it reads are of actors it reads, so its own
        of.iter().any(|a| self.its_own(a) || rests(a) || self.divides(on).contains(a)) || self.may_divide(on, of)
    }
}

impl Core {
    /// Role commit `id` of thing `on` was opened under a unit of `t` and pends here.
    pub(crate) fn note_opened_under(&mut self, t: &Tid, id: &CommitId, on: &Tid) {
        self.st.ix.acts.opened.insert(*t, (*id, *on));
        self.st.ix.acts.opened_at.insert(*on, (*id, *t));
        self.st.ix.acts.opened_of.insert(*id, *t);
    }

    /// Commit `id` is neither held nor pending here: what was opened of it under other things' units goes.
    pub(crate) fn forget_opened_under(&mut self, id: &CommitId) {
        let under: Vec<Tid> = self.st.ix.acts.opened_of.get(id).into_iter().flatten().copied().collect();
        for t in under {
            let of: Vec<(CommitId, Tid)> = self.st.ix.acts.opened.get(&t).into_iter().flatten().filter(|x| x.0 == *id).copied().collect();
            for x in &of {
                self.st.ix.acts.opened.remove(&t, x);
                self.st.ix.acts.opened_at.remove(&x.1, &(*id, t));
            }
            self.st.ix.acts.opened_of.remove(id, &t);
        }
    }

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
            self.st.ix.acts.cuts.remove(id);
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

    /// The stamps borne under `t`'s units are `by` (`Engine::set_stamped`), each judged by what its path rests on.
    pub(crate) fn note_stamps(&mut self, t: &Tid, by: &[Arc<Signed>]) {
        let was = self.ix.acts.stamps.get(t).cloned().unwrap_or_default();
        let mut now: Vec<StampRests> = Vec::new();
        for a in by {
            let id = a.id();
            if now.iter().any(|x| x.0 == id) {
                continue;
            }
            let rests = match was.iter().find(|x| x.0 == id && x.2.is_some()) {
                Some(x) => x.2.clone(),
                None => match self.st.stamp_rests(t, a) {
                    Ok(h) => Some(h),
                    Err(lacks) => {
                        for x in lacks {
                            self.st.ix.acts.stamp_waits.insert(x, *t);
                        }
                        None
                    }
                },
            };
            now.push((id, a.clone(), rests));
        }
        let hops = |v: &[StampRests]| v.iter().flat_map(|x| x.2.iter().flatten()).copied().collect::<BTreeSet<Hop>>();
        let (old, new) = (hops(&was), hops(&now));
        for h in old.difference(&new) {
            self.st.ix.acts.stamp_by.remove(h, t);
        }
        for h in new.difference(&old) {
            self.st.ix.acts.stamp_by.insert(*h, *t);
        }
        match now.is_empty() {
            true => drop(self.st.ix.acts.stamps.remove(t)),
            false => drop(self.st.ix.acts.stamps.insert(*t, Arc::new(now))),
        }
    }

    /// The record of `t` came: the paths through `t` and to it are read by it.
    pub(crate) fn note_record_paths(&mut self, t: &Tid) {
        let waits: Vec<Tid> = self.ix.acts.stamp_waits.get(t).into_iter().flatten().copied().collect();
        for x in waits {
            self.st.ix.acts.stamp_waits.remove(t, &x);
            let by: Vec<Arc<Signed>> = self.ix.acts.stamps.get(&x).into_iter().flat_map(|v| v.iter()).map(|v| v.1.clone()).collect();
            self.note_stamps(&x, &by);
        }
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
    let id = copy.id();
    // one that waits asks for its whole path: the log of an actor on it is found by the grants past that actor
    let far = |t: &Tid, along: &[Tid], direct| match st.path_judged(&copy.header, &id, t, along, direct) {
        Along::Ends(n) => Along::Ends(n),
        _ => Along::Whole,
    };
    let path = |t: &Tid| if let Some(osis_commit::ThingPath::Known(p)) = copy.path(t) { Some((p.to(t).to_vec(), p.direct)) } else { None };
    copy.header.things().into_iter().filter_map(|t| path(&t).map(|(along, direct)| (t, st.rests_on(&copy.header, &t, &along, direct, far(&t, &along, direct))))).collect()
}

/// The table of how far the paths held commits state can be judged (`State::cut`), its subjects the held commits.
pub(crate) type CutTable = Verdicts<CommitId, Arc<Cuts>>;

pub(crate) fn cut_table(st: &State) -> CutTable {
    Verdicts::new("evidence: paths judged", crate::apply::validity::STRATUM, st.ix.commits.feed(), st.ix.commits.removals())
}

/// Brings what each held commit rests on into line with how far its paths are judged: the commits where that moved.
pub(crate) fn settle_cuts(tx: &mut Tx<'_>) -> Vec<CommitId> {
    let Some(mut t) = tx.core.tables.cuts.take() else { return Vec::new() };
    let now = |tx: &mut Tx<'_>, c: &CommitId| tx.core.ix.acts.cuts.get(c).cloned().unwrap_or_default();
    let due = t.due(tx, |tx, c| tx.core.ix.commits.get(c).is_some(), |tx, c| tx.core.st.cut(c), |tx, c, v| now(tx, c) == *v);
    let news: Vec<(CommitId, Arc<Cuts>)> = due.into_iter().filter_map(|c| Some((c, t.verdict(&c)?))).collect();
    tx.core.tables.cuts = Some(t);
    for (c, cuts) in &news {
        match cuts.is_empty() {
            true => drop(tx.core.st.ix.acts.cuts.remove(c)),
            false => drop(tx.core.st.ix.acts.cuts.insert(*c, cuts.clone())),
        }
        tx.core.st.ix.acts.set(&(*c, false), Rests::default());
        let m = tx.core.ix.commits.get(c).cloned();
        tx.core.note_rests(c, m.as_ref());
    }
    news.into_iter().map(|x| x.0).collect()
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
