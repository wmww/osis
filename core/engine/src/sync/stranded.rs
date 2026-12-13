//! Stranded reports (spec/sync-status.md §4 Stranded, spec/wire.md §11.2
//! Stranded): what a stranded node tells, and what a re-sealer does with a report.
//!
//! Principle: a report asks only for the re-seal any node holding the epoch owes a current holder
//! anyway (spec/keys.md §14 Re-seal); the receiver judges it from what it holds, never
//! from the sender. So a report brings nothing but the named holder's keys, taken only along that
//! holder's authority chain and only where judged valid, and records one ask per (thing, holder),
//! met at once: a stranded holder waits for no pass of the re-sealer's.
//!
//! - Sending side: `stranded(s)` (S read here, a current read epoch of its thing known and none
//!   held), with the holder this node reads the thing through, its current key commits and
//!   its head's sync key; `holder_keys(holder)` (the report's keys); `resealer_of(s, proven)` (who a Stranded message goes to).
//! - Receiving side: `take_stranded(s, holder, keys)` (a Stranded message): the keys taken (`take_holder_keys`) and the ask recorded
//!   (rows `rs/`, durable), keyed by the holder's current key commits as held after taking and
//!   the thing's current epochs: a report again with nothing new asks nothing (a peer repeating
//!   a message). The ask is answered at once (`Engine::reseal_asked`): each asked holder
//!   re-sealed (`rotation::Reseal::Asked`: every current epoch held, whatever box is there: a
//!   junk one looks like any other) and its ask marked met; one refused stays unmet,
//!   `passes_wanted` wants a pass of the thing's units from it on, and `upkeep` tries it again
//!   at the thing's next pass end. An ask goes, met or
//!   not, once its holder is no longer current (at a pass's end, which a role commit of the thing
//!   begins) or this node loses or destroys the thing.
//!
//! Bounds: an ask per current holder of a thing this node re-seals (a report naming anything
//! else records nothing; a holder that leaves is dropped at the next pass end); a report's work is O(its bytes): each commit it carries is judged and
//! ingested at most once per pass of the chain loop, and the loop runs at most once per thing
//! the chain gains.

use crate::sync::Unit;
use crate::apply::carriers::Carrier;
use crate::apply::Ingested;
use crate::engine::{Engine, Tx};
use crate::error::{Error, Result};
use crate::per_unit::Certs;
use osis_base::{CommitId, CreationRecord, Role, Tid, Value, Weak};
use osis_schema::Codec;
use osis_schema::core_types::{SecretBox, StrandAct, StrandedBy};
use osis_commit::CommitBlob;
use osis_blob::Certificates;
use osis_store::Shred;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// `rs/` + thing + holder: a re-seal a stranded report asked for (`Ask`).
const ASKS: &[u8] = b"rs/";

/// A re-seal asked for by a stranded report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The pass place it was taken at (`Core::place`): a complete pass begun after it meets it.
    pub at: u64,
    /// A digest of the holder's current key commits and the thing's current epochs held when it
    /// was taken (`ask_digest`).
    pub keys: [u8; 32],
    /// Met: kept so the same report asks nothing more.
    pub met: bool,
}

impl Ask {
    fn encode(&self) -> Vec<u8> {
        [&self.at.to_be_bytes()[..], &self.keys, &[u8::from(self.met)]].concat()
    }
    fn decode(v: &[u8]) -> Option<Ask> {
        Some(Ask { at: u64::from_be_bytes(v.get(..8)?.try_into().ok()?), keys: v.get(8..40)?.try_into().ok()?, met: *v.get(40)? == 1 })
    }
}

/// This node stranded on a unit it reads (spec/sync-status.md §4 Stranded): what its report names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stranding {
    /// The unit's thing.
    pub thing: Tid,
    /// The holder this node reads the thing through, as it judges it.
    pub holder: Tid,
    /// A sync key of its head (zeros where it knows none).
    pub step: [u8; 32],
    /// The holder's current key commits: a report goes again when they move
    /// (spec/sync-status.md §4 Stranded).
    pub keys: BTreeSet<CommitId>,
    /// The thing's current read epochs, none held: a report goes again when they move (a
    /// rotation strands it again, which moves neither the step's sync key nor `keys`).
    pub lacks: BTreeSet<osis_crypto::Epoch>,
    /// Whose signed writes stranded it, and what each did (spec/sync-status.md §3, `stranded_by`):
    /// local only.
    pub by: BTreeSet<StrandedBy>,
}

/// Whose signed writes stranded this node on `a` (spec/sync-status.md §3), judged from what it
/// holds, at each current read epoch `e` in `lacks` (none held), at `holder`'s box key there:
/// - each live box there, a reader box too, naming only keysets of `holder` whose secret this
///   node holds: it was tried and opened nothing; its writer did `BadBox`;
/// - with no live box there (reader boxes aside), each removal of one by a commit putting none
///   there (a re-seal replaces, so it is no removal): its writer did `RemovedBox`;
/// - with no box ever there: `e`'s rotator did `LeftOut`.
///
/// Invariant: a party is named only for a write of its own whose effect the node sees, so a
/// writer junking or removing a holder's box at an honest writer's epoch is named, never that
/// writer. A live box at a keyset of the holder this node lacks (an honest box at a keyset it has
/// not got yet) is not judged and names nobody; a writer not known (its commit compacted away,
/// absorbed by no held snapshot) is not named. O(log n + the records at the key) per epoch.
fn stranded_by(tx: &mut Tx<'_>, a: &Tid, holder: &Tid, lacks: &[osis_crypto::Epoch]) -> Result<BTreeSet<StrandedBy>> {
    use crate::engine::secrets::{field_map, typed_as};
    let ak = crate::flows::ak("secrets.0")?;
    tx.state(a, &ak)?;
    let core = &*tx.core;
    let st = core.states.get(&(*a, ak.clone())).and_then(Option::as_ref);
    let (boxes, readers) = (st.and_then(|f| field_map(f, 0)), st.and_then(|f| field_map(f, crate::flows::READERS)));
    let keys = core.epochs(holder);
    let tried = |b: &SecretBox| osis_keys::box_keysets(b).iter().all(|ks| keys.as_ref().is_some_and(|k| k.role(Role::Read).secret(ks).is_some()));
    let author = |d: &osis_crdt::Dot| core.commit_of(a, &ak, d).and_then(|c| core.author_on(a, &ak, &c));
    let mut out = BTreeSet::new();
    let mut by = |who: Option<Tid>, did| out.extend(who.map(|p| StrandedBy { party: Weak(p), did }));
    for e in lacks {
        let key = osis_keys::aspects::box_key(*holder, Role::Read, e).to_value();
        let live: Vec<_> = boxes.into_iter().chain(readers).flat_map(|m| m.live(&key)).collect();
        for (id, f) in &live {
            if f.read().and_then(|v| typed_as::<SecretBox>(&v, "box")).is_none_or(|b| tried(&b)) {
                by(author(&id.dot), StrandAct::BadBox);
            }
        }
        if boxes.is_some_and(|m| !m.live(&key).is_empty()) {
            continue;
        }
        let records = boxes.map(|m| m.records(&key)).unwrap_or_default();
        if records.is_empty() {
            by(core.rotator(a, Role::Read, e), StrandAct::LeftOut);
            continue;
        }
        let puts: BTreeSet<CommitId> = records.iter().filter_map(|(d, _)| core.commit_of(a, &ak, d)).collect();
        for (_, reset) in records {
            let Some(c) = reset.and_then(|r| core.commit_of(a, &ak, &r.dot)) else { continue };
            if !puts.contains(&c) {
                by(core.author_on(a, &ak, &c), StrandAct::RemovedBox);
            }
        }
    }
    Ok(out)
}

fn ask_key(a: &Tid, m: &Tid) -> Vec<u8> {
    [ASKS, a.as_bytes(), m.as_bytes()].concat()
}

/// Loads the asks (an open or reload).
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    let bad = || Error::Corrupt("re-seal ask");
    let rows = tx.scan_rows(ASKS, |k, v| {
        let a = Tid::from_bytes(k.get(..15).ok_or_else(bad)?.try_into().map_err(|_| bad())?);
        let m = Tid::from_bytes(k.get(15..).ok_or_else(bad)?.try_into().map_err(|_| bad())?);
        Ok(((a, m), Ask::decode(&v).ok_or_else(bad)?))
    })?;
    // the pass place goes on from the highest stored (`sync::held::load`)
    let top = rows.iter().map(|(_, k)| k.at).max().unwrap_or(0);
    tx.core.place = tx.core.place.max(top);
    tx.core.ix.reseal_asks.extend(rows);
    Ok(())
}

/// The holders of `a` with an unmet ask.
pub(crate) fn asked(tx: &Tx<'_>, a: &Tid) -> Vec<Tid> {
    of_thing(tx, a).filter(|(_, k)| !k.met).map(|(m, _)| m).collect()
}

/// `a`'s asks, by holder.
fn of_thing<'a>(tx: &'a Tx<'_>, a: &Tid) -> impl Iterator<Item = (Tid, Ask)> + 'a {
    let a = *a;
    tx.core.ix.reseal_asks.iter().filter(move |((x, _), _)| *x == a).map(|((_, m), k)| (*m, *k))
}

/// The ask for (`a`, `m`) met: kept, so the same report asks nothing more.
pub(crate) fn meet(tx: &mut Tx<'_>, a: &Tid, m: &Tid) -> Result<()> {
    let Some(k) = tx.core.ix.reseal_asks.get(&(*a, *m)).copied() else { return Ok(()) };
    let k = Ask { met: true, ..k };
    tx.txn.put_local(&ask_key(a, m), &k.encode(), Shred::No)?;
    tx.core.ix.reseal_asks.insert((*a, *m), k);
    Ok(())
}

/// Drops `a`'s asks, met or not, and its reports, of holders `keep` refuses (a holder no longer
/// current at a pass's end; every one when this node loses the thing).
pub(crate) fn drop_asks(tx: &mut Tx<'_>, a: &Tid, keep: impl Fn(&Tid) -> bool) -> Result<()> {
    // the reports naming them carry nothing more (spec/commits.md §4 Pending storage)
    crate::apply::carriers::reports_gone(tx, a, &keep)?;
    let gone: Vec<Tid> = of_thing(tx, a).map(|(m, _)| m).filter(|m| !keep(m)).collect();
    for m in gone {
        tx.txn.remove_local(&ask_key(a, &m), Shred::No)?;
        tx.core.ix.reseal_asks.remove(&(*a, m));
    }
    Ok(())
}

/// What an ask is keyed by: the holder's current key commits and `a`'s current epochs here. A
/// report with neither moved asks nothing more; once `a` rotates, the same holder stranded again
/// (a rotation boxing it junk) asks again.
fn ask_digest(keys: &BTreeSet<CommitId>, epochs: Option<&osis_keys::ThingEpochs>) -> [u8; 32] {
    let mut h = osis_base::hash::Hasher::new();
    for k in keys {
        h.update(&k.0);
    }
    for r in osis_keys::ROLES {
        for e in epochs.map(|x| x.role(r).current()).unwrap_or_default() {
            h.update(&[r as u8]);
            h.update(&e.n().to_be_bytes());
            h.update(e.nonce());
        }
    }
    h.finalize()
}

impl Engine {
    /// Whether this node is stranded on read unit `s` as its keys tell (spec/sync-status.md §4 Stranded,
    /// spec/keys.md §4 Boxes: a node holding no current read secret of the thing): a current read
    /// epoch of S's thing is known here and none is held. `None` otherwise, for a unit not
    /// read here, or where this node lost read (`read_lost`). Whether a complete pass came first is sync's (it reads this at a heard-out S).
    pub fn stranded(&mut self, s: &Unit) -> Result<Option<Stranding>> {
        let Some(o) = self.read_head(s)? else { return Ok(None) };
        let Some(e) = self.core.epochs(&s.tid) else { return Ok(None) };
        let read = e.role(Role::Read);
        let current = read.current();
        if current.is_empty() || current.iter().any(|ep| read.secret(ep).is_some()) {
            return Ok(None);
        }
        // a node that lost read there is no reader, its drop waiting or not: no one re-seals it
        if self.read(|tx| crate::rotation::lost::read_lost(tx, &s.tid))? {
            return Ok(None);
        }
        let holder = self.own_holder(&s.tid);
        let by = self.read(|tx| stranded_by(tx, &s.tid, &holder, &current))?;
        let step = o.head.keys(osis_crypto::RoleKey::Sync).first().map_or([0; 32], |k| k.to_bytes());
        Ok(Some(Stranding { thing: s.tid, holder, step, keys: self.current_keys(&holder)?, lacks: current.into_iter().collect(), by }))
    }

    /// The holder of `a` this node reads it through, as it judges it (spec/sync-status.md §4 Stranded):
    /// its node thing when that holds `a`, else a holder of `a` that its node thing holds a role
    /// on (an organization); its node thing when it judges none.
    fn own_holder(&self, a: &Tid) -> Tid {
        let me = self.core.tid();
        let holders: Vec<Tid> = self.core.key_holders(a).into_iter().map(|x| x.0).collect();
        if holders.contains(&me) {
            return me;
        }
        holders.into_iter().find(|h| self.core.role_now(&me, h).is_some()).unwrap_or(me)
    }

    /// `holder`'s holder keys (spec/wire.md §9; a stranded report's): its current
    /// key commits each excerpted to keys on it (spec/sync-judgement.md §2 Copies), with their
    /// evidence (excerpted to evidence), the lowerings their keysets carry (spec/keys.md §5 Carried
    /// lowerings: a receiver holds those keysets only with them, and so the lowered party's later
    /// commits are invalid there) and its records.
    pub fn holder_keys(&mut self, holder: &Tid) -> Result<Certificates> {
        let ev = self.evidence_now()?;
        let mut evidence = Certs::default();
        let mut own = Certs::default();
        for k in self.current_keys(holder)? {
            let Some(h) = self.header(&k) else { continue };
            if h.aspect_index(holder, "keys.0").is_none() {
                continue;
            }
            own.commits.entry(k).or_default().extend(self.excerpt_parts(&k, holder, crate::per_unit::Excerpt::Keys));
            evidence.records.insert(h.author);
            self.add_closure(&ev, &BTreeSet::from([(k, *holder)]), &mut evidence);
            self.carried_lowerings(&ev, holder, &k, &mut evidence);
        }
        evidence.records.insert(*holder);
        self.close_records(&ev, &mut evidence);
        let mut certs = own;
        certs.extend(evidence);
        let (commits, records) = self.certs_values(&certs)?;
        Ok(Certificates { commits, records })
    }

    /// A stranded report (a Stranded message): `holder` is stranded on `s`. Judged from what this node holds alone (spec/sync-status.md
    /// §4 Stranded): only for a unit read here whose thing `holder` is a current holder of and that this
    /// node re-seals a role of at or below the holder's; then the keys are taken
    /// (`take_holder_keys`) and the re-seal asked for is made at once (`reseal_asked`), at the
    /// input's end partway through one (`engine::own`); one refused stays asked, tried again at
    /// the thing's next upkeep. Returns whether the ask is new.
    pub fn take_stranded(&mut self, s: &Unit, holder: &Tid, keys: &Certificates) -> Result<bool> {
        self.take_stranded_from(s, holder, keys, Carrier::Report { thing: s.tid, holder: *holder })
    }

    /// `take_stranded` of a report carried by `from`: a Stranded message's report itself (the
    /// newest on its unit replacing the one before, `carriers::report_taken`).
    pub(crate) fn take_stranded_from(&mut self, s: &Unit, holder: &Tid, keys: &Certificates, from: Carrier) -> Result<bool> {
        if self.read_head(s)?.is_none() {
            return Ok(false);
        }
        let a = s.tid;
        if !self.may_reseal(&a, holder) {
            return Ok(false);
        }
        self.take_holder_keys(holder, keys, Some(from))?;
        if matches!(from, Carrier::Report { .. }) {
            let ids: BTreeSet<CommitId> = keys.commits.iter().filter_map(|v| CommitBlob::decode(&osis_base::encode(v)).ok()).map(|b| b.id()).collect();
            self.run(|tx| crate::apply::carriers::report_taken(tx, &from, &ids))?;
        }
        let m = *holder;
        if !self.may_reseal(&a, &m) {
            return Ok(false);
        }
        let digest = ask_digest(&self.current_keys(&m)?, self.core.epochs(&a).as_deref());
        if self.core.ix.reseal_asks.get(&(a, m)).is_some_and(|k| k.keys == digest) {
            return Ok(false);
        }
        // the next pass place, as a role commit's arrival takes (`sync::held`): an ask left
        // unmet waits for the next pass's upkeep
        self.core.place += 1;
        let k = Ask { at: self.core.place, keys: digest, met: false };
        self.run(|tx| {
            tx.txn.put_local(&ask_key(&a, &m), &k.encode(), Shred::No)?;
            tx.core.ix.reseal_asks.insert((a, m), k);
            Ok(())
        })?;
        // answered at once (spec/keys.md §14 Re-seal), at the input's end where partway through
        // one (`engine::own`). Invariant (security): it boxes only a holder current as this node
        // judges then (`may_reseal`, judged again in `reseal_asked`), only at epochs it holds: a
        // holder removed where this node has not heard of it yet gets the epochs this node would
        // box it at anyway, as at its next upkeep. A refusal a peer can cause leaves the ask for
        // that upkeep: the report was taken (spec/wire.md, Stranded)
        if self.partway() {
            self.core.own_owed.reseals.insert(a);
            return Ok(true);
        }
        match self.reseal_asked(&a) {
            Err(e) if e.is_store() => Err(e),
            _ => Ok(true),
        }
    }

    /// `m` is a current holder of `a` and this node re-seals a role of `a` at or below `m`'s
    /// (`rotation::reseals`: a reader too, by reader boxes).
    fn may_reseal(&self, a: &Tid, m: &Tid) -> bool {
        let Some(role) = self.core.key_holders(a).into_iter().find(|(x, _)| x == m).map(|x| x.1) else { return false };
        let me = self.core.tid();
        crate::rotation::reseals(&self.core, &me, a).iter().any(|r| *r <= role)
    }

    /// Takes a report's holder keys of `holder` (spec/sync-status.md §4 Stranded, spec/wire.md §11.2): only
    /// what is on the holder's authority chain as judged while taking them (the holder, then
    /// each one's mint admin and current holders, transitively, judged again as what is taken
    /// extends it): records of chain things, `keys.0` deltas on the holder and on chain things
    /// (the keysets placing the keys the commits taken list), `roles.0` deltas on chain things;
    /// each commit, projected to those deltas, kept only if judged valid with every grant write it makes
    /// applied (`ingest_valid`), carried by `from` while it pends, one not kept judged again while
    /// others are taken (in whatever order they come). Everything else is ignored.
    /// Returns the commits taken.
    pub fn take_holder_keys(&mut self, holder: &Tid, keys: &Certificates, from: Option<Carrier>) -> Result<usize> {
        let blobs: Vec<CommitBlob> = keys.commits.iter().filter_map(|v| CommitBlob::decode(&osis_base::encode(v)).ok()).collect();
        let records: BTreeMap<Tid, CreationRecord> = keys.records.iter().map(|r| (r.tid(), r.clone())).collect();
        let mut done: BTreeSet<usize> = BTreeSet::new();
        let mut learned: BTreeSet<Tid> = BTreeSet::new();
        let mut taken = 0;
        loop {
            let chain = self.authority_chain(holder);
            let mut moved = false;
            let recs: Vec<CreationRecord> = records.iter().filter(|(t, _)| chain.contains(*t) && !learned.contains(*t) && self.core.created(t).is_none()).map(|(_, r)| r.clone()).collect();
            if !recs.is_empty() {
                learned.extend(recs.iter().map(CreationRecord::tid));
                self.learn_records(recs)?;
                // a record learned extends the chain (its mint admin): judge nothing before the
                // chain stands, or a commit signed by a chain thing not yet on it pends on a
                // record that is here, and is dropped (`from` None) or never retried
                continue;
            }
            for (i, b) in blobs.iter().enumerate() {
                if done.contains(&i) {
                    continue;
                }
                let on = |ai: usize| {
                    b.header.aspects.get(ai).is_some_and(|a| match a.ak.as_str() {
                        // the holder's keys, and the keysets of the chain's commits (the
                        // holder's, its authors')
                        "keys.0" => a.tid == *holder || chain.contains(&a.tid),
                        // whether the holder is an actor
                        "actor.0" => a.tid == *holder,
                        "roles.0" => chain.contains(&a.tid),
                        _ => false,
                    })
                };
                if !b.parts.iter().any(|x| on(x.ai)) {
                    continue;
                }
                let mut p = b.clone();
                p.parts.retain(|x| on(x.ai));
                osis_base::costs::count("stranded: holder keys judged", 1);
                // a commit that is bad input (a bad signature, a malformed part) counts for
                // nothing: the rest are taken all the same; one not kept (its evidence later in
                // the list) is judged again once something else is taken, so what is taken rests
                // on the commits alone, never their order
                let kept = match self.ingest_valid(&p.encode(), from) {
                    // pending, it is kept only carried by `from`
                    Ok(Some(Ingested::Pending(..))) => from.is_some(),
                    Ok(Some(Ingested::Applied(_) | Ingested::Duplicate(_))) => true,
                    Ok(_) => false,
                    Err(e) if osis_base::Classified::class(&e) == osis_base::ErrorClass::BadInput => {
                        done.insert(i);
                        false
                    }
                    Err(e) => return Err(e),
                };
                if kept {
                    done.insert(i);
                    taken += 1;
                    moved = true;
                }
            }
            if !moved {
                return Ok(taken);
            }
        }
    }

    /// The authority chain of `holder` (spec/sync-status.md §4 Stranded): the holder, then each one's
    /// mint admin and current holders, transitively, as held here.
    fn authority_chain(&self, holder: &Tid) -> BTreeSet<Tid> {
        let mut out = BTreeSet::from([*holder]);
        let mut todo = vec![*holder];
        while let Some(x) = todo.pop() {
            let up = self.core.created(&x).and_then(CreationRecord::mint_admin).into_iter().chain(self.core.key_holders(&x).into_iter().map(|h| h.0));
            for y in up {
                if out.insert(y) {
                    todo.push(y);
                }
            }
        }
        out
    }

    /// `certs` as `CommitBlobPlaintext` values projected to their parts (its header-only copies
    /// with none), in the order written, and creation records
    /// (spec/wire.md §11.2 Stranded).
    pub(crate) fn certs_values(&mut self, certs: &Certs) -> Result<(Vec<Value>, Vec<CreationRecord>)> {
        let mut out = Vec::new();
        let none = BTreeSet::new();
        let ids: BTreeSet<CommitId> = certs.commits.keys().chain(&certs.headers).copied().collect();
        for id in ids {
            let ps = certs.commits.get(&id).unwrap_or(&none);
            let Some(full) = self.read(|tx| tx.get_commit(&id))? else { continue };
            let mut b = Arc::unwrap_or_clone(full);
            b.parts.retain(|p| ps.contains(&p.ai));
            // a copy with no part is kept only as a header-only copy (an account's rotation)
            if b.parts.is_empty() && !certs.headers.contains(&id) {
                continue;
            }
            out.push((b.header.ts, id, osis_base::decode(&b.encode(), &osis_base::Limits::new(osis_base::format::MAX_OBJECT_DEPTH, osis_base::format::MAX_BLOB)).ok()));
        }
        // in the order written: a receiver takes each as it comes, a rotation before the commits
        // at the epoch it mints
        out.sort_by_key(|x| (x.0, x.1));
        let out = out.into_iter().filter_map(|x| x.2).collect();
        let records = certs.records.iter().filter_map(|t| self.core.created(t).cloned()).collect();
        Ok((out, records))
    }
}
