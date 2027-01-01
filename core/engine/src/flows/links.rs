//! Share links (spec/links.md, spec/wire.md §10): an actor whose record and key come of the link's seed, granted on the target with
//! may-grant. Redeeming is a may-grant grant by it, its own grant revoked beside it where the link is single use; ending it and
//! revoking a joiner are lowerings by an admin that holds the seed.

use super::Done;
use crate::Mutation;
use crate::engine::{Engine, Tx};
use crate::error::{Error, Result};
use crate::flows::grants::{History, Lowering, grant_history, lower_in};
use osis_base::{ActorId, Role, Tid, Time, Value};
use osis_blob::ShareLink;
use osis_crdt::{Op, PathOp};
use osis_crypto::Secret32;
use osis_schema::Codec;
use osis_schema::core_types::{self as ct, Grant};
use std::collections::BTreeSet;
use std::sync::Arc;

/// A link whose seed this node holds (`Engine::held_links`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct HeldLink {
    /// The link's actor.
    pub l: ActorId,
    pub target: Tid,
    pub until: Option<Time>,
    pub single_use: bool,
    /// The thing keeping the seed (its `link.0`), held where the sharer's things are while the link works.
    pub keep: Tid,
    /// This node wrote the seed: it made the link, so its redeemer dials this node (the link's
    /// peers, spec/wire.md §10).
    pub here: bool,
}

/// What a sharer asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkSpec {
    pub target: Tid,
    pub role: Role,
    /// Nobody joins by it from this time on (spec/links.md §1 End date).
    pub until: Option<Time>,
    pub peers: Vec<osis_blob::DialHint>,
    /// Its redemption revokes L (spec/links.md §1 Single use).
    pub single_use: bool,
}

impl Engine {
    /// Creates a link to `spec.target`: its actor's grant there, with may-grant, and a thing keeping the seed, held from `kept_on` and
    /// minted with whom this node writes `kept_on` as. Returns the link and the seed thing.
    pub fn create_link(&mut self, kept_on: &Tid, spec: &LinkSpec) -> Result<(ShareLink, Tid, Done)> {
        if spec.role < Role::Read {
            return Err(Error::Misuse("a link gives read or above: grant sync to the actor instead"));
        }
        let mut seed = Secret32::from_bytes([0; 32]);
        self.run(|tx| {
            seed = Secret32::random(&mut *tx.rng);
            Ok(())
        })?;
        let l = self.hold_link(&seed)?;
        let made = self.run(|tx| create_link_in(tx, *kept_on, spec, &seed, l));
        self.drop_link(&l)?;
        let (keep, done) = made?;
        Ok((ShareLink { seed, target: spec.target, peers: spec.peers.clone(), until: spec.until, single_use: spec.single_use }, keep, done))
    }

    /// Redeems a link whose target is held (`redeemable`): as its actor, a may-grant grant with the link's role of whom this node
    /// writes `held_from` as, and a strong to the target from `held_from`;
    /// `single_use` also revokes the link's own grant, in the same transaction. Leaves the seed held as it was: a redeemer proves
    /// the link's actor until its join is at a source (spec/links.md §2).
    pub fn redeem(&mut self, link: &ShareLink, held_from: Tid, single_use: bool) -> Result<Done> {
        let l = link_actor(link);
        let held = self.core.link_actors.contains_key(&l);
        if !held {
            self.hold_link(&link.seed)?;
        }
        let res = self.redeem_in(l, link, held_from, single_use);
        if held {
            return res;
        }
        let dropped = self.drop_link(&l);
        res.and_then(|d| dropped.map(|()| d))
    }

    /// Whom this node writes `t` as (`State::writer`); none where it may not write `t` now.
    pub fn writes_as(&self, t: &Tid) -> Option<ActorId> {
        self.judged(|st| st.writer(&[(*t, Role::Write)], None))
    }

    /// The role the link gives now, while its end date has not come.
    fn link_role(&self, link: &ShareLink) -> Option<Role> {
        self.judged(|st| {
            let g = st.grant_now(&link.target, &link_actor(link)).filter(|g| g.may_grant && !link.until.is_some_and(|t| st.time.reached(t.0)))?;
            Some(g.role)
        })
    }

    /// Whether this node can write a link's join now (spec/links.md §2): the link's grant is held, and it opens the target's current
    /// key, which the join seals to the joiner.
    pub fn redeemable(&mut self, link: &ShareLink) -> bool {
        self.link_role(link).is_some() && self.judged(|st| st.write_key(&link.target).is_some())
    }

    fn redeem_in(&mut self, l: ActorId, link: &ShareLink, held_from: Tid, single_use: bool) -> Result<Done> {
        let target = link.target;
        let joiner = self.writes_as(&held_from).ok_or(Error::Permission { tid: held_from, needs: Role::Write })?;
        let role = self.link_role(link).ok_or(Error::Misuse("the link has ended, or its grant is not held here"))?;
        let grant = Grant { role, may_grant: false, floor: None };
        self.grant_signed_then(Some(l), target, joiner, &grant, History::All, move |tx| {
            // a commit of its own: each write takes one grant's word
            if single_use {
                let perm = tx.core.perm().on(&target);
                let mut list = perm.resting(&l, &target);
                let out = perm.unlisted(&list, &(l, target), true);
                list.retain(|c| !out.contains(c));
                lower_in(tx, Some(l), target, &Lowering { actor: l, new: None, retain: Some(false) }, &[], Some(osis_perm::CommitList::new(list)), None)?;
            }
            hold_from(tx, held_from, target).map(drop)
        })
    }

    /// Redeems a locator (spec/links.md §5 Redeeming a locator): a strong to its target from `held_from`, unless the node closure holds the
    /// target by a strong, and nothing else. Written once the link reaches the target here (`reaches`).
    pub fn redeem_locator(&mut self, link: &osis_blob::Locator, held_from: &Tid) -> Result<Done> {
        let (t, h) = (link.target, *held_from);
        if !self.reaches(&t) {
            return Err(Error::Misuse("the link's target is not reached here"));
        }
        let mut done = Done::default();
        done.add(self.run(|tx| hold_from(tx, h, t))?);
        Ok(done)
    }

    /// A locator of `t` naming `peers` (spec/wire.md §10). `None` while `t`'s record is not held.
    pub fn locator(&mut self, t: &Tid, peers: Vec<osis_blob::DialHint>) -> Option<osis_blob::Locator> {
        self.core.exists(t).then_some(osis_blob::Locator { target: *t, peers, public: self.core.public_reads(t) })
    }

    /// Whether a locator of `t` reaches it here (spec/links.md §5 Redeeming a locator): the public's grant on
    /// `t` is held, or this node holds a role on it, the public's counting, by its grants as held.
    pub fn reaches(&self, t: &Tid) -> bool {
        self.core.exists(t) && self.core.role_here(t).is_some()
    }

    /// Whether the held role history shows `actor` granted on `thing` and its grant over (spec/links.md §2 Redeem). An actor not seen
    /// yet says nothing: its grant may be on its way.
    pub fn grant_gone(&self, thing: &Tid, actor: ActorId) -> bool {
        self.judged(|st| st.role_now(&actor, thing).is_none() && st.perm().on(thing).last(&actor, thing, None).is_some())
    }

    /// Whether a link being redeemed has ended here (spec/links.md §2 Redeem): its end date has come, or the held role history shows
    /// its grant gone.
    pub fn link_ended(&self, link: &ShareLink) -> bool {
        link.until.is_some_and(|t| self.reached(t)) || self.grant_gone(&link.target, link_actor(link))
    }

    /// Ends the link of actor `l` (spec/links.md §4): an explicit revoke from its target of it and of everyone who may add actors by it
    /// (`link_adders`), with this node's list. Its seed goes with it, where this node has it (`let_seeds_go`). Nothing to do without its
    /// seed where the held role history shows it over; unknown else, as what was not heard of may work still.
    pub fn end_link(&mut self, l: &ActorId) -> Result<Done> {
        let Some((target, adders)) = self.link_adders(l)? else {
            return if self.link_over(l) { Ok(Done::default()) } else { Err(Error::Misuse("no link of this actor is known here")) };
        };
        if adders.is_empty() {
            let keeps = self.keeps(l)?;
            return self.run(|tx| let_seeds_go(tx, &keeps)).map(|()| Done::default());
        }
        self.end_with(l, target, Lowering { actor: *l, new: None, retain: Some(false) }, adders)
    }

    /// The things that keep the seed of link `l` here.
    fn keeps(&mut self, l: &ActorId) -> Result<Vec<Tid>> {
        Ok(self.held_links()?.iter().filter(|h| h.l == *l).map(|h| h.keep).collect())
    }

    /// The revoke `d` from `target`, with `adders` in the same commit.
    fn end_with(&mut self, l: &ActorId, target: Tid, d: Lowering, mut adders: BTreeSet<ActorId>) -> Result<Done> {
        let keeps = self.keeps(l)?;
        adders.remove(&d.actor);
        // a stranger may have granted this node itself
        let own = self.core.node_actors();
        let others: Vec<ActorId> = adders.into_iter().filter(|a| a.is_public() || !own.contains_key(a)).collect();
        self.revoke_signed_then(None, &target, &d, &others, move |tx| let_seeds_go(tx, &keeps))
    }

    /// The target of link `l` whose seed is held here, and who may add actors there by it, or could sign a grant as from before their
    /// own ended (no explicit revoke since): the link works while there is one.
    ///
    /// Invariant (security): whoever holds the link may hand its may-grant on to an actor of its own, so ending the link's grant
    /// alone ends nothing.
    pub fn link_adders(&mut self, l: &ActorId) -> Result<Option<(Tid, BTreeSet<ActorId>)>> {
        let target = self.held_links()?.iter().find(|h| h.l == *l).map(|h| h.target);
        Ok(target.map(|t| (t, self.adders_by(l, t))))
    }

    /// Whether the role history held says that link `l` had a grant, and that nobody may add actors by it any more.
    fn link_over(&self, l: &ActorId) -> bool {
        let on: Vec<Tid> = self.judged(|st| st.ix.held.named_on(*l).copied().collect());
        !on.is_empty() && on.into_iter().all(|t| self.adders_by(l, t).is_empty())
    }

    /// Who may add actors on `t` by link `l` (`link_adders`).
    fn adders_by(&self, l: &ActorId, t: Tid) -> BTreeSet<ActorId> {
        let mut named = BTreeSet::from([*l]);
        loop {
            let by: BTreeSet<ActorId> = self.core.ix.held.grants_on(&t).filter(|g| named.contains(&g.author)).flat_map(|g| g.ops.iter().filter(|(_, o)| o.value.is_some_and(|v| v.may_grant)).map(|(_, o)| o.actor).collect::<Vec<_>>()).collect();
            if by.is_subset(&named) {
                break;
            }
            named.extend(by);
        }
        let on = self.core.perm().on(&t);
        named.retain(|a| on.unanswered(a, &t) || on.values(a, &t, None, osis_perm::Side::Own).iter().any(|g| g.lets_grant()));
        named
    }

    /// The links whose seed this node holds (a `link.0`, spec/links.md §1 Link; `flows::Kept::links`).
    pub fn held_links(&mut self) -> Result<Arc<Vec<HeldLink>>> {
        osis_base::memo::Memo::get_in(self, |e| &e.core.flows.links, &(), Self::held_links_read)
    }

    fn held_links_read(&mut self) -> Result<Arc<Vec<HeldLink>>> {
        let ak = ct::LINK.name();
        let keep: Vec<Tid> = self.core.ix.aspect_things.get(&ak).into_iter().flatten().copied().collect();
        let mut out = Vec::new();
        for t in keep {
            // (one that does not read as its type is none)
            if let Some(ct::KeptLink { seed, target, single_use, until }) = self.get(&t, &ak)?.and_then(|v| ct::KeptLink::from_value(&v).ok()) {
                let ids: Vec<osis_base::CommitId> = self.core.on_thing(&t).collect();
                let here = ids.iter().any(|c| self.core.ix.commits.get(c).is_some_and(|m| m.origin == crate::events::Origin::Local && m.view.aspect(&t, ct::LINK.as_str()).is_some()));
                out.push(HeldLink { l: ShareLink::actor(&Secret32::from_bytes(seed)).1.id(), target: target.0, until, single_use, keep: t, here });
            }
        }
        out.sort();
        out.dedup();
        Ok(Arc::new(out))
    }

    /// Whether this node is to make `e` now, none where not. True once a complete pass of each unit of the thing read here began after this
    /// node first judged it so (noted here, which has `pass_wanted` ask for one; spec/sync-status.md §1), so the list covers the grants that
    /// reached the thing's sources before. Idempotent across nodes: any one's lowering ends it.
    pub fn end_due(&mut self, e: &Ending) -> Result<Option<bool>> {
        // a writer step (it notes the cause it judged), judged at now
        if !osis_base::memo::computing() {
            self.step_to_now();
        }
        let (target, actor, due) = match e {
            Ending::Link(l) => {
                let Some(target) = self.held_links()?.iter().find(|h| h.l == *l).map(|h| h.target) else { return Ok(None) };
                let links = self.held_links()?;
                // (its own grant given up, or closed since by an admin that has not its seed)
                let over = |h: &HeldLink| h.until.is_some_and(|t| self.reached(t)) || self.grant_gone(&target, *l);
                (target, *l, links.iter().any(|h| h.l == *l && over(h)))
            }
            // (a link whose seed is held here ends as one)
            Ending::Left(t, a) if self.held_links()?.iter().any(|h| h.l == *a && h.target == *t) => return Ok(None),
            Ending::Left(t, a) => (*t, *a, self.core.perm().on(t).left_open(a, t)),
        };
        let due = due && self.core.node_role(&target) == Some(Role::Admin);
        let since = self.end_from(target, actor, due)?;
        Ok(due.then(|| self.core.thing_passed_after(&target, since)))
    }

    /// Makes it: a link's end, or for one who left a lowering by this node, with its list, that leaves what the grant gives now.
    pub fn end(&mut self, e: &Ending) -> Result<Done> {
        match e {
            Ending::Link(l) => self.end_link(l),
            Ending::Left(t, a) => match self.core.grant_now(t, a) {
                None => self.lower(t, &Lowering { actor: *a, new: None, retain: Some(false) }),
                Some(g) => self.grant(t, *a, &Grant { role: g.role, may_grant: false, floor: g.floor }),
            },
        }
    }

    /// Revokes one joiner of a link and ends the link (spec/links.md §4): the joiner, which may still hold the seed, goes with everyone
    /// who may add actors by it, in one commit; the others stay. Of one ended already: the joiner alone.
    pub fn revoke_joiner(&mut self, l: &ActorId, joiner: ActorId, retain: Option<bool>) -> Result<Done> {
        let (target, adders) = self.link_adders(l)?.ok_or(Error::Misuse("no link whose seed is held here"))?;
        self.end_with(l, target, Lowering { actor: joiner, new: None, retain }, adders)
    }
}

/// What a node that is an admin of a thing ends there unasked (`Engine::end_due`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ending {
    /// The link of this actor, whose seed is held here (spec/links.md §4).
    Link(ActorId),
    /// What an actor that left a thing may still let others in by (spec/permissions.md §2.5).
    Left(Tid, ActorId),
}

fn link_actor(link: &ShareLink) -> ActorId {
    ShareLink::actor(&link.seed).1.id()
}

/// A strong to `t` from `held_from`, unless the node closure has one.
fn hold_from(tx: &mut Tx<'_>, held_from: Tid, t: Tid) -> Result<Option<osis_base::CommitId>> {
    if crate::closure::held_by_strong(tx, &t)? {
        return Ok(None);
    }
    let mut m = Mutation::new();
    m.op(held_from, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) })?;
    Engine::commit_tx(tx, m)
}

/// A link ends with its revoke: the things keeping its seed, which serve only a working link, lose the strong to them
/// (spec/links.md §4), so each goes as any thing whose last reference goes (spec/sync-set.md §3).
fn let_seeds_go(tx: &mut Tx<'_>, keeps: &[Tid]) -> Result<()> {
    for t in keeps {
        let from = crate::engine::refs::to(&mut tx.txn, t)?.into_iter().filter(|r| r.kind == osis_base::RefKind::Strong && r.ak == ct::HOLDS.name());
        for s in from.map(|r| r.source).filter(|s| tx.core.writer(&[(*s, Role::Write)], None).is_some()).collect::<Vec<_>>() {
            let mut m = Mutation::new();
            m.op(s, &ct::HOLDS, PathOp { path: Vec::new(), op: Op::Remove(Value::Strong(*t)) })?;
            Engine::commit_tx(tx, m)?;
        }
    }
    Ok(())
}

fn create_link_in(tx: &mut Tx<'_>, kept_on: Tid, spec: &LinkSpec, seed: &Secret32, l: ActorId) -> Result<(Tid, Done)> {
    let sharer = tx.core.writer(&[(kept_on, Role::Write)], None).ok_or(Error::Permission { tid: kept_on, needs: Role::Write })?;
    let mut done = Done::default();
    crate::actors::learn(tx, osis_commit::Record::Actor(ShareLink::actor(seed).1))?;
    done.extend(grant_history(tx, None, spec.target, l, &Grant { role: spec.role, may_grant: true, floor: None }, None, History::All)?);
    // the seed on a thing minted with the sharer: every node behind it holds the seed
    let mut m = Mutation::new();
    let keep = m.create(crate::identity::thing_record(sharer, None, &mut *tx.rng));
    if spec.until.is_some_and(|t| i64::try_from(t.0).is_err()) {
        return Err(Error::Misuse("a link's end date is out of range"));
    }
    m.set(keep, &ct::LINK, &ct::KeptLink { seed: *seed.expose(), target: osis_base::Weak(spec.target), single_use: spec.single_use, until: spec.until })?;
    m.op(kept_on, &ct::HOLDS, PathOp { path: Vec::new(), op: Op::Add(Value::Strong(keep)) })?;
    m.author(sharer);
    done.add(Engine::commit_tx(tx, m)?);
    Ok((keep, done))
}
