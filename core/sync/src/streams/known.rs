//! What each source holds (spec/sync-judgement.md §4 `known`: its stream showed it, or its
//! Applied reported a message carrying it), with what else a source told on its stream: its head
//! per unit, full, and the refusals it sent (spec/sync-streams.md §4 Full, Refused).
//!
//! A row per entry a source shows, taken here or not: one of an entry neither held nor
//! tombstoned here when shown keeps the announcement's wrap and stamp (`Shown`), so its want is
//! judged again with no bytes (`want`), until the entry is held here, its blob is known, or the
//! row goes: an announced row.
//!
//! A refusal stands only while its ground does: it goes when the entry is offered again to that
//! source (`Op::Lift`, from serving), when the source's stream shows the entry present, with
//! every refusal of S there when the head its stream names moves or S's log there ends, and with the entry
//! (`store::entries::remove`; `settle` for memory rows). `full` is a fact of the connection it
//! was told on (spec/sync-streams.md §4 Full), kept under `Source::Conn` whatever the source: it
//! ends with `full` false, S leaving the connection, or the connection.
//!
//! All of it is the source's rows (`store::source`, tags `PRESENT HEAD KEPT FULL REFUSED`),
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
use crate::store::rows::tag::{FULL, HEAD, KEPT, OUTDATED, PRESENT, REFUSED};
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

fn shown_bytes((wrap, stamp): &Shown) -> Vec<u8> {
    let mut v = wrap.to_vec();
    if let Some(st) = stamp {
        v.extend_from_slice(&st.0);
    }
    v
}

/// A row's value read back: `None` for a row not announced (empty).
pub(super) fn shown_of(v: &[u8]) -> Option<Shown> {
    let wrap: Wrap = v.get(..osis_crypto::WRAP_LEN)?.try_into().ok()?;
    let stamp = match v.get(osis_crypto::WRAP_LEN..)? {
        [] => None,
        x => Some(osis_crypto::Signature(x.try_into().ok()?)),
    };
    Some((wrap, stamp))
}

/// A change of what a source showed of S.
#[derive(Clone, Debug)]
pub(super) enum Op {
    /// Shown present; `Some`: an entry not held here, its row announced.
    Add(Unit, BlobId, Option<Shown>),
    Remove(Unit, BlobId),
    Head(Unit, SrcHead),
    /// The source joined S keeping it in a blind store (a store source, spec/sync-opens.md §4) or not.
    Kept(Unit, bool),
    /// Told on a connection (under `Source::Conn` only).
    Full(Unit, bool),
    /// The source told S outdated on this connection (under `Source::Conn` only), or whole
    /// again: what the named source shows of S stands where it stood, its deletions untold
    /// (`Store::shown_whole`).
    Outdated(Unit, Source, bool),
    Refused(Unit, BlobId, Code),
    /// The source's refusal of one entry of S, or of every entry of S, ends: offered to it again.
    Lift(Unit, Option<BlobId>),
    /// S's log at the source ended (spec/sync-opens.md §6 Incarnations): its head and refusals
    /// go. Its presence goes row by row (`Op::Remove`, which the feed sees: `Streams::log_ended`).
    Ended(Unit),
    /// Everything shown of S goes.
    Forget(Unit),
}

/// Writes `op` into `src`'s rows in `t`'s part.
pub(super) fn write(t: &mut Transaction<'_>, src: Source, op: &Op) -> Result<(), osis_store::Error> {
    let lift_all = |t: &mut Transaction<'_>, s: &Unit| -> Result<(), osis_store::Error> {
        for (k, _) in source::rows(t, src, REFUSED, s, usize::MAX)? {
            source::remove(t, src, REFUSED, s, &k)?;
        }
        Ok(())
    };
    match op {
        Op::Add(s, b, shown) => {
            source::remove(t, src, REFUSED, s, &b.0)?;
            source::put(t, src, PRESENT, s, &b.0, shown.as_ref().map(shown_bytes).unwrap_or_default())
        }
        Op::Remove(s, b) => source::remove(t, src, PRESENT, s, &b.0).map(drop),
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
        Op::Outdated(s, of, true) => source::put(t, src, OUTDATED, s, &crate::store::rows::source_bytes(*of), Vec::new()),
        Op::Outdated(s, of, false) => source::remove(t, src, OUTDATED, s, &crate::store::rows::source_bytes(*of)).map(drop),
        Op::Refused(s, b, c) => source::put(t, src, REFUSED, s, &b.0, c.0.to_be_bytes().to_vec()),
        Op::Lift(s, Some(b)) => source::remove(t, src, REFUSED, s, &b.0).map(drop),
        Op::Lift(s, None) => lift_all(t, s),
        Op::Ended(s) => {
            lift_all(t, s)?;
            source::remove(t, src, HEAD, s, b"").map(drop)
        }
        Op::Forget(s) => {
            write(t, src, &Op::Ended(*s))?;
            for (k, _) in source::rows(t, src, PRESENT, s, usize::MAX)? {
                source::remove(t, src, PRESENT, s, &k)?;
            }
            for tag in [KEPT, FULL] {
                source::remove(t, src, tag, s, b"")?;
            }
            Ok(())
        }
    }
}

/// What a record's durable `op` ends of its memory rows (its refusals of ephemeral entries end
/// as its durable ones do; `moved`: an `Op::Head` naming a head other than the one stored).
pub(super) fn memory_lift(op: &Op, moved: bool) -> Option<Op> {
    match op {
        Op::Add(s, b, _) | Op::Lift(s, Some(b)) => Some(Op::Lift(*s, Some(*b))),
        Op::Lift(s, None) | Op::Ended(s) | Op::Forget(s) => Some(Op::Lift(*s, None)),
        Op::Head(s, _) if moved => Some(Op::Lift(*s, None)),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct Known {
    store: Store,
    /// The store's entries changed: a memory refusal of an entry no longer held goes, a row of
    /// one held now keeps its announcement no more (`settle`).
    entries: Feed<(Unit, BlobId)>,
    /// Every presence row written (shown present or removed, any source): `feed` readers take
    /// each (read, judging what a source showed of a commit).
    log: Stamps,
}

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

    /// `f` over a read of `memory`'s part. A store failure fails the step (`Store::fail`: the
    /// node closes at its end, `Node::handle`): the default stands in, and nothing commits after.
    fn read<T: Default>(&self, memory: bool, f: impl FnOnce(&mut Transaction<'_>) -> Result<T, osis_store::Error>) -> T {
        match self.store.with_read_in(memory, f) {
            Ok(v) => v,
            Err(e) => {
                debug_assert!(e.is_store(), "a sync step failed on a fault: {e}");
                self.store.fail();
                T::default()
            }
        }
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
    /// transaction applying what showed them), then logs them.
    pub(super) fn remember(&mut self, ops: &[(Source, Op)]) -> crate::types::Result<()> {
        if ops.is_empty() {
            return Ok(());
        }
        self.store.with_tx_in(true, |t| ops.iter().try_for_each(|(src, op)| write(t, *src, op)))?;
        for (src, op) in ops {
            self.logged(*src, op);
        }
        Ok(())
    }

    /// The memory refusals of entries that left this node go (spec/sync-streams.md §4 Refused:
    /// kept per entry held; a record's rows go with the entry, `store::entries::remove`), and an
    /// entry held now has no announced row. The entries that came to be held. O(the entries
    /// changed).
    pub(super) fn settle(&mut self) -> crate::types::Result<Vec<(Unit, BlobId)>> {
        let mut held = Vec::new();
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
            self.release(&s, &b)?;
        }
        Ok(held)
    }

    /// Entry `b` of S is held here, or its blob known (`want`): no row of it keeps its
    /// announcement.
    pub(super) fn release(&mut self, s: &Unit, b: &BlobId) -> crate::types::Result<()> {
        for m in [true, false] {
            let at: Vec<Source> = self.read(m, |t| Ok(source::with_row(t, s, PRESENT, &b.0, usize::MAX)?.into_iter().filter(|src| source::home(*src) == m).collect::<Vec<_>>()));
            let at: Vec<Source> = at.into_iter().filter(|src| self.announced(*src, s, b).is_some()).collect();
            if at.is_empty() {
                continue;
            }
            self.store.with_tx_in(m, |t| at.iter().try_for_each(|src| write(t, *src, &Op::Add(*s, *b, None))))?;
        }
        Ok(())
    }

    /// The announcement `src`'s row of entry `b` of S keeps; none for no row or one not
    /// announced.
    pub fn announced(&self, src: Source, s: &Unit, b: &BlobId) -> Option<Shown> {
        self.read(home(src), |t| Ok(source::get(t, src, PRESENT, s, &b.0)?.as_deref().and_then(shown_of)))
    }

    /// The announced rows of entry `b` of S, by source.
    pub fn announcements(&self, s: &Unit, b: &BlobId) -> Vec<(Source, Shown)> {
        self.shown_at(s, b).into_iter().filter_map(|src| Some((src, self.announced(src, s, b)?))).collect()
    }

    /// Every entry a record's announced row shows (a start judges each: memory rows do not
    /// outlive it). O(the durable presence rows).
    pub fn announced_all(&self) -> crate::types::Result<BTreeSet<(Unit, BlobId)>> {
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

    /// Everything a connection's source showed goes with it (its ephemeral entries and what a
    /// peer with no record showed): the rows under the tags `Known` keeps.
    pub fn forget_source(&mut self, src: Source) -> crate::types::Result<()> {
        self.store.with_tx_in(true, |t| source::forget_tags(t, src, |x| [PRESENT, HEAD, KEPT, FULL, REFUSED, OUTDATED].contains(&x)))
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

    /// Whether the source keeps S in a blind store, as it last joined S (`Op::Kept`): kept with what its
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
