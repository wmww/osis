//! First contact through a link (spec/links.md §2 First contact), on the redeemer's side.
//!
//! `redeem` keeps the link durably (store rows `r/`, shredded: they hold the seed) and follows it in the engine
//! for this start (`Engine::follow_link`: its key actor L acts and opens, K and the target are wanted), so the
//! node proves L and opens what is sealed to it; the link's peers are dial hints. Once the join can be written
//! (`Engine::redeemable`) it is (`Engine::redeem`, which writes strongs to K and the target, so both sync by the
//! node closure from then on, link or not), once; the link is kept, and L held at every start, until the join is
//! held at a source of K's unit (`Status::held_under`); then it is unfollowed and the seed forgotten, its peers
//! kept as dial hints (rows `p/`) while `peers_kept` holds. So a redeem dropped or a restart before the join
//! reached the sharer's node still completes.
//!
//! One rule says whether there is anything to write: a joiner this node acts as holding K by a grant
//! (`Engine::joined_link`, a join by this node or a sibling). Then `redeem` answers `Done` at once, with no row,
//! and a redeem under way is forgotten. A link that ends before the join (`Engine::link_ended`) is forgotten the
//! same way, and redeeming it again answers `Never`. So is a link not joined within the node's follow time
//! (`FOLLOW_LINK_MS`, from the redeem's start kept in its row, judged on the engine's clock): the user
//! may redeem it again. A joined link has no follow time: its join is an own write waiting for a source like any
//! other, and the seed is its only way there. Limit: a node stopping between the join's write and its row's
//! forgets the link at its next start, so that join waits for a source through the strong to K alone.
//!
//! A locator (spec/links.md §5 Redeeming a locator) has no join: the engine wants its target
//! (`Engine::follow_locator`); once the locator reaches it (`Engine::reaches`) the strong to the target is
//! written in the joiner's `holds.0` (`Engine::redeem_locator`), and the locator forgotten once the node closure
//! holds the target by that strong, its peers kept as a joined link's are. It is kept as a share link's is (a row
//! `r/` under its target, not shredded: no secret). Its follow time is a share link's, except that a locator to
//! the thing the node thing's `settings^.0` names (pairing, notes/accounts.md) is followed until held.

use crate::status::Status;
use crate::types::{Cx, FOLLOW_LINK_MS, FromEngine, OrFail, Result, Unit, Waiting};
use osis_base::memo::{Effects, Stamped};
use osis_base::{CommitId, Tid, Time};
use osis_engine::Engine;
use osis_blob::{DialHint, Link};
use osis_store::Shred;
use std::collections::BTreeSet;

const ROWS: &[u8] = b"r/";
/// A link's or locator's peers kept once it is no longer redeemed (`peers_kept`), by the thing
/// they serve: a link's K, a locator's target.
const PEERS: &[u8] = b"p/";

/// A link or locator being redeemed, by its thing: a link's K, a locator's target. Its durable row (`r/`):
/// `[joined: 0 | 1 commit][since][joiner][link text]`.
#[derive(Clone, Debug, PartialEq)]
struct Pending {
    link: Link,
    /// When this node started redeeming it (node clock): its follow time runs from here.
    since: Time,
    /// Whom the join grants K (spec/links.md §2 Redeem: an own thing or a thing its own
    /// things administer, such as the node's account), or whose `holds.0` takes the strong to a locator's target.
    joiner: Tid,
    /// The join of a share link, once written.
    joined: Option<CommitId>,
}

/// The thing a link is redeemed by.
fn thing(link: &Link) -> Tid {
    match link {
        Link::Share(l) => l.k,
        Link::Locator(l) => l.target,
    }
}

fn peers(link: &Link) -> &[DialHint] {
    match link {
        Link::Share(l) => &l.peers,
        Link::Locator(l) => &l.peers,
    }
}

impl Pending {
    fn encode(&self) -> Result<Vec<u8>> {
        let text = self.link.to_text().map_err(|_| crate::types::Error::Fault("link text"))?;
        let joined = self.joined.map_or(vec![0], |c| [&[1u8][..], &c.0].concat());
        Ok([joined, self.since.0.to_be_bytes().to_vec(), self.joiner.as_bytes().to_vec(), text.into_bytes()].concat())
    }

    fn decode(v: &[u8]) -> Option<Pending> {
        let (joined, rest) = match v.first()? {
            0 => (None, v.get(1..)?),
            _ => (Some(CommitId(v.get(1..33)?.try_into().ok()?)), v.get(33..)?),
        };
        let since = Time(u64::from_be_bytes(rest.get(..8)?.try_into().ok()?));
        let joiner = Tid::from_bytes(rest.get(8..8 + osis_base::format::TID_LEN)?.try_into().ok()?);
        let link = Link::from_text(std::str::from_utf8(rest.get(8 + osis_base::format::TID_LEN..)?).ok()?).ok()?;
        Some(Pending { link, since, joiner, joined })
    }
}

fn key(rows: &[u8], k: &Tid) -> Vec<u8> {
    [rows, k.as_bytes()].concat()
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

/// What a link not joined yet, or a locator, waits on.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    /// The join cannot be written yet (`Engine::redeemable`), or the locator does not reach its target here yet
    /// (no role on it held, the public's counting).
    Waiting,
    /// The join, or the strong to the target, can be written.
    Ready,
    /// Nothing is left to write: the account holds K by a join another node wrote (`Engine::joined_link`), the
    /// node closure holds the target by a strong, the link has ended (`Engine::link_ended`), or its follow time
    /// ran out.
    Over,
}

#[derive(Clone)]
pub struct Redemptions {
    started: bool,
    /// Stamped, as `kept_peers`: the driver follows the dial hints as they move.
    pending: Stamped<Tid, Pending>,
    ready: Effects<Tid, Stage>,
    held: Effects<Tid, bool>,
    /// The peers of links and locators no longer redeemed that stay dial hints (rows `p/`, by the
    /// thing they serve) while `peers_kept` holds.
    kept_peers: Stamped<Tid, Vec<DialHint>>,
    kept: Effects<Tid, bool>,
    /// Links and locators followed so far: each a change that could make a peer share
    /// something (the dials' quiet candidates are due again).
    follows: u64,
}

impl Default for Redemptions {
    fn default() -> Self {
        Redemptions { started: false, pending: Stamped::default(), ready: Effects::new("redeem: ready"), held: Effects::new("redeem: join held"), kept_peers: Stamped::default(), kept: Effects::new("redeem: kept peers"), follows: 0 }
    }
}

impl Redemptions {
    /// A start: the links being redeemed are followed again from the store, before any module
    /// reads the sync set (`leave` judges what left it by the set as it stands). Whether it
    /// started now.
    pub fn start(&mut self, cx: &mut Cx) -> Result<bool> {
        if self.started {
            return Ok(false);
        }
        let thing = |rows: &[u8], k: &[u8]| k.get(rows.len()..).and_then(|x| <[u8; 15]>::try_from(x).ok()).map(Tid::from_bytes);
        for (k, v) in cx.store.with_read(|t| t.scan_local(ROWS, b"", usize::MAX))? {
            if let (Some(k), Some(p)) = (thing(ROWS, &k), Pending::decode(&v)) {
                self.follow(cx, k, p)?;
            }
        }
        for (k, v) in cx.store.with_read(|t| t.scan_local(PEERS, b"", usize::MAX))? {
            if let (Some(k), Some(hints)) = (thing(PEERS, &k), decode_peers(&v)) {
                self.kept_peers.insert(k, hints);
                self.kept.want(k);
            }
        }
        self.started = true;
        Ok(true)
    }

    /// First contact through a link (spec/links.md §2 First contact): a share link durable until the join
    /// is held elsewhere, `Done` once the join is written; a locator durable until the strong
    /// to its target is written (`Done` once the node closure holds it, spec/links.md §5 Redeeming a locator).
    /// A store failure closes the node (`OrFail`): it can never be redeemed in this open.
    pub fn redeem(&mut self, cx: &mut Cx, link: &Link, joiner: Tid) -> Waiting {
        let r = self.begin(cx, link, joiner);
        r.or_fail(cx.engine, cx.store).unwrap_or(Waiting::Never("the node closed: its store failed"))
    }

    fn begin(&mut self, cx: &mut Cx, link: &Link, joiner: Tid) -> Result<Waiting> {
        self.start(cx)?;
        let k = thing(link);
        match link {
            _ if self.pending.get(&k).is_some_and(|p| p.joined.is_some()) => return Ok(Waiting::Done),
            // a locator of a target held already adds its peers to the kept ones (spec/links.md §5): it
            // may name a holder no other address reaches
            Link::Locator(l) if cx.engine.holds_by_strong(&k).local()? => {
                if !l.peers.is_empty() && peers_kept(cx.engine, &k)? {
                    self.keep_peers(cx, k, &l.peers)?;
                    // they are asked now, as any locator's: a new grant there may be what it was handed for
                    self.follows += 1;
                }
                return Ok(Waiting::Done);
            }
            _ if self.pending.contains_key(&k) => return Ok(Waiting::Pending),
            // joined (here or at a sibling), the link forgotten or never followed here: nothing to write
            Link::Share(_) if cx.engine.joined_link(&k) => return Ok(Waiting::Done),
            Link::Share(l) if cx.engine.link_ended(l) => return Ok(Waiting::Never("the link has ended")),
            _ => {}
        }
        let p = Pending { link: link.clone(), since: cx.now, joiner, joined: None };
        let row = p.encode()?;
        cx.store.with_tx(|t| t.put_local(&key(ROWS, &k), &row, Shred::Yes))?;
        self.follow(cx, k, p)?;
        Ok(Waiting::Pending)
    }

    /// Whether a link or locator being redeemed here names the node of dialable key `key` among
    /// its peers: what it waits for may come from there (spec/sync-opens.md §1 Keep or close).
    pub fn redeeming_at(&self, key: &[u8; 32]) -> bool {
        self.pending.values().any(|p| peers(&p.link).iter().any(|h| h.dialable == *key))
    }

    /// Dial hints from links and locators being redeemed, and joined links' peers: dial
    /// candidates (spec/sync-opens.md §1), for dialing only. Stamped reads: the driver follows
    /// them in an `Effects` key, read again only as they move.
    pub fn dial_hints(&self) -> BTreeSet<DialHint> {
        self.pending.values().flat_map(|p| peers(&p.link)).chain(self.kept_peers.values().flatten()).cloned().collect()
    }

    fn follow(&mut self, cx: &mut Cx, k: Tid, p: Pending) -> Result<()> {
        match &p.link {
            Link::Share(l) => cx.engine.follow_link(l).map(drop),
            Link::Locator(l) => cx.engine.follow_locator(l),
        }
        .local()?;
        self.follows += 1;
        match p.joined {
            None => self.ready.want(k),
            Some(_) => self.held.want(k),
        }
        self.pending.insert(k, p);
        Ok(())
    }

    /// Whether anything acted.
    pub fn settle(&mut self, cx: &mut Cx, status: &Status) -> Result<bool> {
        let mut acted = self.start(cx)?;
        for k in self.ready.due() {
            let Some(p) = self.pending.get(&k).cloned() else {
                self.ready.unwant(&k);
                continue;
            };
            let Some((_, now)) = self.ready.try_settle(&k, || stage(cx.engine, &p))? else { continue };
            match (now, &p.link) {
                (Stage::Waiting, _) => {}
                (Stage::Over, _) => {
                    self.ready.unwant(&k);
                    self.forget(cx, &k)?;
                    acted = true;
                }
                // a refused write (what the link's admin wrote) is tried again at the next change of what it read
                (Stage::Ready, Link::Share(l)) => {
                    let Some(c) = cx.engine.redeem(l, p.joiner, l.single_use).isolate()?.and_then(|d| d.commits.first().copied()) else { continue };
                    self.ready.unwant(&k);
                    let p = Pending { joined: Some(c), ..p };
                    let row = p.encode()?;
                    cx.store.with_tx(|t| t.put_local(&key(ROWS, &k), &row, Shred::Yes))?;
                    self.pending.insert(k, p);
                    self.held.want(k);
                    acted = true;
                }
                // followed on until the strong brings the target in, once its role entries are held here
                (Stage::Ready, Link::Locator(l)) => acted |= cx.engine.redeem_locator(l, &p.joiner).isolate()?.is_some(),
            }
        }
        for k in self.held.due() {
            let Some(c) = self.pending.get(&k).and_then(|p| p.joined) else {
                self.held.unwant(&k);
                continue;
            };
            // at a source of K's unit (spec/links.md §2 Redeem), whatever else it is under (D,
            // which files K, has no source while the account has one node)
            let Some((_, true)) = self.held.settle(&k, || status.held_under(&Unit::thing(k), &c)) else { continue };
            self.held.unwant(&k);
            self.forget(cx, &k)?;
            acted = true;
        }
        for k in self.kept.due() {
            let Some((_, false)) = self.kept.try_settle(&k, || peers_kept(cx.engine, &k))? else { continue };
            self.kept.unwant(&k);
            self.kept_peers.remove(&k);
            cx.store.with_tx(|t| t.remove_local(&key(PEERS, &k), Shred::No))?;
            acted = true;
        }
        Ok(acted)
    }

    /// `peers` of a link or locator of `t` kept as dial hints beside those kept already (row `p/`).
    fn keep_peers(&mut self, cx: &mut Cx, t: Tid, peers: &[DialHint]) -> Result<()> {
        let mut all = self.kept_peers.get(&t).cloned().unwrap_or_default();
        let old = all.len();
        all.extend(peers.iter().filter(|p| !all.contains(p)).cloned().collect::<Vec<_>>());
        if all.len() != old {
            cx.store.with_tx(|x| x.put_local(&key(PEERS, &t), &encode_peers(&all), Shred::No))?;
            self.kept_peers.insert(t, all);
        }
        if !self.kept.wants(&t) {
            self.kept.want(t);
        }
        Ok(())
    }

    /// Stops redeeming the link or locator of `k`: unfollowed, a link's L and the row forgotten (spec/links.md §2
    /// Redeem). Its peers stay dial hints while `peers_kept` holds, else go: the node may hold a target before the
    /// `dial.0` entries naming where to reach it (a paired node, its account before the account's nodes' entries).
    fn forget(&mut self, cx: &mut Cx, k: &Tid) -> Result<()> {
        let Some(p) = self.pending.remove(k) else { return Ok(()) };
        match &p.link {
            Link::Share(_) => cx.engine.unfollow_link(k),
            Link::Locator(_) => cx.engine.unfollow_locator(k),
        }
        .local()?;
        let keep = !peers(&p.link).is_empty() && peers_kept(cx.engine, k)?;
        cx.store.with_tx(|t| t.remove_local(&key(ROWS, k), Shred::Yes))?;
        if keep {
            self.keep_peers(cx, *k, peers(&p.link))?;
        }
        Ok(())
    }

    /// Links and locators followed so far (`follows`).
    pub fn follows(&self) -> u64 {
        self.follows
    }

    /// Whether link K, or a locator of target `k`, is being redeemed here.
    pub fn redeeming(&self, k: &Tid) -> bool {
        self.pending.contains_key(k)
    }
}

/// Where `p`, not joined yet, stands (`Stage`). The engine's clock is read up to its follow time's end, so its passing
/// moves this.
fn stage(engine: &mut Engine, p: &Pending) -> Result<Stage> {
    let until = Time(p.since.0.saturating_add(FOLLOW_LINK_MS));
    Ok(match &p.link {
        Link::Share(l) if engine.joined_link(&l.k) || engine.link_ended(l) => Stage::Over,
        Link::Share(l) if engine.redeemable(l) => Stage::Ready,
        Link::Locator(l) if engine.reaches(&l.target) => if engine.holds_by_strong(&l.target).local()? { Stage::Over } else { Stage::Ready },
        // the node's own settings thing (pairing) is followed until held: no time ends it
        Link::Locator(l) if engine.settings_named().local()? == Some(l.target) => Stage::Waiting,
        _ if engine.reached(until) => Stage::Over,
        _ => Stage::Waiting,
    })
}
