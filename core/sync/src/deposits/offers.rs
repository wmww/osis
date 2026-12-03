//! Deposit items out (spec/sync-deposits.md §1 Sending).
//!
//! An offer is an own deposited entry (S, blob) and who may take it: a source of S keeping S
//! unread (`Target::Stores`: readers pull deposited entries); or an entry of the store offered on
//! given connections, each signed for that source's head (`Target::On`: read's `Act::Deposit`,
//! an entry whose stamp that head's write key does not verify, offered there until taken; read
//! offers it again on the next connection while it is owed). Never another peer.
//!
//! An offer goes on a connection only once the digests of its record agreed there
//! (spec/sync-opens.md §3 Agreement), and on each such connection until moot: answered 0 is done
//! for that connection alone, since the store that took it may lose it while away (a restart, S
//! shredded and synced again) and nothing it shows says so.
//!
//! Per connection: one Deposit item unanswered at a time; answered 0, it is done there and every
//! other offer of S backed off there is ready again (one taken ends the others' back-off); 4, 5
//! or 12 (refused for now) back it off, doubling from `BACKOFF_MIN_MS` to `BACKOFF_MAX_MS` (once
//! its wake came it waits for nothing, though the peer could not take it then); 14
//! (or any other refusal) sends it again only when signing again changes the signature (the
//! deposit key moved), else not until the receiver's next filter arrives. An offer whose entry
//! was stamped, dropped or sealed again is removed (moot).
//!
//! Work follows change: each connection keeps the offers ready for it; an offer added is placed
//! at the connections it may go to (O(connections)), a member opening gets the offers of its S
//! (a range); a settle sends only on connections with something ready, a back-off due or a
//! refusal waiting for a filter.

use super::Net;
use osis_engine::sync::Unit;
use crate::store::{Source, Store};
use crate::session::RequestId;
use crate::types::{ConnId, Result, SourceClass};
use osis_base::{BlobId, Mono};
use osis_base::memo::Effects;
use osis_blob::StepId;
use osis_crypto::{Signature, SigningSecret, VerifyingKey};
use osis_proto::{Code, DepositItem, Msg, OfferItem};
use std::collections::{BTreeMap, BTreeSet};

/// The first back-off after a refusal for now (local policy; minor consequence: how soon a
/// deposit is offered again). At 0 a full peer is asked again at once, every settle; at infinity
/// a deposit refused once is never offered there again.
pub const BACKOFF_MIN_MS: u64 = 2_000;
/// The longest back-off (local policy, the spec's bound): at 0 as above; at infinity a peer full
/// for a while is asked again ever more rarely, so a deposit waits long after room returned.
pub const BACKOFF_MAX_MS: u64 = 10 * 60 * 1000;

type Key = (Unit, BlobId);

/// What offers read of the engine: the engine in a node, a test's values in tests.
pub trait Judge {
    /// The deposit key S's offers are signed with.
    fn deposit_key(&mut self, s: &Unit) -> Result<Option<SigningSecret>>;
    /// The deposit key of recorded step `step` of S, where held (`Target::On`).
    fn step_deposit_key(&mut self, s: &Unit, step: &StepId) -> Result<Option<SigningSecret>>;
    /// Whether `b` is a role entry of S, signed so (`Target::On`: a pulled entry's row does not
    /// say).
    fn role_entry(&mut self, s: &Unit, b: &BlobId) -> bool;
    /// Blob `b`'s bytes held here (`store::blob_bytes`).
    fn bytes(&mut self, store: &Store, b: &BlobId) -> Result<Option<Vec<u8>>> {
        store.kept_bytes(b)
    }
}

impl Judge for osis_engine::Engine {
    fn deposit_key(&mut self, s: &Unit) -> Result<Option<SigningSecret>> {
        // deposits are of kept units alone (spec/sync-judgement.md §1)
        if !s.is_kept() {
            return Ok(None);
        }
        let h = self.unit_head(s);
        Ok(self.signers(&h)?.deposit)
    }
    fn step_deposit_key(&mut self, s: &Unit, step: &StepId) -> Result<Option<SigningSecret>> {
        if !s.is_kept() {
            return Ok(None);
        }
        let h = self.unit_head(s);
        Ok(self.read_credentials(&h)?.and_then(|c| c.keys.get(step).and_then(|k| k.deposit.clone())))
    }
    fn role_entry(&mut self, s: &Unit, b: &BlobId) -> bool {
        osis_engine::Engine::role_entry(self, s, b)
    }
    fn bytes(&mut self, store: &Store, b: &BlobId) -> Result<Option<Vec<u8>>> {
        crate::store::blob_bytes(self, store, b)
    }
}

/// Who may take an offer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Sources of S keeping S unread.
    Stores,
    /// The sources on these connections, each on the step given (signed with its deposit key):
    /// an entry of the store, deposited or not.
    On(BTreeMap<ConnId, StepId>),
}

#[derive(Clone, Debug, Default)]
struct Conn {
    /// Its record, once its digests agreed: nothing goes before.
    src: Option<Source>,
    out: Option<(RequestId, Key, Signature)>,
    ready: BTreeSet<Key>,
    /// Refused for now: until when, and how many times in a row.
    backoff: BTreeMap<Key, (Mono, u32)>,
    /// Refused (14) with this signature; the filter generation it waits past, once known.
    parked: BTreeMap<Key, (Signature, Option<u64>)>,
}

#[derive(Clone)]
pub struct Offers {
    items: BTreeMap<Key, Target>,
    /// Each connection's record once its digests agreed there (`Net::agreed_on`).
    agreed: Effects<ConnId, Option<Source>>,
    /// The deposit key of each offer refused (14) somewhere: one moving sends it again there.
    keys: Effects<Key, Option<VerifyingKey>>,
    conns: BTreeMap<ConnId, Conn>,
    /// Connections with an offer ready and none out.
    active: BTreeSet<ConnId>,
    /// Back-offs by when they end.
    wakes: BTreeSet<(Mono, ConnId, Key)>,
    /// Connections with a refusal waiting for the next filter.
    parked: BTreeSet<ConnId>,
}

impl Default for Offers {
    fn default() -> Self {
        Offers { items: BTreeMap::new(), agreed: Effects::new("deposits: offer agreed"), keys: Effects::new("deposits: deposit keys"), conns: BTreeMap::new(), active: BTreeSet::new(), wakes: BTreeSet::new(), parked: BTreeSet::new() }
    }
}

impl std::fmt::Debug for Offers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Offers").field("items", &self.items).field("conns", &self.conns).finish_non_exhaustive()
    }
}

impl Offers {
    /// Whether a deposit to `conn` may land (spec/sync-opens.md §1 Keep or close): one is out,
    /// ready, or refused for now and backed off. One refused (14) waits for the peer's next filter,
    /// which a later connection sends.
    pub fn may_land(&self, conn: ConnId) -> bool {
        self.conns.get(&conn).is_some_and(|c| c.out.is_some() || !c.ready.is_empty() || c.backoff.keys().any(|k| backed_off(&self.wakes, conn, c, k)))
    }

    pub fn add(&mut self, s: Unit, b: BlobId, target: Target) {
        let k = (s, b);
        let target = match (self.items.get(&k), target) {
            // an own deposit's offer goes to every store
            (Some(Target::Stores), Target::On(_)) => return,
            (Some(t), target) if *t == target => return,
            (Some(Target::On(was)), Target::On(on)) => {
                let mut all = was.clone();
                all.extend(on);
                Target::On(all)
            }
            (_, target) => target,
        };
        self.items.insert(k, target);
        osis_base::costs::count("deposits: offer placed", self.conns.len() as u64);
        // eligibility needs `Net`: placed at the next settle on every connection
        for (c, conn) in &mut self.conns {
            conn.ready.insert(k);
            self.active.insert(*c);
        }
    }

    /// `Target::On` offer `k` goes on `conn` no more (taken there, or the connection ended); with
    /// no connection left, it goes.
    fn off(&mut self, k: &Key, conn: ConnId) {
        let Some(Target::On(on)) = self.items.get_mut(k) else { return };
        on.remove(&conn);
        if on.is_empty() {
            self.remove(&k.0, &k.1);
        }
    }

    pub fn remove(&mut self, s: &Unit, b: &BlobId) {
        let k = (*s, *b);
        if self.items.remove(&k).is_none() {
            return;
        }
        for conn in self.conns.values_mut() {
            conn.ready.remove(&k);
            conn.parked.remove(&k);
            conn.backoff.remove(&k);
        }
        self.wakes.retain(|(_, _, x)| *x != k);
        self.keys.unwant(&k);
    }

    /// A connection's proofs are done: whether its digests agreed is judged at the next settle,
    /// before anything is sent on it.
    pub fn connected(&mut self, conn: ConnId) {
        self.agreed.want(conn);
        self.conns.insert(conn, Conn::default());
    }

    /// Member S opened on a connection (or came with the record it took): its offers may go
    /// there now, those to stores only where it is a store's.
    pub fn joined(&mut self, conn: ConnId, s: &Unit, net: &impl Net) {
        if !self.conns.contains_key(&conn) {
            self.connected(conn);
        }
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let store = net.member(conn, s).is_some_and(|m| m.class == SourceClass::Store);
        let range = self.items.range((*s, BlobId([0; 32]))..=(*s, BlobId([0xff; 32])));
        let ks: Vec<Key> = range.filter(|_| store).map(|(k, _)| *k).collect();
        osis_base::costs::count("deposits: offer placed", ks.len() as u64);
        for k in ks {
            if !backed_off(&self.wakes, conn, c, &k) && !c.parked.contains_key(&k) {
                c.ready.insert(k);
            }
        }
        if !c.ready.is_empty() {
            self.active.insert(conn);
        }
    }

    /// `conn` took or let go its record: whether its digests agreed there is judged again (where
    /// the connection's record is read is no stamped value).
    pub fn record_moved(&mut self, conn: ConnId) {
        if self.conns.contains_key(&conn) {
            self.agreed.unwant(&conn);
            self.agreed.want(conn);
        }
    }

    pub fn closed(&mut self, conn: ConnId) {
        let on: Vec<Key> = self.items.iter().filter(|(_, t)| matches!(t, Target::On(m) if m.contains_key(&conn))).map(|(k, _)| *k).collect();
        for k in on {
            self.off(&k, conn);
        }
        self.agreed.unwant(&conn);
        self.conns.remove(&conn);
        self.active.remove(&conn);
        self.parked.remove(&conn);
        self.wakes.retain(|(_, c, _)| *c != conn);
    }

    /// Sends one Deposit item on each connection with one ready and none out.
    pub fn settle(&mut self, now: Mono, store: &Store, net: &mut impl Net, judge: &mut dyn Judge) -> Result<bool> {
        let mut acted = false;
        // the digests agreed: what is ready may go there; an offer of S is readied as S opens
        // there (`joined`)
        for conn in self.agreed.due() {
            let Some(c) = self.conns.get_mut(&conn) else {
                self.agreed.unwant(&conn);
                continue;
            };
            let mut src = None;
            self.agreed.settle(&conn, || {
                let at = net.source(conn);
                src = (net.agreed_on(at) == Some(conn)).then_some(at);
                src
            });
            if c.src == src {
                continue;
            }
            c.src = src;
            if src.is_some() && !c.ready.is_empty() {
                self.active.insert(conn);
            }
        }
        for k in self.keys.due() {
            let Some(target) = self.items.get(&k).cloned() else {
                self.keys.unwant(&k);
                continue;
            };
            // a step's deposit key never moves: an offer on a connection is signed again only
            // for another step, by read
            let key = |judge: &mut dyn Judge| match &target {
                Target::On(_) => Ok(None),
                Target::Stores => Ok::<_, crate::types::Error>(judge.deposit_key(&k.0)?.map(|d| d.verifying_key())),
            };
            let Some((Some(_), _)) = self.keys.try_settle(&k, || key(judge))? else { continue };
            // the deposit key moved: signed again, it goes again wherever it was refused
            for (c, conn) in &mut self.conns {
                if conn.parked.remove(&k).is_some() {
                    conn.ready.insert(k);
                    self.active.insert(*c);
                }
            }
        }
        while let Some(&(t, conn, k)) = self.wakes.first() {
            if t > now {
                break;
            }
            self.wakes.remove(&(t, conn, k));
            if let Some(c) = self.conns.get_mut(&conn)
                && c.backoff.get(&k).is_some_and(|(at, _)| *at == t)
                && self.items.contains_key(&k)
            {
                c.ready.insert(k);
                self.active.insert(conn);
            }
        }
        for conn in std::mem::take(&mut self.parked) {
            let generation = net.filter_generation(conn);
            let Some(c) = self.conns.get_mut(&conn) else { continue };
            let parked: Vec<Key> = c.parked.keys().copied().collect();
            for k in parked {
                let Some(&(sig, waits)) = c.parked.get(&k) else { continue };
                let again = match waits {
                    Some(g) => g != generation,
                    // just refused: again at once only if signing again changes the signature
                    None => match self.items.get(&k) {
                        Some(target) => item(store, judge, &k, target, conn)?.is_some_and(|i| i.sig != sig),
                        None => true,
                    },
                };
                if again {
                    c.parked.remove(&k);
                    c.ready.insert(k);
                } else if waits.is_none() {
                    c.parked.insert(k, (sig, Some(generation)));
                }
            }
            if !c.parked.is_empty() {
                self.parked.insert(conn);
            }
            if !c.ready.is_empty() {
                self.active.insert(conn);
            }
        }
        for conn in std::mem::take(&mut self.active) {
            let Some(c) = self.conns.get_mut(&conn) else { continue };
            // nothing goes before the digests agree: what is ready waits for it
            if c.src.is_none() {
                continue;
            }
            if c.out.is_some() {
                continue;
            }
            while let Some(k) = c.ready.pop_first() {
                let Some(target) = self.items.get(&k) else { continue };
                osis_base::costs::count("deposits: offer judged", 1);
                if signing_key(judge, &k, target, conn)?.is_none() {
                    // an offer on other connections, or for a step whose deposit key is not held
                    // here: it goes on this one no more (`closed` lets it go)
                    if !matches!(target, Target::On(_)) {
                        self.items.remove(&k);
                    }
                    continue;
                };
                if !may_take(net, conn, &k.0, target) {
                    continue;
                }
                let Some(item) = item(store, judge, &k, target, conn)? else {
                    self.items.remove(&k);
                    continue;
                };
                let sig = item.sig;
                let Some(id) = net.request(conn, Msg::Offer { id: 0, items: vec![OfferItem::Deposit(item)] }) else { break };
                osis_base::costs::count("deposits: deposit item sent", 1);
                c.out = Some((id, k, sig));
                acted = true;
                break;
            }
        }
        Ok(acted)
    }

    /// A Shared (or Error) answering a Deposit item of ours: whether it was one.
    pub fn answered(&mut self, now: Mono, conn: ConnId, id: RequestId, m: &Msg) -> bool {
        let Some(c) = self.conns.get_mut(&conn) else { return false };
        let Some((out, k, sig)) = c.out else { return false };
        if out != id {
            return false;
        }
        c.out = None;
        let code = match m {
            Msg::Shared { items, .. } => items.first().map_or(Code::DECLINED, |i| i.code),
            _ => Code::DECLINED,
        };
        if self.items.contains_key(&k) {
            match code {
                Code::OK => {
                    // one taken ends the back-off of the others of S at this peer
                    c.backoff.remove(&k);
                    let s = k.0;
                    let waiting: Vec<Key> = c.backoff.range((s, BlobId([0; 32]))..=(s, BlobId([0xff; 32]))).map(|(k, _)| *k).collect();
                    for w in waiting {
                        c.backoff.remove(&w);
                        c.ready.insert(w);
                    }
                }
                Code::RATE_LIMITED | Code::DEPOSIT_BUDGET_FULL | Code::STORAGE_CAP => {
                    let n = c.backoff.get(&k).map_or(0, |(_, n)| n.saturating_add(1));
                    let at = now.after(backoff_ms(n));
                    c.backoff.insert(k, (at, n));
                    self.wakes.insert((at, conn, k));
                }
                _ => {
                    c.parked.insert(k, (sig, None));
                    self.keys.want(k);
                    self.parked.insert(conn);
                }
            }
        }
        self.active.insert(conn);
        // an offer on given connections is done on this one once taken
        if code == Code::OK {
            self.off(&k, conn);
        }
        true
    }

    pub fn next_wake(&self) -> Option<Mono> {
        self.wakes.first().map(|(t, _, _)| *t)
    }

    /// Tests only: the connections with state kept.
    #[doc(hidden)]
    pub fn held(&self) -> usize {
        self.conns.len() + self.wakes.len() + self.parked.len() + self.active.len()
    }
}

/// The back-off after the `n`th refusal for now in a row.
pub fn backoff_ms(n: u32) -> u64 {
    BACKOFF_MIN_MS.saturating_mul(1u64 << n.min(32)).min(BACKOFF_MAX_MS)
}

/// Whether offer `k` waits out a back-off on `conn`: its wake is still to come. One whose wake
/// came waits for nothing, though the peer could not take it then (the count stays, for the
/// next refusal's back-off).
fn backed_off(wakes: &BTreeSet<(Mono, ConnId, Key)>, conn: ConnId, c: &Conn, k: &Key) -> bool {
    c.backoff.get(k).is_some_and(|(at, _)| wakes.contains(&(*at, conn, *k)))
}

/// Whether the peer on `conn` may take a deposit of S (spec/sync-deposits.md §1 Sending).
fn may_take(net: &impl Net, conn: ConnId, s: &Unit, target: &Target) -> bool {
    // an ended member is served nothing past its `until` (spec/sync-opens.md §6), and an offer
    // goes now, past it
    let member = net.member(conn, s).filter(|m| m.until.is_none());
    match target {
        Target::Stores => member.is_some_and(|m| m.class == SourceClass::Store),
        Target::On(on) => on.contains_key(&conn) && member.is_some_and(|m| m.class == SourceClass::Store),
    }
}

/// The key offer `k` is signed with on `conn` now: the deposit key of the step it goes on there
/// (`Target::On`), else S's.
fn signing_key(judge: &mut dyn Judge, k: &Key, target: &Target, conn: ConnId) -> Result<Option<SigningSecret>> {
    match target {
        Target::On(on) => match on.get(&conn) {
            Some(step) => judge.step_deposit_key(&k.0, step),
            None => Ok(None),
        },
        Target::Stores => judge.deposit_key(&k.0),
    }
}

/// The Deposit item of offer `k` on `conn`, signed with its key now (`signing_key`); `None`: moot
/// (its entry is no longer an own deposit, or for `Target::On` no longer held with its bytes, or
/// no deposit key is held).
fn item(store: &Store, judge: &mut dyn Judge, k: &Key, target: &Target, conn: ConnId) -> Result<Option<DepositItem>> {
    let (s, b) = k;
    let Some(e) = store.entry(s, b)? else { return Ok(None) };
    if !matches!(target, Target::On(_)) && (!e.deposited || !e.own) {
        return Ok(None);
    }
    let Some(blob) = judge.bytes(store, b)? else { return Ok(None) };
    let Some(key) = signing_key(judge, k, target, conn)? else { return Ok(None) };
    let role = match target {
        Target::On(_) => judge.role_entry(s, b),
        Target::Stores => e.role,
    };
    let sig = osis_blob::sign_deposit(&key, &crate::types::unit_id(s), b, &e.wrap, role);
    Ok(Some(DepositItem { unit: crate::types::unit_id(s), blob, wrap: e.wrap, sig }))
}
