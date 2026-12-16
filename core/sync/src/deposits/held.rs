//! Entries in this node's store to act on (spec/sync-deposits.md §1 Sending, §2 Promotion and
//! clearing).
//!
//! Every entry added or changed reaches this module through the store's entry feed, and each is
//! judged by one `Effects` key over what it reads (the entry, the engine's verdicts), so a change
//! costs what it touched. Per entry:
//! - a peer's deposit under a unit this node reads: opened (`deposit_commit`);
//! - a deposit under a unit this node reads and writes that `promotion` says read promotes:
//!   kept from clearing (read stamps it in place, its own-store rule: one mechanism stamps what
//!   this node logs under S);
//! - an own deposit: offered (`offers`, to the sources keeping S in a blind store) until stamped or gone.
//!
//! Clearing: a writer of S keeps at most `DEPOSITS_WAITING` (and
//! `DEPOSITS_WAITING_BYTES`) of the deposits in its own store it can do nothing with: one
//! `Effects` key per S holding deposits (`clearing`), judged again as what it read moves (S's
//! deposits, their acts, whether this node writes S): O(S's deposits), which its deposit budget
//! bounds.

use super::offers::{Offers, Target};
use crate::types::FromEngine;
use crate::types::Unit;
use crate::types::Here;
use crate::store::Store;
use crate::types::{Entry, Holding, Result};
use osis_base::format::{DEPOSITS_WAITING, DEPOSITS_WAITING_BYTES};
use osis_base::memo::{Effects, Feed, Stamped};
use osis_base::{BlobId, CommitId};
use osis_engine::Engine;
use osis_engine::sync::{Opened, PartSet, Promote, SealedSet};
use std::collections::BTreeSet;
use std::sync::Arc;

type Key = (Unit, BlobId);

/// What one entry calls for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// Not held (gone, expired, never there).
    Gone,
    /// Nothing: a stamped entry.
    Nothing,
    /// A deposit read promotes (`promotion`): kept from clearing.
    Promote,
    /// An own deposit: offered.
    Offer,
    /// A deposit nothing is done with yet.
    Waiting,
}

#[derive(Clone)]
pub(super) struct Held {
    feed: Option<Feed<Key>>,
    judged: Effects<Key, Act>,
    /// What each deposit's judgement last acted on: clearing reads which read promotes.
    acts: Stamped<Key, Act>,
    /// Peers' deposits opened here to a commit (`deposit_commit`): taken, so opened again only
    /// as any entry is, by the store's follow (its read secrets moving), never as their commit
    /// goes. Bounded by the deposits held.
    taken: BTreeSet<Key>,
    /// Per S holding deposits, the ones to clear (`to_clear_of`; none: S holds none).
    clearing: Effects<Unit, Option<Vec<BlobId>>>,
}

impl Default for Held {
    fn default() -> Self {
        Held { feed: None, judged: Effects::new("deposits: held"), acts: Stamped::new("deposits: acts"), taken: BTreeSet::new(), clearing: Effects::new("deposits: clearing") }
    }
}

impl Held {
    /// A start: every deposit held is judged once.
    pub(super) fn start(&mut self, h: &mut Here<'_>, _offers: &mut Offers) -> Result<()> {
        self.feed = Some(h.store.entry_feed());
        for (s, e) in h.store.all_deposits()? {
            self.judged.want((s, e.blob));
            self.clearing.want(s);
        }
        Ok(())
    }

    pub(super) fn settle(&mut self, h: &mut Here<'_>, offers: &mut Offers) -> Result<bool> {
        let mut acted = false;
        if let Some(feed) = self.feed.as_mut() {
            for k in feed.added() {
                osis_base::costs::count("deposits: entry fed", 1);
                self.judged.want(k);
                self.clearing.want(k.0);
            }
        }
        for k in self.judged.due() {
            let moved = {
                let (engine, store, taken) = (&mut *h.engine, &*h.store, &mut self.taken);
                self.judged.try_settle(&k, || judge(engine, store, taken, &k))?
            };
            let Some((was, now)) = moved else { continue };
            acted = true;
            if matches!(was, Some(Act::Offer)) && now != Act::Offer {
                offers.remove(&k.0, &k.1);
            }
            self.act(offers, &k, &now);
        }
        for s in self.clearing.due() {
            let (engine, store, acts) = (&mut *h.engine, &*h.store, &self.acts);
            self.clearing.try_settle(&s, || to_clear_of(engine, store, acts, &s))?;
            match self.clearing.value(&s) {
                Some(Some(gone)) => {
                    for b in gone {
                        acted |= h.store.drop_entry(&s, &b, Vec::new())?;
                    }
                }
                _ => self.clearing.unwant(&s),
            }
        }
        Ok(acted)
    }

    fn act(&mut self, offers: &mut Offers, k: &Key, now: &Act) {
        let (s, _) = k;
        match now {
            Act::Gone | Act::Nothing => {
                self.taken.remove(k);
                self.judged.unwant(k);
                self.acts.remove(k);
                return;
            }
            Act::Offer => offers.add(*s, k.1, Target::Stores),
            Act::Promote | Act::Waiting => {}
        }
        self.acts.insert(*k, now.clone());
    }
}

/// S's deposits to clear (spec/sync-deposits.md §2 Clearing deposits): where this node writes S,
/// those past the bounds of the ones it can do nothing with (`to_clear`), none where it does
/// not; `None` where S holds no deposit.
fn to_clear_of(engine: &mut Engine, store: &Store, acts: &Stamped<Key, Act>, s: &Unit) -> Result<Option<Vec<BlobId>>> {
    let deposits = store.deposits(s)?;
    if deposits.is_empty() {
        return Ok(None);
    }
    if engine.signing_keys(s).local()?.stamp.is_none() {
        return Ok(Some(Vec::new()));
    }
    let mut idle = Vec::new();
    for e in deposits {
        if matches!(acts.get(&(*s, e.blob)), Some(Act::Promote)) {
            continue;
        }
        let Some(size) = store.blob_len(&e.blob)?.filter(|n| *n > 0) else { continue };
        idle.push((e, size));
    }
    osis_base::costs::count("deposits: clearing read", idle.len() as u64);
    Ok(Some(to_clear(idle)))
}

/// spec/sync-deposits.md §2 Clearing deposits: of the deposits a writer of S can do
/// nothing with (each with its size), the ones it drops to keep at most `DEPOSITS_WAITING` and
/// `DEPOSITS_WAITING_BYTES`: those with no prefix expiry first, then earliest to expire.
pub fn to_clear(mut idle: Vec<(Entry, u64)>) -> Vec<BlobId> {
    let (mut n, mut bytes) = (idle.len(), idle.iter().map(|(_, b)| *b).sum::<u64>());
    let mut out = Vec::new();
    idle.sort_by_key(|(e, _)| e.expires.map_or((false, 0), |t| (true, t.0)));
    for (e, size) in idle {
        if n <= DEPOSITS_WAITING && bytes <= DEPOSITS_WAITING_BYTES as u64 {
            break;
        }
        out.push(e.blob);
        n -= 1;
        bytes = bytes.saturating_sub(size);
    }
    out
}

/// A blob of a commit as this node judges it for promotion: the parts it opened and checked, and
/// its other sections by their bytes (`BlobOf::parts`, `BlobOf::sealed`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Judged {
    pub parts: PartSet,
    pub sealed: SealedSet,
}

/// spec/sync-deposits.md §2 Promotion: whether a deposit `mine` of a commit S must hold parts `need`
/// of adds to the entries of S holding that commit stamped (`stamped`):
/// - by a delta: a part of `need` it holds is in none of them (one stamped copy per delta);
/// - by its bytes alone: some section it did not open or check is byte-identical to none in any
///   one stamped entry, so it is no duplicate of one nor loses to one as needed, as this node judges it
///   (spec/sync-compaction.md §1 Duplicates), while no stamped entry adds only bytes (each of
///   its `need` parts held by another stamped entry): one bytes-only promotion per commit while
///   one stands.
pub fn adds_delta(need: &PartSet, mine: &Judged, stamped: &[Judged]) -> bool {
    if mine.parts.iter().any(|p| need.contains(p) && !stamped.iter().any(|x| x.parts.contains(p))) {
        return true;
    }
    let covered = |x: &Judged| mine.sealed.is_subset(&x.sealed);
    // a stamped entry promoted by its bytes alone: it holds a needed part, every one of which
    // another stamped entry holds (one holding no needed part, a certificate copy, was not)
    let bytes_only = |(i, x): (usize, &Judged)| {
        let mut needed = x.parts.iter().filter(|p| need.contains(p)).peekable();
        needed.peek().is_some() && needed.all(|p| stamped.iter().enumerate().any(|(j, y)| j != i && y.parts.contains(p)))
    };
    !mine.sealed.is_empty() && !stamped.iter().any(covered) && !stamped.iter().enumerate().any(bytes_only)
}

/// Whether read promotes deposit `b` of commit `c` under `s` (spec/sync-deposits.md §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Promotion {
    /// Stamped in place now.
    Yes,
    /// Not yet: the commit is not applied here, or its evidence is not under S.
    Wait,
    /// Never as things stand: no writer here, its author lacked write, S carries nothing of it,
    /// or it adds no delta to the entries of `c` held stamped under S (`adds_delta`).
    No,
}

/// spec/sync-deposits.md §2 Promotion: whether this node, a writer of S, promotes deposited entry
/// `b` of body `id`: the engine's word (`Engine::promotable`: applied, a body S must hold, its
/// author held write at its `ts`), the deposit adds a delta (`adds_delta`), and the commit's
/// evidence is under S (`evidence_under`). The one judgement of it: read stamps by it, held keeps such a
/// deposit from clearing.
pub fn promotion(engine: &mut Engine, store: &Store, s: &Unit, id: &osis_engine::sync::BodyId, b: &BlobId) -> Result<Promotion> {
    if !store.holding(s).is_some_and(Holding::opens) || engine.signing_keys(s).local()?.stamp.is_none() {
        return Ok(Promotion::No);
    }
    let ev = match engine.promotable(s, id).local()? {
        Promote::Never => return Ok(Promotion::No),
        Promote::NotYet => return Ok(Promotion::Wait),
        Promote::Yes { evidence } => evidence,
    };
    let need = engine.sync_body(s, id).local()?.map(|m| m.parts).unwrap_or_default();
    let judged = |o: Arc<osis_engine::sync::BlobOf>| Judged { parts: o.parts.clone(), sealed: o.sealed.clone() };
    let mine = engine.blob_of(b).map(judged).unwrap_or_default();
    let mut others = Vec::new();
    for x in engine.commit_blobs(&id.commit).local()?.iter().filter(|x| *x != b) {
        if store.entry(s, x)?.is_some_and(|e| !e.deposited)
            && let Some(held) = engine.blob_of(x)
        {
            others.push(judged(held));
        }
    }
    if !adds_delta(&need, &mine, &others) {
        return Ok(Promotion::No);
    }
    Ok(if evidence_under(engine, store, s, &ev)? { Promotion::Yes } else { Promotion::Wait })
}

/// Whether a commit's evidence `ev` is under S as S carries it (spec/sync-deposits.md §2: a
/// promoter completes the evidence it holds, logging what S lacks of it as its own certificate
/// copies): of each evidence commit S must hold a body of, the parts of that body the evidence
/// names are held by entries of S stamped or this node's own (never a deposit), and a header-only
/// one by some such entry. What S carries of the evidence is in its required set, so read logs it
/// as any certificate (spec/sync-judgement.md §1); a part S does not carry is not waited for.
/// Record blobs are read's certificate blobs, not waited for here.
fn evidence_under(engine: &mut Engine, store: &Store, s: &Unit, ev: &osis_engine::per_unit::Certs) -> Result<bool> {
    let commits = ev.commits.iter().map(|(c, p)| (*c, Some(p))).chain(ev.headers.iter().map(|c| (*c, None)));
    for (c, parts) in commits {
        // what S carries of it, over its sync unit body and its certificate copies
        let bodies = engine.unit_bodies(s, &c).local()?;
        if bodies.is_empty() {
            continue;
        }
        let carried: PartSet = bodies.iter().flat_map(|(_, m)| m.parts.iter().copied()).collect();
        let mut held = PartSet::new();
        let mut any = false;
        for x in engine.commit_blobs(&c).local()?.iter() {
            if store.entry(s, x)?.is_some_and(|e| !e.deposited) {
                any = true;
                held.extend(engine.blob_parts(x).into_iter().flatten());
            }
        }
        let complete = match parts {
            Some(p) => p.iter().filter(|ai| carried.contains(*ai)).all(|ai| held.contains(ai)),
            None => any,
        };
        if !complete {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The commit deposit `b` of S holds: as opened or sealed here, else opened now (a deposit a
/// peer left, under a read S) unless it was `taken` before. One refused (applying invalid, or
/// with a part waiting) is opened again only when what its rolled-back ingest read
/// moves (`judge`'s `Effects` key, `memo::Undoable`), never for the ingest's own undone writes.
/// One taken whose commit went since (forgotten as nothing held needs it, spec/history.md §12) is
/// parked as any entry of a read S (`store::Follow`): opening it again here would take what
/// retention lets go at every settle round, never settling.
fn deposit_commit(engine: &mut Engine, store: &Store, taken: &mut BTreeSet<Key>, s: &Unit, e: &Entry) -> Result<Option<CommitId>> {
    if let Some(c) = engine.blob_commit(&e.blob) {
        return Ok(Some(c));
    }
    if taken.contains(&(*s, e.blob)) {
        return Ok(None);
    }
    let Some(bytes) = crate::store::blob_bytes(engine, store, &e.blob)? else { return Ok(None) };
    osis_base::costs::count("deposits: deposit opened", 1);
    Ok(match crate::store::open_entry(engine, store, s, &e.blob, &e.wrap, &bytes)? {
        Opened::Commit(c, _) => {
            taken.insert((*s, e.blob));
            Some(c)
        }
        _ => None,
    })
}

fn judge(engine: &mut Engine, store: &Store, taken: &mut BTreeSet<Key>, k: &Key) -> Result<Act> {
    osis_base::costs::count("deposits: held judged", 1);
    let (s, b) = k;
    let Some(e) = store.entry(s, b)? else { return Ok(Act::Gone) };
    if !e.deposited {
        return Ok(Act::Nothing);
    }
    // an own deposit is offered until stamped (read stamps it once this node writes S's head) or
    // gone: also after S's holding went, until its shred (spec/sync-deposits.md §1 Sending; with
    // no source of S connected, it goes nowhere)
    if e.own {
        return Ok(Act::Offer);
    }
    let holding = store.holding(s);
    // a peer's deposit under a read S: opened as any entry a reader
    // takes, whether or not this node writes S (spec/sync-deposits.md §1 Who takes it: a stamp
    // arriving later for its bytes fetches nothing); where it writes S, whether read promotes it.
    // `Wait` clears: it is the commit's evidence not yet under S, which read logs (a deposit whose
    // commit would pend is refused at its open, `deposit_commit` none)
    if holding.is_some_and(Holding::opens)
        && let Some(c) = deposit_commit(engine, store, taken, s, &e)?
        && let ends = engine.blob_of(b).and_then(|o| o.ends)
        && promotion(engine, store, s, &osis_engine::sync::BodyId::unit(c, ends), b)? == Promotion::Yes
    {
        return Ok(Act::Promote);
    }
    Ok(Act::Waiting)
}
