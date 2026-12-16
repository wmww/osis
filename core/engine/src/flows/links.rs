//! Share links (spec/links.md §1 Link, spec/wire.md §10): K an actor whose mint
//! admin is the sharer's thing, a holder of the target with the link's role; L the link key, a
//! thing minted with the key the link's seed derives, its secrets the seed's, with (r,
//! may-grant) on K. Redeem (a
//! may-grant grant signed as L, single use with L's self-removal in the same commit), bearer use,
//! finalization and removing a joiner are lowerings by a sharer node.

use super::{Done, put_grant};
use crate::engine::{Engine, Tx};
use crate::error::{Error, Result};
use crate::flows::grants::{History, grant_history};
use crate::rotation;
use crate::Mutation;
use osis_base::{Role, Tid, Value, Time};
use osis_crdt::{Op, PathOp};
use osis_crypto::Secret32;
use osis_keys::{box_holder, roles_up_to};
use osis_blob::ShareLink;
use osis_schema::core_types::{self as ct, Grant};
use std::sync::Arc;

/// The untyped aspect, on a thing minted with K's mint admin S, that keeps a link's seed.
pub const LINK_SEED: &str = "link:seed.0";

/// A link whose seed this node holds (`Engine::held_links`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct HeldLink {
    pub k: Tid,
    pub l: Tid,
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
    /// Creates a link to `spec.target` for `sharer` (a thing this node is admin of): K (mint
    /// admin `sharer`, an actor), L (minted with the key
    /// of a fresh seed, its minting signed by that key as L), L's grant (r, may-grant, `until`) on
    /// K with its boxes, K's grant on the target, and a thing minted with K's mint admin as admin
    /// keeping the seed. Returns the link and the seed thing.
    pub fn create_link(&mut self, sharer: &Tid, spec: &LinkSpec) -> Result<(ShareLink, Tid, Done)> {
        // redeeming reads K's unit as L (its roster shows K's grant on the target), which a
        // role below read does not give (spec/links.md §2 Redeem)
        if spec.role < Role::Read {
            return Err(Error::Misuse("a link gives read or above: grant sync to the holder's account instead"));
        }
        // a fresh seed, never copied to an unwiped stack array
        let (seed, k) = self.run(|tx| Ok((Secret32::random(&mut *tx.rng), crate::identity::link_record(*sharer, spec.target, &mut *tx.rng))))?;
        let l = self.hold_link_key(seed.clone(), k.tid())?;
        let res = self.run(|tx| create_link_in(tx, *sharer, spec, k.clone(), l, &seed));
        let dropped = self.drop_link_key(&l);
        let (k, keep, done) = res?;
        self.after_commit(dropped);
        Ok((ShareLink { seed, target: spec.target, k, peers: spec.peers.clone(), single_use: spec.single_use }, keep, done))
    }

    /// Redeems a link once K's unit was downloaded (node-sync;
    /// `hold_link_key` came first so L's boxes open): signing as L, a may-grant grant
    /// of `grantee` (a thing this node acts for, or this node) to K with the link's role and K's boxes;
    /// `single_use` also removes L's own grant in the same commit. Deposited under K's unit
    /// unless the role is write or above. Leaves the seed held as it was: a caller holding it
    /// keeps it (a redeemer proves L until its join is at a source, spec/links.md §2 Redeem).
    pub fn redeem(&mut self, link: &ShareLink, grantee: &Tid, single_use: bool) -> Result<Done> {
        let l = crate::identity::link_key_tid(&link.seed, link.k);
        let held = self.core.link_keys.contains_key(&l);
        if !held {
            self.hold_link_key(link.seed.clone(), link.k)?;
        }
        let res = self.redeem_in(l, link, *grantee, single_use);
        if !held {
            let dropped = self.drop_link_key(&l);
            return res.and_then(|d| dropped.map(|()| d));
        }
        res
    }

    /// Whether this node can write a link's join now (spec/links.md §2, Redeem steps 3-4):
    /// the target's roster here lists K, K's lists L, both alive, and K's keyset is held (the join seals K's secrets to the
    /// grantee). K's unit brings L's grant and K's keyset as separate bodies, the keyset's
    /// wrapped under the epoch it supersedes and so fetched last: L listed says nothing of it.
    pub fn redeemable(&mut self, link: &ShareLink) -> bool {
        let l = crate::identity::link_key_tid(&link.seed, link.k);
        let ts = osis_base::Ts::make(self.core.now(), 0).unwrap_or_default();
        // the target is the link text's word: K's grant on it held first (step 3)
        let on_target = self.roster(&link.target).get(&link.k).is_some_and(|e| e.alive_at(Some(ts)));
        let Some(role) = self.roster(&link.k).get(&l).filter(|e| on_target && e.alive_at(Some(ts))).map(|e| e.role) else { return false };
        // the join boxes K's current secret of each role up to L's: read through the memo, so
        // their arrival makes a waiting redeem due
        self.epochs(&link.k).is_some_and(|e| roles_up_to(role).into_iter().all(|r| e.role(r).current().iter().any(|x| e.role(r).secret(x).is_some())))
    }

    fn redeem_in(&mut self, l: Tid, link: &ShareLink, grantee: Tid, single_use: bool) -> Result<Done> {
        let k = link.k;
        let cur = self.roster(&k).get(&l).copied().ok_or(Error::Misuse("the link is no holder of K (finalized or unknown)"))?;
        if !cur.alive_at(Some(osis_base::Ts::make(self.core.now(), 0).unwrap_or_default())) {
            return Err(Error::Misuse("the link expired"));
        }
        if !self.roster(&link.target).get(&k).is_some_and(|e| e.alive_at(Some(osis_base::Ts::make(self.core.now(), 0).unwrap_or_default()))) {
            return Err(Error::Misuse("K's grant on the link's target is not held here"));
        }
        let grant = Grant { role: cur.role, until: None, may_grant: false, retain: false, floor: None };
        // L signs with its own role, so the grant deposits only below write; a redeem holds K
        // and the target (spec/links.md §2 Redeeming): strongs to both in the joiner's `holds.0`,
        // unless the node closure holds them
        let target = link.target;
        self.grant_signed_then(Some(l), k, grantee, &grant, single_use, History::All, move |tx| {
            let d = grantee;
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

    /// A locator of `t` naming `peers` (spec/wire.md §10): the first sharing point on `t`'s
    /// record chain named where it is not `t`. `None` while `t`'s record is not held.
    pub fn locator(&mut self, t: &Tid, peers: Vec<osis_blob::DialHint>) -> Result<Option<osis_blob::Locator>> {
        if !self.core.exists(t) {
            return Ok(None);
        }
        let point = self.chain_to_point(t).last().copied();
        Ok(Some(osis_blob::Locator { target: *t, peers, point }))
    }

    /// Whether the public reads `t` by its own grant there, as held here (spec/permissions.md
    /// §1.2, `Core::public_reads`).
    pub fn public_reads(&self, t: &Tid) -> bool {
        self.core.public_reads(t)
    }

    /// Whether a locator of `t` reaches it here (spec/links.md §5 Redeeming a locator): the public's grant on
    /// `t` is held, or this node holds a role on it, the public's counting, by its grants as held.
    pub fn reaches(&self, t: &Tid) -> bool {
        self.public_reads(t) || self.core.exists(t) && crate::rotation::role_here(&self.core, t).is_some()
    }

    /// Whether the held role history shows `holder` put on `thing` and its grant over: removed, or
    /// past `until` (spec/links.md §2 Redeem). A holder not seen yet says nothing: its grant may be
    /// on its way.
    pub fn grant_gone(&mut self, thing: &Tid, holder: &Tid) -> bool {
        let ts = super::now_ts(&self.core);
        self.core.timelines().get(thing).is_some_and(|tl| tl.ended(thing, ts).contains_key(holder))
    }

    /// Whether a link being redeemed has ended here (spec/links.md §2 Redeem): the held role history
    /// shows L's grant on K, or K's on the target the link names, removed or past `until`. Reads
    /// the clock up to the next `until` or role commit of K's and the target's components, so an
    /// `until` passing moves it.
    pub fn link_ended(&mut self, link: &ShareLink) -> bool {
        let l = crate::identity::link_key_tid(&link.seed, link.k);
        let _horizon = self.core.bound_to_horizon([link.k, link.target].into_iter());
        self.grant_gone(&link.k, &l) || self.grant_gone(&link.target, &link.k)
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

    /// The joiner of link's thing `k` this node acts as (spec/links.md §2 Redeem: an own thing
    /// or a thing its own things administer, such as its account): a holder of `k` by a live
    /// grant, neither K's mint admin (it holds K by K's record) nor a link key of K. Reads the
    /// clock up to that grant's `until`.
    pub fn joiner_of(&mut self, k: &Tid) -> Option<Tid> {
        let me = self.core.tid();
        let mint = self.mint_admin(k);
        let grants: Vec<(Tid, osis_perm::Grant)> = self.core.timelines().get(k).map(|tl| tl.edges_at(None).holders(k).map(|(h, e)| (*h, *e)).collect()).unwrap_or_default();
        let ours: Vec<(Tid, osis_perm::Grant)> = grants.into_iter().filter(|(h, _)| Some(*h) != mint && self.core.created(h).is_none_or(|r| r.link_key_of() != Some(*k)) && (*h == me || self.core.role_now(&me, h) == Some(Role::Admin))).collect();
        self.core.time.at(|now| {
            let alive = ours.iter().find(|(_, e)| e.alive_at(Some(super::ts_at(now)))).map(|(h, _)| *h);
            (alive, ours.iter().filter_map(|(_, e)| e.until).map(|u| u.0).filter(|u| *u > now).min())
        })
    }

    /// Whether a join of link's thing `k` granting a joiner this node acts as (as `joiner_of`
    /// finds it) is held while its link key L's grant on `k` is lowered with no explicit write
    /// since: an unfinalized single-use race, whose finalization may still make that join stand
    /// (spec/links.md §2 First contact, Finalized). The redeemer keeps the link's peers
    /// meanwhile, so the finalization reaches it.
    pub fn join_unsettled(&mut self, k: &Tid) -> bool {
        let me = self.core.tid();
        let core = &self.core;
        let Some(tl) = core.timelines().get(k) else { return false };
        let joiner = |h: &Tid| *h == me || core.role_now(&me, h) == Some(Role::Admin);
        core.on_thing(k).filter_map(|c| tl.role_commit(&c)).any(|mc| {
            core.created(&mc.author).is_some_and(|r| r.link_key_of() == Some(*k))
                && mc.ops.iter().any(|o| o.target == *k && o.grant.is_some() && o.holder.thing().is_some_and(|h| h != mc.author && joiner(&h)))
                && tl.lowered_unaudited(&mc.author, k)
        })
    }

    /// The leave of link's thing `k` by the joiner this node acts as (`joined_link_ended`): a
    /// self-removal of its grant on K. Idempotent: once a leave is here, the grant is gone.
    pub fn leave_link(&mut self, k: &Tid) -> Result<Done> {
        let Some(holder) = self.joiner_of(k) else { return Ok(Done::default()) };
        self.lower(k, &crate::flows::Lowering { holder, new: None, retain: None })
    }

    /// Finalizes a link (spec/links.md §4 Finalized): a sharer node's plain removal of L from K,
    /// an explicit lowering with the sharer's frontier, after `until` passed, after a single-use
    /// redemption (L's grant already gone: its entry is reset again, spec/permissions.md §2.1), or
    /// to end the link. K rotates before its next encryption (L's departure). The link ends
    /// with it, and so does its seed (`let_seeds_go`).
    pub fn finalize_link(&mut self, k: &Tid, l: &Tid) -> Result<Done> {
        let keeps = self.link_seeds(k, l)?;
        self.remove_signed_then(None, k, &crate::flows::Lowering { holder: *l, new: None, retain: Some(false) }, &[], move |tx| let_seeds_go(tx, &keeps))
    }

    /// The things keeping the seed of link (K `k`, L `l`) held here (`HeldLink::keep`).
    fn link_seeds(&mut self, k: &Tid, l: &Tid) -> Result<Vec<Tid>> {
        Ok(self.held_links()?.iter().filter(|h| h.k == *k && h.l == *l).map(|h| h.keep).collect())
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
                out.push(HeldLink { k: *k, l: crate::identity::link_key_tid(&Secret32::from_bytes(seed), *k), mint_admin, target: *target, single_use: *single_use, keep: t, here });
            }
        }
        out.sort();
        out.dedup();
        Ok(Arc::new(out))
    }

    /// The link keys L of link's thing `k` this node finalizes now (spec/links.md §4
    /// Finalized; sync's `Life` writes each, `finalize_link`): it holds the link's seed thing and
    /// admin on K; L's grant on K expired (`until`, read on the memo clock, so its passing moves
    /// this), or its last write is not explicit (a self-removal, a finalize, a may-grant grant
    /// renewing it); and a complete pass of each
    /// unit of K read here began after this node first judged it so (`Cause::Finalize`, noted
    /// here; spec/sync-status.md §1), so for an expiry the pass ended after `until`, and the
    /// frontier covers the joins that reached K's sources while the link worked. Idempotent
    /// across nodes: any one's finalization is that explicit write.
    pub fn link_finalize_due(&mut self, k: &Tid) -> Result<Vec<Tid>> {
        // a writer step (it notes the cause it judged), judged at now
        if !osis_base::memo::computing() {
            self.step_to_now();
        }
        let me = self.core.tid();
        let ls: Vec<Tid> = self.held_links()?.iter().filter(|h| h.k == *k).map(|h| h.l).collect();
        let due: Vec<Tid> = match self.core.timelines().get(k) {
            Some(tl) if !ls.is_empty() && self.core.role_now(&me, k) == Some(Role::Admin) => {
                let edges: Vec<(Tid, Option<osis_perm::Grant>)> = ls.iter().map(|l| (*l, tl.edges_at(None).get(l, k).copied())).collect();
                // the last write on L's grant not explicit: a self-removal, a finalize, or a
                // may-grant grant over it once expired or removed (a seed holder's own, which
                // would otherwise keep L live past its end)
                let unaudited: Vec<Tid> = ls.iter().filter(|l| tl.paths().last(&osis_base::Holder::Thing(**l), k).is_some_and(|(_, a)| !a.explicit)).copied().collect();
                self.core.time.at(|now| {
                    let ts = super::ts_at(now);
                    let due = edges.iter().filter(|(l, e)| unaudited.contains(l) || e.is_some_and(|e| !e.alive_at(Some(ts)))).map(|(l, _)| *l).collect();
                    (due, edges.iter().filter_map(|(_, e)| e.and_then(|e| e.until)).map(|u| u.0).filter(|u| *u > now).min())
                })
            }
            _ => Vec::new(),
        };
        let since = self.judge_cause(crate::waits::held::Cause::Finalize(*k), !due.is_empty())?;
        if due.is_empty() {
            return Ok(due);
        }
        let ids = self.opened_ids(k)?;
        Ok(if self.passed_after(ids.iter(), since) { due } else { Vec::new() })
    }

    /// Removes one joiner of a link (spec/links.md §4 Finalized): removes the joiner and L (the
    /// joiner may still hold the seed) in one commit under one rotation of K (spec/commits.md
    /// §2); the remaining joiners need a new link. L unknown (the link ended, its seed gone) or
    /// already gone from K (a used single-use link): the joiner alone.
    pub fn remove_joiner(&mut self, k: &Tid, l: Option<&Tid>, joiner: &Tid, retain: Option<bool>) -> Result<Done> {
        let d = crate::flows::Lowering { holder: *joiner, new: None, retain };
        let Some(l) = l.filter(|l| self.core.timelines().get(k).is_some_and(|tl| tl.edges_at(None).get(l, k).is_some())) else {
            return self.remove_signed(None, k, &d, &[]);
        };
        let keeps = self.link_seeds(k, l)?;
        self.remove_signed_then(None, k, &d, std::slice::from_ref(l), move |tx| let_seeds_go(tx, &keeps))
    }

    /// Bearer use (spec/links.md §1 Bearer use): act as L without writing anything; reads open
    /// through L's boxes once K's unit is downloaded. Returns L.
    pub fn bear(&mut self, link: &ShareLink) -> Result<Tid> {
        self.hold_link_key(link.seed.clone(), link.k)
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

fn create_link_in(tx: &mut Tx<'_>, sharer: Tid, spec: &LinkSpec, krec: osis_base::CreationRecord, l: Tid, seed: &Secret32) -> Result<(Tid, Tid, Done)> {
    let me = tx.core.tid();
    if crate::engine::secrets::usable_role_now(tx.core, &me, &sharer) != Some(Role::Admin) {
        return Err(Error::Permission { tid: sharer, needs: Role::Admin });
    }
    let mut done = Done::default();
    // K, an actor, in one commit with its secrets
    let lid = crate::identity::Identity::link_key(seed.clone(), krec.tid());
    // K is an actor from its minting: its keysets carry KEM keys (spec/keys.md §1, Published
    // KEM keys)
    tx.publishing.push(krec.tid());
    let k = rotation::mint_actor(tx, krec, None, &mut done)?;
    // L: minted with the seed's key, its secrets the seed's, signed by that key as L
    rotation::mint_actor(tx, lid.record().clone(), Some(seed), &mut done)?;
    debug_assert_eq!(lid.tid(), l);
    // L's grant (r, may-grant, until) with its boxes, sealed to L's keysets
    let epochs = tx.core.epochs(&k).ok_or(Error::Misuse("K's secrets"))?;
    let rcpt = super::recipient(tx, l, spec.role)?;
    let hist = crate::rotation::history_boxes(tx, &sharer, &k)?;
    let boxes = box_holder(&k, &epochs, &hist, &rcpt, &roles_up_to(spec.role), &mut *tx.rng)?.ok_or(Error::Misuse("L's keys"))?;
    let mut m = Mutation::new();
    // its `until` passing says what the target's default says now (spec/keys.md §16, Retain)
    let retain = spec.until.is_some() && crate::apply::validity::retain_default(tx.core, &spec.target);
    put_grant(&mut m, k, l, &Grant { role: spec.role, until: spec.until, may_grant: true, retain, floor: None })?;
    super::put_secrets(&mut m, k, &boxes, false)?;
    done.add(Engine::commit_tx(tx, m)?);
    // a joiner's removal from K reads K's default: the target's now
    if crate::apply::validity::retain_default(tx.core, &spec.target) {
        let mut m = Mutation::new();
        m.set(k, &ct::RETENTION, &ct::RetentionSetting { retain: true, ..Default::default() })?;
        done.add(Engine::commit_tx(tx, m)?);
    }
    // K on the target, which K holds by a strong: K's sync unit carries the target, and so K's
    // grant on it, to a redeemer (spec/links.md §2 Redeem step 3)
    let target_grant = Grant { role: spec.role, until: None, may_grant: false, retain: false, floor: None };
    // K is new: the grant lowers nobody, so it carries no frontier
    done.extend(grant_history(tx, None, spec.target, k, &target_grant, false, None, History::All)?);
    let mut m = Mutation::new();
    m.op(k, &ct::HOLDS, PathOp { path: Vec::new(), op: Op::Add(Value::Strong(spec.target)) })?;
    done.add(Engine::commit_tx(tx, m)?);
    // the seed on a thing minted with K's mint admin S as admin (spec/links.md §1 Link), held
    // with K by strongs from S's `holds.0`: every node holding S holds the seed, may finalize and
    // serves K's unit to redeemers
    let mut m = Mutation::new();
    let keep = m.create(crate::identity::thing_record(sharer, None, &mut *tx.rng));
    for t in [keep, k] {
        m.op(sharer, &ct::HOLDS, PathOp { path: Vec::new(), op: Op::Add(Value::Strong(t)) })?;
    }
    m.op(keep, &super::ak(LINK_SEED)?, PathOp { path: Vec::new(), op: Op::Set(Value::Map([(Value::Int(0), Value::Weak(k)), (Value::Int(1), Value::Bytes(seed.expose().to_vec())), (Value::Int(2), Value::Weak(spec.target)), (Value::Int(3), Value::Bool(spec.single_use))].into_iter().collect())) })?;
    done.add(Engine::commit_tx(tx, m)?);
    Ok((k, keep, done))
}
