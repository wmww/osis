//! Certificate blobs under a unit (spec/sync-judgement.md §1): record blobs (spec/wire.md
//! §3), the raw creation records a unit's certificates name that no body there
//! carries, each sealed as one blob of all the unit carries, and taken when one opens. Each one
//! sealed here or opened from a peer is kept per unit with what it carries (`CERT_BLOBS` rows: one
//! per blob), so read knows what its own store and its sources carry across
//! a restart, whoever logged it (spec/sync-judgement.md §2 Logging certificates: a record blob logged by any node counts).

use crate::sync::Unit;
use super::Wrap;
use crate::per_unit::Cert;
use crate::engine::{Engine, Tx};
use crate::error::{Error, Result};
use osis_base::memo::{Effects, Feed, Quiet, Stamped, Unrecorded};
use osis_base::{BlobId, CreationRecord, Tid};
use osis_crypto::NodeRng;
use osis_store::Shred;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// `cb/` + unit + blob ID: what the certificate blob carries (`encode`).
pub(crate) const CERT_BLOBS: &[u8] = b"cb/";

/// One certificate blob: what it carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertBlob {
    pub tids: BTreeSet<Tid>,
    /// The epoch its wrap is under (sealed here: its certificate epoch; opened: the one a held secret opened
    /// it by), whose certificate epoch's records it counts for (spec/sync-judgement.md §2 Logging certificates).
    pub under: Option<osis_crypto::Epoch>,
}

impl CertBlob {
    /// What blob `bytes` carries: `tids`. `None`: its prefix is not a certificate blob's
    /// (spec/wire.md §3: no expiry, durable), so it is bad input.
    pub(crate) fn of(bytes: &[u8], tids: BTreeSet<Tid>) -> Option<CertBlob> {
        let prefix = osis_blob::Prefix::parse(bytes).ok()?;
        (prefix.expiry().is_none() && prefix.class() == osis_blob::Class::Durable).then_some(CertBlob { tids, under: None })
    }
}

/// Row bytes: the wrap's epoch (a byte, 1 if known, then n as le64 and the nonce; zeros if
/// not); tids (15 bytes each).
fn encode(c: &CertBlob) -> Vec<u8> {
    let under = match &c.under {
        Some(e) => [vec![1], e.n().to_le_bytes().to_vec(), e.nonce().to_vec()].concat(),
        None => vec![0; 41],
    };
    [under, c.tids.iter().flat_map(|t| *t.as_bytes()).collect()].concat()
}

fn decode(v: &[u8]) -> Option<CertBlob> {
    let (under, tids) = v.split_at_checked(41)?;
    let under = match under.split_first()? {
        (0, _) => None,
        (1, e) => Some(osis_crypto::Epoch::new(u64::from_le_bytes(e.get(..8)?.try_into().ok()?), e.get(8..)?.try_into().ok()?).ok()?),
        _ => return None,
    };
    let tids = tids.len().is_multiple_of(15).then(|| tids.chunks(15).filter_map(|x| x.try_into().ok().map(Tid::from_bytes)).collect::<BTreeSet<Tid>>())?;
    Some(CertBlob { tids, under })
}

/// The certificate blobs noted here under one unit.
pub type CertBlobs = BTreeMap<BlobId, CertBlob>;

/// The run of unit `s`'s certificate blobs in `Indexes::cert_blobs`.
pub(crate) fn unit_run(s: &Unit) -> u64 {
    crate::engine::thing_run(&s.tid) ^ u64::from(s.kind == crate::sync::UnitKind::Kept)
}

/// Unit `s`'s keys in `Indexes::cert_blobs`.
fn of_unit(s: &Unit) -> std::ops::RangeInclusive<(Unit, BlobId)> {
    (*s, BlobId([0; 32]))..=(*s, BlobId([0xff; 32]))
}

/// Loads the certificate blobs kept (an open or reload).
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    let bad = || Error::Corrupt("certificate blob row");
    let mut rows: Vec<((Unit, BlobId), CertBlob)> = Vec::new();
    tx.scan(CERT_BLOBS, |k, v| {
        let (s, b) = k.split_at_checked(osis_blob::UNIT_LEN).ok_or_else(bad)?;
        let s = Unit::from_bytes(s).ok_or_else(bad)?;
        let b = BlobId(b.try_into().map_err(|_| bad())?);
        rows.push(((s, b), decode(&v).ok_or_else(bad)?));
        Ok(())
    })?;
    tx.core.ix.cert_blobs.extend(rows);
    Ok(())
}

fn note(tx: &mut Tx<'_>, s: &Unit, b: &BlobId, c: CertBlob) -> Result<()> {
    if tx.core.ix.cert_blobs.get(&(*s, *b)) == Some(&c) {
        return Ok(());
    }
    tx.txn.put_local(&[CERT_BLOBS, &s.to_bytes()[..], &b.0].concat(), &encode(&c), Shred::No)?;
    tx.core.ix.cert_blobs.insert((*s, *b), c);
    Ok(())
}

impl Engine {
    /// Certificate blob `b`, opened under `s`, is `c` (`certblobs`).
    pub(crate) fn note_cert_blob(&mut self, s: &Unit, b: &BlobId, c: CertBlob) -> Result<()> {
        if self.core.ix.cert_blobs.get(&(*s, *b)) == Some(&c) {
            return Ok(());
        }
        let (s, b) = (*s, *b);
        self.run(|tx| note(tx, &s, &b, c))
    }
}

/// Whether a certificate blob sealed under `s` is kept.
pub(crate) fn any(core: &crate::engine::Core, s: &Unit) -> bool {
    core.ix.cert_blobs.run(unit_run(s), of_unit(s)).next().is_some()
}

/// The rows of every certificate blob sealed under `s` go (`s` is read here no more).
pub(crate) fn forget(tx: &mut Tx<'_>, s: &Unit) -> Result<()> {
    let keys: Vec<(Unit, BlobId)> = tx.core.ix.cert_blobs.run(unit_run(s), of_unit(s)).map(|(k, _)| *k).collect();
    for k in keys {
        tx.txn.remove_local(&[CERT_BLOBS, &k.0.to_bytes()[..], &k.1.0].concat(), Shred::No)?;
        tx.core.ix.cert_blobs.remove(&k);
    }
    Ok(())
}

/// The row of certificate blob `b` under `s` goes (neither the own store nor a source holds it
/// any more).
pub(crate) fn forget_blob(tx: &mut Tx<'_>, s: &Unit, b: &BlobId) -> Result<()> {
    if tx.core.ix.cert_blobs.remove(&(*s, *b)).is_some() {
        tx.txn.remove_local(&[CERT_BLOBS, &s.to_bytes()[..], &b.0].concat(), Shred::No)?;
    }
    Ok(())
}

/// A fresh durable blob of `plain`, and its wrap under read secret `w` (spec/wire.md §3: no
/// expiry, order 0; a fresh encryption per unit).
pub(crate) fn seal_cert_blob(w: &osis_crypto::Secret32, plain: &[u8], tids: BTreeSet<Tid>, rng: &mut dyn NodeRng) -> Result<(BlobId, Vec<u8>, Wrap, CertBlob)> {
    let prefix = osis_blob::Prefix::new(osis_blob::Prefix::random_salt(rng), None)?;
    let (key, blob) = osis_blob::frame(&prefix, plain, rng)?;
    let id = osis_blob::blob_id(&blob);
    let wrap = osis_crypto::wrap(w, &id, &key, 0)?;
    Ok((id, blob, wrap, CertBlob { tids, under: None }))
}

/// The keys followed, taken out of `CertRecords` while they settle (their function reads the
/// engine whole).
#[derive(Clone)]
struct Followers {
    /// Per record named (`Certified::namers`), the read things naming it whose units carry it
    /// as a certificate (`Engine::cert_carriers`).
    carriers: Effects<Tid, Arc<BTreeSet<Unit>>>,
    /// The records named from the first follow on.
    named: Option<Feed<Tid>>,
    /// The follow's fixed point (`certified`'s inside it).
    quiet: Quiet,
}

impl Default for Followers {
    fn default() -> Self {
        Followers { carriers: Effects::new("sync: certificate record carriers"), named: None, quiet: Quiet::default() }
    }
}

/// Per opened unit, the records it carries as certificates (`Engine::certificate_records`),
/// followed per record: a record named, held or minted anew judges itself alone, never the other
/// records its namers name. Bounded by what is held: a row per opened unit naming a record its
/// closure does not carry.
#[derive(Clone, Default)]
pub(crate) struct CertRecords {
    followers: Followers,
    /// Per record, the opened units carrying it, as placed.
    carriers: BTreeMap<Tid, Arc<BTreeSet<Unit>>>,
    pub(crate) rows: Stamped<Unit, Arc<BTreeSet<Tid>>>,
    /// Whether a row moved since the running follow began.
    wrote: bool,
}

impl CertRecords {
    /// Record `x`'s carriers are `now`: the rows of the units it came to or left.
    fn place(&mut self, x: Tid, now: Arc<BTreeSet<Unit>>) {
        let was = match now.is_empty() {
            true => self.carriers.remove(&x),
            false => self.carriers.insert(x, now.clone()),
        }
        .unwrap_or_default();
        for (t, add) in was.difference(&now).map(|t| (*t, false)).chain(now.difference(&was).map(|t| (*t, true))) {
            self.wrote = true;
            self.rows.update(t, |row| {
                let mut row = row.unwrap_or_default();
                let edit = Arc::make_mut(&mut row);
                match add {
                    true => edit.insert(x),
                    false => edit.remove(&x),
                };
                (!edit.is_empty()).then_some(row)
            });
        }
    }
}

impl Engine {
    /// The records unit `s` carries as certificates (spec/sync-judgement.md §2 Logging certificates): those its
    /// certificates name (`certified_records`) whose `created.0` no body there carries (only `s`'s
    /// thing's own, minted by no commit giving it epochs, `minted_unrotated`, at or above the
    /// seal floor, `minted_above_floor`, is so carried) or that its role entries' evidence names (`Certs::role_records`: a
    /// holder of the stub takes role entries alone), held here; of a kept unit, none its thing's
    /// walk reads (its thing unit carries those, spec/sync-judgement.md §2 Copies). A read of the
    /// rows of `s` alone (and of a kept unit's thing unit's walk).
    pub fn certificate_records(&mut self, s: &Unit) -> Result<Arc<BTreeSet<Tid>>> {
        self.follow_cert_records()?;
        let mut out = BTreeSet::new();
        if self.read_thing(s)?.is_some() {
            let walk = match s.kind {
                crate::sync::UnitKind::Kept => self.core.certified.walk.get(&Unit::thing(s.tid)).cloned(),
                crate::sync::UnitKind::Thing => None,
            };
            let walked = |x: &Tid| walk.as_ref().is_some_and(|w| w.records.contains(x));
            out.extend(self.core.cert_records.rows.get(s).into_iter().flat_map(|x| x.iter().copied()).filter(|x| !walked(x)));
        }
        Ok(Arc::new(out))
    }

    /// The records `s` carries as certificates (`certificate_records`) by certificate epoch (spec/crypto.md §4
    /// Who wraps under what; spec/sync-judgement.md §2 Logging certificates: one record blob per
    /// certificate epoch), each at its certificate epoch at `s`'s thing as its
    /// record blob is wrapped there (`cert_wrap_under`: a sync epoch for one a node keeping the
    /// thing unread reads, else a read epoch), a record of no certificate epoch here (no epoch to wrap under)
    /// in none.
    pub fn record_epochs(&mut self, s: &Unit) -> Result<BTreeMap<osis_crypto::Epoch, BTreeSet<Tid>>> {
        let carried = self.certificate_records(s)?;
        let Some(t) = self.read_thing(s)? else { return Ok(BTreeMap::new()) };
        let mut out: BTreeMap<osis_crypto::Epoch, BTreeSet<Tid>> = BTreeMap::new();
        for x in carried.iter() {
            let one = BTreeSet::from([*x]);
            let Some((rank, _)) = self.cert_wrap_under(&t, None, Cert::Records(&one))? else { continue };
            out.entry(rank).or_default().insert(*x);
        }
        Ok(out)
    }

    /// The opened units naming record `x` (`Certified::namers`) that carry it as a
    /// certificate: held here, and named by their thing's role entries' evidence or carried by no
    /// body of theirs (`certificate_records`). Reads per (namer, `x`).
    fn cert_carriers(&mut self, x: &Tid) -> Result<Arc<BTreeSet<Unit>>> {
        // counted: tests read that a make judges the records it moved, not every record named
        osis_base::costs::count("certificate records: judged", 1);
        let namers: Vec<Unit> = self.core.certified.namers.get(x).into_iter().flat_map(|n| n.iter().copied()).collect();
        if namers.is_empty() || self.core.created(x).is_none() {
            return Ok(Arc::default());
        }
        let plain = self.minted_unrotated(x);
        let mut out = BTreeSet::new();
        for t in namers {
            if self.core.certified.role_records.get(&t).is_some_and(|r| r.contains(x)) {
                out.insert(t);
                continue;
            }
            if !(plain && *x == t.tid && self.minted_above_floor(x, &t.tid)?) {
                out.insert(t);
            }
        }
        Ok(Arc::new(out))
    }

    /// Brings `Certified` and then `CertRecords` up to date with what moved since the last call:
    /// the records whose carriers' reads moved, and those named since. Whether a row of either
    /// moved.
    pub(crate) fn follow_cert_records(&mut self) -> Result<bool> {
        let f = &self.core.cert_records.followers;
        if f.quiet.holds(f.carriers.idle()) && self.certificates_quiet()? {
            return Ok(false);
        }
        let _u = Unrecorded::start();
        let from = Quiet::begin();
        let moved = self.follow_certificates()?;
        self.core.cert_records.wrote = false;
        let mut f = std::mem::take(&mut self.core.cert_records.followers);
        let came: Vec<Tid> = match f.named.as_mut() {
            Some(feed) => feed.added(),
            None => {
                f.named = Some(self.core.certified.namers.feed());
                self.core.certified.namers.keys().copied().collect()
            }
        };
        for x in came {
            f.carriers.want(x);
        }
        // followed while named; once not, again as the feed gives it
        for x in f.carriers.due() {
            let Some((_, now)) = f.carriers.try_settle(&x, || self.cert_carriers(&x))? else { continue };
            if now.is_empty() && self.core.certified.namers.get(&x).is_none() {
                f.carriers.unwant(&x);
            }
            self.core.cert_records.place(x, now);
        }
        f.quiet.ended(from, true);
        self.core.cert_records.followers = f;
        Ok(self.core.cert_records.wrote | moved)
    }

    /// The records opened unit `u` carries as certificates, derived whole (`cert_carriers` the
    /// other way): for tests.
    #[cfg(test)]
    pub(crate) fn cert_records_whole(&mut self, u: &Unit) -> Result<BTreeSet<Tid>> {
        let t = &u.tid;
        let records = self.certified_records(u)?;
        let role = self.core.certified.role_records.get(u).cloned().unwrap_or_default();
        let mut out = BTreeSet::new();
        for x in records.iter() {
            if self.core.created(x).is_some() && (role.contains(x) || !(x == t && self.minted_unrotated(x) && self.minted_above_floor(x, t)?)) {
                out.insert(*x);
            }
        }
        Ok(out)
    }

    /// Whether a held minting of `x` lies at or above the floor of the epoch this node seals read
    /// thing `t`'s content under (spec/keys.md §17 Granted without history): always where that floor is 0
    /// (`t` never granted without history). A minting below it rides only in bodies a holder granted without history
    /// never opens, so it counts as no carrier and `x`'s record goes as a certificate, beside the
    /// snapshots carrying `x`'s state. A minting of unknown floor (read in no section) counts as
    /// below.
    fn minted_above_floor(&mut self, x: &Tid, t: &Tid) -> Result<bool> {
        let Some((_, f)) = self.core.seal_epoch(t).filter(|(_, f)| *f > 0) else { return Ok(true) };
        let mints: Vec<(osis_base::CommitId, usize)> = self.core.mintings(x).collect();
        let x = *x;
        self.read(|tx| {
            for (c, ai) in &mints {
                if crate::per_unit::opened::part_floor(tx, c, *ai, &x)?.is_some_and(|p| p >= f) {
                    return Ok(true);
                }
            }
            Ok(false)
        })
    }

    /// Whether no held minting of `x` gives it epochs: its own-secrets rotation carrying its record
    /// (spec/keys.md §13 Rotation duties) is wrapped under the derived epoch it supersedes (spec/crypto.md
    /// §4), so it carries the record to that epoch's holders alone and counts as no carrier
    /// (spec/sync-judgement.md §2 Logging certificates).
    fn minted_unrotated(&self, x: &Tid) -> bool {
        let Ok(secrets) = osis_base::Ak::new("secrets.0") else { return true };
        !self.core.mintings(x).any(|(c, _)| self.core.ix.commits.get(&c).is_some_and(|m| m.aspect(x, &secrets).is_some()))
    }

    /// Whether a record blob can be sealed under `s` now (a current read epoch of its thing to
    /// wrap under; none while, say, a rotation is owed before encrypting).
    pub fn cert_wrap(&mut self, s: &Unit) -> Result<bool> {
        let Some(t) = self.read_thing(s)? else { return Ok(false) };
        self.cert_wraps(&t, None)
    }

    /// The certificate blobs noted under `s` (sealed here or opened), each with what it carries.
    /// A read of `s`'s blobs alone.
    pub fn cert_blobs(&self, s: &Unit) -> Arc<CertBlobs> {
        Arc::new(self.core.ix.cert_blobs.run(unit_run(s), of_unit(s)).map(|((_, b), c)| (*b, c.clone())).collect())
    }

    /// Whether `b` is a certificate blob noted under `s`: what it carries is known here, held in
    /// the own store or shown at a source (spec/sync-judgement.md §2 Logging certificates: it counts).
    /// A read of `(s, b)` alone.
    pub fn cert_blob_noted(&self, s: &Unit, b: &BlobId) -> bool {
        self.core.ix.cert_blobs.contains_key(&(*s, *b))
    }

    /// One record blob of `records` (those held here) under `s` and its wrap (`seal_cert_blob`).
    /// `None` when none is held or no epoch is.
    pub fn seal_records(&mut self, s: &Unit, records: &BTreeSet<Tid>, rng: &mut dyn NodeRng) -> Result<Option<(BlobId, Vec<u8>, Wrap)>> {
        // under the thing reading `s` (a record proves itself by its hash)
        let Some(t) = self.read_thing(s)? else { return Ok(None) };
        let recs: Vec<osis_base::CreationRecord> = records.iter().filter_map(|x| self.core.created(x).cloned()).collect();
        if recs.is_empty() {
            return Ok(None);
        }
        let plain = osis_commit::record_blob::encode_record_blob(&recs);
        let Some((under, w)) = self.cert_wrap_under(&t, None, Cert::Records(records))? else { return Ok(None) };
        let tids: BTreeSet<Tid> = recs.iter().map(CreationRecord::tid).collect();
        let (id, blob, wrap, mut c) = seal_cert_blob(&w, &plain, tids, rng)?;
        c.under = Some(under);
        let s = *s;
        self.run(|tx| note(tx, &s, &id, c))?;
        Ok(Some((id, blob, wrap)))
    }

    /// Takes a record blob's plaintext `plain`, the plaintext of blob `b` (a record proves itself
    /// by its hash): the records something here awaits are learned, with those on their record
    /// chains; the rest are kept loose, carried by `b` (spec/commits.md §4 Pending storage), and
    /// learned once something awaits them (`Engine::promote_loose`). `None` when `plain` is no
    /// record blob.
    pub(crate) fn take_record_blob(&mut self, b: &BlobId, plain: &[u8]) -> Result<Option<BTreeSet<Tid>>> {
        let Ok(recs) = osis_commit::record_blob::decode_record_blob(plain) else { return Ok(None) };
        let tids: BTreeSet<Tid> = recs.iter().map(|r| r.tid()).collect();
        let batch: BTreeMap<Tid, CreationRecord> = recs.into_iter().map(|r| (r.tid(), r)).filter(|(t, _)| self.core.created(t).is_none()).collect();
        let seeds: Vec<Tid> = batch.keys().filter(|t| crate::apply::awaits_record(&self.core, t)).copied().collect();
        let learn = with_chains(&self.core, seeds, &batch);
        let learned: BTreeSet<Tid> = learn.iter().map(|r| r.tid()).collect();
        for (t, r) in batch {
            if !learned.contains(&t) {
                self.core.st.loose.keep(*b, r);
            }
        }
        self.learn_records(learn)?;
        Ok(Some(tids))
    }

    /// Whether something here awaits record `t` and lacks it (spec/commits.md §4 Records;
    /// `apply::awaits_record`): a record blob carrying it is kept and fetched whatever it carries
    /// for its unit. A stamped read.
    pub fn record_awaited(&self, t: &Tid) -> bool {
        crate::apply::awaits_record(&self.core, t) && self.core.created(t).is_none()
    }

    /// Whether blob `b` carries a record or thing lists kept loose here (its entry is kept as
    /// its carrier).
    pub fn carries_loose(&self, b: &BlobId) -> bool {
        self.core.st.loose.carries(b)
    }

    /// No entry in the store carries blob `b` any more: the loose records and lists only it
    /// carried go.
    pub fn forget_carrier(&mut self, b: &BlobId) {
        self.core.st.loose.forget(b);
    }

    /// Loose records kept (scale checks).
    pub fn loose_records(&self) -> usize {
        self.core.st.loose.len()
    }
}

/// The records named by `seeds` not known here, with those on their record chains (each
/// `Thing`'s mint admin), from `batch` or the loose records.
pub(crate) fn with_chains(core: &crate::engine::Core, seeds: Vec<Tid>, batch: &BTreeMap<Tid, CreationRecord>) -> Vec<CreationRecord> {
    let mut out: BTreeMap<Tid, CreationRecord> = BTreeMap::new();
    let mut stack = seeds;
    while let Some(t) = stack.pop() {
        if out.contains_key(&t) || core.created(&t).is_some() {
            continue;
        }
        let Some(r) = batch.get(&t).or_else(|| core.loose.get(&t)) else { continue };
        if let Some(admin) = r.mint_admin() {
            stack.push(admin);
        }
        out.insert(t, r.clone());
    }
    out.into_values().collect()
}
