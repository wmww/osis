//! What the roster says between two nodes (spec/sync-opens.md, spec/sync-store.md §3-§4): the key actors this node
//! proves, the role a peer's give it on a thing, the role commits shown for a role given or ended, and the path a stamp
//! or a delete is judged along.
//!
//! Invariant: a role is read from the grants this node holds of the thing asked of, never from the peer's
//! word. What a peer shows is taken as any role commit is, so it moves a role only by what the walk makes of
//! it here.

use crate::Engine;
use crate::closure::Class;
use crate::engine::State;
use crate::error::Result;
use crate::sync::{Holding, Proved, Unit, UnitKind};
use osis_base::{Actor, CommitId, CreationRecord, KeyActorId, Role, Tid};
use osis_blob::{Along, Certificates, Stamp};
use osis_crypto::{KeyActor, SigningSecret, VerifyingKey};
use osis_perm::{At, Grant, Need};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A key actor this node proves (spec/sync-opens.md §2 Proof), with its node thing's record for its node's own.
#[derive(Clone)]
pub struct Prover {
    pub key: KeyActor,
    pub record: Option<CreationRecord>,
}

/// By what a peer has a role on a thing here.
///
/// Invariant: a role is had in one reading. What one reading gives a peer on an actor says nothing of another's
/// grants to that actor, so a role on a thing that sides judge is the peer's own, and stands for no actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum By {
    /// An actor it counts as, in this node's own reading.
    Actor(Actor),
    /// This thing, which forks reach: the greatest role a reading of it gives the peer, each judged whole.
    Sides(Tid),
}

impl By {
    /// Its kind and the ID it is of, as what keeps one writes it.
    pub fn parts(&self) -> (u8, &[u8]) {
        match self {
            By::Actor(Actor::Thing(t)) => (0, t.as_bytes()),
            By::Actor(Actor::Key(k)) => (1, &k.0),
            By::Sides(t) => (2, t.as_bytes()),
        }
    }
}

/// What a peer is served as, and what a thing is served to (`Engine::peer_actors`, `Engine::served`): the peer's
/// role is the greatest of the lesser of the two at one `By`.
pub type Roles = BTreeMap<By, Role>;

/// Whom a stamp or a delete is signed as.
#[derive(Clone)]
pub struct SignsAs {
    pub by: Arc<Along>,
    pub key: SigningSecret,
}

/// Whom a peer counts as (`State::counts_as`) per reading: a side's by the trust set its walk is the timeline with
/// (a side's timeline is this node's with that set), this node's own by none.
type Counted = BTreeMap<Option<BTreeSet<osis_perm::WriteId>>, BTreeMap<Actor, Role>>;

/// One reading of a thing at a store (spec/sync-store.md §3): this node's own, or a side's.
pub(super) enum Reading<'a> {
    Own,
    Side(&'a crate::sides::SideWalk),
}

impl State {
    /// `f` over each reading of `t` this node answers by: its own, and, kept in a blind store or held by no
    /// side of a fork reaching it, each side's.
    fn readings<T>(&self, t: &Tid, mut f: impl FnMut(&Reading<'_>) -> T) -> Vec<T> {
        let mut out = vec![f(&Reading::Own)];
        if self.ix.closure.class(t) != Some(Class::Read) {
            out.extend(self.side_walks(&self.forks_reaching(t)).iter().map(|w| f(&Reading::Side(w))));
        }
        out
    }

    /// `actor`'s grant on `t` alive now in reading `r`.
    pub(super) fn grant_in(&self, r: &Reading<'_>, t: &Tid, actor: &Actor) -> Option<Grant> {
        match r {
            Reading::Own => self.grant_held(t, actor),
            Reading::Side(w) => self.grant_on_side(w, t, actor),
        }
    }

    /// `actor`'s grant on `t` alive now on side `w` of a fork.
    pub(crate) fn grant_on_side(&self, w: &crate::sides::SideWalk, t: &Tid, actor: &Actor) -> Option<Grant> {
        self.time.at(|now| {
            let g = w.tl.roster(t, At::now(crate::flows::ts_at(now))).get(actor).copied();
            (g, g.and_then(|g| g.until).map(|u| u.0).filter(|u| *u > now))
        })
    }

    /// The role a peer that proved `p` has on `t` here: the greatest a reading of `t` gives, each judged whole by
    /// itself.
    ///
    /// Invariant: no role joins two sides: one removed from an actor on one side, the actor from the thing on the
    /// other, has none.
    fn peer_role_now(&self, t: &Tid, p: &Proved) -> Option<Role> {
        self.peer_role_counted(t, p, &mut Counted::new())
    }

    /// `peer_role_now`, whom the peer counts as in each reading (`counts_as`, which reads no `t`) taken from
    /// `counted` or put there: asked of every thing forks reach, it is read once per reading, not per thing.
    fn peer_role_counted(&self, t: &Tid, p: &Proved, counted: &mut Counted) -> Option<Role> {
        let roles = self.readings(t, |r| {
            let key = match r {
                Reading::Own => None,
                Reading::Side(w) => Some(w.tl.trusted()),
            };
            let counts = counted.entry(key).or_insert_with(|| self.counts_as(r, p));
            self.role_in(r, t, counts)
        });
        roles.into_iter().flatten().max()
    }

    /// Whether `t` is answered for by more readings than this node's own.
    fn read_by_sides(&self, t: &Tid) -> bool {
        self.ix.closure.class(t) != Some(Class::Read) && !self.forks_reaching(t).is_empty()
    }

    /// What `Engine::peer_actors` gives: `counts_here`, and for each thing here that forks
    /// reach the peer's role on it (`served_now`).
    fn peer_actors_now(&self, p: &Proved) -> Roles {
        let mut out = self.counts_here(p);
        if !self.forks_held().is_empty() {
            let mut counted = Counted::new();
            for t in self.ix.closure.things().copied().filter(|t| self.read_by_sides(t)).collect::<Vec<_>>() {
                out.extend(self.peer_role_counted(&t, p, &mut counted).map(|r| (By::Sides(t), r)));
            }
        }
        out
    }

    /// Each actor `t`'s roster gives a role, with it; where forks reach `t`, whoever a side of it gives one
    /// (`peer_role_now`).
    fn served_now(&self, t: &Tid) -> Roles {
        match self.read_by_sides(t) {
            true => Roles::from([(By::Sides(*t), Role::Admin)]),
            false => self.roster_of(t).into_iter().map(|(a, g)| (By::Actor(a), g.role)).collect(),
        }
    }

    /// Per actor `of` whose grant on `t` ended, the write that did it; or, where `role` is still left of what they
    /// gave, per one that fell below read. None where `role` is read or above. A grant that fell with what its
    /// author had ended by the write that took that.
    fn ended_by(&self, t: &Tid, role: Option<Role>, of: impl Fn(&Actor) -> bool) -> impl Iterator<Item = CommitId> {
        let ends: Vec<(Actor, osis_perm::Point)> = match (self.timelines().on(t), role) {
            (None, _) | (_, Some(Role::Read | Role::Write | Role::Admin)) => Vec::new(),
            (Some(on), Some(_)) => on.actors_below_read().into_iter().collect(),
            (Some(on), None) => on.actors_gone(crate::flows::ts_at(self.time.now())).into_iter().filter_map(|(a, x)| Some((a, x.1?))).collect(),
        };
        let mut out: BTreeSet<CommitId> = ends.into_iter().filter(|(a, _)| of(a)).map(|x| x.1.commit).collect();
        if let (Some(on), None) = (self.timelines().on(t), role) {
            let fell = on.actors_held().filter(|a| of(a)).flat_map(|a| on.held_by(*a)).filter(|(w, _, o)| o.grant.is_some() && !on.is_applied(w));
            for (w, c, _) in fell {
                match on.dropped_by(&w) {
                    Some(d) => drop(out.insert(d)),
                    None => out.extend(self.hops_ended(t, &on, &c.id)),
                }
            }
        }
        out.into_iter()
    }

    /// The writes on `t` that ended or lowered below read the grants held commit `c`'s path to it goes along.
    fn hops_ended(&self, t: &Tid, on: &crate::engine::held::On<'_>, c: &CommitId) -> Vec<CommitId> {
        let Some(m) = self.ix.commits.get(c) else { return Vec::new() };
        let Some((along, marks, _)) = crate::apply::validity::stated(&m.header, &m.view, t) else { return Vec::new() };
        let key = crate::apply::validity::signing_key(self, &m.view);
        let gone = on.actors_gone(crate::flows::ts_at(self.time.now()));
        let below = on.actors_below_read();
        let hops = self.timelines().path_hops(key, m.header.author, &along, marks, *t).into_iter().flatten();
        hops.filter(|h| h.1 == *t).filter_map(|(a, _)| gone.get(&a).and_then(|g| g.1).or(below.get(&a).copied()).map(|p| p.commit)).collect()
    }

    /// The writes on `t` by which writes held here against the grants of `by` do not apply: each that ended a grant
    /// such a write's path goes along. One who holds only the write against them, on the other side of a fork,
    /// gives them a role again by these alone.
    fn defends(&self, t: &Tid, by: &[Actor]) -> BTreeSet<CommitId> {
        let Some(on) = self.timelines().on(t) else { return BTreeSet::new() };
        let against: Vec<CommitId> = by.iter().flat_map(|a| on.held_by(*a)).filter(|(w, _, o)| !on.is_applied(w) && o.grant.is_none_or(|g| on.grant_at(&o.actor, None).is_some_and(|now| g.role < now.role))).map(|x| x.1.id).collect();
        against.iter().flat_map(|c| self.hops_ended(t, &on, c)).collect()
    }

    /// The least role of the grants the path `by` states to `t` rests on, in reading `r`; none where one gives
    /// nothing.
    fn path_role(&self, r: &Reading<'_>, by: &Along, t: &Tid) -> Option<Role> {
        let key = self.along_key(by)?;
        let path = by.path.to(t);
        let hops = match r {
            Reading::Own => self.timelines().path_hops(key, by.author, path, by.path.direct, *t)?,
            Reading::Side(w) => w.tl.path_hops(key, by.author, path, by.path.direct, *t)?,
        };
        hops.iter().map(|(a, x)| self.grant_in(r, x, a).map(|g| g.role)).min().flatten()
    }

    fn along_key(&self, by: &Along) -> Option<KeyActorId> {
        by.key.or_else(|| self.created(&by.author)?.key_actor().map(|k| k.id()))
    }

}

impl Engine {
    // ---- what this node proves ----

    /// The key actors this node proves, its node's first, then that of each link it redeems by ID.
    pub fn provers(&self) -> Vec<Prover> {
        let st = &self.core.st;
        let links: BTreeMap<KeyActorId, &KeyActor> = st.link_actors.values().map(|a| (a.id(), &**a)).collect();
        std::iter::once(Prover { key: st.id.actor().clone(), record: Some(st.id.record().clone()) }).chain(links.into_values().map(|a| Prover { key: a.clone(), record: None })).collect()
    }

    // ---- what a peer is served as ----

    /// The actors a peer that proved `p` is served as, each with the most it gets by one: read against `served`.
    pub fn peer_actors(&self, p: &Proved) -> Roles {
        self.judged(|st| st.peer_actors_now(p))
    }

    /// The actors `t` is served to, each with its role: read against `peer_actors`.
    pub fn served(&self, t: &Tid) -> Roles {
        self.judged(|st| st.served_now(t))
    }

    /// The role a peer that proved `p` has on `t` here (spec/sync-opens.md §3).
    pub fn peer_role(&self, t: &Tid, p: &Proved) -> Option<Role> {
        self.judged(|st| st.peer_role_now(t, p))
    }

    /// The writes on `t` by which the role `p` gave there ended or fell below read, where none of read stands
    /// (spec/sync-opens.md §6 Telling).
    ///
    /// Invariant: only by what the peer counts as here: any stranger can name an actor that had a role.
    pub fn roles_ended(&self, t: &Tid, p: &Proved) -> BTreeSet<CommitId> {
        let role = self.peer_role(t, p);
        self.judged(|st| {
            if role >= Some(Role::Read) {
                return BTreeSet::new();
            }
            let roles = st.counts_here(p);
            st.ended_by(t, role, |a| roles.contains_key(&By::Actor(*a))).collect()
        })
    }

    /// The write by which this node's own role on `t` ended or fell below read, where none of read stands
    /// (spec/sync-opens.md §6 Passing it on).
    pub fn own_role_ended(&self, t: &Tid) -> Option<CommitId> {
        self.judged(|st| {
            st.ended_by(t, st.role_here(t), |a| *a == Actor::PUBLIC || st.acts_as(a) || a.thing().is_some_and(|m| st.role_here(&m).is_some())).max_by_key(|c| st.ix.commits.get(c).map(|m| (m.header.ts, *c)))
        })
    }

    /// What this node shows a peer that refuses it `t` (spec/sync-opens.md §6 Show): the role commits of `t` that give it
    /// its role there along the shortest path that does, and those by which writes held against it do not apply.
    pub fn role_given_by(&self, t: &Tid) -> BTreeSet<CommitId> {
        self.judged(|st| {
            let ts = crate::flows::ts_at(st.time.now());
            let path = st.node_role(t).and_then(|role| st.timelines().path_now(&st.tid(), t, Need::Role(role), ts));
            let hops = path.and_then(|(things, direct, _)| st.timelines().path_hops(st.id.actor().id(), st.tid(), &things, direct, *t)).unwrap_or_default();
            let (Some((a, _)), Some(on)) = (hops.last(), st.timelines().on(t)) else { return BTreeSet::new() };
            on.in_force(a).into_iter().chain(st.defends(t, &[*a])).collect()
        })
    }

    /// Held role commits `seeds` of a thing as another is shown them: each after the role commits it names, as copies
    /// without boxes, with what they link, and the thing's record.
    ///
    /// Invariant: nothing stamped after the last of `seeds`: a commit names none stamped after it.
    pub fn shown(&mut self, seeds: &BTreeSet<CommitId>) -> Result<Certificates> {
        let (mut order, mut seen, mut things) = (Vec::new(), BTreeSet::new(), BTreeSet::new());
        let mut go: Vec<(CommitId, bool)> = seeds.iter().map(|c| (*c, false)).collect();
        while let Some((c, named)) = go.pop() {
            if named {
                order.push(c);
            } else if seen.insert(c) {
                go.push((c, true));
                go.extend(self.core.st.ix.commits.get(&c).into_iter().flat_map(|m| m.header.role.iter().flat_map(|r| r.names())).map(|x| (*x, false)));
            }
        }
        let mut out = Certificates::default();
        for c in order {
            let Some(blob) = self.read(|tx| tx.get_commit(&c))? else { continue };
            let Some(h) = self.header(&c) else { continue };
            things.extend(h.things());
            let mut blob = (*blob).clone();
            blob.parts.retain(|p| h.aspects.get(p.ai).is_some_and(|a| a.ak.as_str() != "secrets.0"));
            let Ok(v) = osis_base::cbor::decode(&blob.encode(), &osis_base::Limits::new(32, osis_base::format::MAX_MESSAGE)) else { continue };
            for b in self.pieces_of(&c, &blob)? {
                out.pieces.push((out.commits.len(), b));
            }
            out.commits.push(v);
        }
        out.records = things.iter().filter_map(|t| self.core.created(t).cloned()).collect();
        Ok(out)
    }

    /// The blobs that held commit `c` links, by its header's lists and the parts of `blob`, each after the one that links it.
    fn pieces_of(&mut self, c: &CommitId, blob: &osis_commit::CommitBlob) -> Result<Vec<Vec<u8>>> {
        let parts: crate::sync::PartSet = blob.parts.iter().map(|p| p.ai).collect();
        let mut go: std::collections::VecDeque<_> = self.piece_roots(c, &parts)?.iter().copied().collect();
        let (mut out, mut seen) = (Vec::new(), BTreeSet::new());
        while let Some(p) = go.pop_front() {
            if seen.insert(p.blob()) && let Some(b) = self.blob(&p.blob())? {
                out.push(b);
                go.extend(self.piece_below(&p)?.iter().flat_map(|x| x.iter().copied()));
            }
        }
        Ok(out)
    }

    /// Takes the role commits and records a peer showed, each as it would be from any unit: what is bad or cannot
    /// be judged gives nothing.
    pub fn take_shown(&mut self, shown: &Certificates) -> Result<()> {
        // each grant comes ahead of what rests on it: judged once all are in
        let pass = self.open_pass();
        let r = self.take_shown_in(shown);
        self.close_pass(pass)?;
        r
    }

    fn take_shown_in(&mut self, shown: &Certificates) -> Result<()> {
        let take = |r: Result<()>| match r {
            Err(e) if e.is_store() => Err(e),
            _ => Ok(()),
        };
        let new: Vec<_> = shown.records.iter().filter(|r| self.core.created(&r.tid()).is_none()).cloned().collect();
        if !new.is_empty() {
            take(self.learn_records(new).map(drop))?;
        }
        for (n, v) in shown.commits.iter().enumerate() {
            let bytes = osis_base::cbor::encode(v);
            let Ok(b) = osis_commit::CommitBlob::decode(&bytes) else { continue };
            // only what a roster is made of is taken in the clear
            if b.header.kind.is_role() && !self.core.ix.commits.contains_key(&b.id()) {
                take(self.ingest(&bytes, Vec::new()).map(drop))?;
                // Invariant: nothing a peer adds is kept but what the commit waits for
                for (_, piece) in shown.pieces.iter().filter(|p| p.0 == n) {
                    let id = osis_blob::blob_id(piece);
                    if self.wants_blob(&id) {
                        take(self.put_blobs(vec![(id, piece.clone())]))?;
                    }
                }
            }
        }
        Ok(())
    }

    // ---- stamps and deletes ----

    /// Whether this node writes `t` now, so signs stamps and deletes there (`signs_as`): it moves with its
    /// roles, not with the clock.
    pub fn writes(&self, t: &Tid) -> bool {
        self.judged(|st| st.node_role(t) >= Some(Role::Write))
    }

    /// The thing and key actor this node signs a stamp or a delete on `t` as, where it writes `t` now.
    pub fn signs_as(&self, t: &Tid) -> Option<SignsAs> {
        self.judged(|st| {
            let me = st.tid();
            if st.node_role(t) < Some(Role::Write) {
                return None;
            }
            let (key, named) = st.key_for(&me)?;
            let ts = crate::flows::ts_at(st.time.now());
            let (things, direct, _) = if *t == me { Default::default() } else { st.timelines().path_now(&me, t, Need::Role(Role::Write), ts)? };
            Some(SignsAs { by: Arc::new(Along { author: me, key: named, path: osis_commit::Path { purge: 0, things, direct } }), key: key.clone() })
        })
    }

    /// The key a stamp or delete signed along `by` must verify under: none where that key actor is not known here.
    pub fn along_key(&self, by: &Along) -> Option<VerifyingKey> {
        self.judged(|st| VerifyingKey::from_slice(&st.keys_of(&st.along_key(by)?)?.sign).ok())
    }

    /// Whether a store of `t` takes a stamp signed along `by` (spec/sync-store.md §4 Judged): its path gives write
    /// on `t` in one of the readings here, now.
    pub fn stamps(&self, t: &Tid, by: &Along) -> bool {
        self.judged(|st| st.readings(t, |r| st.path_role(r, by, t) >= Some(Role::Write)).contains(&true))
    }

    /// Whether a store of `t` takes a delete signed along `by` of an entry stamped along `stamp`: its path gives
    /// write in every reading in which the stamp's does, and in one at least. Where not every side was tried, that
    /// is known of one signed as the stamp is alone.
    ///
    /// Invariant: no side of a fork deletes what a writer of another alone stamped, be it one not tried.
    pub fn deletes(&self, t: &Tid, by: &Along, stamp: Option<&Along>) -> bool {
        self.judged(|st| {
            let writes = |r: &Reading<'_>, a: &Along| st.path_role(r, a, t) >= Some(Role::Write);
            if stamp.is_some_and(|s| s != by) && st.read_by_sides(t) && !st.every_side_tried(t) {
                return false;
            }
            let each = st.readings(t, |r| (writes(r, by), stamp.is_some_and(|s| writes(r, s))));
            each.iter().any(|x| x.0) && each.iter().all(|(d, s)| *d || !*s)
        })
    }

    /// Whether `stamp` of an entry of `u` verifies and is one a store of `u` would take.
    pub fn stamp_taken(&self, u: &Unit, blob: &osis_base::BlobId, wrap: &super::Wrap, stamp: &Stamp) -> bool {
        self.stamps(&u.tid, &stamp.by) && self.along_key(&stamp.by).is_some_and(|k| stamp.verify(&k, &u.name(), blob, wrap).is_ok())
    }

    // ---- who else holds what ----

    /// Whether some node other than this one may read `t`, or hold it at all, by its roster: an actor on it at
    /// `least` or above that is neither this node nor one whose roster names none other.
    pub fn others_may(&self, t: &Tid, least: Role) -> bool {
        self.judged(|st| st.others_may(t, least, &mut BTreeSet::new()))
    }

    /// Whether some other node may hold `u` (spec/sync-status.md §3).
    pub fn others_may_hold(&mut self, u: &Unit) -> Result<bool> {
        Ok(match self.sync_held(u)? {
            None => false,
            Some(Holding::Kept) => true,
            Some(_) if u.kind == UnitKind::Permissions => true,
            Some(_) => self.others_may(&u.tid, if u.kind == UnitKind::Thing { Role::Read } else { Role::Sync }),
        })
    }
}

impl State {
    fn others_may(&self, t: &Tid, least: Role, seen: &mut BTreeSet<Tid>) -> bool {
        if !seen.insert(*t) {
            return false;
        }
        self.roster_of(t).into_iter().filter(|(_, g)| g.role >= least).any(|(a, _)| match a {
            a if a == Actor::PUBLIC => true,
            Actor::Key(_) => !self.acts_as(&a),
            Actor::Thing(m) => !self.acts_as(&a) && self.others_may(&m, Role::Sync, seen),
        })
    }
}
