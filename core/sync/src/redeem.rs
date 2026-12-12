//! First contact through a link (spec/links.md §2 First contact), on the redeemer's side.
//!
//! `redeem` keeps the link durably (store rows `r/`, shredded: they hold the seed) and follows
//! it in the engine for this start (`Engine::follow_link`: L held, K's unit read in the sync
//! set), so the node proves L and its boxes open; the
//! link's peers are dial hints. Once the join can be written
//! (`Engine::redeemable`: the target's roster lists K, K's lists L, K's keyset is held) it is
//! written (`Engine::redeem`, which writes strongs to K and the target in D, so
//! both sync by the sync set from then on, link or not), once; the link is kept, and L held at
//! every start, until the join is held at a source of K's unit (status's view, spec/sync-status.md
//! §2: the join is an own commit while L is followed, `Engine::own_commits`); then it
//! is unfollowed and L forgotten (spec/links.md §2 Redeem), its peers kept as dial hints (rows
//! `p/`, no seed) while the account holds K by a grant (`Engine::joined_link`; so too for a
//! link forgotten because a sibling joined), which is while the account reads the target through
//! K, or while its join may still come to stand (`Engine::join_unsettled`: a single-use race lost
//! by its own view, which the sharer's finalization may flip and must reach it to). So a redeem dropped or a restart before
//! the join reached the sharer's node still completes (`redeem-dropped-before-delivery`).
//!
//! One rule says whether there is anything to write: the account holding K by a grant
//! (`Engine::joined_link`, a join by this node or a sibling). Then `redeem` answers `Done` at once,
//! with no row, and a redeem under way is forgotten. A link that ends before the join (the held
//! role history shows L's grant on K, or K's on the target, removed or past `until`) is forgotten
//! the same way, and redeeming it again answers `Never`. So is a link not joined within the node's
//! follow time (`Policy::follow_link_ms`, from the redeem's start kept in its row, judged on the
//! engine's clock, whose wake comes through `Engine::clock_next`): a sharer that never answers is
//! followed no longer (spec/links.md §2 Redeem); the user may redeem it again. A joined link has no
//! follow time: its join is an own write waiting for a source like any other, and the seed is its
//! only way there (spec/links.md §2 Redeem). Limit: a node stopping between the join's write and
//! its row's forgets the link at its next start (the join is the account's), so that join waits
//! for a source through D's strong to K alone. Not built: the other end, every route refusing L's static
//! entry (a link ended before its join was taken is followed until then).
//!
//! Finalize is the sharer's engine's, on a complete pass of K's unit (status tells it).
//!
//! A locator (spec/links.md §5 Redeeming a locator) has no join: `redeem_locator` follows it in the engine
//! (`Engine::follow_locator`: the sharing point it names opened by the public's claims, the
//! target wanted); once the locator reaches its target (`Engine::reaches`) it writes the strong
//! to the target in the joiner's `holds.0` (`Engine::redeem_locator`), and forgets it once the
//! node closure holds the target by that strong, its peers kept as a joined link's are. It is kept
//! as a share link's is (a row `r/` under its target, not shredded: no secret), so a restart
//! goes on with it. Its follow time is a share link's, except that a locator to the thing the node
//! root's `settings^.0` names (pairing) is followed until held: no time ends it.
//!
//! Pairing (notes/accounts.md) hands over the account's locator: redeemed like any, so a
//! node paired and restarted before it entered the account still dials the pairer.

use crate::types::{FromEngine, OrFail};
use crate::types::{Cx, Here, Result, Unit, Waiting};
use osis_base::memo::{Effects, Stamped};
use osis_base::{CommitId, Tid, Time};
use osis_engine::Engine;
use osis_blob::{DialHint, Link, Locator, ShareLink};
use osis_store::Shred;
use std::collections::{BTreeMap, BTreeSet};

const ROWS: &[u8] = b"r/";
/// A link's or locator's peers kept once it is no longer redeemed (`peers_kept`), by the thing
/// they serve: a link's K, a locator's target.
const PEERS: &[u8] = b"p/";

#[derive(Clone, Debug)]
struct Pending {
    link: ShareLink,
    /// When this node started redeeming it (node clock): its follow time runs from here.
    since: Time,
    /// Whom the join grants K (spec/links.md §2 Redeem: an own thing or a thing its own
    /// things administer, such as the node's account).
    joiner: Tid,
    joined: Option<CommitId>,
}

/// A link's peers as dial hints.
fn link_hints(link: &ShareLink) -> Vec<DialHint> {
    link.peers.clone()
}

/// A redeem's durable row (`r/`, keyed by K or a locator's target), either kind of link:
/// `[joined: 0 | 1 commit][since][joiner][link text]`.
fn encode_row(link: &Link, since: Time, joiner: &Tid, joined: Option<CommitId>) -> Result<Vec<u8>> {
    let text = link.to_text().map_err(|_| crate::types::Error::Fault("link text"))?;
    let joined = joined.map_or(vec![0], |c| [&[1u8][..], &c.0].concat());
    Ok([joined, since.0.to_be_bytes().to_vec(), joiner.as_bytes().to_vec(), text.into_bytes()].concat())
}

fn decode_row(v: &[u8]) -> Option<(Link, Time, Tid, Option<CommitId>)> {
    let (joined, rest) = match v.first()? {
        0 => (None, v.get(1..)?),
        _ => (Some(CommitId(v.get(1..33)?.try_into().ok()?)), v.get(33..)?),
    };
    let since = Time(u64::from_be_bytes(rest.get(..8)?.try_into().ok()?));
    let joiner = Tid::from_bytes(rest.get(8..8 + osis_base::format::TID_LEN)?.try_into().ok()?);
    let link = Link::from_text(std::str::from_utf8(rest.get(8 + osis_base::format::TID_LEN..)?).ok()?).ok()?;
    Some((link, since, joiner, joined))
}

impl Pending {
    fn encode(&self) -> Result<Vec<u8>> {
        encode_row(&Link::Share(self.link.clone()), self.since, &self.joiner, self.joined)
    }
}

impl LocatorPending {
    fn encode(&self) -> Result<Vec<u8>> {
        encode_row(&Link::Locator(self.link.clone()), self.since, &self.joiner, None)
    }
}

fn row_key(k: &Tid) -> Vec<u8> {
    [ROWS, k.as_bytes()].concat()
}

fn peers_key(k: &Tid) -> Vec<u8> {
    [PEERS, k.as_bytes()].concat()
}

/// Whether a link's or locator's peers stay dial hints once it is no longer redeemed (spec/links.md
/// §2 Kept peers): while the node follows the thing they serve, `k` (a link's K, a locator's
/// target): a joiner this node acts as holds it by a grant (`Engine::joiner_of`), a join of it may
/// still come to stand (`Engine::join_unsettled`), or a strong of the node closure names it or a
/// link's target (`Engine::strong_in_closure`). One lifetime for every kept peer row, whatever
/// ended the role.
fn peers_kept(engine: &mut Engine, k: &Tid) -> Result<bool> {
    let target = engine.link_target(k);
    Ok(engine.joiner_of(k).is_some() || engine.join_unsettled(k) || engine.strong_in_closure(k).local()? || match target {
        Some(t) => engine.strong_in_closure(&t).local()?,
        None => false,
    })
}

fn encode_peers(hints: &[DialHint]) -> Vec<u8> {
    osis_base::cbor::encode(&osis_base::Value::List(hints.iter().map(DialHint::to_value).collect()))
}

fn decode_peers(v: &[u8]) -> Option<Vec<DialHint>> {
    let osis_base::Value::List(l) = osis_base::cbor::decode(v, &osis_base::cbor::Limits::DEFAULT).ok()? else { return None };
    l.iter().map(|x| DialHint::from_value(x, usize::MAX, "kept link peer").ok()).collect()
}

/// What a link not joined yet waits on.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    /// The join cannot be written yet (`Engine::redeemable`).
    Waiting,
    /// The join can be written.
    Ready,
    /// The link has ended (`Engine::link_ended`): the redeemer stops.
    Ended,
    /// The account holds K by a join another node wrote (`Engine::joined_link`): held here, so at
    /// a source; the redeemer stops.
    Joined,
    /// Not joined within the node's follow time: the redeemer stops.
    GaveUp,
}

/// A locator being redeemed (`redeem_locator`).
#[derive(Clone, Debug)]
struct LocatorPending {
    link: Locator,
    since: Time,
    joiner: Tid,
}

/// What a locator being redeemed waits on.
#[derive(Clone, Copy, PartialEq, Debug)]
enum LocatorStage {
    /// The locator does not reach its target here yet (no role on it held, the public's counting).
    Waiting,
    /// It is: the strong can be written.
    Ready,
    /// The node closure holds the target: nothing to write.
    Held,
    /// Not redeemed within the node's follow time.
    GaveUp,
}

#[derive(Clone)]
pub struct Redemptions {
    started: bool,
    pending: BTreeMap<Tid, Pending>,
    /// Locators being redeemed, by target.
    locators: BTreeMap<Tid, LocatorPending>,
    locators_ready: Effects<Tid, LocatorStage>,
    /// Stamped: the driver follows the dial hints as they move.
    hints: Stamped<Tid, Vec<DialHint>>,
    ready: Effects<Tid, Stage>,
    held: Effects<Tid, bool>,
    /// Links and locators no longer redeemed whose peers stay dial hints (rows `p/`, by the
    /// thing they serve) while `peers_kept` holds.
    kept: Effects<Tid, bool>,
    /// Links and locators followed so far: each a change that could make a peer share
    /// something (the dials' quiet candidates are due again).
    follows: u64,
}

impl Default for Redemptions {
    fn default() -> Self {
        Redemptions { started: false, pending: BTreeMap::new(), locators: BTreeMap::new(), locators_ready: Effects::new("redeem: locator ready"), hints: Stamped::default(), ready: Effects::new("redeem: link ready"), held: Effects::new("redeem: join held"), kept: Effects::new("redeem: kept peers"), follows: 0 }
    }
}

impl Redemptions {
    /// A start: the links being redeemed are followed again from the store, before any module
    /// reads the sync set (`leave` judges what left it by the set as it stands). Whether it
    /// started now.
    pub fn start(&mut self, cx: &mut Cx) -> Result<bool> {
        self.begin(&mut Here::of(cx, None))
    }

    fn begin(&mut self, h: &mut Here<'_>) -> Result<bool> {
        if self.started {
            return Ok(false);
        }
        self.load(h)?;
        self.started = true;
        Ok(true)
    }

    /// Whether anything acted.
    pub fn settle(&mut self, cx: &mut Cx, status: &crate::status::Status) -> Result<bool> {
        let h = &mut Here::of(cx, Some(status));
        let started = self.begin(h)?;
        Ok(self.step(h)? | started)
    }

    /// First contact through a link (spec/links.md §2 First contact): a share link durable until the join
    /// is held elsewhere, `Done` once the join is written; a locator durable until the strong
    /// to its target is written (`Done` once the node closure holds it, spec/links.md §5 Redeeming a locator).
    /// A store failure closes the node (`OrFail`): it can never be redeemed in this open.
    pub fn redeem(&mut self, cx: &mut Cx, link: &Link, joiner: Tid) -> Waiting {
        let h = &mut Here::of(cx, None);
        let r = match link {
            Link::Share(l) => self.redeem_share(h, l, joiner),
            Link::Locator(l) => self.redeem_locator(h, l, joiner),
        };
        r.or_fail(h.engine, h.store).unwrap_or(Waiting::Never("the node closed: its store failed"))
    }

    /// Whether a link or locator being redeemed here names the node of dialable key `key` among
    /// its peers: what it waits for may come from there (spec/sync-opens.md §1 Keep or close).
    pub fn redeeming_at(&self, key: &[u8; 32]) -> bool {
        let names = |peers: &[DialHint]| peers.iter().any(|h| h.dialable == *key);
        self.pending.values().any(|p| names(&p.link.peers)) || self.locators.values().any(|p| names(&p.link.peers))
    }

    /// Dial hints from links and locators being redeemed, and joined links' peers: dial
    /// candidates (spec/sync-opens.md §1), for dialing only. Stamped reads: the driver follows
    /// them in an `Effects` key, read again only as they move.
    pub fn dial_hints(&self) -> BTreeSet<DialHint> {
        self.hints.values().flatten().cloned().collect()
    }

    /// Every link being redeemed is held again.
    fn load(&mut self, h: &mut Here<'_>) -> Result<()> {
        for (k, v) in h.store.with_tx(|t| t.scan_local(ROWS, b"", usize::MAX))? {
            let Some(k) = k.get(ROWS.len()..).and_then(|x| <[u8; 15]>::try_from(x).ok()).map(Tid::from_bytes) else { continue };
            match decode_row(&v) {
                Some((Link::Share(link), since, joiner, joined)) => self.follow(h, k, Pending { link, since, joiner, joined })?,
                Some((Link::Locator(link), since, joiner, None)) => self.follow_locator(h, LocatorPending { link, since, joiner })?,
                _ => {}
            }
        }
        for (k, v) in h.store.with_tx(|t| t.scan_local(PEERS, b"", usize::MAX))? {
            let Some(hints) = decode_peers(&v) else { continue };
            let Some(k) = k.get(PEERS.len()..).and_then(|x| <[u8; 15]>::try_from(x).ok()).map(Tid::from_bytes) else { continue };
            if !self.pending.contains_key(&k) {
                self.hints.insert(k, hints);
                self.kept.want(k);
            }
        }
        Ok(())
    }

    fn follow(&mut self, h: &mut Here<'_>, k: Tid, p: Pending) -> Result<()> {
        h.engine.follow_link(&p.link).local()?;
        self.follows += 1;
        match p.joined {
            None => self.ready.want(k),
            Some(_) => self.held.want(k),
        }
        self.hints.insert(k, link_hints(&p.link));
        self.pending.insert(k, p);
        Ok(())
    }

    fn redeem_share(&mut self, h: &mut Here<'_>, link: &ShareLink, joiner: Tid) -> Result<Waiting> {
        // a redeem before this start's: the kept row, with its start
        if !self.pending.contains_key(&link.k)
            && let Some((Link::Share(l), since, joiner, joined)) = h.store.with_tx(|t| t.get_local(&row_key(&link.k)))?.as_deref().and_then(decode_row)
        {
            self.follow(h, link.k, Pending { link: l, since, joiner, joined })?;
        }
        if let Some(p) = self.pending.get(&link.k) {
            return Ok(if p.joined.is_some() { Waiting::Done } else { Waiting::Pending });
        }
        // joined (here or at a sibling), the link forgotten or never followed here: nothing to write
        if h.engine.joined_link(&link.k) {
            return Ok(Waiting::Done);
        }
        if h.engine.link_ended(link) {
            return Ok(Waiting::Never("the link has ended"));
        }
        let p = Pending { link: link.clone(), since: h.now, joiner, joined: None };
        let row = p.encode()?;
        h.store.with_tx(|t| t.put_local(&row_key(&link.k), &row, Shred::Yes))?;
        self.follow(h, link.k, p)?;
        Ok(Waiting::Pending)
    }

    /// Redeems a locator (module doc): `Done` once the node closure holds its target. A
    /// locator of a target held already adds its peers to the kept ones (spec/links.md §5): it
    /// may name a holder no other address reaches.
    fn redeem_locator(&mut self, h: &mut Here<'_>, link: &Locator, joiner: Tid) -> Result<Waiting> {
        let t = link.target;
        if h.engine.holds_by_strong(&t).local()? {
            if !link.peers.is_empty() && peers_kept(h.engine, &t)? {
                self.keep_peers(h, t, &link.peers)?;
            }
            return Ok(Waiting::Done);
        }
        if !self.locators.contains_key(&t) {
            let p = LocatorPending { link: link.clone(), since: h.now, joiner };
            let row = p.encode()?;
            h.store.with_tx(|x| x.put_local(&row_key(&t), &row, Shred::No))?;
            self.follow_locator(h, p)?;
        }
        Ok(Waiting::Pending)
    }

    fn follow_locator(&mut self, h: &mut Here<'_>, p: LocatorPending) -> Result<()> {
        let t = p.link.target;
        h.engine.follow_locator(&p.link).local()?;
        self.follows += 1;
        self.hints.insert(t, p.link.peers.clone());
        self.locators.insert(t, p);
        self.locators_ready.want(t);
        Ok(())
    }

    fn step(&mut self, h: &mut Here<'_>) -> Result<bool> {
        let mut acted = false;
        for t in self.locators_ready.due() {
            let Some(p) = self.locators.get(&t).cloned() else {
                self.locators_ready.unwant(&t);
                continue;
            };
            let settings = h.engine.settings_named().local()?;
            let engine = &mut *h.engine;
            let until = Time(p.since.0.saturating_add(h.policy.follow_link_ms()));
            let stage = || -> Result<LocatorStage> { Ok(match () {
                _ if engine.holds_by_strong(&t).local()? && engine.reaches(&t) => LocatorStage::Held,
                _ if engine.reaches(&t) => LocatorStage::Ready,
                // the node's own settings thing (pairing) is followed until held: no time ends it
                _ if settings != Some(t) && engine.reached(until) => LocatorStage::GaveUp,
                _ => LocatorStage::Waiting,
            }) };
            let Some((_, stage)) = self.locators_ready.try_settle(&t, stage)? else { continue };
            match stage {
                LocatorStage::Waiting => continue,
                // followed on until the strong brings the target in (`Held`), once its role
                // entries are held here; a refused write (what peers wrote) is tried again at the
                // next change
                LocatorStage::Ready => {
                    acted |= h.engine.redeem_locator(&p.link, &p.joiner).isolate()?.is_some();
                    continue;
                }
                _ => {}
            }
            self.locators_ready.unwant(&t);
            self.locators.remove(&t);
            h.engine.unfollow_locator(&t);
            // held, its peers stay dial hints as a joined link's do (`kept`): the node may hold
            // the target before the `dial.0` entries naming where to reach it (a paired node, its
            // account before the account's nodes' entries)
            let keep = stage == LocatorStage::Held && !p.link.peers.is_empty() && peers_kept(h.engine, &t)?;
            h.store.with_tx(|x| x.remove_local(&row_key(&t), Shred::No))?;
            self.hints.remove(&t);
            if keep {
                self.keep_peers(h, t, &p.link.peers)?;
            }
            acted = true;
        }
        for k in self.ready.due() {
            let Some((link, since, joiner)) = self.pending.get(&k).map(|p| (p.link.clone(), p.since, p.joiner)) else {
                self.ready.unwant(&k);
                continue;
            };
            let engine = &mut *h.engine;
            let until = Time(since.0.saturating_add(h.policy.follow_link_ms()));
            let Some((_, stage)) = self.ready.settle(&k, || link_stage(engine, &link, until)) else { continue };
            if stage == Stage::Waiting {
                continue;
            }
            if matches!(stage, Stage::Ended | Stage::Joined | Stage::GaveUp) {
                self.ready.unwant(&k);
                self.forget(h, &k)?;
                acted = true;
                continue;
            }
            // kept wanted until the join is written: a refused write (K's keyset not here yet, or
            // what the link's admin wrote) is tried again at the next change of what it read
            let Some(c) = h.engine.redeem(&link, &joiner, link.single_use).isolate()?.and_then(|d| d.commits.first().copied()) else { continue };
            self.ready.unwant(&k);
            let p = Pending { link, since, joiner, joined: Some(c) };
            let row = p.encode()?;
            h.store.with_tx(|t| t.put_local(&row_key(&k), &row, Shred::Yes))?;
            self.pending.insert(k, p);
            self.held.want(k);
            acted = true;
        }
        for k in self.held.due() {
            let Some((s, c)) = self.pending.get(&k).and_then(|p| Some((p.link.unit_tid(), p.joined?))) else {
                self.held.unwant(&k);
                continue;
            };
            // at a source of K's unit (spec/links.md §2 Redeem), whatever else it is under (D,
            // which files K, has no source while the account has one node)
            let status = h.status;
            let Some((_, true)) = self.held.settle(&k, || status.is_some_and(|st| st.held_under(&Unit::thing(s), &c))) else { continue };
            self.held.unwant(&k);
            self.forget(h, &k)?;
            acted = true;
        }
        for k in self.kept.due() {
            let engine = &mut *h.engine;
            let Some((_, false)) = self.kept.try_settle(&k, || peers_kept(engine, &k))? else { continue };
            self.kept.unwant(&k);
            self.hints.remove(&k);
            h.store.with_tx(|t| t.remove_local(&peers_key(&k), Shred::No))?;
            acted = true;
        }
        Ok(acted)
    }

    /// `peers` of a link or locator of held `t` kept as dial hints beside those kept already (row
    /// `p/`).
    fn keep_peers(&mut self, h: &mut Here<'_>, t: Tid, peers: &[DialHint]) -> Result<()> {
        let key = peers_key(&t);
        let mut all = h.store.with_tx(|x| x.get_local(&key))?.as_deref().and_then(decode_peers).unwrap_or_default();
        let old = all.len();
        all.extend(peers.iter().filter(|p| !all.contains(p)).cloned().collect::<Vec<_>>());
        if all.len() != old {
            h.store.with_tx(|x| x.put_local(&key, &encode_peers(&all), Shred::No))?;
        }
        self.hints.insert(t, all);
        if !self.kept.wants(&t) {
            self.kept.want(t);
        }
        Ok(())
    }

    /// Stops redeeming link K: unfollowed, L and the kept link forgotten (spec/links.md §2 Redeem).
    /// Its peers stay dial hints while `peers_kept` holds (`kept`), else go.
    fn forget(&mut self, h: &mut Here<'_>, k: &Tid) -> Result<()> {
        let peers = self.pending.remove(k).map(|p| link_hints(&p.link)).unwrap_or_default();
        h.engine.unfollow_link(k);
        let keep = !peers.is_empty() && peers_kept(h.engine, k)?;
        h.store.with_tx(|t| t.remove_local(&row_key(k), Shred::Yes))?;
        self.hints.remove(k);
        if keep {
            self.keep_peers(h, *k, &peers)?;
        }
        Ok(())
    }

    /// Links and locators followed so far (`follows`).
    pub fn follows(&self) -> u64 {
        self.follows
    }

    /// Whether link K, or a locator of target `k`, is being redeemed here.
    pub fn redeeming(&self, k: &Tid) -> bool {
        self.pending.contains_key(k) || self.locators.contains_key(k)
    }
}

/// The account joined K already, the link has ended, the join can be written (`Engine::redeemable`), or the follow time ran out
/// at `until` (the engine's clock read up to `until`, so its passing moves this).
fn link_stage(engine: &mut Engine, link: &ShareLink, until: Time) -> Stage {
    if engine.joined_link(&link.k) {
        return Stage::Joined;
    }
    if engine.link_ended(link) {
        return Stage::Ended;
    }
    if engine.redeemable(link) {
        return Stage::Ready;
    }
    if engine.reached(until) { Stage::GaveUp } else { Stage::Waiting }
}
