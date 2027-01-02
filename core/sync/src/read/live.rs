//! The product's ground: the engine's facade, the store, the sources of each S (opens' records in
//! memory holding it) and streams' `known` (notes/sync-read.md). A call
//! failing in the middle of a settle fails the node's step, closing the node.

use super::ground::{BlobInfo, Ground, PieceAt, RecordBlob, Seen, SrcView};
use crate::opens::Opens;
use crate::session::{RequestId, Sessions, To};
use crate::status::Status;
use crate::store::{Source, Stand};
use crate::streams::Streams;
use crate::types::{Ask, ConnId, Cx, Entry, FromEngine, OrFail, Result, SourceClass, Unit, Wrap, opens};
use osis_base::memo::{Cutoff, Feed, Stamped};
use osis_base::{BlobId, CommitId, Tid, Time};
use osis_blob::{Class, DeleteItem, Stamp};
use osis_engine::sync::{Bodies, BodyFacts, BodyId, Entry as Body, HeldBlob, Holding, Loss, Made, PieceLink, RecordId, Strip};
use osis_proto::{Code, Msg};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Read's cursors over the rows other modules write, each from its first settle.
#[derive(Clone)]
pub struct Feeds {
    on: Option<On>,
    /// Entries `entries_of` found of a commit pending whole, for `unjudged_added`.
    unjudged: Vec<(Unit, BlobId)>,
    blobs: BlobsAt,
    /// Per S, the record blobs noted by the engine that its own store holds or a source shows.
    records: Stamped<Unit, BTreeSet<BlobId>>,
}

#[derive(Clone)]
struct On {
    commits: Feed<CommitId>,
    known: Feed<crate::streams::KnownRow>,
    sources: Feed<(Unit, Source)>,
    freed: Feed<(BlobId, Tid)>,
    syncs: Feed<Unit>,
    /// The own store's entries, the blobs coming to name a commit and the commits coming to be held
    /// (`entries_added`).
    entries: Feed<(Unit, BlobId)>,
    blobs: Feed<BlobId>,
    held: Feed<CommitId>,
    records: Feed<BlobId>,
    /// What was there before is not listed yet.
    start: [bool; 5],
}

impl Default for Feeds {
    fn default() -> Feeds {
        Feeds { on: None, unjudged: Vec::new(), blobs: BlobsAt::default(), records: Stamped::new("read: record blobs") }
    }
}

/// Per judged (S, body), the blobs of the body (`Engine::blob_body`) S has an entry, a tombstone
/// or a source's presence of (`Live::blobs_at`): a row each, so a blob of the commit coming under
/// another unit (a copy sealed or opened there) moves no judgement at S.
#[derive(Clone)]
struct BlobsAt(Cutoff<(Unit, BodyId), Arc<Vec<BlobId>>>);

impl Default for BlobsAt {
    fn default() -> Self {
        BlobsAt(Cutoff::new("read: blobs at S"))
    }
}

pub struct Live<'a, 'b> {
    pub cx: &'a mut Cx<'b>,
    pub sessions: &'a mut Sessions,
    pub opens: &'a Opens,
    pub streams: &'a Streams,
    pub status: &'a Status,
    pub feeds: &'a mut Feeds,
    /// Entries to fetch again and bodies to ask for by ID, per connection: the driver hands them to streams.
    pub asks: &'a mut Vec<(ConnId, Unit, Ask)>,
}

const COMMITS: usize = 0;
const KNOWN: usize = 1;
const FREED: usize = 2;
const SYNCS: usize = 3;
const ENTRIES: usize = 4;

impl Live<'_, '_> {
    /// The feeds, begun at the first ask.
    fn on(&mut self) -> &mut On {
        let (engine, store) = (&*self.cx.engine, &*self.cx.store);
        self.feeds.on.get_or_insert_with(|| On {
            commits: engine.commit_feed(),
            known: self.streams.known().feed(),
            sources: self.opens.sources_feed(),
            freed: engine.freed_feed(),
            syncs: store.syncs_feed(),
            entries: store.entry_feed(),
            blobs: engine.blob_feed(),
            held: engine.commit_feed(),
            records: engine.record_blobs().1,
            start: [true; 5],
        })
    }

    /// Whether feed `i` is read for the first time: what it covers before is listed then.
    fn first(&mut self, i: usize) -> bool {
        self.on().start.get_mut(i).is_some_and(std::mem::take)
    }

    /// Whether entries of S of body `c` are judged here: every one where S is opened, the role entries of one
    /// kept in a blind store.
    fn judges(&self, s: &Unit, c: &BodyId) -> bool {
        match self.cx.store.holding(s) {
            Some(Holding::Kept) => self.cx.engine.role_entry(s, c),
            Some(h) => opens(h),
            None => false,
        }
    }

    /// Of `at`, the units judged here whose own store holds an entry of blob `b` (all of them when
    /// `None`), each with the body it is of (`entries_added`).
    fn entries_of(&mut self, b: &BlobId, at: Option<Unit>, out: &mut Vec<(Unit, BodyId)>) -> Result<()> {
        let Some(c) = self.cx.engine.blob_commit(b) else { return Ok(()) };
        let unjudged = self.cx.engine.pends_unjudged(&c);
        let held = match at {
            Some(s) if self.cx.store.entry(&s, b)?.is_some() => vec![s],
            Some(_) => Vec::new(),
            None => self.cx.store.naming(b)?,
        };
        for s in held {
            if unjudged && self.cx.store.entry(&s, b)?.is_some_and(|e| e.role() || self.cx.store.holding(&s).is_some_and(opens)) {
                self.feeds.unjudged.push((s, *b));
            }
            if let Some(id) = self.cx.engine.blob_body(b).filter(|id| self.judges(&s, id)) {
                out.push((s, id));
            }
        }
        Ok(())
    }

    /// Whether blob `b` is a record blob under S, held or shown there, noted as it stands (`Feeds::records`).
    fn note_record(&mut self, s: &Unit, b: &BlobId) -> Result<()> {
        let on = self.cx.engine.record_blob(b).is_some() && (self.cx.store.entry(s, b)?.is_some() || self.streams.known().present(s, b));
        self.feeds.records.mark(*s, *b, on);
        Ok(())
    }

    /// The stamp an entry of S this node logs goes with: a kept unit is for a store, which takes no other. An
    /// entry of a thing unit is stamped once a store source lacks it.
    fn stamp_logged(&mut self, s: &Unit, b: &BlobId, wrap: &Wrap) -> Result<Option<Stamp>> {
        if !s.is_kept() || wrap.is_open() || !self.writes(s) {
            return Ok(None);
        }
        let Some(w) = self.signs(s, None) else { return Ok(None) };
        Stamp::sign(&w, &s.name(), b, wrap, self.cx.rng).map(Some).map_err(|_| crate::types::Error::Fault(crate::types::UNSIGNED))
    }

    /// As whom this node signs what it says of S's thing.
    fn signs(&self, s: &Unit, among: Option<&osis_engine::sync::Roles>) -> Option<osis_crypto::ActingSecrets> {
        self.cx.engine.signs_on(&s.tid()?, among)
    }

    /// Logs `m` as this node's own entry of S.
    fn log_made(&mut self, s: &Unit, m: Made) -> Result<Option<BlobId>> {
        let stamp = self.stamp_logged(s, &m.id, &m.wrap)?;
        let e = Entry { blob: m.id, wrap: m.wrap, stamp, own: true, class: Class::Durable, expires: None };
        let code = self.cx.store.log(s, e, Some(m.bytes))?;
        Ok((code == Code::OK).then_some(m.id))
    }

    /// `c`'s body under `s` as a fresh encryption (logging again, a body with no held
    /// encryption): `Engine::seal_body` given every blob of `c` the store holds bytes of, each
    /// with an entry's wrap, tombstoned under `s` or not (spec/keys.md §10 Passing on: what
    /// this node may not encrypt goes as the section it came in).
    /// The only place read makes a fresh encryption of a body.
    fn fresh(&mut self, s: &Unit, c: &BodyId) -> Result<Option<Made>> {
        let mut held = Vec::new();
        for (b, x, e) in self.held_blobs(&c.commit)? {
            let Some(bytes) = crate::store::blob_bytes(self.cx.engine, self.cx.store, &b)? else { continue };
            held.push(HeldBlob { unit: x, wrap: e.wrap, bytes });
        }
        // sections as peers sent them: a refusal (one too large, say) makes no fresh encryption
        Ok(self.cx.engine.seal_body(s, c, &held, self.cx.rng).isolate()?.flatten())
    }

    /// Body `c`'s blobs (`body_blobs`) that S has an entry or a tombstone of, or a source of S
    /// shows (`BlobsAt`), in `commit_blobs` order: a read of that row alone.
    fn blobs_at(&mut self, s: &Unit, c: &BodyId) -> Result<Arc<Vec<BlobId>>> {
        Cutoff::get_in(self, |l| &l.feeds.blobs.0, &(*s, *c), |l, (s, c)| l.derive_blobs_at(s, c))
    }

    fn derive_blobs_at(&mut self, s: &Unit, c: &BodyId) -> Result<Arc<Vec<BlobId>>> {
        let mut out = Vec::new();
        if !self.judges(s, c) {
            return Ok(Arc::new(out));
        }
        for b in self.body_blobs(c)? {
            if self.cx.store.entry(s, &b)?.is_some() || self.cx.store.tombstone(s, &b)?.is_some() || self.streams.known().present(s, &b) {
                out.push(b);
            }
        }
        Ok(Arc::new(out))
    }

    /// The blobs opened or sealed here that are of body `c` of S (`Engine::blob_body`), in `commit_blobs` order.
    fn body_blobs(&mut self, c: &BodyId) -> Result<Vec<BlobId>> {
        let blobs = self.cx.engine.commit_blobs(&c.commit).local()?;
        Ok(blobs.iter().filter(|b| self.cx.engine.blob_body(b) == Some(*c)).copied().collect())
    }

    /// The blobs of `c` opened or sealed here whose bytes the store holds, each with an entry
    /// naming it under a unit whose wraps open here: what a fresh encryption carries and a verbatim log passes
    /// on, and so what `Engine::may_log` reads (one truth: what this node may log is what it can).
    fn held_blobs(&mut self, c: &CommitId) -> Result<Vec<(BlobId, Unit, Entry)>> {
        let mut out = Vec::new();
        for b in self.cx.engine.commit_blobs(c).local()?.iter() {
            // the entry first: its row moves when the bytes arrive, so a reader follows them
            let mut found = None;
            for x in self.cx.store.naming(b)? {
                if let Some(e) = self.cx.store.entry(&x, b)?.filter(|e| e.role() || self.cx.store.holding(&x).is_some_and(opens)) {
                    found = Some((x, e));
                    break;
                }
            }
            let Some((x, e)) = found else { continue };
            if self.cx.store.blob_len(b)?.is_some() {
                out.push((*b, x, e));
            }
        }
        Ok(out)
    }
}

impl Ground for Live<'_, '_> {
    fn commits_added(&mut self) -> Vec<CommitId> {
        match self.first(COMMITS) {
            true => self.cx.engine.commit_ids(),
            false => self.on().commits.added(),
        }
    }
    fn place(&mut self) -> u64 {
        self.cx.engine.pass_place()
    }
    fn passed(&mut self, s: &Unit, since: u64) -> bool {
        self.status.passed_since(s, since)
    }
    fn unlog(&mut self, s: &Unit, b: &BlobId) -> Result<()> {
        self.cx.store.unlog_entry(s, b)?;
        Ok(())
    }
    fn entries_added(&mut self) -> Result<Vec<(Unit, BodyId)>> {
        let mut out = Vec::new();
        if self.first(ENTRIES) {
            // a start: every entry of every held or pending commit
            let pending = self.cx.engine.pending().into_iter().map(|(c, _)| c);
            for c in self.cx.engine.commit_ids().into_iter().chain(pending) {
                for b in self.cx.engine.commit_blobs(&c).local()?.iter() {
                    self.entries_of(b, None, &mut out)?;
                }
            }
            for b in self.cx.engine.record_blobs().0 {
                for s in self.cx.store.naming(&b)? {
                    self.note_record(&s, &b)?;
                }
            }
            return Ok(out);
        }
        let on = self.on();
        let (entries, blobs, commits, records) = (on.entries.added(), on.blobs.added(), on.held.added(), on.records.added());
        for (s, b) in entries {
            self.note_record(&s, &b)?;
            self.entries_of(&b, Some(s), &mut out)?;
        }
        for b in blobs {
            self.entries_of(&b, None, &mut out)?;
        }
        for c in commits {
            for b in self.cx.engine.commit_blobs(&c).local()?.iter() {
                self.entries_of(b, None, &mut out)?;
            }
        }
        for b in records {
            for s in self.cx.store.naming(&b)? {
                self.note_record(&s, &b)?;
            }
        }
        Ok(out)
    }
    fn unjudged_added(&mut self) -> Result<Vec<(Unit, BlobId)>> {
        Ok(std::mem::take(&mut self.feeds.unjudged))
    }
    fn unjudged(&mut self, s: &Unit, b: &BlobId) -> Result<bool> {
        if self.cx.store.entry(s, b)?.is_none() {
            return Ok(false);
        }
        Ok(self.cx.engine.blob_commit(b).is_some_and(|c| self.cx.engine.pends_unjudged(&c)))
    }
    fn unjudged_over(&mut self, b: &BlobId) -> bool {
        self.cx.engine.blob_commit(b).is_none_or(|c| self.cx.engine.pend_passes_ended(&c))
    }
    fn bodies(&mut self, s: &Unit, c: &CommitId) -> Result<Bodies> {
        self.cx.engine.unit_bodies(s, c).local()
    }
    fn units(&mut self, c: &CommitId) -> Result<Arc<BTreeSet<Unit>>> {
        self.cx.engine.body_units(c).local()
    }
    fn facts(&mut self, s: &Unit, c: &BodyId) -> Result<BodyFacts> {
        self.cx.engine.body_facts(s, c).local()
    }
    fn carriers(&mut self, s: &Unit, c: &BodyId) -> Result<Vec<BTreeSet<BodyId>>> {
        self.cx.engine.carriers(s, c).local()
    }
    fn unfollow_facts(&mut self, s: &Unit, c: &BodyId) {
        self.cx.engine.unfollow_facts(s, c);
        self.feeds.blobs.0.unfollow(&(*s, *c));
    }
    fn refresh(&mut self) -> Result<()> {
        Cutoff::refresh_in(self, |l| &l.feeds.blobs.0, |l, (s, c)| l.derive_blobs_at(s, c)).map(drop)
    }
    fn unfollow_fate(&mut self, c: &CommitId) {
        self.cx.engine.unfollow_commit(c);
    }
    fn ground_mark(&mut self, _s: &Unit, c: &BodyId) -> u64 {
        self.cx.engine.body_ground_mark(&c.commit)
    }
    fn shows_wanted(&mut self, s: &Unit, at: &Source) -> bool {
        self.streams.shows_wanted(*at, s)
    }
    fn writes(&mut self, s: &Unit) -> bool {
        s.tid().is_some_and(|t| self.cx.engine.writes(&t))
    }
    fn reads(&mut self, s: &Unit) -> bool {
        self.cx.store.holding(s).is_some_and(|h| h != Holding::Wanted)
    }
    fn role_entry(&mut self, s: &Unit, c: &BodyId) -> bool {
        self.cx.engine.role_entry(s, c)
    }
    fn keys(&mut self, s: &Unit) -> Vec<Unit> {
        crate::types::named_keys(self.cx.engine, s)
    }
    fn holdings_moved(&mut self) -> Vec<Unit> {
        match self.first(SYNCS) {
            true => self.cx.store.syncs().into_keys().collect(),
            false => self.on().syncs.added(),
        }
    }
    fn unit_settled(&mut self, s: &Unit) -> Result<bool> {
        Ok(self.cx.store.holding(s).is_some() && self.cx.engine.unit_settled(s).local()?)
    }
    fn pullable(&mut self, s: &Unit) -> Result<bool> {
        // a source of S (stamped: moves only as S comes to have one or has none)
        if self.opens.has_sources(s) {
            return Ok(true);
        }
        self.cx.engine.publishes_dial().local()
    }
    fn first_synced(&mut self, s: &Unit) -> Result<bool> {
        if self.cx.store.first_synced(s)? {
            return Ok(true);
        }
        // S's thing minted here: nothing to sync first
        Ok(self.cx.store.holding(s).is_some() && s.tid().is_some_and(|t| self.cx.engine.minted_here(&t)))
    }
    fn may_log(&mut self, s: &Unit, c: &BodyId) -> Result<bool> {
        // S's own entries first, read by key: what may be logged only grows with the blobs
        // held, so where they do, no other unit's entries are read (a commit logged under
        // many units judges each without the others)
        let mut own = Vec::new();
        for b in self.blobs_at(s, c)?.iter() {
            if self.cx.store.entry(s, b)?.is_some() && self.cx.store.blob_len(b)?.is_some() {
                own.push(*b);
            }
        }
        if self.cx.engine.may_log(s, c, &own).local()? {
            return Ok(true);
        }
        // nor where every blob of the commit held here logs nothing (S stranded here): whether
        // any other unit's entry names one is asked only where it may decide
        let mut bytes = Vec::new();
        for b in self.cx.engine.commit_blobs(&c.commit).local()?.iter() {
            if self.cx.store.blob_len(b)?.is_some() {
                bytes.push(*b);
            }
        }
        if !self.cx.engine.may_log(s, c, &bytes).local()? {
            return Ok(false);
        }
        let held: Vec<BlobId> = self.held_blobs(&c.commit)?.into_iter().map(|(b, _, _)| b).collect();
        self.cx.engine.may_log(s, c, &held).local()
    }
    fn now(&self) -> Time {
        self.cx.now
    }
    fn own(&mut self, s: &Unit, c: &BodyId) -> Result<Vec<Entry>> {
        let mut out = Vec::new();
        for b in self.blobs_at(s, c)?.iter() {
            out.extend(self.cx.store.entry(s, b)?);
        }
        Ok(out)
    }
    fn stamp_taken(&mut self, s: &Unit, e: &Entry) -> bool {
        e.stamp.as_ref().is_some_and(|st| self.cx.engine.stamp_taken(s, &e.blob, &e.wrap, st))
    }
    fn holds_body(&mut self, body: &Body, b: &BlobId) -> bool {
        self.cx.engine.holds_entry(body, b)
    }
    fn wrap_for(&mut self, s: &Unit, e: &Entry) -> bool {
        self.cx.engine.wrap_for(s, &e.blob, &e.wrap)
    }
    fn stamp(&mut self, s: &Unit, b: &BlobId) -> Result<()> {
        let (Some(e), Some(w)) = (self.cx.store.entry(s, b)?, self.signs(s, None)) else { return Ok(()) };
        let stamp = Stamp::sign(&w, &s.name(), b, &e.wrap, self.cx.rng).map_err(|_| crate::types::Error::Fault(crate::types::UNSIGNED))?;
        self.cx.store.set_stamp(s, b, stamp)
    }
    fn own_tombstones(&mut self, s: &Unit, c: &BodyId) -> Result<Vec<BlobId>> {
        let mut out = Vec::new();
        for b in self.blobs_at(s, c)?.iter() {
            if self.cx.store.tombstone(s, b)?.is_some() {
                out.push(*b);
            }
        }
        Ok(out)
    }
    fn blob(&mut self, b: &BlobId) -> Result<Option<BlobInfo>> {
        if self.cx.store.blob_len(b)?.is_none() {
            return Ok(None);
        }
        let Some(x) = self.cx.engine.blob_of(b) else { return Ok(None) };
        Ok(Some(BlobInfo { parts: x.parts.clone(), sealed: x.sealed.clone(), copy: x.copy }))
    }
    fn gone(&mut self, b: &BlobId) -> Option<Strip> {
        self.cx.engine.strip_of(b)
    }
    fn loses(&mut self, body: &Body, b: &BlobId, o: &BlobId, stands: (bool, bool)) -> Result<Option<Loss>> {
        self.cx.engine.blob_loses(body, b, o, stands).local()
    }
    fn gives_missing(&mut self, b: &BlobId) -> bool {
        let r = self.cx.engine.blob_gives_missing(b).local();
        r.or_fail(self.cx.engine, self.cx.store).unwrap_or(false)
    }
    fn neither(&mut self, s: &Unit, c: &BodyId, there: &BTreeSet<BlobId>) -> Result<bool> {
        self.cx.engine.neither(s, c, there).local()
    }
    fn sources(&mut self, s: &Unit) -> Arc<Vec<SrcView>> {
        Arc::new(self.opens.sources_of(s).iter().filter_map(|at| self.source(s, at)).collect())
    }
    fn source(&mut self, s: &Unit, at: &Source) -> Option<SrcView> {
        let store = self.opens.member_at(*at, s)?.class == SourceClass::Store;
        Some(SrcView { at: *at, store })
    }
    fn connected(&mut self, at: &Source) -> Option<ConnId> {
        self.opens.agreed_on(*at)
    }
    fn may_sign(&mut self, conn: ConnId, s: &Unit) -> bool {
        self.opens.own_side(conn).is_some_and(|side| self.signs(s, Some(side)).is_some())
    }
    fn told_full(&mut self, at: &Source, s: &Unit) -> bool {
        self.connected(at).is_some_and(|c| self.streams.known().full(c, s))
    }
    fn holds(&mut self, c: &CommitId) -> bool {
        self.cx.engine.holds_commit(c)
    }
    fn pends(&mut self, c: &CommitId) -> bool {
        self.cx.engine.pends_unjudged(c)
    }
    fn shown_at(&mut self, s: &Unit, c: &BodyId) -> Result<BTreeSet<Source>> {
        let known = self.streams.known();
        Ok(self.body_blobs(c)?.iter().flat_map(|b| known.shown_at(s, b)).collect())
    }
    fn sources_added(&mut self) -> Vec<(Unit, Source)> {
        self.on().sources.added()
    }
    fn seen_added(&mut self) -> Result<Vec<(Source, Unit, BodyId)>> {
        let mut out = Vec::new();
        let rows = match self.first(KNOWN) {
            false => self.on().known.added(),
            // a start: every entry each source showed present (what one deleted matters of a must-hold body alone, judged at each store
            // as its verdict comes)
            true => self.streams.known().rows_all()?,
        };
        // a blob this node never opened or sealed names no commit here: it is pulled, and its
        // commit known, once opened
        for (at, s, b) in rows {
            self.note_record(&s, &b)?;
            if let Some(c) = self.cx.engine.blob_body(&b).filter(|c| self.judges(&s, c)) {
                out.push((at, s, c));
            }
        }
        Ok(out)
    }
    fn present_anywhere(&mut self, s: &Unit, c: &BodyId) -> Result<bool> {
        let blobs = self.blobs_at(s, c)?;
        let known = self.streams.known();
        Ok(blobs.iter().any(|b| known.present(s, b)))
    }
    fn seen(&mut self, at: &Source, s: &Unit, c: &BodyId) -> Result<Seen> {
        let mut seen = Seen::default();
        for b in self.body_blobs(c)? {
            if self.streams.known().knows(*at, s, &b) {
                seen.present.insert(b);
            } else if self.cx.store.seen_deleted(*at, s, &b)? {
                seen.deleted.insert(b);
            }
        }
        Ok(seen)
    }
    fn heard_out(&mut self, s: &Unit) -> Result<bool> {
        Ok(self.status.heard_out_or_alone(s, &crate::status::Connected { opens: self.opens, streams: self.streams }))
    }
    fn stand(&mut self, at: &Source, s: &Unit, c: &BodyId) -> Result<Option<Stand>> {
        self.cx.store.stand(*at, s, &stand_key(c))
    }
    fn ts(&mut self, c: &CommitId) -> Option<osis_base::Ts> {
        self.cx.engine.commit_ts(c)
    }
    fn log_own(&mut self, s: &Unit, c: &BodyId, fresh: bool, skip: &[BlobId]) -> Result<Option<BlobId>> {
        let Some(body) = self.cx.engine.unit_body(s, c).local()? else { return Ok(None) };
        if !fresh {
            // a held blob of the commit not tombstoned under S, verbatim under a wrap for S
            for (b, from, e) in self.held_blobs(&c.commit)? {
                if self.cx.store.tombstone(s, &b)?.is_some() || self.cx.engine.blob_gone(&b) || skip.contains(&b) {
                    continue;
                }
                // the wrap is as a peer sent it: a refusal wraps nothing
                let Some(wrap) = self.cx.engine.rewrap(&body, &b, &from, &e.wrap, s).isolate()?.flatten() else { continue };
                #[cfg(debug_assertions)]
                osis_base::trace::note(|| format!("logged {b:?} under {s:?} verbatim"));
                let stamp = self.stamp_logged(s, &b, &wrap)?;
                let code = self.cx.store.log(s, Entry { blob: b, wrap, stamp, own: true, class: e.class, expires: None }, None)?;
                return Ok((code == Code::OK).then_some(b));
            }
        }
        let Some(m) = self.fresh(s, c)? else { return Ok(None) };
        #[cfg(debug_assertions)]
        osis_base::trace::note(|| format!("logged {:?} under {s:?} fresh", m.id));
        self.log_made(s, m)
    }
    fn drop_own(&mut self, s: &Unit, b: &BlobId, c: &BodyId) -> Result<()> {
        self.cx.store.drop_entry(s, b, c.commit.0.to_vec())?;
        Ok(())
    }
    fn lift(&mut self, s: &Unit, b: &BlobId) -> Result<()> {
        self.cx.store.lift_tombstone(s, b)?;
        Ok(())
    }
    fn fetch(&mut self, conn: ConnId, s: &Unit, b: &BlobId) -> Result<()> {
        self.asks.push((conn, *s, Ask::Entry(*b)));
        Ok(())
    }
    fn want(&mut self, conn: ConnId, s: &Unit, c: &BodyId) -> Result<()> {
        self.asks.push((conn, *s, Ask::Body(*c)));
        Ok(())
    }
    fn delete(&mut self, conn: ConnId, s: &Unit, b: &BlobId, salt: Option<[u8; 16]>) -> Result<Option<RequestId>> {
        // as an actor of this side there alone
        let Some(w) = self.opens.own_side(conn).and_then(|side| self.signs(s, Some(side))) else { return Ok(None) };
        let Some((x, to)) = self.sessions.get_mut(conn).and_then(|x| x.binding().map(|b| b.said(!x.dialer, w.by())).map(|to| (x, to))) else { return Ok(None) };
        let item = DeleteItem::sign(&w, &s.name(), &to, *b, salt, self.cx.rng).map_err(|_| crate::types::Error::Fault(crate::types::UNSIGNED))?;
        Ok(Some(x.request(To::Read, Msg::Delete { id: 0, unit: s.name(), items: vec![item] })))
    }
    fn set_stand(&mut self, at: &Source, s: &Unit, c: &BodyId, stand: &Stand) -> Result<()> {
        self.cx.store.set_stand(*at, s, &stand_key(c), Some(stand))
    }
    fn record_needs(&mut self, s: &Unit, open: bool) -> Result<BTreeSet<RecordId>> {
        // what its other records judge a node keeping S in a blind store does not know
        if !open && self.cx.store.holding(s) != Some(Holding::Read) {
            return Ok(BTreeSet::new());
        }
        let (clear, sealed) = self.cx.engine.unit_records(s).local()?;
        Ok(if open { clear } else { sealed }.into_iter().collect())
    }
    fn record_blobs(&mut self, s: &Unit, open: bool) -> Result<BTreeMap<BlobId, RecordBlob>> {
        let mut out = BTreeMap::new();
        let known = self.streams.known();
        for b in self.feeds.records.get(s).cloned().unwrap_or_default() {
            let Some(id) = self.cx.engine.record_blob(&b) else { continue };
            let own = self.cx.store.entry(s, &b)?;
            // one not held here is of the kind what it holds says: S's own go in the clear
            let clear = own.as_ref().map_or(s.tid().is_none_or(|t| id == RecordId::Thing(t)), Entry::role);
            if clear != open {
                continue;
            }
            let mut deleted = BTreeSet::new();
            for at in self.opens.sources_of(s) {
                if self.cx.store.seen_deleted(at, s, &b)? {
                    deleted.insert(at);
                }
            }
            let awaited = self.cx.engine.record_awaited(&id);
            out.insert(b, RecordBlob { id, own, tombstoned: self.cx.store.tombstone(s, &b)?.is_some(), shown: known.shown_at(s, &b), deleted, awaited });
        }
        Ok(out)
    }
    fn may_log_records(&mut self, s: &Unit, open: bool) -> bool {
        open || s.tid().is_some_and(|t| self.cx.engine.may_encrypt(&t))
    }
    fn log_record(&mut self, s: &Unit, r: &RecordId, open: bool) -> Result<()> {
        for fresh in [false, true] {
            // a record as its writer made it: a refusal logs none now
            let Some(m) = self.cx.engine.seal_record(s, r, open, fresh, self.cx.rng).isolate()?.flatten() else { return Ok(()) };
            let mut gone = self.cx.store.tombstone(s, &m.id)?.is_some();
            for at in self.opens.sources_of(s) {
                gone |= self.cx.store.seen_deleted(at, s, &m.id)?;
            }
            if !gone {
                self.log_made(s, m)?;
                break;
            }
            self.cx.engine.record_blob_gone(&m.id).local()?;
        }
        Ok(())
    }
    fn piece_roots(&mut self, c: &CommitId, parts: &osis_engine::sync::PartSet) -> Result<Arc<Vec<PieceLink>>> {
        self.cx.engine.piece_roots(c, parts).local()
    }
    fn piece_below(&mut self, p: &PieceLink) -> Result<Option<Arc<Vec<PieceLink>>>> {
        self.cx.engine.piece_below(p).local()
    }
    fn piece(&mut self, s: &Unit, b: &BlobId) -> Result<PieceAt> {
        Ok(match self.cx.store.entry(s, b)? {
            Some(e) => PieceAt::Held(e),
            None if self.cx.store.tombstone(s, b)?.is_some() => PieceAt::Tombstoned,
            None => PieceAt::Absent,
        })
    }
    fn blob_shown(&mut self, at: &Source, s: &Unit, b: &BlobId) -> bool {
        self.streams.known().knows(*at, s, b)
    }
    fn role_shown(&mut self, at: &Source, s: &Unit, b: &BlobId) -> bool {
        self.streams.known().announced(*at, s, b).is_some_and(|x| x.0.is_open())
    }
    fn blob_deleted(&mut self, at: &Source, s: &Unit, b: &BlobId) -> Result<bool> {
        self.cx.store.seen_deleted(*at, s, b)
    }
    fn log_piece(&mut self, s: &Unit, p: &PieceLink) -> Result<()> {
        let b = p.blob();
        let Some(bytes) = crate::store::blob_bytes(self.cx.engine, self.cx.store, &b)? else { return Ok(()) };
        // class and expiry come from the bytes' prefix
        let wrap = p.open_wrap(s).unwrap_or_else(|| Wrap::Sealed(osis_crypto::filler_wrap(&mut *self.cx.rng)));
        self.log_made(s, Made { id: b, bytes, wrap })?;
        Ok(())
    }
    fn take(&mut self, s: &Unit, b: &BlobId) -> Result<()> {
        let (Some(e), Some(bytes)) = (self.cx.store.entry(s, b)?, crate::store::blob_bytes(self.cx.engine, self.cx.store, b)?) else { return Ok(()) };
        crate::store::open_entry(self.cx.engine, s, &e.wrap, &bytes)?;
        Ok(())
    }
    fn take_piece(&mut self, s: &Unit, b: &BlobId) -> Result<()> {
        let _ = s;
        if let Some(bytes) = crate::store::blob_bytes(self.cx.engine, self.cx.store, b)? {
            // a peer's bytes: a refusal takes nothing
            self.cx.engine.take_piece(b, bytes).isolate()?;
        }
        Ok(())
    }
    fn repairs(&mut self, p: &PieceLink) -> Option<osis_base::Role> {
        self.cx.engine.repairs(p)
    }
    fn repair(&mut self, c: &CommitId, b: &BTreeSet<BlobId>) -> Result<()> {
        let Some(h) = self.cx.engine.header(c) else { return Ok(()) };
        let things: BTreeSet<Tid> = h.aspects.iter().map(|a| a.tid).collect();
        // a rewrite refused (a value too large) leaves it
        self.cx.engine.relink(b, &things).isolate()?;
        Ok(())
    }
    fn freed_added(&mut self) -> Vec<(BlobId, Tid)> {
        match self.first(FREED) {
            true => self.cx.engine.freed_rows(),
            false => self.on().freed.added(),
        }
    }
    fn freed_link(&mut self, b: &BlobId, t: &Tid) -> Result<Option<[u8; 16]>> {
        // Invariant: nothing goes through a freed link of t but a blob bearing t's piece salt. Its
        // writer fixes a blob's salt under the dedup secret of the thing it framed it for, and the
        // blob ID covers it: a writer of t1 linking t2's blob cannot make it bear t1's.
        let Some(salt) = self.cx.engine.freed_link(b, t) else { return Ok(None) };
        Ok(self.cx.store.kept_head(b)?.is_none_or(|h| osis_blob::prefix_salt(&h) == Some(salt)).then_some(salt))
    }
    fn carrying(&mut self, t: &Tid) -> Result<BTreeSet<Unit>> {
        self.cx.engine.carrying(t).local()
    }
    fn drop_blob(&mut self, s: &Unit, b: &BlobId) -> Result<()> {
        self.cx.store.drop_entry(s, b, Vec::new())?;
        Ok(())
    }
    fn freed_done(&mut self, b: &BlobId, t: &Tid) -> Result<()> {
        self.cx.engine.freed_done(&[(*t, *b)]).local()
    }
    fn forgettable(&mut self, c: &CommitId) -> Result<Option<bool>> {
        Ok(self.cx.engine.held_fate(c).local()?.map(|f| f.forgettable))
    }
    fn known_under(&mut self, c: &CommitId, at: &BTreeSet<Unit>) -> Result<BTreeSet<(Unit, BodyId)>> {
        let mut out = BTreeSet::new();
        for b in self.cx.engine.commit_blobs(c).local()?.iter() {
            let mut ids = at.clone();
            ids.extend(self.cx.store.naming(b)?);
            ids.extend(self.cx.store.tombstoned_under(b)?);
            out.extend(ids.into_iter().filter_map(|s| Some((s, self.cx.engine.blob_body(b)?))));
        }
        Ok(out)
    }
    fn covered_drops(&mut self, c: &CommitId) -> Result<Vec<(Tid, osis_base::Ak)>> {
        Ok(self.cx.engine.held_fate(c).local()?.map(|f| f.drops.to_vec()).unwrap_or_default())
    }
    fn drop_body(&mut self, c: &CommitId, t: &Tid, ak: &osis_base::Ak) -> Result<()> {
        // refused while no held valid snapshot covers it or the drop does not stand yet: kept
        self.cx.engine.drop_body(c, t, ak).isolate()?;
        Ok(())
    }
    fn forget_commits(&mut self, cs: &[CommitId]) -> Result<()> {
        self.cx.engine.forget_commits(cs).local()
    }
}

/// The key of body `c`'s stand rows (`Store::stand`): its commit ID, when its deltas end (0: never), and
/// whether it is the header alone.
fn stand_key(c: &BodyId) -> Vec<u8> {
    [&c.commit.0[..], &c.ends.map_or(0, |t| t.0).to_be_bytes(), &[u8::from(c.header)]].concat()
}

/// A peer's Delete on `conn` (spec/sync-store.md §6 Delete), each item judged by the grants held here
/// (`Engine::may_delete`) and answered.
pub(super) fn take_delete(cx: &mut Cx, sessions: &mut Sessions, opens: &Opens, conn: ConnId, id: RequestId, unit: &crate::types::UnitName, items: &[DeleteItem]) -> Result<()> {
    let at = sessions.get(conn).and_then(|x| Some((*x.binding()?, x.dialer)));
    let s = cx.store.unit_named(unit).filter(|s| opens.agreed(conn) && opens.member(conn, s).is_some());
    let codes = match s {
        None => vec![Code::UNKNOWN_UNIT; items.len()],
        Some(s) => {
            let engine = &*cx.engine;
            let signed = |d: &DeleteItem| at.zip(engine.keys_named(&d.by)).is_some_and(|((b, listener), keys)| d.verify(&keys, &s.name(), &b.said(listener, &d.by)).is_ok());
            cx.store.take_delete(&s, items, &mut |d, stamp| s.tid().is_some_and(|t| engine.may_delete(&t, &d.by, stamp.map(|x| &*x.by))) && signed(d))?
        }
    };
    if let Some(x) = sessions.get_mut(conn) {
        x.answer(id, Msg::Status { id, codes });
    }
    Ok(())
}
