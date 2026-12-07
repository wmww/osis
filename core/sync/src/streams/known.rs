//! What each source holds (spec/sync-judgement.md §4 `known`: its stream showed it, or its
//! Applied reported a message carrying it), with what else a source told on its stream: its head
//! per unit, full, and the refusals it sent (spec/sync-streams.md §4 Full, Refused).
//!
//! A row per entry a source shows, taken here or not: one of an entry neither held nor
//! tombstoned here when shown keeps the announcement's wrap and stamp (`Shown`), so its want is
//! judged again with no bytes (`want`), and is charged to the source (`ROW_COST` each, counted
//! per (source, S) under `ROWS`) until the entry is held here or the row goes. Streams admits a
//! charged row only within the source's peer budget, else marks the source (`Store::row_refused`).
//!
//! A refusal stands only while its ground does: it goes when the entry is offered again to that
//! source (`Op::Lift`, from serving), when the source's stream shows the entry present, with
//! every refusal of S there when the head its stream names moves, and with the entry
//! (`store::entries::remove`; `settle` for memory rows). `full` is a fact of the connection it
//! was told on (spec/sync-streams.md §4 Full), kept under `Source::Conn` whatever the source: it
//! ends with `full` false, S leaving the connection, or the connection.
//!
//! All of it is the source's rows (`store::source`, tags `PRESENT HEAD KEPT FULL REFUSED ROWS`),
//! one mechanism whatever the source: a peer's record keeps its word durably, in the record,
//! written by the transaction that applies what showed it (`write`) and lost with the record (a
//! lost record is a first contact); a connection keeps its rows in the memory part, gone with it.
//! What holds only while an ephemeral entry does (they have no log position and are lost at a
//! restart without an event) is in the memory part whatever the source: presence under
//! `Source::Conn`, a refusal under the source that sent it. The store stamps every row, so a memo
//! or `Effects` reading it is moved by exactly the source, unit and entry that changed.
//!
//! A read the store fails answers as if nothing were shown, which only ever holds back an act
//! (nothing is judged held elsewhere, left or registered on it); the one read whose absence
//! would act, the presence a listing replaces, fails the step instead (`list`).

use crate::store::Source;
use crate::types::Unit;
use crate::store::Store;
use crate::store::rows::tag::{FULL, HEAD, KEPT, PRESENT, REFUSED, ROWS};
use crate::store::source::{self, home, parts};
use crate::types::ConnId;
use osis_base::memo::{Feed, Stamps};
use osis_base::BlobId;
use crate::types::SrcHead;
use osis_proto::{Code, Stamp, Wrap};
use osis_store::Transaction;
use std::collections::BTreeSet;

/// What a row of an entry not held here keeps of its announcement: its wrap and stamp.
pub type Shown = (Wrap, Option<Stamp>);

/// What a charged row costs its source against its peer budget: its key and value, as a row
/// held in memory costs (`osis_store::MEM_ROW_COST`).
pub const ROW_COST: u64 = (1 + osis_blob::UNIT_LEN + 32 + osis_crypto::WRAP_LEN + 64) as u64 + osis_store::MEM_ROW_COST;

fn shown_bytes((wrap, stamp): &Shown) -> Vec<u8> {
    let mut v = wrap.to_vec();
    if let Some(st) = stamp {
        v.extend_from_slice(&st.0);
    }
    v
}

/// A row's value read back: `None` for a row not charged (empty).
pub(super) fn shown_of(v: &[u8]) -> Option<Shown> {
    let wrap: Wrap = v.get(..osis_crypto::WRAP_LEN)?.try_into().ok()?;
    let stamp = match v.get(osis_crypto::WRAP_LEN..)? {
        [] => None,
        x => Some(osis_crypto::Signature(x.try_into().ok()?)),
    };
    Some((wrap, stamp))
}

/// `src`'s charged rows of S moved by `d`.
fn count(t: &mut Transaction<'_>, src: Source, s: &Unit, d: i64) -> Result<(), osis_store::Error> {
    if d == 0 {
        return Ok(());
    }
    let n = source::get(t, src, ROWS, s, b"")?.and_then(|v| Some(u64::from_be_bytes(v.try_into().ok()?))).unwrap_or(0);
    match n.saturating_add_signed(d) {
        0 => source::remove(t, src, ROWS, s, b"").map(drop),
        n => source::put(t, src, ROWS, s, b"", n.to_be_bytes().to_vec()),
    }
}

/// A change of what a source showed of S.
#[derive(Clone, Debug)]
pub(super) enum Op {
    /// Shown present; `Some`: an entry not held here, its row charged.
    Add(Unit, BlobId, Option<Shown>),
    Remove(Unit, BlobId),
    Head(Unit, SrcHead),
    /// The source joined S keeping it unread (a store source, spec/sync-opens.md §4) or not.
    Kept(Unit, bool),
    /// Told on a connection (under `Source::Conn` only).
    Full(Unit, bool),
    Refused(Unit, BlobId, Code),
    /// The source's refusal of one entry of S, or of every entry of S, ends: offered to it again.
    Lift(Unit, Option<BlobId>),
    /// Everything shown of S goes.
    Forget(Unit),
}

/// Writes `op` into `src`'s rows in `t`'s part: the charged rows it released (negative) or added.
pub(super) fn write(t: &mut Transaction<'_>, src: Source, op: &Op) -> Result<i64, osis_store::Error> {
    let charged = |t: &mut Transaction<'_>, s: &Unit, b: &BlobId| -> Result<Option<bool>, osis_store::Error> { Ok(source::get(t, src, PRESENT, s, &b.0)?.map(|v| !v.is_empty())) };
    let lift_all = |t: &mut Transaction<'_>, s: &Unit| -> Result<(), osis_store::Error> {
        for (k, _) in source::rows(t, src, REFUSED, s, usize::MAX)? {
            source::remove(t, src, REFUSED, s, &k)?;
        }
        Ok(())
    };
    let d = match op {
        Op::Add(s, b, shown) => {
            source::remove(t, src, REFUSED, s, &b.0)?;
            let was = charged(t, s, b)?;
            let now = shown.is_some();
            source::put(t, src, PRESENT, s, &b.0, shown.as_ref().map(shown_bytes).unwrap_or_default())?;
            let d = i64::from(now) - i64::from(was == Some(true));
            count(t, src, s, d)?;
            return Ok(d);
        }
        Op::Remove(s, b) => {
            let d = -i64::from(charged(t, s, b)? == Some(true));
            source::remove(t, src, PRESENT, s, &b.0)?;
            count(t, src, s, d)?;
            return Ok(d);
        }
        // the same head named again writes nothing: what read it does not move as a stream
        // rejoins
        Op::Head(s, h) => match source::get(t, src, HEAD, s, b"")? {
            Some(v) if v == crate::types::src_head_bytes(h) => Ok(()),
            old => {
                if old.is_some() {
                    lift_all(t, s)?;
                }
                source::put(t, src, HEAD, s, b"", crate::types::src_head_bytes(h))
            }
        },
        Op::Kept(s, k) => match source::get(t, src, KEPT, s, b"")? {
            Some(v) if v == [*k as u8] => Ok(()),
            _ => source::put(t, src, KEPT, s, b"", vec![*k as u8]),
        },
        Op::Full(s, true) => match source::get(t, src, FULL, s, b"")? {
            Some(_) => Ok(()),
            None => source::put(t, src, FULL, s, b"", Vec::new()),
        },
        Op::Full(s, false) => source::remove(t, src, FULL, s, b"").map(drop),
        Op::Refused(s, b, c) => source::put(t, src, REFUSED, s, &b.0, c.0.to_be_bytes().to_vec()),
        Op::Lift(s, Some(b)) => source::remove(t, src, REFUSED, s, &b.0).map(drop),
        Op::Lift(s, None) => lift_all(t, s),
        Op::Forget(s) => {
            lift_all(t, s)?;
            let mut d = 0;
            for (k, v) in source::rows(t, src, PRESENT, s, usize::MAX)? {
                d -= i64::from(!v.is_empty());
                source::remove(t, src, PRESENT, s, &k)?;
            }
            for tag in [KEPT, HEAD, FULL, ROWS] {
                source::remove(t, src, tag, s, b"")?;
            }
            return Ok(d);
        }
    };
    d.map(|()| 0)
}

/// What a record's durable `op` ends of its memory rows (its refusals of ephemeral entries end
/// as its durable ones do; `moved`: an `Op::Head` naming a head other than the one stored).
pub(super) fn memory_lift(op: &Op, moved: bool) -> Option<Op> {
    match op {
        Op::Add(s, b, _) | Op::Lift(s, Some(b)) => Some(Op::Lift(*s, Some(*b))),
        Op::Lift(s, None) | Op::Forget(s) => Some(Op::Lift(*s, None)),
        Op::Head(s, _) if moved => Some(Op::Lift(*s, None)),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct Known {
    store: Store,
    /// The store's entries changed: a memory refusal of an entry no longer held goes, a row of
    /// one held now is charged no more (`settle`).
    entries: Feed<(Unit, BlobId)>,
    /// Every presence row written (shown present or removed, any source): `feed` readers take
    /// each (read, judging what a source showed of a commit).
    log: Stamps,
}

/// What `Known::settle` found: the entries held now, and the sources that released a charged row.
pub(super) type Settled = (Vec<(Unit, BlobId)>, BTreeSet<Source>);

/// A presence row as `Known::feed` names it.
pub type Row = (Source, Unit, BlobId);

impl Known {
    pub(super) fn new(store: Store) -> Known {
        let entries = store.entry_feed();
        Known { store, entries, log: Stamps::named("streams: known rows") }
    }

    /// Tests only (world copies): the copy's store.
    pub(super) fn set_store(&mut self, store: Store) {
        self.entries = store.entry_feed();
        self.store = store;
    }

    /// `f` over a read of `memory`'s part; a store failure answers the default.
    fn read<T: Default>(&self, memory: bool, f: impl FnOnce(&mut Transaction<'_>) -> Result<T, osis_store::Error>) -> T {
        self.store.with_read_in(memory, f).unwrap_or_default()
    }

    /// `op` of `src` was applied: a presence row goes to the feed.
    pub(super) fn logged(&self, src: Source, op: &Op) {
        if let Op::Add(s, b, _) | Op::Remove(s, b) = op {
            self.log.wrote_added(&(src, *s, *b), true, true);
        }
    }

    /// A cursor over the presence rows written from now on.
    pub fn feed(&self) -> osis_base::memo::Feed<Row> {
        self.log.feed()
    }

    /// Writes `ops` into the memory part, each under its source (a connection's, and what holds
    /// only while an ephemeral entry does; a record's durable rows go through `write` in the
    /// transaction applying what showed them), then logs them: the sources that released a
    /// charged row.
    pub(super) fn remember(&mut self, ops: &[(Source, Op)]) -> crate::types::Result<BTreeSet<Source>> {
        if ops.is_empty() {
            return Ok(BTreeSet::new());
        }
        let freed = self.store.with_tx_in(true, |t| {
            let mut freed = BTreeSet::new();
            for (src, op) in ops {
                if write(t, *src, op)? < 0 {
                    freed.insert(*src);
                }
            }
            Ok(freed)
        })?;
        for (src, op) in ops {
            self.logged(*src, op);
        }
        Ok(freed)
    }

    /// The memory refusals of entries that left this node go (spec/sync-streams.md §4 Refused:
    /// kept per entry held; a record's rows go with the entry, `store::entries::remove`), and an
    /// entry held now is charged to no source showing it. The entries that came to be held, and
    /// the sources that released a charged row. O(the entries changed).
    pub(super) fn settle(&mut self) -> crate::types::Result<Settled> {
        let mut held = Vec::new();
        let mut freed = BTreeSet::new();
        for (s, b) in self.entries.added() {
            let here = self.store.entry(&s, &b)?.is_some();
            let srcs = self.store.with_read_in(true, |t| source::with_row(t, &s, REFUSED, &b.0, usize::MAX))?;
            if !srcs.is_empty() && !here {
                self.store.with_tx_in(true, |t| srcs.iter().try_for_each(|src| source::remove(t, *src, REFUSED, &s, &b.0).map(drop)))?;
            }
            if !here {
                continue;
            }
            held.push((s, b));
            freed.extend(self.release(&s, &b)?);
        }
        Ok((held, freed))
    }

    /// Entry `b` of S is held here, or its blob known (`want`): charged to no source showing it.
    /// The sources that released a charged row.
    pub(super) fn release(&mut self, s: &Unit, b: &BlobId) -> crate::types::Result<BTreeSet<Source>> {
        let mut freed = BTreeSet::new();
        for m in [true, false] {
            let charged: Vec<Source> = self.read(m, |t| Ok(source::with_row(t, s, PRESENT, &b.0, usize::MAX)?.into_iter().filter(|src| source::home(*src) == m).collect::<Vec<_>>()));
            let charged: Vec<Source> = charged.into_iter().filter(|src| self.announced(*src, s, b).is_some()).collect();
            if charged.is_empty() {
                continue;
            }
            self.store.with_tx_in(m, |t| {
                for src in &charged {
                    write(t, *src, &Op::Add(*s, *b, None))?;
                }
                Ok(())
            })?;
            freed.extend(charged);
        }
        Ok(freed)
    }

    /// The announcement `src`'s charged row of entry `b` of S keeps; none for no row or one not
    /// charged.
    pub fn announced(&self, src: Source, s: &Unit, b: &BlobId) -> Option<Shown> {
        self.read(home(src), |t| Ok(source::get(t, src, PRESENT, s, &b.0)?.as_deref().and_then(shown_of)))
    }

    /// The charged rows of entry `b` of S, by source.
    pub fn charged(&self, s: &Unit, b: &BlobId) -> Vec<(Source, Shown)> {
        self.shown_at(s, b).into_iter().filter_map(|src| Some((src, self.announced(src, s, b)?))).collect()
    }

    /// Every entry a record's charged row shows (a start judges each: memory rows do not outlive
    /// it). O(the durable presence rows).
    pub fn charged_all(&self) -> crate::types::Result<BTreeSet<(Unit, BlobId)>> {
        let rows = self.store.with_read_in(false, |t| {
            let mut out = BTreeSet::new();
            for r in t.records_all()? {
                for (s, k, v) in t.record_tag_rows(&r.id, PRESENT)? {
                    if let (false, Ok(b)) = (v.is_empty(), <[u8; 32]>::try_from(k.as_slice())) {
                        out.insert((s, BlobId(b)));
                    }
                }
            }
            Ok(out)
        })?;
        Ok(rows)
    }

    /// How many presence rows are charged to `src`, over every unit. O(the units it shows).
    pub fn rows_charged(&self, src: Source) -> crate::types::Result<u64> {
        let rows = self.store.with_read_in(home(src), |t| source::tag_rows_of(t, src, ROWS))?;
        Ok(rows.into_iter().filter_map(|(_, _, v)| Some(u64::from_be_bytes(v.try_into().ok()?))).sum())
    }

    /// Everything a connection's source showed goes with it (its ephemeral entries and what a
    /// peer with no record showed): the rows under the tags `Known` keeps.
    pub fn forget_source(&mut self, src: Source) -> crate::types::Result<()> {
        self.store.with_tx_in(true, |t| source::forget_tags(t, src, |x| [PRESENT, HEAD, KEPT, FULL, REFUSED, ROWS].contains(&x)))
    }

    /// Whether `src` holds `b` present under S.
    pub fn knows(&self, src: Source, s: &Unit, b: &BlobId) -> bool {
        self.read(home(src), |t| Ok(source::get(t, src, PRESENT, s, &b.0)?.is_some()))
    }

    /// Whether any source's stream showed `b` present under S.
    pub fn present(&self, s: &Unit, b: &BlobId) -> bool {
        [true, false].into_iter().any(|m| self.read(m, |t| source::any_row(t, s, PRESENT, &b.0)))
    }

    /// Every presence row, of every source (a start judges what each shows; O(rows)).
    pub fn rows_all(&self) -> Result<Vec<Row>, osis_store::Error> {
        let mut out = Vec::new();
        for m in [true, false] {
            let rows = self.store.with_read_in(m, |t| source::tag_rows(t, PRESENT)).map_err(|e| e.into_store("streams: known"))?;
            out.extend(rows.into_iter().filter_map(|(src, s, k)| Some((src, s, BlobId(k.try_into().ok()?)))));
        }
        Ok(out)
    }

    /// The sources whose stream showed `b` present under S.
    pub fn shown_at(&self, s: &Unit, b: &BlobId) -> BTreeSet<Source> {
        [true, false].into_iter().flat_map(|m| self.read(m, |t| source::with_row(t, s, PRESENT, &b.0, usize::MAX))).collect()
    }

    /// What `src`'s stream showed present under S, or the store's failure: a listing replacing
    /// presence reads it, and a list read as empty would keep presence the listing proved gone.
    pub fn list(&self, src: Source, s: &Unit) -> Result<Vec<BlobId>, osis_store::Error> {
        let rows = self.store.with_read_in(home(src), |t| source::rows(t, src, PRESENT, s, usize::MAX)).map_err(|e| e.into_store("streams: known"))?;
        Ok(rows.into_iter().filter_map(|(k, _)| Some(BlobId(k.try_into().ok()?))).collect())
    }

    /// The source's head for S: the head its stream last named.
    pub fn head(&self, src: Source, s: &Unit) -> Option<SrcHead> {
        self.read(home(src), |t| Ok(source::get(t, src, HEAD, s, b"")?.and_then(|v| crate::types::src_head_of(&v))))
    }

    /// Whether the source keeps S unread, as it last joined S (`Op::Kept`): kept with what its
    /// stream showed, so it reads alike while the source is away and after a restart.
    pub fn kept(&self, src: Source, s: &Unit) -> bool {
        self.read(home(src), |t| Ok(source::get(t, src, KEPT, s, b"")? == Some(vec![1])))
    }

    /// Whether the peer on `conn` told on it that it is full for S.
    pub fn full(&self, conn: ConnId, s: &Unit) -> bool {
        let src = Source::Conn(conn);
        self.read(home(src), |t| Ok(source::get(t, src, FULL, s, b"")?.is_some()))
    }

    /// Whether a refusal the source sent of some entry of S stands (spec/sync-streams.md §4
    /// Refused): status names it among those that do not take S.
    pub fn refusing(&self, src: Source, s: &Unit) -> bool {
        parts(src).iter().any(|m| self.read(*m, |t| Ok(!source::rows(t, src, REFUSED, s, 1)?.is_empty())))
    }

    /// The code of the source's standing refusal of entry `b` of S.
    pub fn refusal(&self, src: Source, s: &Unit, b: &BlobId) -> Option<Code> {
        parts(src).iter().find_map(|m| self.read(*m, |t| Ok(source::get(t, src, REFUSED, s, &b.0)?.and_then(|v| Some(Code(u64::from_be_bytes(v.try_into().ok()?)))))))
    }
}
