//! What opens reads of its own node (spec/sync-opens.md §4): per independent thing the
//! credentials it holds now, and the units it syncs. `Holds` is the one seam: the product reads it from the engine's facade and `unread`
//! (`NodeHolds`); a test from a table.

use super::cred::{Shown, Tested};
use crate::session::Proven;
use crate::types::{Credential, Cursor, Cx, Holding, Position, Unit};
use crate::unread::{Unread, UnreadCredentials};
use osis_base::Tid;
use osis_engine::sync::ReadCredentials;
use osis_proto::{Code, DepositItem, Level};
use std::collections::{BTreeMap, BTreeSet};
use osis_base::memo::Effects;
use osis_store::Named;
use std::sync::Arc;

/// What a record of `proven`'s connection names (spec/sync-opens.md §3): its claims.
pub fn named(proven: &Proven) -> Named {
    proven.named.clone()
}

/// An independent thing's credentials at this node (spec/sync-opens.md §4 Admissible).
#[derive(Clone, Debug, Default)]
pub struct Creds {
    /// The node reads, or follows as a stub, a thing whose head H is: it may ask Head of H
    /// (spec/sync-store.md §6 Head); else it keeps H's things unread alone.
    pub reads: bool,
    /// Credentials it shows.
    pub shows: Vec<Shown>,
    /// Credentials it tests, in test order.
    pub tests: Vec<Tested>,
    /// The sync key of this node's head (its step kept unread, its newest recorded step read):
    /// what signs an answer to a Hit on a claim key.
    pub step: Option<osis_crypto::SigningSecret>,
    /// The sync key of its head (none: no head here): an open by a credential of another is
    /// ended (spec/sync-opens.md §4 One open rule).
    pub head: Option<[u8; 32]>,
}

impl Creds {
    /// What a node keeping S unread holds (spec/sync-opens.md §4 Admissible): it shows and tests
    /// the sync proof of each sync secret it shows (`UnreadCredentials::keys`), and shows its
    /// head claim keys (`claims`); its head's sync key, held, answers.
    /// At a head past its keys it tests its claim keys there (`UnreadCredentials::claims`).
    pub fn kept_unread(uc: &UnreadCredentials, claims: &[[u8; 32]]) -> Creds {
        let mut c = Creds::default();
        for (k, p) in &uc.keys {
            c.shows.push(Shown::Proof(*p.expose(), k.verifying_key().to_bytes()));
        }
        if uc.step.is_some() {
            c.shows.extend(claims.iter().map(|x| Shown::ClaimKey(*x)));
        }
        for (k, p) in &uc.keys {
            c.tests.push(Tested::Proof(*p.expose(), k.verifying_key().to_bytes()));
        }
        if let Some(head) = uc.head {
            c.tests.extend(uc.claims.iter().map(|key| Tested::ClaimKey { key: key.clone(), sync: head }));
        }
        c.step = uc.step.and(uc.keys.first().map(|(k, _)| k.clone()));
        c.head = uc.head;
        c
    }

    /// What a reader of H holds (spec/sync-opens.md §4 Admissible): it shows the read proof and
    /// the sync proof of each distinct step on its path whose step secret (sync secret) it holds
    /// and its head claim keys (`claims`), and tests its read proofs, deepest first, then the sync
    /// proofs of the sync secrets it holds, newest first, then its claim keys
    /// (`ReadCredentials::claim_keys`).
    pub fn reader(rc: &ReadCredentials, claims: &[[u8; 32]]) -> Creds {
        let mut c = Creds { reads: true, ..Creds::default() };
        let key_of = |id: &osis_blob::StepId| rc.keys.get(id).and_then(|k| k.sync.as_ref()).map(|k| k.verifying_key().to_bytes());
        let mut keys = std::collections::BTreeSet::new();
        let mut read = Vec::new();
        for (id, p) in &rc.read_proofs {
            let Some(k) = key_of(id) else { continue };
            if keys.insert(k) {
                read.push((*p, k));
            }
        }
        c.shows.extend(read.iter().map(|(p, k)| Shown::ReadProof(*p, *k)));
        let mut keys = std::collections::BTreeSet::new();
        for (id, p) in &rc.proofs {
            let Some(k) = key_of(id) else { continue };
            if keys.insert(k) {
                c.shows.push(Shown::Proof(*p, k));
            }
        }
        if let Some(head) = &rc.head {
            c.shows.extend(claims.iter().map(|x| Shown::ClaimKey(*x)));
            c.head = Some(head.keys.sync.to_bytes());
            c.step = rc.keys.get(&head.id()).and_then(|k| k.sync.clone());
        }
        c.tests = read.iter().map(|(p, k)| Tested::ReadProof(*p, *k)).collect();
        c.tests.extend(rc.held_proofs.iter().map(|(p, k)| Tested::Proof(*p, *k)));
        c.tests.extend(rc.claim_keys.iter().map(|(sync, key)| Tested::ClaimKey { key: key.clone(), sync: *sync }));
        c
    }

    /// The digest `changed_at` compares (spec/sync-opens.md §3): what is shown and tested, and
    /// the step that answers.
    pub fn digest(&self) -> [u8; 32] {
        let mut h = osis_base::hash::Hasher::new();
        h.update(&[u8::from(self.reads)]);
        for c in &self.shows {
            h.update(b"s").update(c.matched());
        }
        for c in &self.tests {
            h.update(b"t").update(&c.matched());
        }
        if let Some(k) = &self.step {
            h.update(b"k").update(&k.verifying_key().to_bytes());
        }
        if let Some(k) = &self.head {
            h.update(b"h").update(k);
        }
        h.finalize()
    }
}

/// What opens reads of its node now (spec/sync-opens.md §4).
pub trait Holds {
    /// The node's generator (nonces, record ids).
    fn rng(&mut self) -> &mut dyn osis_crypto::NodeRng;
    /// What may have moved since the last call (each settled again; the product's is the memo
    /// effects' `due`): the independent things whose `Creds` may have moved, and the units whose
    /// holding or head moved (left the units this node syncs, entered them, moved class).
    fn due(&mut self) -> (Vec<Tid>, Vec<Unit>);
    /// H's credentials, `None` when this node syncs no unit whose head H is.
    fn creds(&mut self, h: &Tid) -> Option<Arc<Creds>>;
    /// How this node syncs unit S now (`Store::holding`).
    fn holding(&mut self, s: &Unit) -> Option<Holding>;
    /// The units this node syncs, with how (`Store::syncs`).
    fn syncs(&mut self) -> Vec<(Unit, Holding)>;
    /// The independent thing whose head unit S is checked against (`Engine::unit_head`).
    fn head_of(&mut self, s: &Unit) -> Tid;
    /// Whether an open of H at `level` covers thing `x` here (spec/sync-opens.md §4 Covers,
    /// `Engine::covers`).
    fn covers(&mut self, h: &Tid, x: &Tid, level: Level) -> bool;
    /// The things this node wants (spec/sync-opens.md §4 Wanted, `Engine::wanted`).
    fn wanted(&mut self) -> Vec<Tid>;
    /// A peer named `chain` the record chain of wanted thing `x` (`Engine::hear_wanted_chain`).
    fn hear_wanted_chain(&mut self, x: &Tid, chain: &[Tid]);
    /// `x`'s record chain up to its independent here (`Engine::chain_to_head`).
    fn chain_to_head(&mut self, x: &Tid) -> Vec<Tid>;
    /// Whether `x` is wanted here (`Engine::is_wanted`).
    fn is_wanted(&mut self, x: &Tid) -> bool;
    /// What a connection's proofs count for at its proof (spec/sync-opens.md §2): what its
    /// record names (`named`).
    fn named(&mut self, proven: &Proven) -> Named;
    /// An ended open's `until` (spec/sync-opens.md §6): at a node keeping H's units unread the
    /// position of their head event; at a reader the highest position at which an entry, under a
    /// unit of H here, of a rotation superseding `by`'s sync epoch, or of a role commit the
    /// recorded step past `by`'s sync key waits on, was first logged, else the node log's end.
    fn until(&mut self, h: &Tid, by: &Credential) -> Position;
    /// The cursor naming `pos` of this node's log, for a Lost.
    fn cursor_at(&mut self, pos: Position) -> Option<Cursor>;
    /// Takes a Deposit item (spec/sync-deposits.md §1) a peer offered; `src` is where its peer
    /// budget charge lives (the peer's record, else the connection).
    fn deposit(&mut self, src: crate::store::Source, item: &DepositItem) -> Code;
    /// A verified path of H a Head answer gave (`Engine::hear_path`).
    fn hear_path(&mut self, h: &Tid, steps: Vec<osis_blob::Step>);
    /// Whether a peer proving `proven` is answered Head of H not open on its connection, by the
    /// rosters here (spec/sync-opens.md §4 What a request is answered; `Engine::answers_head`).
    fn answers_head(&mut self, h: &Tid, proven: &Proven) -> bool;
    /// This node's path of H, as a Head answers it (spec/sync-store.md §6 Head).
    fn path(&mut self, h: &Tid) -> Option<Arc<osis_engine::sync::Path>>;
}

/// The memo effects opens follows (notes/sync-facade.md, Effects): the units this node syncs,
/// each one's head, and per independent thing the digest of its credentials. A step settles
/// only the keys whose reads moved.
#[derive(Clone)]
pub struct Fx {
    set: crate::set::SyncsFollow,
    heads: Effects<Unit, Tid>,
    /// The units synced here by their head.
    of_head: BTreeMap<Tid, BTreeSet<Unit>>,
    creds: Effects<Tid, Option<[u8; 32]>>,
}

impl Default for Fx {
    fn default() -> Fx {
        Fx { set: crate::set::SyncsFollow::default(), heads: Effects::new("opens heads"), of_head: BTreeMap::new(), creds: Effects::new("opens credentials") }
    }
}

impl std::fmt::Debug for Fx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Fx")
    }
}

/// The product's `Holds`: the engine's facade for things read here, `unread` for those kept
/// unread. Every engine call not built answers as if the node held nothing.
pub struct NodeHolds<'a, 'c> {
    pub cx: &'a mut Cx<'c>,
    pub unread: &'a Unread,
    pub fx: &'a mut Fx,
}

/// H's credentials as the engine (a unit of H read or held as a stub) or `unread` (its units kept
/// unread alone) gives them.
fn node_creds(cx: &mut Cx, unread: &Unread, units: &BTreeSet<Unit>, h: &Tid) -> Option<Arc<Creds>> {
    if units.is_empty() {
        return None;
    }
    let reads = units.iter().any(|u| cx.store.holding(u).is_some_and(Holding::opens));
    let c = if reads {
        match cx.engine.read_credentials(h).ok()? {
            Some(rc) => {
                let claims = rc.head.as_ref().map(|h| head_claim_keys(cx, units, &h.keys.sync.to_bytes())).unwrap_or_default();
                Creds::reader(&rc, &claims)
            }
            None => Creds { reads: true, ..Creds::default() },
        }
    } else {
        // at a head past its keys it holds H's units and shows only the secrets no step of its
        // path bears: they are still in the sync set, so H's `changed_at` moves and the peer
        // hears a generation
        let kept = units.iter().find(|u| cx.store.holding(u) == Some(Holding::Unread))?;
        match unread.credentials(kept) {
            Some(uc) => Creds::kept_unread(&uc, &cx.store.head_claim_keys(kept).ok()?),
            None => Creds::default(),
        }
    };
    Some(Arc::new(c))
}

/// The head claim keys of H, its head bearing sync key `head`, indexed under its units here
/// (`Store::claim_keys_bound`), each once.
fn head_claim_keys(cx: &mut Cx, units: &BTreeSet<Unit>, head: &[u8; 32]) -> Vec<[u8; 32]> {
    let mut out = Vec::new();
    for u in units {
        for k in cx.store.claim_keys_bound(u, head).unwrap_or_default() {
            if !out.contains(&k) {
                out.push(k);
            }
        }
    }
    out
}

/// An ended open's `until` (spec/sync-opens.md §6), over the units of H here: kept unread, the
/// position of their head event; read and opened by an older step's sync or read proof, the
/// highest position at which an entry of a rotation superseding that step's sync epoch, of a
/// certificate ranked at that epoch or one it supersedes (`Engine::certificate_blobs_ranked`), or
/// of a role commit the recorded step past that sync key waits on, was first logged (a store
/// takes that step only holding those); else (or none such) the log's end.
pub(crate) fn open_until(cx: &mut Cx, units: &BTreeSet<Unit>, h: &Tid, by: &Credential) -> crate::types::Result<Position> {
    let end = cx.store.log_bounds()?.0;
    let reads = units.iter().any(|u| cx.store.holding(u).is_some_and(Holding::opens));
    let k = match by {
        Credential::SyncProof(k) | Credential::ReadProof(k) => *k,
        Credential::ClaimKey(_) => [0; 32],
    };
    if !reads {
        let mut at = None;
        for u in units {
            at = at.max(cx.store.head_at(u)?);
        }
        return Ok(at.unwrap_or(end));
    }
    if matches!(by, Credential::ClaimKey(_)) {
        return Ok(end);
    }
    let rc = cx.engine.read_credentials(h)?;
    let e = rc.as_ref().and_then(|rc| rc.keys.values().find(|x| x.sync.as_ref().is_some_and(|x| x.verifying_key().to_bytes() == k)).and_then(|x| x.epochs[0]));
    let mut commits = match e {
        Some(e) => cx.engine.rotations_superseding(h, &e)?,
        None => Vec::new(),
    };
    commits.extend(step_past_needs(cx, h, rc.as_deref(), &k)?);
    let mut at = None;
    for u in units {
        let mut blobs = match e {
            Some(e) => cx.engine.certificate_blobs_ranked(u, &e)?,
            None => Vec::new(),
        };
        for c in &commits {
            blobs.extend(cx.engine.commit_blobs(c)?.iter().copied());
        }
        for b in &blobs {
            at = at.max(cx.store.first_logged(u, b)?);
        }
    }
    Ok(at.unwrap_or(end))
}

/// The role commits the recorded step of H moving past sync key `k` waits on (`Engine::step_needs`):
/// the first recorded step not bearing `k` after the last bearing it.
fn step_past_needs(cx: &mut Cx, h: &Tid, rc: Option<&ReadCredentials>, k: &[u8; 32]) -> crate::types::Result<Vec<osis_base::CommitId>> {
    let Some(path) = cx.engine.unit_tids(h)?.iter().find(|o| o.id == *h && !o.hint).map(|o| o.path.clone()) else { return Ok(Vec::new()) };
    let _ = rc;
    let Some(last) = path.steps.iter().rposition(|st| st.keys.sync.to_bytes() == *k) else { return Ok(Vec::new()) };
    let Some(past) = path.steps.get(last + 1) else { return Ok(Vec::new()) };
    Ok(cx.engine.step_needs(h, &past.id())?.to_vec())
}

impl Holds for NodeHolds<'_, '_> {
    fn rng(&mut self) -> &mut dyn osis_crypto::NodeRng {
        &mut *self.cx.rng
    }

    fn due(&mut self) -> (Vec<Tid>, Vec<Unit>) {
        let (mut heads, mut units) = (BTreeSet::new(), Vec::new());
        // the units this node syncs: what moved of them alone
        for (s, _, now) in self.fx.set.settle(self.cx.store) {
            units.push(s);
            match now {
                Some(_) => self.fx.heads.want(s),
                None => {
                    self.fx.heads.unwant(&s);
                    for (h, us) in self.fx.of_head.iter_mut() {
                        if us.remove(&s) {
                            heads.insert(*h);
                        }
                    }
                }
            }
        }
        for s in self.fx.heads.due() {
            let engine = &mut *self.cx.engine;
            let Some((was, now)) = self.fx.heads.settle(&s, || engine.unit_head(&s)) else { continue };
            if let Some(w) = was
                && let Some(us) = self.fx.of_head.get_mut(&w)
            {
                us.remove(&s);
                heads.insert(w);
            }
            self.fx.of_head.entry(now).or_default().insert(s);
            heads.insert(now);
            if !units.contains(&s) {
                units.push(s);
            }
        }
        self.fx.of_head.retain(|_, us| !us.is_empty());
        let mut out = Vec::new();
        for h in heads {
            if self.fx.of_head.contains_key(&h) {
                self.fx.creds.want(h);
            } else if self.fx.creds.wants(&h) {
                // no unit here has H as its head any more: its credentials went
                self.fx.creds.unwant(&h);
                out.push(h);
            }
        }
        for h in self.fx.creds.due() {
            let (cx, unread) = (&mut *self.cx, self.unread);
            let units = self.fx.of_head.get(&h).cloned().unwrap_or_default();
            if self.fx.creds.settle(&h, || node_creds(cx, unread, &units, &h).map(|c| c.digest())).is_some() {
                out.push(h);
            }
        }
        (out, units)
    }

    fn creds(&mut self, h: &Tid) -> Option<Arc<Creds>> {
        let units = self.fx.of_head.get(h).cloned().unwrap_or_default();
        node_creds(self.cx, self.unread, &units, h)
    }

    fn holding(&mut self, s: &Unit) -> Option<Holding> {
        self.cx.store.holding(s)
    }

    fn syncs(&mut self) -> Vec<(Unit, Holding)> {
        self.cx.store.syncs().into_iter().collect()
    }

    fn head_of(&mut self, s: &Unit) -> Tid {
        self.cx.engine.unit_head(s)
    }

    fn covers(&mut self, h: &Tid, x: &Tid, level: Level) -> bool {
        let role = match level {
            Level::Sync => osis_base::Role::Sync,
            Level::Read => osis_base::Role::Read,
        };
        self.cx.engine.covers(h, x, role)
    }

    fn wanted(&mut self) -> Vec<Tid> {
        self.cx.engine.wanted().into_iter().collect()
    }

    fn hear_wanted_chain(&mut self, x: &Tid, chain: &[Tid]) {
        self.cx.engine.hear_wanted_chain(x, chain);
    }

    fn chain_to_head(&mut self, x: &Tid) -> Vec<Tid> {
        self.cx.engine.chain_to_head(x)
    }

    fn is_wanted(&mut self, x: &Tid) -> bool {
        self.cx.engine.is_wanted(x)
    }

    fn named(&mut self, proven: &Proven) -> Named {
        named(proven)
    }

    fn until(&mut self, h: &Tid, by: &Credential) -> Position {
        let units = self.fx.of_head.get(h).cloned().unwrap_or_default();
        // a store failure ends the open at the log's end read before it (0: nothing served)
        open_until(self.cx, &units, h, by).unwrap_or(0)
    }

    fn cursor_at(&mut self, pos: Position) -> Option<Cursor> {
        self.cx.store.cursor_at(pos).ok().flatten()
    }

    fn deposit(&mut self, src: crate::store::Source, item: &DepositItem) -> Code {
        // a store failure refuses for now: the sender offers it again after its back-off
        self.cx.store.take_deposit(item, Some(src)).unwrap_or(Code::RATE_LIMITED)
    }

    fn answers_head(&mut self, h: &Tid, proven: &Proven) -> bool {
        // a failed read tells nothing
        let none = osis_blob::Certificates::default();
        self.cx.engine.proven(&proven.named.claims, &none).and_then(|p| self.cx.engine.answers_head(h, &p)).unwrap_or(false)
    }

    fn path(&mut self, h: &Tid) -> Option<Arc<osis_engine::sync::Path>> {
        let units = self.fx.of_head.get(h).cloned().unwrap_or_default();
        // a reader's recorded path; a node keeping H's units unread serves its kept units' path
        if let Some(p) = self.cx.engine.unit_tids(h).ok()?.iter().find(|o| o.id == *h && !o.hint && !o.path.steps.is_empty()) {
            return Some(p.path.clone());
        }
        units.iter().filter(|u| u.is_kept()).find_map(|u| self.cx.store.path(u).ok().flatten())
    }

    fn hear_path(&mut self, h: &Tid, steps: Vec<osis_blob::Step>) {
        // the longest path heard stands: a shorter answer is a peer behind
        let known = self.cx.engine.heard_len(h);
        let Some(head) = steps.last().map(|st| st.keys.sync.to_bytes()) else { return };
        if steps.len() <= known {
            return;
        }
        self.cx.engine.hear_path(h, steps);
        // held as a stub: its entries bound to the heard head, come before the step was known,
        // are taken now (spec/sync-store.md §3 Taking a claim), as a store's at a head move
        let units = self.fx.of_head.get(h).cloned().unwrap_or_default();
        for s in units.iter().filter(|u| self.cx.store.holding(u) == Some(Holding::Stub)) {
            for b in self.cx.store.entries_bound_to(s, &head).unwrap_or_default() {
                let (Ok(Some(e)), Ok(Some(bytes))) = (self.cx.store.entry(s, &b), crate::store::blob_bytes(self.cx.engine, self.cx.store, &b)) else { continue };
                let pages = crate::store::page_bytes(self.cx.engine, self.cx.store, &bytes).unwrap_or_default();
                let _ = self.cx.engine.open_entry(s, &b, &e.wrap, &bytes, &pages, 0);
            }
        }
    }
}
