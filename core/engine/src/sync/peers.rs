//! What the grants say between two nodes (spec/sync-opens.md, spec/sync-store.md §3-§4): as whom this node is found and
//! shown, what it and a peer have in common, the role commits shown for a role given or ended, and whom a stamp or a
//! delete is by.
//!
//! Invariant: what a peer proves says who signs and nothing more. A role is read from the grants this node holds of the
//! thing asked of, never from the peer's word. What a peer shows is taken as any role commit is, so it moves a role only
//! by what perm makes of it here.

use crate::Engine;
use crate::closure::Class;
use crate::engine::State;
use crate::error::Result;
use crate::actors::KeySide;
use crate::sync::{Holding, Unit};
use crate::flows::followed::For;
use osis_commit::RecordId;
use osis_base::{SuccessionId, ActorId, ActingKey, ActingKeyId, CommitId, Role, SignedBy, Tid, Ts};
use osis_blob::{Certificates, Stamp};
use osis_crypto::ActingSecrets;
use osis_perm::{Keys, Side};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// By what a side has a role on a thing here.
///
/// Invariant: a role is had in one reading. What this node's own gives an actor says nothing of who may hold
/// a role on some side of a fork, nor the other way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum By {
    /// In this node's own reading.
    Now(ActorId),
    /// On some side of the forks held (spec/validity.md §5.3): by what a thing kept in a blind store is served.
    May(ActorId),
}

/// A key of an actor.
pub type StampKey = (ActorId, ActingKeyId);

impl By {
    pub fn actor(&self) -> &ActorId {
        match self {
            By::Now(a) | By::May(a) => a,
        }
    }
}

/// The actors of a side of a connection (`Engine::common`), each with the most it gives, or whom a thing is served to
/// (`Engine::served`): a side's role on the thing is the greatest of the lesser of the two at one `By` (`role_in`).
pub type Roles = BTreeMap<By, Role>;

/// The role a side of actors `side` has on what is served to `served`.
pub fn role_in(side: &Roles, served: &Roles) -> Option<Role> {
    side.iter().filter_map(|(a, most)| Some((*served.get(a)?).min(*most))).max()
}

/// Whether `keys` has one of level `level` or above of set `s`.
fn passes(s: &Keys, level: Role, keys: &[ActingKeyId]) -> bool {
    let of = [(Role::Admin, s.admin), (Role::Write, Some(s.write)), (Role::Read, Some(s.read))];
    of.into_iter().filter(|x| x.0 >= level).filter_map(|x| x.1).any(|k| keys.contains(&k))
}

impl State {
    /// How a role on `t` is read for others here (spec/sync-store.md §3): by this node's own reading where it reads `t`,
    /// else by what may be on some side, whether or not its grants differ from side to side: a peer that has the keys of one side
    /// of a fork of its actor's is served by that alone (`By::May`).
    fn read_as(&self, t: &Tid) -> Side {
        if self.ix.closure.class(t) == Some(Class::Read) { Side::Own } else { Side::May }
    }

    /// The two sides of a connection on which `own` and `peer` were shown (spec/sync-opens.md §3 Sides): each starts as its
    /// actor, and where both have a grant of read or above on one thing, that thing's own actors join both, each at the
    /// side's role there. The least such.
    fn sides(&self, own: &ActorId, peer: &ActorId) -> [BTreeMap<ActorId, Role>; 2] {
        let mut out = [own, peer].map(|a| BTreeMap::from([(*a, Role::Admin)]));
        let mut go: Vec<Tid> = self.ix.held.named_on(*own).copied().collect();
        while let Some(t) = go.pop() {
            let grants = self.grants_now(&t);
            let role = |side: &BTreeMap<ActorId, Role>| side.iter().filter_map(|(a, l)| Some(grants.get(a)?.role.min(*l))).max().filter(|r| *r >= Role::Read);
            let [Some(own), Some(peer)] = out.each_ref().map(role) else { continue };
            for f in self.actors_of(&t) {
                let mut rose = false;
                for (side, r) in out.iter_mut().zip([own, peer]) {
                    if side.get(&f).is_none_or(|had| *had < r) {
                        side.insert(f, r);
                        rose = true;
                    }
                }
                if rose {
                    go.extend(self.ix.held.named_on(f));
                }
            }
        }
        out
    }

    /// A side's actors, as they are read against `served_now`.
    fn as_roles(&self, side: &BTreeMap<ActorId, Role>) -> Roles {
        side.iter().flat_map(|(a, r)| [(By::Now(*a), *r), (By::May(*a), *r)]).collect()
    }

    /// Each actor `t`'s grants give a role, with it; of what is read as what may be on some side, each that has one there.
    fn served_now(&self, t: &Tid) -> Roles {
        match self.read_as(t) {
            Side::May => self.roles_may(t).into_iter().map(|(a, r)| (By::May(a), r)).collect(),
            _ => self.grants_now(t).into_iter().map(|(a, g)| (By::Now(a), g.role)).collect(),
        }
    }

    /// The held writes on `t` that grant `a` a role, whether or not they apply.
    fn gave<'a>(&'a self, t: &'a Tid, a: &'a ActorId) -> impl Iterator<Item = osis_perm::WriteId> + 'a {
        self.ix.held.grants_on(t).flat_map(move |c| c.ops.iter().filter(|(_, o)| o.actor == *a && o.value.is_some()).map(|(i, _)| osis_perm::WriteId(c.id, *i)))
    }

    /// The writes on `t` by which the grant of `a` ended: the revoke that applies, what struck a write that gave it, and
    /// each self-revoke since it was last given: by one, a party of a fork gives way, whatever else took its grant.
    fn ends_of(&self, t: &Tid, a: &ActorId) -> BTreeSet<CommitId> {
        let perm = self.perm().on(t);
        let last = perm.last(a, t, None).filter(|(_, g)| g.is_none_or(|g| g.role < Role::Read)).map(|x| x.0.0);
        let struck = self.gave(t, a).filter(|w| perm.applies(w) == Some(false)).filter_map(|w| perm.cut_by(&w));
        last.into_iter().chain(struck).chain(self.left(t, a)).collect()
    }

    /// The writes on `t` by which writes held here against the grant of `a` do not apply. One who holds only the write
    /// against it, on the other side of a fork, gives it its role again by these alone.
    fn defends(&self, t: &Tid, a: &ActorId) -> BTreeSet<CommitId> {
        let perm = self.perm().on(t);
        let now = self.grant_held(t, a).map(|g| g.role);
        let mut out = BTreeSet::new();
        for c in self.ix.held.grants_on(t) {
            for (i, _o) in c.ops.iter().filter(|(_, o)| o.actor == *a && o.value.map(|g| g.role) < now) {
                let w = osis_perm::WriteId(c.id, *i);
                if perm.applies(&w) == Some(false) {
                    out.extend(perm.cut_by(&w));
                    out.extend(self.ends_of(t, &c.author));
                }
            }
        }
        out
    }

    /// Whether each current set of `by`'s actor has a key of `level` or above among `by`'s: each end where `all`.
    pub(crate) fn signs_every(&self, by: &SignedBy, level: Role, all: bool) -> bool {
        let sets = self.perm().keys(&by.actor).actors().ends(&by.actor, all);
        !sets.is_empty() && sets.iter().all(|s| passes(&s.1, level, by.keys()))
    }

    /// Whether some end of `by`'s actor's keys has a key of `level` or above among `keys`.
    fn signs_any(&self, by: &SignedBy, level: Role, keys: &[ActingKeyId]) -> bool {
        self.perm().keys(&by.actor).actors().ends(&by.actor, true).iter().any(|s| passes(&s.1, level, keys))
    }

    /// The side of a fork that `by`, a key of an actor, stamps `t` on (spec/sync-store.md §5 Sides): that of the key, or that by
    /// which its actor was given its role, whichever came later. `keys`: `key_sides` of the actors asked for so far.
    ///
    /// Invariant: what a side gives a role is on no side ahead of it, however many actors on.
    fn side_of(&self, t: &Tid, by: &StampKey, keys: &mut BTreeMap<ActorId, BTreeMap<ActingKeyId, KeySide>>) -> Option<KeySide> {
        let mut side = |f: ActorId, by: &[ActingKeyId]| {
            let sides = keys.entry(f).or_insert_with(|| self.key_sides(&f));
            by.iter().filter_map(|k| sides.get(k).copied()).max()
        };
        let (mut f, mut out, mut seen) = (by.0, side(by.0, &[by.1]), BTreeSet::new());
        while seen.insert(f) {
            // what gives it the role here, else any that may on some side
            let now = self.perm().grant(&f, t, Side::Own).is_some_and(|g| g.role >= Role::Write);
            let gave = match self.perm().on(t).last_giving(&f, t, None).filter(|_| now) {
                Some((w, _)) => vec![w.0],
                None if now => vec![],
                None => self.gave(t, &f).map(|w| w.0).collect(),
            };
            let signed = gave.iter().filter_map(|c| self.ix.commits.get(c)).map(|c| &c.header.by);
            let Some((by, giver)) = signed.map(|by| (side(by.actor, by.keys()), by.actor)).max() else { break };
            (f, out) = (giver, out.max(by));
        }
        out
    }

    /// What signs as `own` for another node to serve it: its read keys, every current set held.
    pub(crate) fn shows_now(&self, own: &ActorId) -> Option<ActingSecrets> {
        self.node_actors().contains_key(own).then(|| self.acting_keys(own, Role::Read)).flatten()
    }

    /// `Engine::wanted_for`.
    fn wanted_for(&self, t: &Tid) -> BTreeSet<BTreeSet<ActorId>> {
        // (whom it writes a thing as may turn while a locator is redeemed)
        let by = |x| match x {
            For::Link(l) => Some(l),
            For::Locator(t) => self.writer(&[(t, Role::Write)], None),
            For::Public => Some(ActorId::PUBLIC),
        };
        let redeemed = self.followed.redeemed_for(t).into_iter().filter_map(by).map(|a| BTreeSet::from([a]));
        self.ix.closure.named_by(t).map(|x| self.grants_now(x).into_keys().collect()).chain(redeemed).collect()
    }

    /// Whom this node shows `peer`.
    fn meets_as_now(&self, peer: &ActorId) -> BTreeSet<ActorId> {
        let own = self.node_actors();
        if own.contains_key(peer) {
            return BTreeSet::new();
        }
        let on = self.ix.held.named_on(*peer).filter_map(|t| Some((t, self.span(t, peer)?)));
        // as one on it, and as the public only where as nobody else: who reads a thing as the public shows nobody who it is
        let of = |(t, theirs): (&Tid, (Ts, Ts))| {
            let of = |a: &ActorId| match self.span(t, a) {
                Some(x) => x.0 < theirs.1 && theirs.0 < x.1,
                // a grant to it counts for nothing here, as a join that another came before: one who has a role may know better
                None => theirs.1 == Ts::MAX && self.gave(t, a).next().is_some(),
            };
            let (public, named): (Vec<ActorId>, Vec<ActorId>) = own.keys().filter(|a| of(a)).partition(|a| a.is_public());
            if named.is_empty() { public } else { named }
        };
        let may: BTreeSet<ActorId> = on.flat_map(of).collect();
        let joins: BTreeMap<ActorId, BTreeSet<ActorId>> = may.iter().filter(|a| self.shows_now(a).is_some()).map(|a| (*a, self.sides(a, peer).into_iter().next().into_iter().flat_map(|s| s.into_keys()).collect())).collect();
        // of several that join each other's side, the least
        let within = |a: &ActorId| joins.iter().any(|(b, s)| b != a && s.contains(a) && !(a < b && joins.get(a).is_some_and(|s| s.contains(b))));
        joins.keys().filter(|a| !within(a)).copied().collect()
    }

    /// From the first write that gave `a` a role on `t` to the last by which it had none, or without end; none where it
    /// never had one.
    fn span(&self, t: &Tid, a: &ActorId) -> Option<(Ts, Ts)> {
        let perm = self.perm().on(t);
        let ts = |c: &CommitId| self.ix.commits.get(c).map(|m| m.header.ts);
        let from = self.gave(t, a).filter(|w| perm.applies(w) == Some(true) || perm.cut_by(w).is_some()).filter_map(|w| ts(&w.0)).min();
        // a thing's record gives its first admin a role by no write
        let minted = (self.mint_admin(t) == Some(*a)).then_some(Ts::ZERO);
        match self.read_role(t, a) {
            Some(_) => Some((minted.or(from).unwrap_or(Ts::ZERO), Ts::MAX)),
            None => Some((minted.or(from)?, self.ends_of(t, a).iter().filter_map(ts).max()?)),
        }
    }

    /// The role `t`'s grants give `a` for others here (`read_as`).
    fn read_role(&self, t: &Tid, a: &ActorId) -> Option<Role> {
        self.perm().grant(a, t, self.read_as(t)).map(|g| g.role)
    }

    /// Whether some node other than this one may have `least` or above on one of `things`: by a grant to the public, to an
    /// actor that is none of this node's, or to one of its own that others are behind.
    fn others_may(&self, things: impl IntoIterator<Item = Tid>, least: Role) -> bool {
        let own = self.node_actors();
        let mut go: Vec<(Tid, Role)> = things.into_iter().map(|t| (t, least)).collect();
        // the least role each thing was asked for
        let mut asked: BTreeMap<Tid, Role> = BTreeMap::new();
        while let Some((t, least)) = go.pop() {
            if asked.get(&t).is_some_and(|r| *r <= least) {
                continue;
            }
            asked.insert(t, least);
            for a in self.grants_now(&t).into_iter().filter(|(a, g)| g.role >= least && *a != self.me()).map(|x| x.0) {
                // (as the public everybody acts, and not this node alone)
                if !own.contains_key(&a) || a.is_public() || self.link_actors.contains_key(&a) {
                    return true;
                }
                go.extend(self.things_of(&a).iter().map(|x| (*x, Role::Read)));
            }
        }
        false
    }
}

impl Engine {
    // ---- as whom this node is found and shown ----

    /// The names this node is found by (spec/sync-opens.md §2 Node name), each with its actor: its node root, each actor it
    /// can show but the public, and that of each link it redeems.
    pub fn names(&self) -> Vec<(ActorId, [u8; 32])> {
        self.judged(|st| st.node_actors().keys().filter(|a| !a.is_public() && st.shows_now(a).is_some()).map(|a| (*a, st.name_as(a))).collect())
    }

    /// The name it gives itself as `own` to the peer named `peer`. As the public one for each peer: as anybody proves the public, who
    /// knew it could pass for this node, and two peers would know a reader for the same.
    pub fn name_to(&self, own: &ActorId, peer: &[u8; 32]) -> [u8; 32] {
        match own.is_public() {
            true => osis_crypto::kdf::node_name(self.core.id.key().seed(), &ActorId::from_bytes(*peer)),
            false => self.core.name_as(own),
        }
    }

    /// Its name for the actor it writes `t` as (a link's peer): none where it does not write `t`.
    pub fn name_on(&self, t: &Tid) -> Option<[u8; 32]> {
        self.judged(|st| st.dial_name(t))
    }

    /// What proves its actor `own` to another node (spec/sync-opens.md §2 Proof): its read keys, those of every current set
    /// held. None where one is lacking.
    pub fn shows(&self, own: &ActorId) -> Option<ActingSecrets> {
        self.judged(|st| st.shows_now(own))
    }

    /// Whom this node shows a peer that showed `peer` (spec/sync-opens.md §2 Whom to show): each of its actors that has or
    /// had a role on a thing while `peer` did, or that wants one the public's grant alone gives this node, but those that
    /// join the side of another.
    ///
    /// Invariant: one whose role ended is shown none granted later: whom it may see, it saw then.
    pub fn meets_as(&self, peer: &ActorId) -> BTreeSet<ActorId> {
        self.judged(|st| st.meets_as_now(peer))
    }

    /// The sides of a connection on which this node showed `own` and the peer `peer` (spec/sync-opens.md §3 Sides), this
    /// node's first: read against `served`. The public is of the peer's always, and of this node's only where it shows it.
    pub fn common(&self, own: &ActorId, peer: &ActorId) -> Arc<(Roles, Roles)> {
        self.judged(|st| self.core.facade.common.get(&(*own, *peer), || {
            let [a, mut b] = st.sides(own, peer);
            b.insert(ActorId::PUBLIC, Role::Admin);
            Arc::new((st.as_roles(&a), st.as_roles(&b)))
        }))
    }

    /// Whether some thing's grants name both (or each is the other, or the public): only then may `own` be seen to know `peer`.
    pub fn names_both(&self, own: &ActorId, peer: &ActorId) -> bool {
        own == peer || peer.is_public() || self.judged(|st| {
            let on: BTreeSet<&Tid> = st.ix.held.named_on(*own).collect();
            st.ix.held.named_on(*peer).any(|t| on.contains(t))
        })
    }

    /// Whom this node wants `t` as (spec/sync-opens.md §4 Of a side): for each thing it reads that names `t` by a strong the
    /// actors with a role there, and whom it redeems `t` as.
    pub fn wanted_for(&self, t: &Tid) -> BTreeSet<BTreeSet<ActorId>> {
        self.judged(|st| st.wanted_for(t))
    }

    // ---- a peer ----

    /// The public halves of the keys `by` names, in its order: any its actor has or had. None while one is not known here.
    pub fn keys_named(&self, by: &SignedBy) -> Option<Vec<ActingKey>> {
        self.judged(|st| by.keys().iter().map(|k| st.key_of(&by.actor, k).cloned()).collect())
    }

    /// Whether what `by` signs now stands at `level` (spec/sync-opens.md §2 Proof): its keys pass every current set of its
    /// actor that this node goes by; where `any`, as for a thing kept in a blind store, one on whatever line.
    pub fn current(&self, by: &SignedBy, level: Role, any: bool) -> bool {
        self.judged(|st| if any { st.signs_any(by, level, by.keys()) } else { st.signs_every(by, level, false) })
    }

    /// The successions that stand between the keys of `by` and the current ones (spec/sync-opens.md §2 Proof).
    pub fn replaced_by(&self, by: &SignedBy) -> BTreeSet<CommitId> {
        self.judged(|st| st.perm().keys(&by.actor).actors().against(&by.actor, by.keys(), Role::Read, u64::MAX).into_keys().map(CommitId::from).collect())
    }

    /// The actors `t` is served to, each with its role: read against a side of `common`.
    pub fn served(&self, t: &Tid) -> Roles {
        self.judged(|st| st.served_now(t))
    }

    /// The writes on `t` by which the role `side` gave there ended or fell below read, where none of read stands
    /// (spec/sync-opens.md §6 Telling).
    ///
    /// Invariant: only by the actors of a side here: any stranger can name an actor that had a role.
    pub fn roles_ended(&self, t: &Tid, side: &Roles) -> BTreeSet<CommitId> {
        self.judged(|st| match role_in(side, &st.served_now(t)) >= Some(Role::Read) {
            true => BTreeSet::new(),
            false => side.keys().filter_map(|a| if let By::Now(a) = a { Some(st.ends_of(t, a)) } else { None }).flatten().collect(),
        })
    }

    /// The writes by which this node's own role on `t` ended or fell below read, where none of read stands
    /// (spec/sync-opens.md §6 Passing it on).
    pub fn own_role_ended(&self, t: &Tid) -> BTreeSet<CommitId> {
        self.judged(|st| match st.role_here(t) >= Some(Role::Read) {
            true => BTreeSet::new(),
            false => st.node_actors().keys().flat_map(|a| st.ends_of(t, a)).collect(),
        })
    }

    /// What this node shows a peer that refuses it `t` as `side` (spec/sync-opens.md §6 Show): the role commit of `t` that
    /// gives the side its role there, and those by which writes held against it do not apply.
    pub fn role_given_by(&self, t: &Tid, side: &Roles) -> BTreeSet<CommitId> {
        self.judged(|st| {
            let grants = st.grants_now(t);
            let best = side.iter().filter_map(|(a, most)| Some((grants.get(a.actor())?.role.min(*most), *a.actor()))).filter(|x| !x.1.is_public()).max();
            let Some((_, a)) = best else { return BTreeSet::new() };
            let gave = st.perm().on(t).last_giving(&a, t, None).map(|x| x.0.0);
            gave.into_iter().chain(st.defends(t, &a)).collect()
        })
    }

    /// Held role commits and successions `seeds` as another is shown them: each commit after those it names, as a copy without
    /// seals, with what it links; the records of its thing and author, with the successions of these; and what those of `seeds` tell.
    ///
    /// Invariant: nothing stamped after the last of `seeds`: a commit names none stamped after it.
    pub fn shown(&mut self, seeds: &BTreeSet<CommitId>) -> Result<Certificates> {
        let (mut order, mut seen, mut things, mut actors) = (Vec::new(), BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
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
            actors.insert(h.author());
            let mut blob = (*blob).clone();
            blob.parts.retain(|p| h.aspects.get(p.ai).is_some_and(|a| a.ak.as_str() != "secrets.0"));
            let Ok(v) = osis_base::cbor::decode(&blob.encode(), &osis_base::Limits::new(32, osis_base::format::MAX_MESSAGE)) else { continue };
            for b in self.pieces_of(&c, &blob)? {
                out.pieces.push((out.commits.len(), b));
            }
            out.commits.push(v);
        }
        let told: BTreeSet<SuccessionId> = seeds.iter().map(|c| SuccessionId(c.0)).filter(|s| self.core.ix.successions.contains_key(s)).collect();
        actors.extend(told.iter().filter_map(|s| self.core.ix.successions.get(s)).map(|h| h.signed.actor()));
        let units: Vec<RecordId> = self.judged(|st| actors.iter().flat_map(|f| st.key_unit(f)).filter(|r| !matches!(r, RecordId::Told(s) if !told.contains(s))).collect());
        for r in things.into_iter().map(RecordId::Thing).chain(units) {
            out.records.extend(self.read(|tx| crate::actors::record(tx, &r))?);
        }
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
    /// be judged gives nothing. Which commits and successions these are.
    pub fn take_shown(&mut self, shown: &Certificates) -> Result<BTreeSet<CommitId>> {
        // each grant comes ahead of what rests on it: judged once all are in
        let pass = self.open_pass();
        let r = self.take_shown_in(shown);
        self.close_pass(pass)?;
        r
    }

    fn take_shown_in(&mut self, shown: &Certificates) -> Result<BTreeSet<CommitId>> {
        let mut out = BTreeSet::new();
        let take = |r: Result<()>| match r {
            Err(e) if e.is_store() => Err(e),
            _ => Ok(()),
        };
        for r in &shown.records {
            if let RecordId::Succession(s) = r.id() {
                out.insert(s.into());
            }
            // each after those it is judged by
            take(self.learn_records(vec![r.clone()]).map(drop))?;
        }
        for (n, v) in shown.commits.iter().enumerate() {
            let bytes = osis_base::cbor::encode(v);
            let Ok(b) = osis_commit::CommitBlob::decode(&bytes) else { continue };
            out.insert(b.id());
            // only what grants are made of is taken in the clear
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
        Ok(out)
    }

    // ---- stamps and deletes ----

    /// Whether this node writes `t` now, so signs stamps and deletes there (`signs_on`): it moves with its
    /// roles, not with the clock.
    pub fn writes(&self, t: &Tid) -> bool {
        self.judged(|st| st.node_role(t) >= Some(Role::Write))
    }

    /// What signs a stamp or a delete on `t`, where this node writes `t` now: as one of the actors of side `among`, where
    /// given.
    pub fn signs_on(&self, t: &Tid, among: Option<&Roles>) -> Option<ActingSecrets> {
        self.judged(|st| {
            let among: Option<BTreeMap<ActorId, Role>> = among.map(|m| m.iter().filter(|x| matches!(x.0, By::Now(_))).map(|(a, r)| (*a.actor(), *r)).collect());
            let by = (st.node_role(t) >= Some(Role::Write)).then(|| st.writer(&[(*t, Role::Write)], among.as_ref())).flatten()?;
            st.acting_keys(&by, Role::Write)
        })
    }

    /// Whether a store of `t` takes a stamp signed by `by` (spec/sync-store.md §4 Judged): its actor may have write on `t`
    /// now, and one of its keys is a current one of that level.
    pub fn may_stamp(&self, t: &Tid, by: &SignedBy) -> bool {
        self.judged(|st| st.read_role(t, &by.actor) >= Some(Role::Write) && st.signs_any(by, Role::Write, by.keys()))
    }

    /// The key that what a stamp by `by` vouches for counts to at a store that takes it now: the first by which it does.
    pub fn stamp_key(&self, by: &SignedBy) -> Option<StampKey> {
        self.judged(|st| by.keys().iter().find(|k| st.signs_any(by, Role::Write, &[**k])).map(|k| (by.actor, *k)))
    }

    /// The side of a fork each of `of` stamps `t` on at a store (spec/sync-store.md §5 Sides).
    pub fn sides_of(&self, t: &Tid, of: &[StampKey]) -> Vec<Option<KeySide>> {
        self.judged(|st| {
            let mut keys = BTreeMap::new();
            of.iter().map(|by| st.side_of(t, by, &mut keys)).collect()
        })
    }

    /// Whether a store of `t` takes a delete signed by `by` of an entry stamped by `stamp` (spec/sync-store.md §4 Judged): its
    /// actor may have write, and surely does or is the stamp's; and it signed with a key of each current set, or with a
    /// current one that signed the stamp.
    ///
    /// Invariant: no side of a fork, of the thing or of the actor's keys, deletes what a writer of another alone stamped.
    pub fn may_delete(&self, t: &Tid, by: &SignedBy, stamp: Option<&SignedBy>) -> bool {
        self.judged(|st| {
            let stamp = stamp.filter(|s| s.actor == by.actor);
            let blind = st.read_as(t) == Side::May;
            let sure = !blind || st.perm().grant(&by.actor, t, Side::Surely).map(|g| g.role) >= Some(Role::Write);
            let shared: Vec<ActingKeyId> = stamp.iter().flat_map(|s| s.keys()).filter(|k| by.keys().contains(k)).copied().collect();
            st.read_role(t, &by.actor) >= Some(Role::Write) && (sure || stamp.is_some()) && (st.signs_every(by, Role::Write, true) || st.signs_any(by, Role::Write, &shared))
        })
    }

    /// Whether `stamp` of an entry of `u` verifies and is one a store of `u` would take.
    pub fn stamp_taken(&self, u: &Unit, blob: &osis_base::BlobId, wrap: &super::Wrap, stamp: &Stamp) -> bool {
        u.tid().is_some_and(|t| self.may_stamp(&t, &stamp.by)) && self.keys_named(&stamp.by).is_some_and(|k| stamp.verify(&k, &u.name(), blob, wrap).is_ok())
    }

    // ---- who else holds what ----

    /// Whether some node other than this one may have `least` or above on `t`, by its grants (`State::others_may`).
    pub fn others_may(&self, t: &Tid, least: Role) -> bool {
        self.judged(|st| st.others_may([*t], least))
    }

    /// Whether some other node may hold `u` (spec/sync-status.md §3).
    pub fn others_may_hold(&mut self, u: &Unit) -> Result<bool> {
        let held = self.sync_held(u)?;
        Ok(match (held, u) {
            (None, _) => false,
            (Some(Holding::Kept), _) => true,
            // an actor of this node's alone: whoever has a role on a thing that names it, or on the one behind it
            (_, Unit::Keys(f)) => self.judged(|st| !st.node_actors().contains_key(f) || st.others_may(st.ix.held.named_on(*f).chain(st.things_of(f).iter()).copied(), Role::Sync)),
            (_, Unit::Thing(t)) => self.others_may(t, Role::Read),
            (_, Unit::Kept(t)) => self.others_may(t, Role::Sync),
        })
    }
}
