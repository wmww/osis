//! What the roster says between two nodes (spec/sync-opens.md, spec/sync-store.md §3-§4): what this node
//! proves, the keys of an actor a peer is challenged on, the role a peer's proofs give it on a thing, the role
//! commits shown for a role given or ended, and the path a stamp or a delete is judged along.
//!
//! Invariant: a role is read from the grants this node holds of the thing asked of, never from the peer's
//! word. What a peer shows is taken as any role commit is, so it moves a role only by what the walk makes of
//! it here.

use crate::Engine;
use crate::closure::Class;
use crate::engine::State;
use crate::error::Result;
use crate::sync::{Holding, Unit, UnitKind};
use osis_base::{Actor, CommitId, CreationRecord, KeyActorId, KeyId, Role, Tid};
use osis_blob::{Along, Certificates, Stamp};
use osis_crypto::{KemPublicKey, KeyActor, KeyProof, SigningSecret, VerifyingKey};
use osis_perm::{At, Grant, Need};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// One signed proof this node makes: a key actor of its own, the thing it is granted on (none known yet for a
/// link's, spec/links.md §2) and the things claimed on from that.
#[derive(Clone)]
pub struct Prover {
    pub key: KeyActor,
    pub record: Option<CreationRecord>,
    pub path: Vec<Tid>,
}

/// What a peer proved on a connection.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Proven {
    /// Key actors by signature, each with the things it claims: the one it is granted on, then the path.
    pub signed: BTreeMap<KeyActorId, BTreeSet<Vec<Tid>>>,
    /// Thing actors by key, each with the mark (`key_mark`) of the set of keys it answered with: those of one side
    /// where the actor forks.
    pub keyed: BTreeMap<Tid, [u8; 32]>,
}

impl Proven {
    pub fn is_empty(&self) -> bool {
        self.signed.is_empty() && self.keyed.is_empty()
    }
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

/// The mark of a set of keys (`Engine::challenge_keys`).
pub fn key_mark(keys: impl IntoIterator<Item = KeyId>) -> [u8; 32] {
    osis_base::hash::hash(&keys.into_iter().collect::<BTreeSet<_>>().into_iter().flat_map(|k| k.0).collect::<Vec<u8>>())
}

/// Whom a stamp or a delete is signed as.
#[derive(Clone)]
pub struct Signer {
    pub by: Arc<Along>,
    pub key: SigningSecret,
}

/// One reading of a thing at a store (spec/sync-store.md §3): this node's own, or a side's.
enum Reading<'a> {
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
    fn grant_in(&self, r: &Reading<'_>, t: &Tid, actor: &Actor) -> Option<Grant> {
        match r {
            Reading::Own => self.grant_now(t, actor),
            Reading::Side(w) => self.time.at(|now| {
                let g = w.tl.roster(t, At::now(crate::flows::ts_at(now))).get(actor).copied();
                (g, g.and_then(|g| g.until).map(|u| u.0).filter(|u| *u > now))
            }),
        }
    }

    /// The actors whose grants count for a peer that proved `p` in reading `r`, each with the most it gets by one
    /// (spec/sync-opens.md §3): those it proved, each actor the roster held here of which gives one of them read,
    /// and, at sync alone, what it stated a path of sync grants to.
    ///
    /// Invariant: who counts as an actor of read reads what that actor reads, so serving it as that actor gives
    /// it no more than it can open here; and a key of an actor changing takes nothing from a peer it is boxed to.
    /// Invariant: a key proof counts in the reading alone whose keys it showed: a member of one side of a fork is
    /// none of the other.
    /// Invariant: a thing is proven by signature only along grants giving sync and no more. One removed from an
    /// actor it read is known to the things above by the actor's new key alone, and would pass by its
    /// signature.
    fn counts_as(&self, r: &Reading<'_>, p: &Proven) -> BTreeMap<Actor, Role> {
        let keyed = p.keyed.iter().filter(|(m, mark)| match r {
            _ if self.forks_reaching(m).is_empty() => true,
            Reading::Own => key_mark(self.thing_keys(m).current()) == **mark,
            Reading::Side(w) => key_mark(self.keys_on(w, m).current()) == **mark,
        });
        let shown = p.signed.keys().map(|k| Actor::Key(*k)).chain(keyed.map(|(m, _)| Actor::Thing(*m))).chain([Actor::PUBLIC]);
        let mut out: BTreeMap<Actor, Role> = shown.map(|a| (a, Role::Admin)).collect();
        let mut go: Vec<Actor> = out.keys().copied().collect();
        while let Some(a) = go.pop() {
            let minted = a.thing().into_iter().flat_map(|t| self.ix.held.branches_of(&t).copied().collect::<Vec<_>>());
            let on: BTreeSet<Tid> = match a {
                Actor::Key(_) => self.ix.held.named_on(a).copied().collect(),
                Actor::Thing(_) => self.ix.held.granted_on(a).copied().chain(minted).collect(),
            };
            for m in on {
                if !out.contains_key(&Actor::Thing(m)) && self.knows_actor(&m) && self.is_actor(&m) && self.grant_in(r, &m, &a).is_some_and(|g| g.role >= Role::Read) {
                    out.insert(Actor::Thing(m), Role::Admin);
                    go.push(Actor::Thing(m));
                }
            }
        }
        let read: BTreeSet<Actor> = out.keys().copied().collect();
        for (k, paths) in &p.signed {
            for path in paths {
                let mut from = Actor::Key(*k);
                for x in path {
                    if self.grant_in(r, x, &from).is_some_and(|g| g.role == Role::Sync && !g.may_grant) {
                        out.entry(Actor::Thing(*x)).or_insert(Role::Sync);
                    } else if !read.contains(&Actor::Thing(*x)) {
                        break;
                    }
                    from = Actor::Thing(*x);
                }
            }
        }
        out
    }

    /// The role a peer that proved `p` has on `t` here: the greatest a reading of `t` gives, each judged whole by
    /// itself.
    ///
    /// Invariant: no role joins two sides: one removed from an actor on one side, the actor from the thing on the
    /// other, has none.
    fn peer_role_now(&self, t: &Tid, p: &Proven) -> Option<Role> {
        self.readings(t, |r| self.counts_as(r, p).iter().filter_map(|(a, most)| self.grant_in(r, t, a).map(|g| g.role.min(*most))).max()).into_iter().flatten().max()
    }

    /// Whether `t` is answered for by more readings than this node's own.
    fn read_by_sides(&self, t: &Tid) -> bool {
        self.ix.closure.class(t) != Some(Class::Read) && !self.forks_reaching(t).is_empty()
    }

    /// What `Engine::peer_actors` gives: `counts_as` in this node's reading, and for each thing here that forks
    /// reach the peer's role on it (`served_now`).
    fn peer_actors_now(&self, p: &Proven) -> Roles {
        let mut out: Roles = self.counts_as(&Reading::Own, p).into_iter().map(|(a, r)| (By::Actor(a), r)).collect();
        if !self.forks_held().is_empty() {
            for t in self.ix.closure.things().copied().filter(|t| self.read_by_sides(t)).collect::<Vec<_>>() {
                out.extend(self.peer_role_now(&t, p).map(|r| (By::Sides(t), r)));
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
    /// maker had ended by the write that took that.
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

    /// Whether this node holds or follows `t`: the names and proofs of others say nothing to it.
    fn knows_actor(&self, t: &Tid) -> bool {
        self.ix.closure.holds(t) || self.follows_log(t)
    }
}

impl Engine {
    // ---- what this node proves ----

    /// The signed proofs this node makes, its node's first (spec/sync-opens.md §2 Signed proof): its node
    /// thing, with a path to each actor it has only sync on, then each link it redeems.
    pub fn provers(&self) -> Vec<Prover> {
        let me = self.core.tid();
        let st = &self.core.st;
        let ts = crate::flows::ts_at(st.time.now());
        let synced = |x: &Tid| st.is_actor(x) && st.role_now(me, x) == Some(Role::Sync);
        let mut ends: BTreeMap<Tid, Vec<Tid>> = BTreeMap::new();
        for x in st.ix.closure.things().filter(|x| synced(x)) {
            if let Some((listed, ..)) = st.timelines().path_now(&me, x, Need::Role(Role::Sync), ts) {
                ends.insert(*x, listed.into_iter().chain([*x]).collect());
            }
        }
        // a path that another goes on from says nothing more
        let inner: BTreeSet<Tid> = ends.values().flat_map(|p| p.iter().rev().skip(1).copied().collect::<Vec<_>>()).collect();
        let paths: Vec<Vec<Tid>> = ends.into_iter().filter(|(x, _)| !inner.contains(x)).map(|x| x.1).collect();
        let node = |path| Prover { key: st.id.actor().clone(), record: Some(st.id.record().clone()), path };
        let mut out: Vec<Prover> = if paths.is_empty() { vec![node(Vec::new())] } else { paths.iter().cloned().map(node).collect() };
        out.extend(st.link_actors.values().map(|a| Prover { key: (**a).clone(), record: None, path: Vec::new() }));
        out
    }

    /// The thing actors this node reads, whose keys it can show (spec/sync-opens.md §2 Key proof), each with a
    /// mark that moves as it opens other current keys of it.
    pub fn actors_read(&self) -> BTreeMap<Tid, [u8; 32]> {
        self.judged(|st| {
            let opened = |t: &Tid| st.thing_keys(t).current().iter().filter(|k| st.read_key(t, k).is_some()).flat_map(|k| k.0).collect::<Vec<u8>>();
            st.ix.closure.read_set().iter().filter(|t| st.is_actor(t)).map(|t| (*t, opened(t))).filter(|x| !x.1.is_empty()).map(|(t, ks)| (t, osis_base::hash::hash(&ks))).collect()
        })
    }

    /// The actors whose names this node knows: those held, and those it follows.
    pub fn actors_known(&mut self) -> BTreeSet<Tid> {
        self.follow_units();
        self.judged(|st| st.ix.held.all_things().iter().filter(|t| st.knows_actor(t) && st.is_actor(t)).copied().collect())
    }

    /// The current keys of actor `m` a peer reading it must open, one set per reading of it here
    /// (spec/sync-opens.md §2 Challenge); none where this node does not know it, or knows no current key.
    pub fn challenge_keys(&self, m: &Tid) -> Vec<Vec<(KeyId, KemPublicKey)>> {
        self.judged(|st| {
            if !st.knows_actor(m) || !st.is_actor(m) {
                return Vec::new();
            }
            let mut sets = Vec::new();
            for keys in std::iter::once(st.thing_keys(m)).chain(st.side_keys(m)) {
                let of = |k: &KeyId| match &keys.records.get(k)?.kem {
                    osis_schema::core_types::KemKey::X25519MlKem768(b) => KemPublicKey::from_slice(b).ok(),
                };
                let current = keys.current();
                let set: Vec<(KeyId, KemPublicKey)> = current.iter().filter_map(|k| Some((*k, of(k)?))).collect();
                // a set is whole or proves nothing
                if !set.is_empty() && set.len() == current.len() && !sets.contains(&set) {
                    sets.push(set);
                }
            }
            sets
        })
    }

    /// The answer to a challenge on actor `m` (`by`): the first set this node opens whole. None: out of date.
    pub fn answer_challenge(&self, m: &Tid, by: &KeyProof<'_>, sets: &[Vec<(KeyId, osis_base::Value)>]) -> Option<(u64, [u8; 32])> {
        self.judged(|st| {
            (0u64..).zip(sets).find_map(|(i, set)| {
                let keys: Vec<osis_crypto::KemSecret> = set.iter().map(|(k, _)| Some(st.read_key(m, k)?.kem().clone())).collect::<Option<_>>()?;
                let all: Vec<_> = set.iter().zip(&keys).map(|((k, v), s)| (*k, v.clone(), s)).collect();
                Some((i, by.answer(&all).ok()?))
            })
        })
    }

    // ---- what a peer is served as ----

    /// The actors a peer that proved `p` is served as, each with the most it gets by one: read against `served`.
    pub fn peer_actors(&self, p: &Proven) -> Roles {
        self.judged(|st| st.peer_actors_now(p))
    }

    /// The actors `t` is served to, each with its role: read against `peer_actors`.
    pub fn served(&self, t: &Tid) -> Roles {
        self.judged(|st| st.served_now(t))
    }

    /// The role a peer that proved `p` has on `t` here (spec/sync-opens.md §3).
    pub fn peer_role(&self, t: &Tid, p: &Proven) -> Option<Role> {
        self.judged(|st| st.peer_role_now(t, p))
    }

    /// The writes by which the role `p` gave on `t` ended or fell below read, where none of read stands, each with
    /// the thing it is on: `t`, or an actor the role on `t` came through (spec/sync-opens.md §6 Telling).
    ///
    /// Invariant: only by what the peer proved. A path it claims is its word: any stranger can name an actor that
    /// had a role.
    pub fn roles_ended(&self, t: &Tid, p: &Proven) -> BTreeSet<(Tid, CommitId)> {
        let role = self.peer_role(t, p);
        self.judged(|st| {
            let counted: BTreeSet<Actor> = st.counts_as(&Reading::Own, p).into_keys().filter(|a| *a != Actor::PUBLIC).collect();
            if role >= Some(Role::Read) {
                return BTreeSet::new();
            }
            let mut out: BTreeSet<(Tid, CommitId)> = st.ended_by(t, role, |a| *a == Actor::PUBLIC || counted.contains(a)).map(|c| (*t, c)).collect();
            let (mut seen, mut go) = (BTreeSet::from([*t]), vec![*t]);
            while let Some(x) = go.pop() {
                for (a, g) in st.roster_of(&x).into_iter().filter(|(a, _)| !counted.contains(a)) {
                    let Some(m) = a.thing().filter(|m| !m.is_public() && seen.insert(*m)) else { continue };
                    // through an actor given sync, any role on it gave sync
                    let left = (g.role >= Role::Read).then_some(Role::Sync);
                    out.extend(st.ended_by(&m, left, |a| counted.contains(a)).map(|c| (m, c)));
                    go.push(m);
                }
            }
            out
        })
    }

    /// The write by which this node's own role on `t` ended or fell below read, where none of read stands
    /// (spec/sync-opens.md §6 Passing it on).
    pub fn own_role_ended(&self, t: &Tid) -> Option<CommitId> {
        self.judged(|st| {
            st.ended_by(t, st.role_here(t), |a| *a == Actor::PUBLIC || st.acts_as(a) || a.thing().is_some_and(|m| st.role_here(&m).is_some())).max_by_key(|c| st.ix.commits.get(c).map(|m| (m.header.ts, *c)))
        })
    }

    /// The role commits that give this node its role on `t` (spec/sync-opens.md §6 Show): those of `t`, and of
    /// each actor it holds it through, those giving it that one, making it an actor and making its current keys,
    /// so whoever holds `t` and never heard of that actor can count this node as it.
    ///
    /// Invariant: nothing of an actor whose log it may not name for `t` (`State::may_name`): whoever administers
    /// `t` grants a role there to any actor it likes.
    pub fn role_given_by(&self, t: &Tid) -> BTreeSet<CommitId> {
        self.judged(|st| {
            let mine = |a: &Actor| *a == Actor::PUBLIC || st.acts_as(a) || a.thing().is_some_and(|m| st.role_here(&m).is_some());
            let (mut out, mut seen, mut go) = (BTreeSet::new(), BTreeSet::from([*t]), vec![*t]);
            while let Some(x) = go.pop() {
                if let Some(on) = st.timelines().on(&x) {
                    let by: Vec<Actor> = on.actors().into_iter().map(|x| x.0).filter(mine).collect();
                    out.extend(by.iter().filter_map(|a| on.in_force(a)));
                    out.extend(st.defends(&x, &by));
                    go.extend(by.into_iter().filter_map(|a| a.thing()).filter(|m| !m.is_public() && st.may_name(m, t) && seen.insert(*m)));
                }
                if x != *t {
                    let keys = st.thing_keys(&x).current();
                    out.extend(st.role_commits(&x).filter(|(c, m)| st.gives(c) && (m.view.aspect(&x, "actor.0").is_some() || st.ix.said.get(c).is_some_and(|p| p.keys.records.keys().any(|k| keys.contains(k))))).map(|x| x.0));
                }
            }
            out
        })
    }

    /// Held role commits `seeds` as another is shown them: each after the role commits it names, with the grants
    /// its path rests on, as copies without boxes, and the records of their things. `of`: the thing it is shown
    /// for; a commit of any other goes as that one's log has it (spec/sync-judgement.md §2 Logs).
    pub fn shown(&mut self, of: Option<&Tid>, seeds: &BTreeSet<CommitId>) -> Result<Certificates> {
        let (mut order, mut seen, mut things) = (Vec::new(), BTreeSet::new(), BTreeSet::new());
        let mut go: Vec<(CommitId, bool)> = seeds.iter().map(|c| (*c, false)).collect();
        while let Some((c, named)) = go.pop() {
            if named {
                order.push(c);
                continue;
            }
            if !seen.insert(c) {
                continue;
            }
            go.push((c, true));
            let st = &self.core.st;
            let Some(m) = st.ix.commits.get(&c) else { continue };
            go.extend(m.header.role.iter().flat_map(|r| r.names()).map(|x| (*x, false)));
            for t in m.header.things() {
                let Some((along, marks, _)) = crate::apply::validity::stated(&m.header, &m.view, &t) else { continue };
                let key = crate::apply::validity::signing_key(st, &m.view);
                for (a, x) in st.timelines().path_hops(key, m.header.author, &along, marks, t).into_iter().flatten().filter(|h| h.1 != t) {
                    // its record too: where it was minted with the one before it, that is the grant
                    things.insert(x);
                    go.extend(st.ix.held.writes_on(a, &x, None).map(|p| (p.commit, false)));
                }
            }
        }
        let mut out = Certificates::default();
        for c in order {
            let Some(blob) = self.read(|tx| tx.get_commit(&c))? else { continue };
            let Some(h) = self.header(&c) else { continue };
            things.extend(h.things());
            things.insert(h.author);
            let mut blob = (*blob).clone();
            let logged = match (of, h.things().into_iter().next()) {
                (Some(t), Some(x)) if x != *t => Some(self.core.log_parts(&x, &c).unwrap_or_default()),
                _ => None,
            };
            blob.parts.retain(|p| h.aspects.get(p.ai).is_some_and(|a| a.ak.as_str() != "secrets.0") && logged.as_ref().is_none_or(|l| l.contains(&p.ai)));
            out.commits.extend(osis_base::cbor::decode(&blob.encode(), &osis_base::Limits::new(32, osis_base::format::MAX_MESSAGE)).ok());
        }
        out.records = things.iter().filter_map(|t| self.core.created(t).cloned()).collect();
        Ok(out)
    }

    /// Takes the role commits and records a peer showed, each as it would be from any unit: what is bad or cannot
    /// be judged gives nothing.
    pub fn take_shown(&mut self, shown: &Certificates) -> Result<()> {
        let take = |r: Result<()>| match r {
            Err(e) if e.is_store() => Err(e),
            _ => Ok(()),
        };
        let new: Vec<_> = shown.records.iter().filter(|r| self.core.created(&r.tid()).is_none()).cloned().collect();
        if !new.is_empty() {
            take(self.learn_records(new).map(drop))?;
        }
        for v in &shown.commits {
            let bytes = osis_base::cbor::encode(v);
            let Ok(b) = osis_commit::CommitBlob::decode(&bytes) else { continue };
            // only what a roster is made of is taken in the clear
            if b.header.kind.is_role() && !self.core.ix.commits.contains_key(&b.id()) {
                take(self.ingest(&bytes, Vec::new()).map(drop))?;
            }
        }
        Ok(())
    }

    // ---- stamps and deletes ----

    /// Whether this node writes `t` now, so signs stamps and deletes there (`signer_of`): it moves with its
    /// roles, not with the clock.
    pub fn writes(&self, t: &Tid) -> bool {
        self.judged(|st| st.node_role(t) >= Some(Role::Write))
    }

    /// Whom this node signs a stamp or a delete on `t` as, where it writes `t` now.
    pub fn signer_of(&self, t: &Tid) -> Option<Signer> {
        self.judged(|st| {
            let me = st.tid();
            if st.node_role(t) < Some(Role::Write) {
                return None;
            }
            let (key, named) = st.key_for(&me)?;
            let ts = crate::flows::ts_at(st.time.now());
            let (things, direct, _) = if *t == me { Default::default() } else { st.timelines().path_now(&me, t, Need::Role(Role::Write), ts)? };
            Some(Signer { by: Arc::new(Along { author: me, key: named, path: osis_commit::Path { purge: 0, things, direct } }), key: key.clone() })
        })
    }

    /// The key a stamp or delete signed along `by` must verify under: none where its signer is not known here.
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
            Some(_) if u.kind == UnitKind::Log => true,
            Some(_) => self.others_may(&u.tid, if u.kind == UnitKind::Thing { Role::Read } else { Role::Sync }),
        })
    }
}

impl State {
    fn others_may(&self, t: &Tid, least: Role, seen: &mut BTreeSet<Tid>) -> bool {
        if !seen.insert(*t) {
            return false;
        }
        self.roster_of(t).into_iter().filter(|(_, g)| g.role >= least && !g.says_retain()).any(|(a, _)| match a {
            a if a == Actor::PUBLIC => true,
            Actor::Key(_) => !self.acts_as(&a),
            Actor::Thing(m) => !self.acts_as(&a) && self.others_may(&m, Role::Sync, seen),
        })
    }

    /// `m`'s keys in each side's reading of the forks reaching it, where this node keeps it in a blind store or
    /// only follows it.
    fn side_keys(&self, m: &Tid) -> Vec<Arc<osis_keys::ThingKeys>> {
        let forks = self.forks_reaching(m);
        if forks.is_empty() || self.ix.closure.class(m) == Some(Class::Read) {
            return Vec::new();
        }
        self.side_walks(&forks).iter().map(|w| self.keys_on(w, m)).collect()
    }
}

