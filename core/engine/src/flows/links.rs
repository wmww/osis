//! Share links (spec/links.md, spec/wire.md §10): K, an actor minted with the sharer's thing, granted on
//! the target; L, the key actor of the link's seed, granted on K with may-grant. Redeeming is a
//! may-grant grant signed as K by L, its own grant removed in the same commit where the link is single
//! use; finalizing it and removing a joiner are lowerings by a sharer node.

use super::{Done, put_grant};
use crate::Mutation;
use crate::engine::{Engine, Tx};
use crate::error::{Error, Result};
use crate::flows::grants::{History, Lowering, grant_history, lower_in};
use crate::keys::act::{self, KeyWrite};
use osis_base::{Actor, KeyActorId, Role, Tid, Time, Value};
use osis_blob::ShareLink;
use osis_crdt::{Op, PathOp};
use osis_crypto::{KeyActor, Secret32};
use osis_schema::core_types::{self as ct, Grant};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The untyped aspect, on a thing minted with K's mint admin S, that keeps a link's seed.
pub const LINK_SEED: &str = "link:seed.0";

/// A link whose seed this node holds (`Engine::held_links`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct HeldLink {
    pub k: Tid,
    pub l: KeyActorId,
    /// K's mint admin S (a thing the sharing node administers). Only a seed thing minted with S as
    /// admin counts: its readers are S's.
    pub mint_admin: Tid,
    pub target: Tid,
    pub single_use: bool,
    /// The thing keeping the seed (`LINK_SEED`), held from S's `holds.0` while the link works.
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
    pub until: Option<Time>,
    pub peers: Vec<osis_blob::DialHint>,
    /// The link's `flags` bit 0: its redemption removes L (spec/links.md §1 Single use).
    pub single_use: bool,
}

impl Engine {
    /// Creates a link to `spec.target` for `sharer` (a thing this node is admin of): K with L's grant
    /// (r, may-grant, `until`), K's grant on the target, and a thing minted with `sharer` keeping the
    /// seed. Returns the link and the seed thing.
    pub fn create_link(&mut self, sharer: &Tid, spec: &LinkSpec) -> Result<(ShareLink, Tid, Done)> {
        if spec.role < Role::Read {
            return Err(Error::Misuse("a link gives read or above: grant sync to the actor instead"));
        }
        let (seed, k, keep, done) = self.run(|tx| {
            let seed = Secret32::random(&mut *tx.rng);
            let (k, keep, done) = create_link_in(tx, *sharer, spec, &seed)?;
            Ok((seed, k, keep, done))
        })?;
        Ok((ShareLink { seed, target: spec.target, k, peers: spec.peers.clone(), single_use: spec.single_use }, keep, done))
    }

    /// Redeems a link whose K and target are held (`redeemable`): as L, a may-grant grant of `joiner` on
    /// K with the link's role; `single_use` also removes L's own grant in the same commit. Leaves
    /// the seed held as it was: a redeemer proves L until its join is at a source (spec/links.md §2).
    pub fn redeem(&mut self, link: &ShareLink, joiner: impl Into<Actor>, single_use: bool) -> Result<Done> {
        let l = KeyActor::from_seed(&link.seed).id();
        let held = self.core.link_actors.contains_key(&l);
        if !held {
            self.hold_link(&link.seed)?;
        }
        let res = self.redeem_in(l, link, joiner.into(), single_use);
        if held {
            return res;
        }
        let dropped = self.drop_link(&l);
        res.and_then(|d| dropped.map(|()| d))
    }

    /// The role L gives on K now, where K's grant on the target is held too (spec/links.md §2 step 2).
    fn link_role(&self, link: &ShareLink) -> Option<Role> {
        let l = Actor::Key(KeyActor::from_seed(&link.seed).id());
        self.judged(|st| {
            st.grant_now(&link.target, &Actor::Thing(link.k))?;
            st.grant_now(&link.k, &l).map(|g| g.role)
        })
    }

    /// Whether `link` is known here to give `joiner` nothing more: it has joined (`joined_link`), or it has a
    /// role on the target by its grants (the public's aside, which may end) and the link has ended or its thing
    /// holds at most that role there.
    pub fn gives_no_more(&mut self, link: &ShareLink, joiner: &Tid) -> bool {
        if self.joined_link(&link.k) {
            return true;
        }
        let Some(has) = self.acting_role(joiner, &link.target) else { return false };
        self.link_ended(link) || self.judged(|st| st.grant_now(&link.target, &Actor::Thing(link.k))).is_some_and(|g| g.role <= has)
    }

    /// Whether this node can write a link's join now (spec/links.md §2): both grants are held, and it
    /// opens K's current key, which the join boxes.
    pub fn redeemable(&mut self, link: &ShareLink) -> bool {
        self.link_role(link).is_some() && self.judged(|st| st.write_key(&link.k).is_some())
    }

    fn redeem_in(&mut self, l: KeyActorId, link: &ShareLink, joiner: Actor, single_use: bool) -> Result<Done> {
        let (k, target) = (link.k, link.target);
        let role = self.link_role(link).ok_or(Error::Misuse("the link has ended, or its grants are not held here"))?;
        let grant = Grant { role, until: None, may_grant: false, retain: false, floor: None, keys: None, secret: None };
        // strongs to K and the target in the joiner's `holds.0`, unless the node closure holds them
        self.grant_signed_then(Some(k), k, joiner, &grant, History::All, move |tx| {
            // a commit of its own: a leave puts no grant (spec/commits.md §2 Opens)
            if single_use {
                lower_in(tx, Some(k), k, &Lowering { actor: Actor::Key(l), new: None, retain: Some(false) }, &[], None, None)?;
            }
            let d = joiner.thing().unwrap_or(tx.core.tid());
            let mut m = Mutation::new();
            for t in [k, target] {
                if !crate::closure::held_by_strong(tx, &t)? {
                    m.op(d, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) })?;
                }
            }
            if !m.is_empty() {
                Engine::commit_tx(tx, m)?;
            }
            Ok(())
        })
    }

    /// Redeems a locator (spec/links.md §5 Redeeming a locator): a strong to its target in `joiner`'s
    /// `holds.0`, unless the node closure holds the target by a strong, and nothing else. Written once the
    /// link reaches the target here (`reaches`): the strong then brings the target into
    /// `joiner`'s sync unit (spec/sync-set.md §2 T's keys open). Who writes it: this node, for a
    /// joiner it writes.
    pub fn redeem_locator(&mut self, link: &osis_blob::Locator, joiner: &Tid) -> Result<Done> {
        let (t, d) = (link.target, *joiner);
        if !self.reaches(&t) {
            return Err(Error::Misuse("the link's target is not reached here"));
        }
        let mut done = Done::default();
        let c = self.run(|tx| {
            if crate::closure::held_by_strong(tx, &t)? {
                return Ok(None);
            }
            let mut m = Mutation::new();
            m.op(d, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) })?;
            Engine::commit_tx(tx, m)
        })?;
        done.add(c);
        Ok(done)
    }

    /// A locator of `t` naming `peers` (spec/wire.md §10). `None` while `t`'s record is not held.
    pub fn locator(&mut self, t: &Tid, peers: Vec<osis_blob::DialHint>) -> Option<osis_blob::Locator> {
        self.core.exists(t).then_some(osis_blob::Locator { target: *t, peers })
    }

    /// Whether the public reads `t` by its own grant there, as held here (spec/permissions.md
    /// §1.2, `Core::public_reads`).
    pub fn public_reads(&self, t: &Tid) -> bool {
        self.core.public_reads(t)
    }

    /// Whether a locator of `t` reaches it here (spec/links.md §5 Redeeming a locator): the public's grant on
    /// `t` is held, or this node holds a role on it, the public's counting, by its grants as held.
    pub fn reaches(&self, t: &Tid) -> bool {
        self.public_reads(t) || self.core.exists(t) && self.core.role_here(t).is_some()
    }

    /// Whether the held role history shows `holder` put on `thing` and its grant over: removed, or
    /// past `until` (spec/links.md §2 Redeem). A holder not seen yet says nothing: its grant may be
    /// on its way.
    pub fn grant_gone(&mut self, thing: &Tid, actor: impl Into<Actor>) -> bool {
        let ts = super::now_ts(&self.core);
        self.core.timelines().get(thing).is_some_and(|tl| tl.ended(thing, ts).contains_key(&actor.into()))
    }

    /// Whether a link being redeemed has ended here (spec/links.md §2 Redeem): the held role history
    /// shows L's grant on K, or K's on the target the link names, removed or past `until`. Reads
    /// the clock up to the next `until` or role commit of K's and the target's components, so an
    /// `until` passing moves it.
    pub fn link_ended(&mut self, link: &ShareLink) -> bool {
        let l = KeyActor::from_seed(&link.seed).id();
        let _horizon = self.core.bound_to_horizon([link.k, link.target].into_iter());
        self.grant_gone(&link.k, l) || self.grant_gone(&link.target, link.k)
    }

    /// Whether `k` is a link a joiner this node acts as joined that has ended (spec/links.md
    /// §3, Joiner's leave): it holds K by a grant (`joiner_of`), and the held role
    /// history shows K's grant on the target K's record names removed or past `until`. The caller
    /// leaves K (`leave_link`): sync's duty follows it per thing (`osis_sync::life`). Only K's
    /// creator wrote that target, and it may remove any joiner anyway. Reads the clock up to the
    /// next `until` or role commit of K's and the target's components.
    pub fn joined_link_ended(&mut self, k: &Tid) -> bool {
        let Some(target) = self.core.created(k).and_then(|r| r.link_target()) else { return false };
        let _horizon = self.core.bound_to_horizon([*k, target].into_iter());
        self.joined_link(k) && self.grant_gone(&target, k)
    }

    /// The target link's thing `k`'s record names (spec/links.md §1); none for any other thing.
    pub fn link_target(&self, k: &Tid) -> Option<Tid> {
        self.core.created(k).and_then(|r| r.link_target())
    }

    /// Whether a joiner this node acts as holds link's thing `k` by a live grant (`joiner_of`): a
    /// redeem of its link writes no other (spec/links.md §2 Redeem). Reads the clock up to that
    /// grant's `until`.
    pub fn joined_link(&mut self, k: &Tid) -> bool {
        self.joiner_of(k).is_some()
    }

    /// The joiner of link's thing `k` this node acts as (spec/links.md §3): an actor on K by a live
    /// grant, neither K's mint admin nor a link's key actor (one granted may-grant), that is this
    /// node's or one it administers. Reads the clock up to that grant's `until`.
    pub fn joiner_of(&mut self, k: &Tid) -> Option<Actor> {
        let mint = self.core.created(k).map(osis_base::CreationRecord::actor);
        self.judged(|st| st.roster_of(k).into_iter().find(|(a, g)| Some(*a) != mint && !(g.may_grant && a.thing().is_none()) && st.joins(a)).map(|x| x.0))
    }

    /// Whether a join of link's thing `k` granting a joiner this node acts as is held while the grant of
    /// the key actor that signed it is lowered with no explicit write since: an unfinalized single-use
    /// race, whose finalization may still make that join stand (spec/links.md §2 Kept peers).
    pub fn join_unsettled(&mut self, k: &Tid) -> bool {
        let core = &self.core;
        let Some(tl) = core.timelines().get(k) else { return false };
        core.on_thing(k).filter_map(|c| tl.role_commit(&c)).any(|mc| {
            let l = Actor::Key(mc.key);
            mc.author == *k && mc.ops.iter().any(|o| o.target == *k && o.grant.is_some() && o.actor != l && core.joins(&o.actor)) && tl.lowered_unaudited(&l, k)
        })
    }

    /// The leave of link's thing `k` by the joiner this node acts as (`joined_link_ended`): a
    /// self-removal of its grant on K. Idempotent: once a leave is here, the grant is gone.
    pub fn leave_link(&mut self, k: &Tid) -> Result<Done> {
        let Some(actor) = self.joiner_of(k) else { return Ok(Done::default()) };
        self.lower(k, &Lowering { actor, new: None, retain: None })
    }

    /// Finalizes a link (spec/links.md §4): a sharer node's explicit removal from K of everyone who may add
    /// actors to it (`link_adders`), with the sharer's list, after `until` passed, after a single-use
    /// redemption (L's grant already gone: its entry is reset again, spec/permissions.md §2.1), or to end the
    /// link. K rotates in the same commit. The link ends with it, and so does its seed, where this node has it
    /// (`let_seeds_go`).
    pub fn finalize_link(&mut self, k: &Tid) -> Result<Done> {
        let (l, adders) = self.link_adders(k).ok_or(Error::Misuse("no link's thing, or its grants are not held here"))?;
        self.end_with(k, Lowering { actor: l, new: None, retain: Some(false) }, adders)
    }

    /// The removal `d` from K, with `adders` in the same commit.
    fn end_with(&mut self, k: &Tid, d: Lowering, mut adders: BTreeSet<Actor>) -> Result<Done> {
        let keeps: Vec<Tid> = self.held_links()?.iter().filter(|h| h.k == *k).map(|h| h.keep).collect();
        adders.remove(&d.actor);
        // a stranger may have granted this node itself
        adders.remove(&self.core.key_actor_of(None)?);
        let others: Vec<Actor> = adders.into_iter().collect();
        self.remove_signed_then(None, k, &d, &others, move |tx| let_seeds_go(tx, &keeps))
    }

    /// Who may add actors to link's thing `k`, or could sign a grant as from before its own ended (no explicit
    /// removal since): its link works while there is one. With a link key of K, ended or not. K's mint admin is
    /// none of them. `None`: no link key's grant on K is held.
    ///
    /// Invariant (security): whoever holds the link may hand its may-grant on to a key of its own, so ending L
    /// alone ends nothing.
    pub fn link_adders(&self, k: &Tid) -> Option<(Actor, BTreeSet<Actor>)> {
        let mint = self.core.created(k).map(osis_base::CreationRecord::actor);
        let tl = self.core.timelines().get(k)?;
        let named: BTreeSet<Actor> = tl.held_on(k).filter(|(_, _, o)| o.grant.is_some_and(|g| g.may_grant) && Some(o.actor) != mint).map(|x| x.2.actor).collect();
        let l = named.iter().copied().find(|a| a.thing().is_none())?;
        Some((l, named.into_iter().filter(|a| tl.paths().restored(a, k).1.is_some()).collect()))
    }

    /// The links whose seed this node holds (a `link:seed.0` on a thing minted with K's mint admin
    /// as admin, spec/links.md §1 Link; `flows::Kept::links`).
    pub fn held_links(&mut self) -> Result<Arc<Vec<HeldLink>>> {
        osis_base::memo::Memo::get_in(self, |e| &e.core.flows.links, &(), Self::held_links_read)
    }

    fn held_links_read(&mut self) -> Result<Arc<Vec<HeldLink>>> {
        let ak = super::ak(LINK_SEED)?;
        let keep: Vec<Tid> = self.core.ix.aspect_things.get(&ak).into_iter().flatten().copied().collect();
        let mut out = Vec::new();
        for t in keep {
            if let Some(Value::Map(m)) = self.get(&t, &ak)?
                && let (Some(Value::Weak(k)), Some(Value::Bytes(b))) = (m.get(&Value::Int(0)), m.get(&Value::Int(1)))
                && let Ok(seed) = <[u8; 32]>::try_from(b.as_slice())
                && let (Some(Value::Weak(target)), Some(Value::Bool(single_use))) = (m.get(&Value::Int(2)), m.get(&Value::Int(3)))
                && let Some(mint_admin) = self.mint_admin(k)
                && self.mint_admin(&t) == Some(mint_admin)
            {
                let ids: Vec<osis_base::CommitId> = self.core.on_thing(&t).collect();
                let here = ids.iter().any(|c| self.core.ix.commits.get(c).is_some_and(|m| m.origin == crate::events::Origin::Local && m.view.aspect(&t, LINK_SEED).is_some()));
                out.push(HeldLink { k: *k, l: KeyActor::from_seed(&Secret32::from_bytes(seed)).id(), mint_admin, target: *target, single_use: *single_use, keep: t, here });
            }
        }
        out.sort();
        out.dedup();
        Ok(Arc::new(out))
    }

    /// Whether this node finalizes the link of link's thing `k` now (spec/links.md §4
    /// Finalized; sync's `Life` writes it, `finalize_link`): it holds the link's seed thing and
    /// admin on K; L's grant on K expired (`until`, read on the memo clock, so its passing moves
    /// this), or its last write is not explicit (a self-removal, a finalize, a may-grant grant
    /// renewing it); and a complete pass of each
    /// unit of K read here began after this node first judged it so (noted
    /// here; spec/sync-status.md §1), so for an expiry the pass ended after `until`, and the
    /// frontier covers the joins that reached K's sources while the link worked. Idempotent
    /// across nodes: any one's finalization is that explicit write.
    pub fn link_finalize_due(&mut self, k: &Tid) -> Result<bool> {
        // a writer step (it notes the cause it judged), judged at now
        if !osis_base::memo::computing() {
            self.step_to_now();
        }
        let ls: Vec<KeyActorId> = self.held_links()?.iter().filter(|h| h.k == *k).map(|h| h.l).collect();
        let due = match self.core.timelines().get(k) {
            Some(tl) if !ls.is_empty() && self.core.own_role(k) == Some(Role::Admin) => {
                let edges: Vec<(KeyActorId, Option<osis_perm::Grant>)> = ls.iter().map(|l| (*l, tl.edges_at(None).get(&Actor::Key(*l), k).copied())).collect();
                // the last write on L's grant not explicit: a self-removal, a finalize, or a
                // may-grant grant over it once expired or removed (a seed holder's own, which
                // would otherwise keep L live past its end)
                let unaudited: Vec<KeyActorId> = ls.iter().filter(|l| tl.paths().last(&Actor::Key(**l), k).is_some_and(|(_, a)| !a.explicit)).copied().collect();
                self.core.time.at(|now| {
                    let ts = super::ts_at(now);
                    let due = edges.iter().any(|(l, e)| unaudited.contains(l) || e.is_some_and(|e| !e.alive_at(Some(ts))));
                    (due, edges.iter().filter_map(|(_, e)| e.and_then(|e| e.until)).map(|u| u.0).filter(|u| *u > now).min())
                })
            }
            _ => false,
        };
        let since = self.finalize_from(*k, due)?;
        Ok(due && self.core.thing_passed_after(k, since))
    }

    /// Removes one joiner of a link and ends the link (spec/links.md §4): the joiner, which may still hold the
    /// seed, goes with everyone who may add actors to K, in one commit under one rotation; the remaining joiners
    /// need a new link. One ended already: the joiner alone.
    pub fn remove_joiner(&mut self, k: &Tid, joiner: impl Into<Actor>, retain: Option<bool>) -> Result<Done> {
        let adders = self.link_adders(k).map(|x| x.1).unwrap_or_default();
        self.end_with(k, Lowering { actor: joiner.into(), new: None, retain }, adders)
    }

    /// Bearer use (spec/links.md §1): acts as L, writing nothing.
    pub fn bear(&mut self, link: &ShareLink) -> Result<KeyActorId> {
        self.hold_link(&link.seed)
    }
}

/// A link ends with L's removal from K: the things keeping its seed, which serve only a working
/// link, lose their mint admin S's strong to them (spec/links.md §4 Finalized), so each goes as any
/// thing whose last reference goes (spec/sync-set.md §3).
fn let_seeds_go(tx: &mut Tx<'_>, keeps: &[Tid]) -> Result<()> {
    let mut m = Mutation::new();
    for t in keeps {
        let Some(s) = tx.core.mint_admin(t) else { continue };
        if crate::engine::refs::strong_from(tx, &s, t)? {
            m.op(s, &ct::HOLDS, PathOp { path: Vec::new(), op: Op::Remove(Value::Strong(*t)) })?;
        }
    }
    if !m.is_empty() {
        Engine::commit_tx(tx, m)?;
    }
    Ok(())
}

impl crate::engine::State {
    /// Whether this node acts as `a` or administers it: whom it joins a link for.
    fn joins(&self, a: &Actor) -> bool {
        self.acts_as(a) || a.thing().is_some_and(|t| self.own_role(&t) == Some(Role::Admin))
    }
}

fn create_link_in(tx: &mut Tx<'_>, sharer: Tid, spec: &LinkSpec, seed: &Secret32) -> Result<(Tid, Tid, Done)> {
    if tx.core.usable(&sharer, tx.core.own_role(&sharer)) != Some(Role::Admin) {
        return Err(Error::Permission { tid: sharer, needs: Role::Admin });
    }
    let mut done = Done::default();
    let rec = crate::identity::link_record(sharer, spec.target, &mut *tx.rng);
    let (k, l) = (rec.tid(), KeyActor::from_seed(seed));
    let retains = crate::apply::validity::retain_default(tx.core, &spec.target);
    // K, an actor granting L, in one commit with its first key (spec/links.md §1)
    let mut m = Mutation::new();
    m.create(rec.clone());
    m.op(k, &ct::ACTOR, PathOp { path: Vec::new(), op: Op::Replace(Value::Bool(true)) })?;
    let who = Actor::Key(l.id());
    let secret = super::secret_for(tx, &k, &who);
    put_grant(tx, &mut m, k, who, &Grant { role: spec.role, until: spec.until, may_grant: true, retain: spec.until.is_some() && retains, floor: None, keys: Some(l.keys().clone()), secret: Some(secret) })?;
    let mut w = KeyWrite::new(&tx.core.st, k, |r| r.extend([(Actor::Thing(sharer), 0), (who, 0)]));
    w.knows(l.keys().clone());
    w.mints(&rec);
    w.grants(who, secret);
    w.rotate(tx, false)?;
    act::commit(tx, m, w, &mut done)?;
    // a joiner's removal from K reads K's default: the target's now
    if retains {
        let mut m = Mutation::new();
        m.set(k, &ct::RETENTION, &ct::RetentionSetting { retain: true, ..Default::default() })?;
        done.add(Engine::commit_tx(tx, m)?);
    }
    // K is new: the grant lowers nobody, so it carries no list
    let on_target = Grant { role: spec.role, until: None, may_grant: false, retain: false, floor: None, keys: None, secret: None };
    done.extend(grant_history(tx, None, spec.target, Actor::Thing(k), &on_target, None, History::All)?);
    let mut m = Mutation::new();
    m.op(k, &ct::HOLDS, PathOp { path: Vec::new(), op: Op::Add(Value::Strong(spec.target)) })?;
    done.add(Engine::commit_tx(tx, m)?);
    // the seed on a thing minted with S, held with K by strongs from S: every node holding S holds the
    // seed, may finalize and serves K to redeemers
    let mut m = Mutation::new();
    let keep = m.create(crate::identity::thing_record(sharer, None, &mut *tx.rng));
    for t in [keep, k] {
        m.op(sharer, &ct::HOLDS, PathOp { path: Vec::new(), op: Op::Add(Value::Strong(t)) })?;
    }
    m.op(keep, &super::ak(LINK_SEED)?, PathOp { path: Vec::new(), op: Op::Set(Value::Map([(Value::Int(0), Value::Weak(k)), (Value::Int(1), Value::Bytes(seed.expose().to_vec())), (Value::Int(2), Value::Weak(spec.target)), (Value::Int(3), Value::Bool(spec.single_use))].into_iter().collect())) })?;
    done.add(Engine::commit_tx(tx, m)?);
    Ok((k, keep, done))
}
