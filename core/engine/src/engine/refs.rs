//! The reference index (notes/engine-refs.md): per side, source thing, AK, target and kind, how many
//! times what is held holds such a reference (spec/data-model.md §8). Local and rebuildable (`write_all`).
//!
//! Two things write it, each what it alone knows: a change of a state (`Side::Now`: `note` what a join moves at its reach,
//! `atomic::Effect`; `resync` with a state written whole), and a held body coming to count or ceasing to (`bodies`).

pub(crate) mod bodies;

use super::{Tx, records, scan_table};
use crate::error::{Error, Result};
use osis_base::{Ak, BlobId, Link, RefKind, Tid, Value};
use osis_crdt::Fragment;
use osis_store::Shred;
use std::collections::{BTreeMap, BTreeSet};

/// Rows by target: side ‖ target ‖ AK ‖ 0 ‖ source ‖ kind, empty: one aspect's rows naming a target
/// are one range.
pub(crate) const TO: &[u8] = b"node/refs to";
/// Rows by source: side ‖ source ‖ AK length (u16) ‖ AK ‖ target ‖ kind, the count (u64).
pub(crate) const FROM: &[u8] = b"node/refs from";
/// The large values `(source, AK)` holds (spec/data-model.md §6), by the tree each link reads (`tree_of`): source ‖ AK
/// length ‖ AK ‖ that, a `LinkRow`. A large value's references count from its row, read once
/// when it is first held there (or when the blob it waited for came), never again. Those of `Side::Now` are the roots of
/// the state's trees (`tree_refs`).
pub(crate) const LINKS: &[u8] = b"node/refs links";
/// Large values whose references wait for a blob not held: blob ‖ source ‖ AK length ‖ AK ‖
/// tree, empty. Read again when the blob is stored (`fetched`).
pub(crate) const WAITS: &[u8] = b"node/refs waits";

/// What names the row of large value `l`: all that a read of it follows.
///
/// Invariant: what one link reads says nothing of another's, of the same content or said to be: that one's blobs may be held
/// where this one's are lost, and a hash in a link is its writer's word until read.
pub(super) fn tree_of(l: &Link) -> [u8; 32] {
    osis_base::hash::hash(&[l.blob.0, l.hash, l.key].concat())
}

/// What holds a reference. Each side is counted alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Side {
    /// A current value, or a held fire: what backlinks show.
    Now,
    /// A held body, of a thing whose history holds its targets.
    History,
}

impl Side {
    const ALL: [Side; 2] = [Side::Now, Side::History];

    /// This side's of a pair, in the order of `ALL`.
    fn of<T>(self, [now, history]: &mut [T; 2]) -> &mut T {
        match self {
            Side::Now => now,
            Side::History => history,
        }
    }

    /// Whether a `kind` row of this side on `ak` holds its target (spec/data-model.md §8 What counts): a fire does only as
    /// history.
    fn holds(self, kind: RefKind, ak: &Ak) -> bool {
        kind == RefKind::Strong && (self == Side::History || !ak.signal())
    }
}

/// One row: `source` holds a `kind` reference to `target` `count` times in its values on `ak`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reference {
    pub target: Tid,
    pub source: Tid,
    pub ak: Ak,
    pub kind: RefKind,
    pub count: u64,
}

/// Count changes by target and kind, and of each large value (by `tree_of`, with its link), whose references `note` counts
/// from its row.
#[derive(Default, Debug)]
pub(crate) struct Delta(BTreeMap<(Tid, RefKind), i64>, BTreeMap<[u8; 32], (Link, i64)>);

impl Delta {
    /// Adds `sign` for every reference and large value in the values `f` reads as
    /// (`Fragment::each_read_value`).
    pub(crate) fn add(&mut self, f: &Fragment, sign: i64) {
        f.each_read_value(&mut |v| {
            drop(osis_base::costs::span("refs: value read"));
            v.each_reference_or_link(&mut |r| self.count(r, sign));
        });
    }
    /// The large values it takes off and those it adds, by root.
    pub(crate) fn links(&self) -> [BTreeMap<BlobId, Link>; 2] {
        [-1, 1].map(|sign| self.1.values().filter(|(_, n)| n.signum() == sign).map(|(l, _)| (l.blob, *l)).collect())
    }
    /// Adds `n` for reference or link `r`.
    fn count(&mut self, r: &Value, n: i64) {
        if let Value::Link(l) = r {
            self.1.entry(tree_of(l)).or_insert((**l, 0)).1 += n;
        } else if let Some((k, t)) = RefKind::of(r) {
            *self.0.entry((t, k)).or_default() += n;
        }
    }
    fn sub(&mut self, o: Delta) {
        for (t, n) in o.0 {
            *self.0.entry(t).or_default() -= n;
        }
        for (h, (l, n)) in o.1 {
            self.1.entry(h).or_insert((l, 0)).1 -= n;
        }
    }
    fn is_zero(&self) -> bool {
        self.0.values().all(|n| *n == 0) && self.1.values().all(|x| x.1 == 0)
    }
}

/// What a change of a state moves of what it holds (the index counts the difference), and whether it superseded a write
/// (spec/crdt.md §4.8).
#[derive(Default, Debug)]
pub(crate) struct Effect {
    pub refs: Delta,
    pub killed: bool,
}

impl Effect {
    /// Of piece `was` becoming `is`, which hold all that changes and what reads with it (`Fragment::reach`).
    pub(crate) fn of(was: &Fragment, is: &Fragment) -> Effect {
        let mut m = Effect::default();
        m.refs.add(was, -1);
        m.refs.add(is, 1);
        m
    }
    /// Whether the join of `d` into `was`, which gave `is`, superseded a write of either.
    pub(crate) fn kills(was: &Fragment, d: &Fragment, is: &Fragment) -> bool {
        let mut won = was.winners();
        won.extend(d.winners());
        !won.minus(&is.winners()).is_empty()
    }
}

/// Calls `f` on every reference at any depth of `v` (`Value::each_reference_or_link`), with its
/// kind and the reference itself; not those inside a large value.
pub(crate) fn references(v: &Value, f: &mut dyn FnMut(RefKind, Tid, &Value)) {
    v.each_reference_or_link(&mut |r| {
        if let Some((k, t)) = RefKind::of(r) {
            f(k, t, r);
        }
    });
}

fn from_prefix(side: Side, source: &Tid, ak: &Ak) -> Vec<u8> {
    records::aspect_key(&[side as u8], source, ak)
}

fn to_key(side: Side, target: &Tid, source: &Tid, ak: &Ak, kind: RefKind) -> Vec<u8> {
    [to_prefix(side, target, Some(ak)).as_slice(), source.as_bytes(), &[kind.id()]].concat()
}

/// The `TO` keys of `target`'s rows, on `ak` alone where given: side ‖ target ‖ AK ‖ 0 (no AK holds a
/// 0 byte, so one AK's rows are never another's).
fn to_prefix(side: Side, target: &Tid, ak: Option<&Ak>) -> Vec<u8> {
    let mut out = [&[side as u8], target.as_bytes().as_slice()].concat();
    if let Some(ak) = ak {
        out.extend([ak.as_str().as_bytes(), &[0]].concat());
    }
    out
}

/// A `TO` key's source, AK and kind, past the target.
fn parse_to(rest: &[u8]) -> Result<(Tid, Ak, RefKind)> {
    let bad = || Error::Corrupt("reference row");
    let z = rest.iter().position(|b| *b == 0).ok_or_else(bad)?;
    let (a, past) = (rest.get(..z).ok_or_else(bad)?, rest.get(z + 1..).ok_or_else(bad)?);
    let ak = std::str::from_utf8(a).ok().and_then(|a| Ak::new(a).ok()).ok_or_else(bad)?;
    let [s @ .., k] = past else { return Err(bad()) };
    let source = Tid::from_bytes(s.try_into().map_err(|_| bad())?);
    Ok((source, ak, RefKind::from_id(u64::from(*k)).ok_or_else(bad)?))
}

fn count_of(v: &[u8]) -> Result<u64> {
    Ok(u64::from_be_bytes(v.try_into().map_err(|_| Error::Corrupt("reference count"))?))
}

/// Applies the count changes `d` to the rows of `(source, ak)`.
pub(crate) fn note(tx: &mut Tx<'_>, side: Side, source: &Tid, ak: &Ak, mut d: Delta) -> Result<()> {
    for (h, (l, n)) in std::mem::take(&mut d.1).into_iter().filter(|x| x.1.1 != 0) {
        for r in move_link(tx, side, source, ak, &h, &l, n)? {
            d.count(&r, n);
        }
    }
    note_rows(tx, side, source, ak, d)
}

/// What a `LINKS` row holds: a link to the large value, how many times each side of `(source, AK)` holds it, and its
/// references (`large::link_references`), or the blob they wait for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LinkRow {
    link: Link,
    counts: [u64; 2],
    refs: std::result::Result<Vec<Value>, BlobId>,
}

impl LinkRow {
    fn count(&self, side: Side) -> i64 {
        let mut counts = self.counts;
        *side.of(&mut counts) as i64
    }
    fn refs(&self) -> &[Value] {
        self.refs.as_deref().unwrap_or_default()
    }
    fn encode(&self) -> Vec<u8> {
        let refs = match &self.refs {
            Ok(r) => Value::List(r.clone()),
            Err(b) => Value::Bytes(b.0.to_vec()),
        };
        let [now, history] = self.counts.map(|n| Value::Int(n as i64));
        osis_base::encode(&Value::List(vec![Value::link(self.link), now, history, refs]))
    }
    fn decode(v: &[u8]) -> Result<LinkRow> {
        let bad = || Error::Corrupt("large value row");
        let lim = osis_base::Limits::new(osis_base::format::MAX_OBJECT_DEPTH, v.len());
        let Value::List(items) = osis_base::decode(v, &lim).map_err(|_| bad())? else { return Err(bad()) };
        let [Value::Link(link), Value::Int(now), Value::Int(history), refs] = items.as_slice() else { return Err(bad()) };
        let refs = match refs {
            Value::List(r) => Ok(r.clone()),
            Value::Bytes(b) => Err(BlobId(b.as_slice().try_into().map_err(|_| bad())?)),
            _ => return Err(bad()),
        };
        Ok(LinkRow { link: **link, counts: [u64::try_from(*now).map_err(|_| bad())?, u64::try_from(*history).map_err(|_| bad())?], refs })
    }
}

fn link_key(source: &Tid, ak: &Ak, hash: &[u8; 32]) -> Vec<u8> {
    [records::aspect_key(&[], source, ak).as_slice(), hash].concat()
}

fn wait_key(blob: &BlobId, lk: &[u8]) -> Vec<u8> {
    [blob.0.as_slice(), lk].concat()
}

/// Writes row `row` at `lk` (`None`: removes it), with the wait it names, `was` the wait before.
fn put_link(tx: &mut Tx<'_>, ak: &Ak, lk: &[u8], row: Option<&LinkRow>, was: Option<BlobId>) -> Result<()> {
    let (links, waits) = (tx.txn.index(LINKS)?, tx.txn.index(WAITS)?);
    let now = row.and_then(|r| r.refs.as_ref().err().copied());
    if was != now {
        if let Some(b) = was {
            tx.txn.table_remove(waits, &wait_key(&b, lk), Shred::Yes)?;
        }
        if let Some(b) = now {
            tx.txn.table_put_in(waits, &wait_key(&b, lk), Vec::new(), Shred::No, ak.ephemeral())?;
        }
    }
    match row {
        Some(r) => drop(tx.txn.table_put_in(links, lk, r.encode(), Shred::No, ak.ephemeral())?),
        None => drop(tx.txn.table_remove(links, lk, Shred::Yes)?),
    }
    Ok(())
}

/// Moves how many times `side` of `(source, ak)` holds the large value `l` of tree `h` by `n`. Its row is made as it is first
/// held (its references read then, or a wait for the blob they lack), and goes when neither side does. The references each
/// time counts.
fn move_link(tx: &mut Tx<'_>, side: Side, source: &Tid, ak: &Ak, h: &[u8; 32], l: &Link, n: i64) -> Result<Vec<Value>> {
    let lk = link_key(source, ak, h);
    let links = tx.txn.index(LINKS)?;
    let old = tx.txn.table_get(links, &lk)?.map(|v| LinkRow::decode(&v)).transpose()?;
    let was = old.as_ref().and_then(|r| r.refs.as_ref().err().copied());
    let mut row = match old {
        Some(r) => r,
        None if n > 0 => LinkRow { link: *l, counts: [0; 2], refs: crate::engine::large::link_references(tx, source, l)? },
        None => return Err(Error::Corrupt("large value row missing")),
    };
    *side.of(&mut row.counts) = u64::try_from(row.count(side) + n).map_err(|_| Error::Corrupt("large value count below zero"))?;
    put_link(tx, ak, &lk, (row.counts != [0; 2]).then_some(&row), was)?;
    Ok(row.refs.unwrap_or_default())
}

/// The `LINKS` rows of `(source, ak)` by tree.
fn stored_links(tx: &mut Tx<'_>, source: &Tid, ak: &Ak) -> Result<BTreeMap<[u8; 32], LinkRow>> {
    let links = tx.txn.index(LINKS)?;
    let pre = records::aspect_key(&[], source, ak);
    let end = [pre.as_slice(), &[0xff; 33]].concat();
    let mut out = BTreeMap::new();
    scan_table(&mut tx.txn, links, &pre, Some(&end), |k, v| {
        let h = k.get(pre.len()..).and_then(|h| <[u8; 32]>::try_from(h).ok()).ok_or(Error::Corrupt("large value row"))?;
        out.insert(h, LinkRow::decode(&v)?);
        Ok(())
    })?;
    Ok(out)
}

/// The large values the state of `(source, ak)` reads as holding.
pub(super) fn links_now(tx: &mut Tx<'_>, source: &Tid, ak: &Ak) -> Result<Vec<Link>> {
    Ok(stored_links(tx, source, ak)?.into_values().filter(|r| r.count(Side::Now) > 0).map(|r| r.link).collect())
}

/// Blobs `ids` were stored: each large value whose references waited for one is read again,
/// and once whole its references count for every read of it (spec/data-model.md §6: seen once
/// the node holds its chunks). A seek per blob stored.
pub(crate) fn fetched(tx: &mut Tx<'_>, ids: &[BlobId]) -> Result<()> {
    let waits = tx.txn.index(WAITS)?;
    let mut due = Vec::new();
    for id in ids {
        let end = [id.0.as_slice(), &[0xff; 16]].concat();
        scan_table(&mut tx.txn, waits, &id.0, Some(&end), |k, _| {
            due.push(k);
            Ok(())
        })?;
    }
    for k in due {
        let lk = k.get(32..).ok_or(Error::Corrupt("large value wait"))?.to_vec();
        let mut r = records::Rd::new(&lk);
        let (source, ak) = (r.tid()?, r.ak()?);
        let links = tx.txn.index(LINKS)?;
        let Some(mut row) = tx.txn.table_get(links, &lk)?.map(|v| LinkRow::decode(&v)).transpose()? else { continue };
        let Err(was) = row.refs else { continue };
        row.refs = crate::engine::large::link_references(tx, &source, &row.link)?;
        put_link(tx, &ak, &lk, Some(&row), Some(was))?;
        for side in Side::ALL {
            let mut d = Delta::default();
            row.refs().iter().for_each(|r| d.count(r, row.count(side)));
            note_rows(tx, side, &source, &ak, d)?;
        }
    }
    Ok(())
}

/// `note` of the rows by target and by source.
fn note_rows(tx: &mut Tx<'_>, side: Side, source: &Tid, ak: &Ak, d: Delta) -> Result<()> {
    if d.is_zero() {
        return Ok(());
    }
    let memory = ak.ephemeral();
    let (to, from) = (tx.txn.index(TO)?, tx.txn.index(FROM)?);
    let pre = from_prefix(side, source, ak);
    for ((target, kind), n) in d.0.into_iter().filter(|x| x.1 != 0) {
        drop(osis_base::costs::span("refs: row written"));
        let fk = [pre.as_slice(), target.as_bytes(), &[kind.id()]].concat();
        let tk = to_key(side, &target, source, ak, kind);
        let old = tx.txn.table_get(from, &fk)?.map(|v| count_of(&v)).transpose()?.unwrap_or(0);
        let new = u64::try_from(old as i64 + n).map_err(|_| Error::Corrupt("reference count below zero"))?;
        if new == 0 {
            // the data it came from went: no local copy of the row stays
            tx.txn.table_remove(from, &fk, Shred::Yes)?;
            tx.txn.table_remove(to, &tk, Shred::Yes)?;
            tx.core.ix.closure.note_row(*source, target);
        } else {
            tx.txn.table_put_in(from, &fk, new.to_be_bytes().to_vec(), Shred::No, memory)?;
            if old == 0 {
                tx.txn.table_put_in(to, &tk, Vec::new(), Shred::No, memory)?;
                // the node closure follows a reference appearing or going (`closure`)
                tx.core.ix.closure.note_row(*source, target);
            }
        }
    }
    Ok(())
}

/// What `side` of `(source, ak)` is counted as holding: its references, those of its large values aside, and these.
fn stored(tx: &mut Tx<'_>, side: Side, source: &Tid, ak: &Ak) -> Result<Delta> {
    let from = tx.txn.index(FROM)?;
    let pre = from_prefix(side, source, ak);
    let end = [pre.as_slice(), &[0xff; osis_base::format::TID_LEN + 2]].concat();
    let mut out = Delta::default();
    scan_table(&mut tx.txn, from, &pre, Some(&end), |k, v| {
        let bad = || Error::Corrupt("reference row");
        let (kind, t) = k.get(pre.len()..).and_then(|b| b.split_last()).ok_or_else(bad)?;
        let t = <[u8; osis_base::format::TID_LEN]>::try_from(t).map_err(|_| bad())?;
        out.0.insert((Tid::from_bytes(t), RefKind::from_id(u64::from(*kind)).ok_or_else(bad)?), count_of(&v)? as i64);
        Ok(())
    })?;
    for (h, r) in stored_links(tx, source, ak)? {
        r.refs().iter().for_each(|x| out.count(x, -r.count(side)));
        out.1.insert(h, (r.link, r.count(side)));
    }
    Ok(out)
}

/// Sets the rows of `(source, ak)` to what the whole state `f` holds (`None`: no state).
pub(crate) fn resync(tx: &mut Tx<'_>, source: &Tid, ak: &Ak, f: Option<&Fragment>) -> Result<()> {
    let mut d = Delta::default();
    f.into_iter().for_each(|f| d.add(f, 1));
    d.sub(stored(tx, Side::Now, source, ak)?);
    note(tx, Side::Now, source, ak, d)
}

/// The rows of `side` naming `target`.
fn rows_to(txn: &mut osis_store::Transaction<'_>, side: Side, target: &Tid) -> Result<Vec<(Tid, Ak, RefKind)>> {
    let to = txn.index(TO)?;
    let pre = to_prefix(side, target, None);
    let end = [pre.as_slice(), &[0xff; osis_base::format::TID_LEN + 2]].concat();
    let mut out = Vec::new();
    scan_table(txn, to, &pre, Some(&end), |k, _| {
        out.push(parse_to(k.get(pre.len()..).ok_or(Error::Corrupt("reference row"))?)?);
        Ok(())
    })?;
    Ok(out)
}

/// The references to `target` in current values and held fires.
pub(crate) fn to(txn: &mut osis_store::Transaction<'_>, target: &Tid) -> Result<Vec<Reference>> {
    let from = txn.index(FROM)?;
    let mut out = Vec::new();
    for (source, ak, kind) in rows_to(txn, Side::Now, target)? {
        let fk = [from_prefix(Side::Now, &source, &ak).as_slice(), target.as_bytes(), &[kind.id()]].concat();
        let count = txn.table_get(from, &fk)?.map(|v| count_of(&v)).transpose()?.ok_or(Error::Corrupt("reference row"))?;
        out.push(Reference { target: *target, source, ak, kind, count });
    }
    Ok(out)
}

/// The things that hold `target` by a strong, in a current value or their history, each with the AK holding it.
pub(crate) fn held_by(txn: &mut osis_store::Transaction<'_>, target: &Tid) -> Result<Vec<(Tid, Ak)>> {
    let mut out = Vec::new();
    for side in Side::ALL {
        out.extend(rows_to(txn, side, target)?.into_iter().filter(|(_, ak, kind)| side.holds(*kind, ak)).map(|(s, ak, _)| (s, ak)));
    }
    Ok(out)
}

/// Up to `n` references to `target` in current values and held fires, on `on` alone where given, after `after` (exclusive; `None`:
/// from the first), in (AK, source, kind) order: `n` rows read.
pub(crate) fn to_page(txn: &mut osis_store::Transaction<'_>, target: &Tid, on: Option<&Ak>, after: Option<(&Tid, &Ak, RefKind)>, n: usize) -> Result<Vec<(Tid, Ak, RefKind)>> {
    let to = txn.index(TO)?;
    let pre = to_prefix(Side::Now, target, None);
    let first = to_prefix(Side::Now, target, on);
    let start = match after {
        // the least key past it
        Some((s, ak, kind)) => [to_key(Side::Now, target, s, ak, kind).as_slice(), &[0]].concat().max(first.clone()),
        None => first.clone(),
    };
    // past every key of the prefix: an AK's rows end before its 0 turns 1, a target's before 0xff
    let end = match on {
        Some(ak) => [pre.as_slice(), ak.as_str().as_bytes(), &[1]].concat(),
        None => [pre.as_slice(), &[0xff; 16]].concat(),
    };
    let mut out = Vec::new();
    for (k, _) in txn.table_range(to, &start, Some(&end), n)? {
        drop(osis_base::costs::span("refs: row read"));
        out.push(parse_to(k.get(pre.len()..).ok_or(Error::Corrupt("reference row"))?)?);
    }
    Ok(out)
}

/// Whether `source`'s value on `ak` references `target` by `kind`: one row probed.
pub(crate) fn has(txn: &mut osis_store::Transaction<'_>, target: &Tid, source: &Tid, ak: &Ak, kind: RefKind) -> Result<bool> {
    let to = txn.index(TO)?;
    drop(osis_base::costs::span("refs: row read"));
    Ok(txn.table_get(to, &to_key(Side::Now, target, source, ak, kind))?.is_some())
}

/// Whether `source` holds `target` by a strong, in a current value or its history: one probe per aspect holding a
/// reference to `target` (aspect names are static), never its other referrers.
pub(crate) fn strong_from(tx: &mut Tx<'_>, source: &Tid, target: &Tid) -> Result<bool> {
    let to = tx.txn.index(TO)?;
    for side in Side::ALL {
        let pre = to_prefix(side, target, None);
        let end = [pre.as_slice(), &[0xff; 16]].concat();
        let mut start = pre.clone();
        // the next aspect's first row
        while let Some((k, _)) = tx.txn.table_range(to, &start, Some(&end), 1)?.into_iter().next() {
            let (_, ak, _) = parse_to(k.get(pre.len()..).ok_or(Error::Corrupt("reference row"))?)?;
            if side.holds(RefKind::Strong, &ak) && tx.txn.table_get(to, &to_key(side, target, source, &ak, RefKind::Strong))?.is_some() {
                return Ok(true);
            }
            start = [pre.as_slice(), ak.as_str().as_bytes(), &[1]].concat();
        }
    }
    Ok(false)
}

/// The things `source` holds by a strong, in a current value or its history.
pub(crate) fn strongs_from(txn: &mut osis_store::Transaction<'_>, source: &Tid) -> Result<BTreeSet<Tid>> {
    let mut out = BTreeSet::new();
    for side in Side::ALL {
        out.extend(from(txn, side, source)?.into_iter().filter(|r| side.holds(r.kind, &r.ak)).map(|r| r.target));
    }
    Ok(out)
}

/// The rows of `side` of `source`, every aspect.
pub(crate) fn from(txn: &mut osis_store::Transaction<'_>, side: Side, source: &Tid) -> Result<Vec<Reference>> {
    let from = txn.index(FROM)?;
    let pre = [&[side as u8], source.as_bytes().as_slice()].concat();
    let end = [pre.as_slice(), &[0xff; 16]].concat();
    let mut out = Vec::new();
    scan_table(txn, from, &pre, Some(&end), |k, v| {
        let mut r = records::Rd::new(&k);
        r.u8()?;
        let (source, ak, target) = (r.tid()?, r.ak()?, r.tid()?);
        let kind = RefKind::from_id(u64::from(r.u8()?)).ok_or(Error::Corrupt("reference row"))?;
        r.end()?;
        out.push(Reference { target, source, ak, kind, count: count_of(&v)? });
        Ok(())
    })?;
    Ok(out)
}

/// Fills the index afresh (after `index::write_all` dropped it): each state read once, the cache left as it was; the bodies'
/// as the transaction ends (`bodies::settle`).
pub(crate) fn write_all(tx: &mut Tx<'_>) -> Result<()> {
    bodies::forget_all(tx);
    for (t, ak) in tx.txn.all_aspects()? {
        let k = (t, ak.clone());
        let cached = tx.core.states.contains_key(&k);
        tx.load(&t, &ak)?;
        let f = tx.cached(&t, &ak).cloned();
        if cached {
            tx.evict_pages(&t, &ak);
        } else {
            tx.core.states.remove(&k);
            tx.core.pages.remove(&k);
        }
        resync(tx, &t, &ak, f.as_ref())?;
    }
    Ok(())
}

/// Debug: the rows of `(source, ak)` are what its whole state `f` and its held bodies hold, read anew, each large value's
/// references what a read gives now, or a wait for a blob not held.
#[cfg(debug_assertions)]
pub(crate) fn check(tx: &mut Tx<'_>, source: &Tid, ak: &Ak, f: Option<&Fragment>) -> Result<()> {
    let mut want = bodies::read_anew(tx, source, ak)?;
    f.into_iter().for_each(|f| Side::Now.of(&mut want).add(f, 1));
    for (side, d) in Side::ALL.into_iter().zip(&mut want) {
        d.sub(stored(tx, side, source, ak)?);
        debug_assert!(d.is_zero(), "references of {source:?} {ak:?}, {side:?}: what is held less the rows: {d:?}");
    }
    let waits = tx.txn.index(WAITS)?;
    for (h, r) in stored_links(tx, source, ak)? {
        let now = crate::engine::large::link_references(tx, source, &r.link)?;
        match &r.refs {
            Ok(refs) => debug_assert_eq!(now.as_ref().ok(), Some(refs), "large value of {source:?} {ak:?}: its references"),
            Err(b) => {
                debug_assert!(now.is_err(), "large value of {source:?} {ak:?}: whole, its references uncounted");
                debug_assert!(tx.txn.table_get(waits, &wait_key(b, &link_key(source, ak, &h)))?.is_some(), "large value of {source:?} {ak:?}: no wait");
            }
        }
    }
    Ok(())
}
