//! What opens reads of its own node (spec/sync-opens.md §4): per sharing point the credentials
//! it holds now, per unit how it holds it and the sharing points covering its thing. `Holds` is the one seam: the product reads it from the engine's facade and `unread`
//! (`NodeHolds`); a test from a table.

use super::cred::{Shown, Tested};
use crate::types::{FromEngine, OrFail};
use osis_engine::Engine;
use crate::types::Unit;
use crate::session::Proven;
use crate::types::{Credential, Cx, Holding};
use crate::unread::{Unread, UnreadCredentials};
use osis_engine::sync::ReadCredentials;
use osis_proto::{Code, DepositItem};
use osis_base::memo::Effects;
use osis_base::{Role, Tid};
use std::collections::{BTreeMap, BTreeSet};
use osis_store::Named;
use std::sync::Arc;

/// What a record of `proven`'s connection names (spec/sync-opens.md §3): its claims.
pub fn named(proven: &Proven) -> Named {
    proven.named.clone()
}

/// How this node holds unit S (spec/sync-opens.md §4 Finding units): its class there, the
/// sharing points whose open covers S's thing, each with its effective role there, and those
/// whose open covers S's thing for a peer following it as a stub (spec/sync-opens.md §4 Covers),
/// and whether the public holds a role on S's thing by the rosters here (`Engine::answers_head`
/// with nothing proven: a peer's ask of the thing is then answered with no open, spec/sync-opens.md
/// §4 Wanted).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Naming {
    pub holding: Holding,
    pub covering: Arc<BTreeMap<Tid, Role>>,
    pub stub_covering: Arc<BTreeSet<Tid>>,
    pub public: bool,
    /// S's thing is followed as a sharing point (`Engine::is_sharing_point`): its credentials,
    /// Head and claims (spec/sync.md §1).
    pub point: bool,
}

impl Naming {
    pub fn digest(&self) -> [u8; 32] {
        let mut h = osis_base::hash::Hasher::new();
        h.update(&[self.holding as u8]);
        h.update(&(self.covering.len() as u64).to_le_bytes());
        for (p, r) in self.covering.iter() {
            h.update(p.as_bytes()).update(&[*r as u8]);
        }
        for p in self.stub_covering.iter() {
            h.update(p.as_bytes());
        }
        h.finalize()
    }

    /// What opens settles a unit by (`Holds::due`): `digest`, the held-set log's, and `public`,
    /// which moves no log entry (it changes nothing named within an open) but answers asks.
    pub fn settled(&self) -> [u8; 32] {
        let mut h = osis_base::hash::Hasher::new();
        h.update(&self.digest()).update(&[u8::from(self.public), u8::from(self.point)]);
        h.finalize()
    }
}

/// What moved since `Holds::due` was last read.
#[derive(Clone, Debug, Default)]
pub struct Due {
    /// Sharing points whose `Creds` may have moved (or that came or went).
    pub points: Vec<Tid>,
    /// Units whose `Naming` may have moved (or that came or went).
    pub units: Vec<Unit>,
}

/// One sharing point's credentials at this node (spec/sync-opens.md §4 Admissible).
#[derive(Clone, Debug, Default)]
pub struct Creds {
    /// How the node holds P's unit: read, as a stub, or kept in a blind store.
    pub holding: Option<Holding>,
    /// Credentials it shows.
    pub shows: Vec<Shown>,
    /// Credentials it tests, in test order.
    pub tests: Vec<Tested>,
    /// How many of `tests`, last, are of heard heads alone (`ReadCredentials::heard_from`): held
    /// for a connection's life, so not in `digest`.
    pub heard: usize,
    /// A head sync key of this node held (kept in a blind store or read): what signs an answer to a Hit on
    /// a claim key.
    pub step: Option<osis_crypto::SigningSecret>,
    /// A sync key of its head, the one `step` holds where it holds one (none: no head known
    /// here): a member opened by a credential of another is outdated (spec/sync-opens.md §4 One open
    /// rule).
    pub head: Option<[u8; 32]>,
    /// Every sync key of its head, beside `head`'s (a reader's: those whose sync secret it holds):
    /// a member opened by any is of the head (every head epoch counts, spec/sync-store.md §3 Head;
    /// each side's at a store holding a fork).
    pub heads: Vec<[u8; 32]>,
    /// The read proofs of its current read epochs: one of another read epoch opens outdated.
    pub read_head: Vec<[u8; 32]>,
    /// Holding no secret of P's thing and no head claim keys, whose claims it would test at a
    /// head (`ReadCredentials::claimants`): a durable input of its tests, so a change advances
    /// `changed_at` (spec/sync-opens.md §3) and a record taken later tests P again.
    pub claimants: Option<[u8; 32]>,
    /// What every superseding mark of P's thing reads (`Engine::superseding_marks`): its opens outdated are
    /// judged again where it moves. Not in `digest`: it shows the peer nothing.
    pub superseding: [u8; 32],
}

impl Creds {
    /// What a node keeping S in a blind store holds (spec/sync-opens.md §4 Admissible): it shows and tests
    /// the sync proof of each sync secret it shows (`UnreadCredentials::keys`), and shows its
    /// head claim keys (`claims`); its head's sync key, held, answers.
    /// At a head past its keys it tests its claim keys there (`UnreadCredentials::claims`).
    pub fn in_blind_store(uc: &UnreadCredentials, claims: &[[u8; 32]]) -> Creds {
        let mut c = Creds { holding: Some(Holding::Unread), ..Creds::default() };
        for (k, p) in &uc.keys {
            c.shows.push(Shown::Proof(*p.expose(), k.verifying_key().to_bytes()));
        }
        if uc.step.is_some() {
            c.shows.extend(claims.iter().map(|x| Shown::ClaimKey(*x)));
        }
        for (k, p) in &uc.keys {
            c.tests.push(Tested::Proof(*p.expose(), k.verifying_key().to_bytes()));
        }
        if let Some(head) = uc.head.first() {
            c.tests.extend(uc.claims.iter().map(|(holder, key)| Tested::ClaimKey { key: Box::new(key.clone()), sync: *head, holder: *holder }));
        }
        c.step = uc.step.and(uc.keys.first().map(|(k, _)| k.clone()));
        c.head = c.step.as_ref().map(|k| k.verifying_key().to_bytes()).or(uc.head.first().copied());
        c.heads = uc.head.clone();
        c
    }

    /// What a reader of S holds (spec/sync-opens.md §4 Admissible): it shows the read proof of
    /// each read secret and the sync proof of each sync secret it holds, and its head claim keys (`claims`); it tests its read proofs, then its sync proofs, newest
    /// first, then its claim keys whose sync key it knows (`ReadCredentials::claim_keys`).
    pub fn reader(rc: &ReadCredentials, claims: &[[u8; 32]]) -> Creds {
        let mut c = Creds::default();
        // read proofs first: a reader opens at read where it can
        c.shows.extend(rc.read.iter().map(|r| Shown::Read(r.proof)));
        c.read_head = rc.read.iter().filter(|r| r.current).map(|r| r.proof).collect();
        c.shows.extend(rc.held.iter().map(|h| Shown::Proof(h.proof, h.sync_pk)));
        c.heads = rc.at_head().map(|h| h.sync_pk).collect();
        if let Some(head) = &rc.head {
            c.shows.extend(claims.iter().map(|x| Shown::ClaimKey(*x)));
            c.step = rc.keys.sync.clone();
            c.head = c.step.as_ref().map(|k| k.verifying_key().to_bytes()).or_else(|| head.keys(osis_crypto::RoleKey::Sync).first().map(|k| k.to_bytes()));
        }
        c.tests = rc.read.iter().map(|r| Tested::Read(r.proof)).collect();
        c.tests.extend(rc.held.iter().map(|h| Tested::Proof(h.proof, h.sync_pk)));
        let claim = |(sync, holder, key): &(Option<[u8; 32]>, Option<[u8; 32]>, osis_crypto::SigningSecret)| Some(Tested::ClaimKey { key: Box::new(key.clone()), sync: (*sync)?, holder: *holder });
        c.tests.extend(rc.claim_keys.iter().take(rc.heard_from).filter_map(claim));
        let own = c.tests.len();
        c.tests.extend(rc.claim_keys.iter().skip(rc.heard_from).filter_map(claim));
        c.heard = c.tests.len() - own;
        c.claimants = rc.claimants;
        c
    }

    /// The digest `changed_at` compares (spec/sync-opens.md §3): what is shown and tested, and
    /// the step that answers; not what heard heads alone add, which a start cannot compute again.
    pub fn digest(&self) -> [u8; 32] {
        let mut h = osis_base::hash::Hasher::new();
        h.update(&[self.holding.map_or(0, |x| x as u8 + 1)]);
        for c in &self.shows {
            h.update(b"s").update(c.matched());
        }
        for c in self.tests.iter().take(self.tests.len().saturating_sub(self.heard)) {
            h.update(b"t").update(&c.matched());
        }
        if let Some(k) = &self.step {
            h.update(b"k").update(&k.verifying_key().to_bytes());
        }
        if let Some(k) = &self.head {
            h.update(b"h").update(k);
        }
        if let Some(c) = &self.claimants {
            h.update(b"c").update(c);
        }
        for k in &self.heads {
            h.update(b"H").update(k);
        }
        for m in &self.read_head {
            h.update(b"r").update(m);
        }
        h.finalize()
    }

    /// `digest`, the tests of heard heads and the superseding marks: what a settle
    /// compares.
    pub fn settled(&self) -> [u8; 32] {
        let mut h = osis_base::hash::Hasher::new();
        h.update(&self.digest()).update(&self.superseding);
        for c in self.tests.iter().skip(self.tests.len().saturating_sub(self.heard)) {
            h.update(b"t").update(&c.matched());
        }
        h.finalize()
    }
}

/// What opens reads of its node now (spec/sync-opens.md §4).
pub trait Holds {
    /// The node's generator (nonces, record ids).
    fn rng(&mut self) -> &mut dyn osis_crypto::NodeRng;
    /// The sharing points and units that may have moved since the last call (each settled again;
    /// the product's is the memo effects' `due`).
    fn due(&mut self) -> Due;
    /// P's credentials, `None` when this node does not follow P as a sharing point.
    fn creds(&mut self, p: &Tid) -> Option<Arc<Creds>>;
    /// How this node holds S, `None` when it does not sync S.
    fn naming(&mut self, s: &Unit) -> Option<Naming>;
    /// What a connection's proofs count for at its proof (spec/sync-opens.md §2): what its
    /// record names (`named`).
    fn named(&mut self, proven: &Proven) -> Named;
    /// What an open of P by `by` (a claim key's bound to head sync key `bound`) serves outdated
    /// (spec/sync-opens.md §6): its credential's epoch of P's thing, as held here, and what
    /// decides its superseding entries now.
    fn outdated(&mut self, p: &Tid, by: &Credential, bound: Option<[u8; 32]>) -> super::CredEpoch;
    /// Takes a Deposit item (spec/sync-deposits.md §1) a peer offered.
    fn deposit(&mut self, item: &DepositItem) -> Code;
    /// Whether this node still holds the claimant keyset whose X25519 key is `holder` (none: the
    /// public's claim) among those it claims P's thing through (`Engine::holds_claimant`).
    fn holds_claimant(&mut self, _p: &Tid, _holder: Option<[u8; 32]>) -> bool {
        true
    }
    /// The heads of P Head answers gave, one per source on a connection up now
    /// (`Engine::hear_heads`).
    fn hear_heads(&mut self, p: &Tid, heads: Vec<osis_blob::WireHead>);
    /// Whether a peer proving `proven` is answered Head of P not open on its connection, by the
    /// rosters here (spec/sync-opens.md §4 What a request is answered; `Engine::answers_head`).
    fn answers_head(&mut self, p: &Tid, proven: &Proven) -> bool;
    /// Whether a thing a peer proving `proven` proved holds a role on P's thing by the rosters
    /// here (`Engine::holds_role`; P kept in a blind store, it cannot tell: yes).
    fn holds_role(&mut self, _p: &Tid, _proven: &Proven) -> bool {
        true
    }
    /// The things that came to be wanted (true) or are wanted no more since the last call
    /// (spec/sync-opens.md §4 Wanted); the first call gives every one wanted.
    fn wanted_moved(&mut self) -> Vec<(Tid, bool)> {
        Vec::new()
    }
    /// `t`'s record chain up to its first sharing point, its mint admin first (`Engine::chain_to_point`).
    fn chain(&mut self, _t: &Tid) -> Vec<Tid> {
        Vec::new()
    }
    /// Wanted thing `t` found by a peer naming `chain` (none: found no more; `Engine::set_found`).
    fn set_found(&mut self, _t: Tid, _chain: Option<Vec<Tid>>) {}
    /// The step failed where its caller could not return the failure (`Ctx::or_fail`): the
    /// node closes (`Engine::close`).
    fn fail(&mut self) {}
}

/// The memo effects opens follows (notes/sync-facade.md, Per-key rows): the units this node syncs,
/// per unit the digest of its naming, and per sharing point followed (a unit of it synced, it a
/// sharing point) the digest of its credentials. A step settles only the keys whose reads moved.
#[derive(Clone)]
pub struct Fx {
    set: crate::set::SyncsFollow,
    naming: Effects<Unit, Option<[u8; 32]>>,
    creds: Effects<Tid, Option<[u8; 32]>>,
    /// Per sharing point followed, its units synced here.
    points: BTreeMap<Tid, BTreeSet<Unit>>,
    /// The things that may have come to be wanted (none before the first look), and per thing
    /// wanted whether it still is.
    wanted_feed: Option<[osis_base::memo::Feed<Tid>; 2]>,
    wanted: Effects<Tid, bool>,
}

impl Default for Fx {
    fn default() -> Fx {
        Fx { set: crate::set::SyncsFollow::default(), naming: Effects::new("opens naming"), creds: Effects::new("opens credentials"), points: BTreeMap::new(), wanted_feed: None, wanted: Effects::new("opens wanted") }
    }
}

impl std::fmt::Debug for Fx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Fx")
    }
}

/// The product's `Holds`: the engine's facade for units read here, `unread` for those kept
/// unread. Every engine call not built answers as if the node held nothing.
pub struct NodeHolds<'a, 'c> {
    pub cx: &'a mut Cx<'c>,
    pub unread: &'a Unread,
    pub fx: &'a mut Fx,
}

/// The unit of P this node syncs (its thing unit, else its kept unit).
fn point_unit(cx: &mut Cx, p: &Tid) -> Option<Unit> {
    [Unit::thing(*p), Unit::kept(*p)].into_iter().find(|s| cx.store.synced(s).is_some())
}

/// P's credentials: those of its unit synced here, P a sharing point.
fn point_creds(cx: &mut Cx, unread: &Unread, p: &Tid) -> Option<Arc<Creds>> {
    let s = point_unit(cx, p)?;
    if !cx.engine.is_sharing_point(p) {
        return None;
    }
    node_creds(cx, unread, &s)
}

/// How this node holds S: its holding, and the sharing points covering S's thing.
fn node_naming(cx: &mut Cx, s: &Unit) -> Option<Naming> {
    let holding = cx.store.synced(s)?;
    let covering = cx.engine.covering(s).local().or_fail(cx.engine, cx.store)?;
    let stub_covering = match s.is_kept() {
        true => Arc::default(),
        false => cx.engine.stub_covering(s).local().or_fail(cx.engine, cx.store)?,
    };
    let public = s.kind == osis_blob::UnitKind::Thing && cx.engine.answers_head(s, &[]).local().or_fail(cx.engine, cx.store)?;
    let point = cx.engine.is_sharing_point(&s.tid);
    Some(Naming { holding, covering, stub_covering, public, point })
}

/// S's credentials as the engine (read) or `unread` (kept in a blind store) gives them.
fn node_creds(cx: &mut Cx, unread: &Unread, s: &Unit) -> Option<Arc<Creds>> {
    let holding = cx.store.synced(s)?;
    let mut c = match holding {
        // held as a stub it opens as a reader does
        Holding::Read | Holding::Stub => {
            let rc = cx.engine.read_credentials(s).local().or_fail(cx.engine, cx.store)??;
            let claims = cx.store.head_claim_keys(s).or_fail(cx.engine, cx.store)?;
            Creds { holding: Some(holding), ..Creds::reader(&rc, &claims) }
        }
        // at a head past its keys it holds S and shows only the secrets no step of its path
        // bears: S is still in the sync set, so its `changed_at` moves and the peer hears a
        // generation
        Holding::Unread => match unread.credentials(s) {
            Some(uc) => Creds::in_blind_store(&uc, &cx.store.head_claim_keys(s).or_fail(cx.engine, cx.store)?),
            None => Creds { holding: Some(holding), ..Creds::default() },
        },
    };
    c.superseding = cx.engine.superseding_marks(s).local().or_fail(cx.engine, cx.store)?;
    Some(Arc::new(c))
}

/// What an open of S's thing by `by` is outdated at (spec/sync-opens.md §6): a sync proof's sync
/// epoch, a claim key's bound head sync key's, a read proof's read epoch, as the secrets held
/// here give them (`Engine::credential_epoch`), with what decides its superseding entries now
/// (`Engine::superseding_mark`).
pub(crate) fn credential_epoch(cx: &mut Cx, s: &Unit, by: &Credential, bound: Option<[u8; 32]>) -> crate::types::Result<super::CredEpoch> {
    let (sync, read) = match by {
        Credential::SyncProof(k) => (Some(*k), None),
        Credential::ReadProof(m) => (None, Some(*m)),
        Credential::ClaimKey(_) => (bound, None),
    };
    // the credential is a peer's: a refusal finds no epoch
    let at = cx.engine.credential_epoch(s, sync.as_ref(), read.as_ref()).isolate()?.flatten();
    let mark = match at {
        Some((role, e)) => cx.engine.superseding_mark(s, role, &e).local()?,
        None => [0; 32],
    };
    Ok(super::CredEpoch { at, mark })
}

impl Holds for NodeHolds<'_, '_> {
    fn rng(&mut self) -> &mut dyn osis_crypto::NodeRng {
        &mut *self.cx.rng
    }

    fn due(&mut self) -> Due {
        let mut out = Due::default();
        let mut touched = BTreeSet::new();
        // the units this node syncs: what moved of them alone
        for (s, _, now) in self.fx.set.settle(self.cx.store) {
            match now {
                Some(_) => self.fx.naming.want(s),
                None => {
                    self.fx.naming.unwant(&s);
                    out.units.push(s);
                    touched.insert(s);
                }
            }
        }
        for s in self.fx.naming.due() {
            let cx = &mut *self.cx;
            if self.fx.naming.settle(&s, || node_naming(cx, &s).map(|n| n.settled())).is_some() {
                out.units.push(s);
                touched.insert(s);
            }
        }
        // a unit whose thing is a sharing point makes the point followed
        for s in touched {
            let is_point = self.fx.naming.current(&s).flatten().is_some() && node_naming(self.cx, &s).is_some_and(|n| n.point);
            let set = self.fx.points.entry(s.tid).or_default();
            let was = !set.is_empty();
            if is_point {
                set.insert(s);
            } else {
                set.remove(&s);
            }
            let now = !set.is_empty();
            if !now {
                self.fx.points.remove(&s.tid);
            }
            if was != now {
                if now {
                    self.fx.creds.want(s.tid);
                } else {
                    self.fx.creds.unwant(&s.tid);
                }
            }
            out.points.push(s.tid);
        }
        for p in self.fx.creds.due() {
            let (cx, unread) = (&mut *self.cx, self.unread);
            if self.fx.creds.settle(&p, || point_creds(cx, unread, &p).map(|c| c.settled())).is_some() {
                out.points.push(p);
            }
        }
        out.points.sort();
        out.points.dedup();
        out
    }

    fn creds(&mut self, p: &Tid) -> Option<Arc<Creds>> {
        if !self.fx.points.contains_key(p) {
            return None;
        }
        point_creds(self.cx, self.unread, p)
    }

    fn naming(&mut self, s: &Unit) -> Option<Naming> {
        node_naming(self.cx, s)
    }

    fn fail(&mut self) {
        self.cx.engine.close();
    }

    fn named(&mut self, proven: &Proven) -> Named {
        named(proven)
    }

    fn outdated(&mut self, p: &Tid, by: &Credential, bound: Option<[u8; 32]>) -> super::CredEpoch {
        let Some(s) = point_unit(self.cx, p) else { return super::CredEpoch::NONE };
        credential_epoch(self.cx, &s, by, bound).or_fail(self.cx.engine, self.cx.store).unwrap_or(super::CredEpoch::NONE)
    }

    fn deposit(&mut self, item: &DepositItem) -> Code {
        self.cx.store.take_deposit(item).or_fail(self.cx.engine, self.cx.store).unwrap_or(Code::RATE_LIMITED)
    }

    fn holds_claimant(&mut self, p: &Tid, holder: Option<[u8; 32]>) -> bool {
        let Some(s) = point_unit(self.cx, p) else { return false };
        self.cx.engine.holds_claimant(&s, holder).local().or_fail(self.cx.engine, self.cx.store).unwrap_or(false)
    }

    fn answers_head(&mut self, p: &Tid, proven: &Proven) -> bool {
        let Some(s) = point_unit(self.cx, p) else { return false };
        // judged on a peer's proofs: a refusal answers no
        let engine = &mut *self.cx.engine;
        let r = engine.proven(&proven.named.claims, &proven.copies).and_then(|x| engine.answers_head(&s, &x)).isolate();
        r.or_fail(self.cx.engine, self.cx.store).flatten().unwrap_or(false)
    }

    fn holds_role(&mut self, p: &Tid, proven: &Proven) -> bool {
        let Some(s) = point_unit(self.cx, p) else { return true };
        // judged on a peer's proofs: a refusal counts the peer as one that may hold P
        let engine = &mut *self.cx.engine;
        let r = engine.proven(&proven.named.claims, &proven.copies).and_then(|x| engine.holds_role(&s, &x)).isolate();
        r.or_fail(self.cx.engine, self.cx.store).flatten().unwrap_or(true)
    }

    fn wanted_moved(&mut self) -> Vec<(Tid, bool)> {
        let came = match self.fx.wanted_feed.as_mut() {
            Some(fs) => fs.iter_mut().flat_map(|f| f.added()).collect::<Vec<Tid>>(),
            None => {
                self.fx.wanted_feed = Some(self.cx.engine.wanted_feed());
                self.cx.engine.wanted_all()
            }
        };
        for t in came {
            self.fx.wanted.want(t);
        }
        let mut out = Vec::new();
        for t in self.fx.wanted.due() {
            let engine = &mut *self.cx.engine;
            let Some((was, now)) = self.fx.wanted.settle(&t, || engine.wants(&t)) else { continue };
            if !now {
                self.fx.wanted.unwant(&t);
            }
            if was.unwrap_or(false) != now {
                out.push((t, now));
            }
        }
        out
    }

    fn chain(&mut self, t: &Tid) -> Vec<Tid> {
        self.cx.engine.chain_to_point(t)
    }

    fn set_found(&mut self, t: Tid, chain: Option<Vec<Tid>>) {
        self.cx.engine.set_found(t, chain).local().or_fail(self.cx.engine, self.cx.store);
    }

    fn hear_heads(&mut self, p: &Tid, heads: Vec<osis_blob::WireHead>) {
        let s = point_unit(self.cx, p).unwrap_or(Unit::thing(*p));
        let s = &s;
        let keys: Vec<[u8; 32]> = heads.iter().flat_map(|h| h.sync.iter()).map(|(k, _)| k.to_bytes()).collect();
        self.cx.engine.hear_heads(s, heads);
        // held as a stub: its entries bound to the heard head, come before its step keys were
        // known, are taken now (spec/sync-store.md §3 Taking a claim), as a store's at a head move
        if self.cx.store.synced(s) == Some(Holding::Stub) {
            let (engine, store) = (&mut *self.cx.engine, &*self.cx.store);
            let take = |engine: &mut Engine| -> crate::types::Result<()> {
                for k in &keys {
                    for b in store.entries_bound_to(s, k)? {
                        let (Some(e), Some(bytes)) = (store.entry(s, &b)?, crate::store::blob_bytes(engine, store, &b)?) else { continue };
                        let pages = crate::store::page_bytes(engine, store, &bytes)?;
                        // a peer's entry: a refusal leaves it unopened
                        engine.open_entry(s, &b, &e.wrap, &bytes, &pages).isolate()?;
                    }
                }
                Ok(())
            };
            let r = take(engine);
            r.or_fail(engine, store);
        }
    }
}
