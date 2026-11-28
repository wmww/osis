//! The product's ground: the engine's facade, the store, the sources of each S (opens' records in
//! memory holding it) and streams' `known` (notes/sync-read.md, The ground in a node). A call
//! failing in the middle of a settle fails the node's step, closing every connection.

use super::{Ask, Why};
use super::ground::{BlobInfo, CertBlobsMissing, SyncCutsDue, Facts, Ground, PieceAt, Seen, SrcView, StepReady};
use osis_engine::sync::PieceLink;
use osis_blob::StepId;
use crate::opens::Opens;
use crate::session::{RequestId, Sessions, To};
use crate::store::{Source, Stand};
use crate::status::{NetView, Status};
use crate::streams::Streams;
use crate::unread::Unread;
use crate::types::{ConnId, Cx, Entry, Result};
use osis_base::memo::{Cutoff, Feed};
use osis_base::{BlobId, CommitId, SyncId, Tid, Time};
use osis_crypto::SigningSecret;
use osis_engine::sync::{BodyId, BodyMeta, HeldBlob, Loss, MustNot, ReadCredentials, Strip};
use osis_blob::{Class, DeleteItem};
use osis_proto::Msg;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Read's cursors over the rows other modules write: streams' `known` and opens' sources.
#[derive(Clone, Default)]
pub struct Feeds {
    known: Option<Feed<crate::streams::KnownRow>>,
    sources: Option<Feed<(SyncId, Source)>>,
    freed: Option<Feed<(BlobId, Tid)>>,
    /// The own store's entries, the blobs coming to name a commit and the commits coming to be
    /// held (`entries_added`).
    entries: Option<EntryFeeds>,
    syncs: Option<Feed<SyncId>>,
    blobs: BlobsAt,
    stamp_keys: StampKeys,
}

/// Per judged (S, body), the blobs of the body (`Engine::blob_body`) S has an entry, a tombstone
/// or a source's presence of (`Live::blobs_at`): a row each, so a blob of the commit coming under
/// another sync ID (a copy sealed or opened there) moves no judgement at S.
#[derive(Clone)]
struct BlobsAt(Cutoff<(SyncId, BodyId), Arc<Vec<BlobId>>>);

impl Default for BlobsAt {
    fn default() -> Self {
        BlobsAt(Cutoff::new("read: blobs at S"))
    }
}

/// Per S, the key of `stamp_key` (`Live::stamp_vk`): a row each, so a head move moves the
/// judgements of S only where the key this node stamps under moved (never a reader's, which
/// holds no write key at either head).
#[derive(Clone)]
struct StampKeys(Cutoff<SyncId, Option<osis_crypto::VerifyingKey>>);

impl Default for StampKeys {
    fn default() -> Self {
        StampKeys(Cutoff::new("read: stamp keys"))
    }
}

/// `Feeds::entries`: the store's entries, blobs opened or sealed, commits held.
type EntryFeeds = (Feed<(SyncId, BlobId)>, Feed<BlobId>, Feed<CommitId>);

pub struct Live<'a, 'b> {
    pub cx: &'a mut Cx<'b>,
    pub sessions: &'a mut Sessions,
    pub opens: &'a Opens,
    pub streams: &'a Streams,
    pub status: &'a Status,
    pub unread: &'a Unread,
    /// The engine's commits held, followed from read's first settle.
    pub commits: &'a mut Option<Feed<CommitId>>,
    pub feeds: &'a mut Feeds,
    /// Entries to fetch again and bodies to ask for by ID, per connection (`Act::Fetch`,
    /// `Act::Want`): the driver hands them to streams.
    pub fetches: &'a mut Vec<(ConnId, SyncId, Ask)>,
    /// Entries given a source as deposits (`Act::Deposit`): the driver hands them to inbox.
    pub gives: &'a mut Vec<super::Give>,
}


/// The write key of the head S's store serves, where this node holds it (established): what it
/// stamps under. The served head, not the one `sync.0` records: the store's stream names a head
/// (its head event) before any stamp under it, so a reader that holds the step's commit before
/// it applies the stamp knows the key.
fn stamp_key(cx: &mut Cx, s: &SyncId) -> Result<Option<SigningSecret>> {
    let Some(head) = cx.store.head_id(s)? else { return Ok(None) };
    Ok(cx.engine.step_write_key(s, &head)?)
}

/// The entry this node logs of its own under `s`: stamped where it writes S's served head, else
/// deposited; `role`: as a role entry (spec/sync-ids.md §6 Role entries; `Engine::role_commit`
/// of its commit, a record or list blob always).
fn own_entry(cx: &mut Cx, s: &SyncId, blob: BlobId, wrap: crate::types::Wrap, class: Class, role: bool) -> Result<Entry> {
    let stamp = stamp_key(cx, s)?.map(|w| osis_blob::sign_stamp(&w, s, &blob, &wrap, role));
    Ok(Entry { blob, wrap, stamp, deposited: stamp.is_none(), own: true, role, class, expires: None })
}

impl Live<'_, '_> {
    /// Logs a blob's claim pages `pages` under S before the blob (spec/wire.md §5 Claim pages),
    /// each as its own entry with a filler wrap, of the blob's class and role: a page held under S
    /// becomes own, else logged from the bytes given or held here (none: left out, its holders'
    /// entries in it not served from here).
    fn log_pages(&mut self, s: &SyncId, pages: Vec<(BlobId, Option<Vec<u8>>)>, class: Class, role: bool) -> Result<()> {
        for (p, bytes) in pages {
            if let Some(e) = self.cx.store.entry(s, &p)? {
                if !e.own {
                    self.cx.store.log(s, Entry { own: true, ..e }, None, None)?;
                    self.cx.store.uncharge(s, &p)?;
                }
                continue;
            }
            let bytes = match bytes {
                Some(b) => Some(b),
                None => crate::store::blob_bytes(self.cx.engine, self.cx.store, &p)?,
            };
            let Some(bytes) = bytes else { continue };
            let wrap = osis_crypto::filler_wrap(&mut *self.cx.rng);
            let e = own_entry(self.cx, s, p, wrap, class, role)?;
            self.cx.store.log(s, e, Some(bytes), None)?;
        }
        Ok(())
    }

    /// Of `at`, the read sync IDs whose own store holds an entry of blob `b` (all of them when
    /// `None`), each with the body `b` is of there where this node holds its commit
    /// (`entries_added`).
    fn entries_of(&mut self, b: &BlobId, at: Option<SyncId>, out: &mut Vec<(SyncId, BodyId)>) -> Result<()> {
        let Some(c) = self.cx.engine.blob_commit(b) else { return Ok(()) };
        if !self.cx.engine.holds_commit(&c) {
            return Ok(());
        }
        let ids = match at {
            Some(s) if self.cx.store.entry(&s, b)?.is_some() => vec![s],
            Some(_) => Vec::new(),
            None => self.cx.store.naming(b)?,
        };
        for s in ids {
            if self.cx.store.holding(&s).is_some_and(osis_engine::sync::Holding::opens)
                && let Some(id) = self.cx.engine.blob_body(&s, b)?
            {
                out.push((s, id));
            }
        }
        Ok(())
    }

    /// S's things, as this node syncs S.
    fn things(&mut self, s: &SyncId) -> std::collections::BTreeSet<Tid> {
        self.cx.store.synced(s).map(|(t, _)| t).unwrap_or_default()
    }

    /// Entry `e` of S is stamped as this node logs it now: under its served head's write key
    /// where it holds it (`stamp_key`, the key `own_entry` and `restamp` sign with, so a
    /// restamped entry stands at once), any entry anywhere else.
    fn under_head(&mut self, s: &SyncId, e: &Entry) -> Result<bool> {
        let Some(w) = self.stamp_vk(s)? else { return Ok(true) };
        Ok(e.stamp.is_some() && self.cx.store.stamp_under(s, &e.blob, &[w])?)
    }

    /// `stamp_key`'s verifying key: a read of S's row alone (`StampKeys`).
    fn stamp_vk(&mut self, s: &SyncId) -> Result<Option<osis_crypto::VerifyingKey>> {
        Cutoff::get_in(self, |l| &l.feeds.stamp_keys.0, s, |l, s| l.derive_stamp_vk(s))
    }

    fn derive_stamp_vk(&mut self, s: &SyncId) -> Result<Option<osis_crypto::VerifyingKey>> {
        Ok(stamp_key(self.cx, s)?.map(|w| w.verifying_key()))
    }

    /// Where an entry of role commit `c` that a recorded step of S waits on is stamped: that
    /// step's parent (`Engine::step_parent`) where this node holds its write key, with that key,
    /// so a source standing there takes it before the step is registered (spec/sync-ids.md §6
    /// Steps). `None`: anything else, stamped under the served head.
    fn pinned(&mut self, s: &SyncId, id: &BodyId) -> Result<Option<(osis_blob::Step, osis_crypto::SigningSecret)>> {
        if !self.cx.engine.read_facts(s, id)?.role {
            return Ok(None);
        }
        let Some(p) = self.cx.engine.step_parent(s, &id.commit)? else { return Ok(None) };
        Ok(self.cx.engine.step_write_key(s, &p.id())?.map(|w| (p, w)))
    }

    /// `c`'s body under `s` as a fresh encryption (logging again, a body with no held
    /// encryption): `Engine::seal_body` given every blob of `c` the store holds bytes of, each
    /// with an entry's wrap, tombstoned under `s` or not (spec/crypto.md §5 Passing on: what
    /// this node may not encrypt under an epoch of its choosing goes as the section it came in).
    /// The only place read makes a fresh encryption of a body.
    fn fresh(&mut self, s: &SyncId, c: &BodyId) -> Result<Option<(osis_engine::sync_ids::Sealed, crate::types::Wrap)>> {
        let mut held = Vec::new();
        for (b, x, e) in self.held_blobs(&c.commit)? {
            let Some(bytes) = crate::store::blob_bytes(self.cx.engine, self.cx.store, &b)? else { continue };
            held.push(HeldBlob { sync_id: x, wrap: e.wrap, bytes });
        }
        Ok(self.cx.engine.seal_body(s, c, &held, self.cx.rng)?)
    }

    /// Body `c`'s blobs (`body_blobs`) that S has an entry or a tombstone of, or a source of S
    /// shows (`BlobsAt`), in `commit_blobs` order: a read of that row alone.
    fn blobs_at(&mut self, s: &SyncId, c: &BodyId) -> Result<Arc<Vec<BlobId>>> {
        Cutoff::get_in(self, |l| &l.feeds.blobs.0, &(*s, *c), |l, (s, c)| l.derive_blobs_at(s, c))
    }

    fn derive_blobs_at(&mut self, s: &SyncId, c: &BodyId) -> Result<Arc<Vec<BlobId>>> {
        let mut out = Vec::new();
        for b in self.body_blobs(s, c)? {
            if self.cx.store.entry(s, &b)?.is_some() || self.cx.store.tombstone(s, &b)?.is_some() || self.streams.known().present(s, &b) {
                out.push(b);
            }
        }
        Ok(Arc::new(out))
    }

    /// The blobs of `c`'s commit opened or sealed here that are of body `c` under S
    /// (`Engine::blob_body`), in `commit_blobs` order.
    fn body_blobs(&mut self, s: &SyncId, c: &BodyId) -> Result<Vec<BlobId>> {
        let mut out = Vec::new();
        for b in self.cx.engine.commit_blobs(&c.commit)?.iter() {
            if self.cx.engine.blob_body(s, b)? == Some(*c) {
                out.push(*b);
            }
        }
        Ok(out)
    }

    /// The sync IDs with an entry of blob `b` that carry the body it is of there
    /// (`Engine::blob_body`, `Engine::sync_body`), in order.
    fn body_ids_naming(&mut self, b: &BlobId) -> Result<Vec<SyncId>> {
        let mut out = Vec::new();
        for x in self.cx.store.naming(b)? {
            if let Some(id) = self.cx.engine.blob_body(&x, b)?
                && self.cx.engine.sync_body(&x, &id)?.is_some()
            {
                out.push(x);
            }
        }
        Ok(out)
    }

    /// The blobs of `c` opened or sealed here whose bytes the store holds, each with an entry
    /// naming it under a sync ID read here that carries a body of `c` (so its wrap opens here):
    /// what a fresh encryption carries and a verbatim log passes on, and so what
    /// `Engine::may_log` reads (one truth: what this node may log is what it can).
    fn held_blobs(&mut self, c: &CommitId) -> Result<Vec<(BlobId, SyncId, Entry)>> {
        let mut out = Vec::new();
        for b in self.cx.engine.commit_blobs(c)?.iter() {
            // the entry first: its row moves when the bytes arrive, so a reader follows them; a
            // sync ID's body asked per sync ID naming the blob, never every sync ID's
            let mut found = None;
            for x in self.body_ids_naming(b)? {
                if let Some(e) = self.cx.store.entry(&x, b).ok().flatten() {
                    found = Some((x, e));
                    break;
                }
            }
            let Some((x, e)) = found else { continue };
            if self.cx.store.blob_len(b)?.is_none() {
                continue;
            }
            out.push((*b, x, e));
        }
        Ok(out)
    }
}

impl Ground for Live<'_, '_> {
    fn commits_added(&mut self) -> Vec<CommitId> {
        // the feeds start with the first settle: what each covers before is judged then
        if self.feeds.sources.is_none() {
            self.feeds.sources = Some(self.opens.sources_feed());
            self.feeds.syncs = Some(self.cx.store.syncs_feed());
        }
        match self.commits.as_mut() {
            Some(f) => f.added(),
            None => {
                *self.commits = Some(self.cx.engine.commit_feed());
                self.cx.engine.commit_ids()
            }
        }
    }
    fn place(&mut self) -> u64 {
        self.cx.engine.pass_place()
    }
    fn passed(&mut self, s: &SyncId, since: u64) -> bool {
        self.status.passed_since(s, since)
    }
    fn unlog(&mut self, s: &SyncId, b: &BlobId) -> Result<()> {
        self.cx.store.unlog_entry(s, b)?;
        Ok(())
    }
    fn entries_added(&mut self) -> Result<Vec<(SyncId, BodyId)>> {
        let mut out = Vec::new();
        let Some((entries, blobs, commits)) = self.feeds.entries.as_mut() else {
            // a start: every entry of every held commit
            self.feeds.entries = Some((self.cx.store.entry_feed(), self.cx.engine.blob_feed(), self.cx.engine.commit_feed()));
            for c in self.cx.engine.commit_ids() {
                for b in self.cx.engine.commit_blobs(&c)?.iter() {
                    self.entries_of(b, None, &mut out)?;
                }
            }
            return Ok(out);
        };
        let (entries, blobs, commits) = (entries.added(), blobs.added(), commits.added());
        for (s, b) in entries {
            self.entries_of(&b, Some(s), &mut out)?;
        }
        for b in blobs {
            self.entries_of(&b, None, &mut out)?;
        }
        for c in commits {
            for b in self.cx.engine.commit_blobs(&c)?.iter() {
                self.entries_of(b, None, &mut out)?;
            }
        }
        Ok(out)
    }
    fn bodies(&mut self, c: &CommitId) -> Result<Arc<osis_engine::sync::Bodies>> {
        Ok(self.cx.engine.sync_bodies(c)?)
    }
    fn facts(&mut self, s: &SyncId, c: &BodyId) -> Result<Facts> {
        let f = self.cx.engine.read_facts(s, c)?;
        let must_not = f.must_not.map(|m| match m {
            MustNot::Purged => Why::Purged,
        });
        Ok(Facts { body: f.body, must_not, own: f.own, repair_fresh: f.repair_fresh, role: f.role, later_unheld: f.later_unheld, missing: f.missing })
    }
    fn carriers(&mut self, s: &SyncId, c: &BodyId) -> Result<Vec<BTreeSet<CommitId>>> {
        Ok(self.cx.engine.carriers(s, c)?)
    }
    fn unfollow_facts(&mut self, s: &SyncId, c: &BodyId) {
        self.cx.engine.unfollow_facts(s, c);
        self.feeds.blobs.0.unfollow(&(*s, *c));
    }
    fn refresh(&mut self) -> Result<()> {
        Cutoff::refresh_in(self, |l| &l.feeds.blobs.0, |l, (s, c)| l.derive_blobs_at(s, c))?;
        Cutoff::refresh_in(self, |l| &l.feeds.stamp_keys.0, |l, s| l.derive_stamp_vk(s)).map(drop)
    }
    fn unfollow_fate(&mut self, c: &CommitId) {
        self.cx.engine.unfollow_fate(c);
    }
    fn unread(&mut self, s: &SyncId) {
        self.feeds.stamp_keys.0.unfollow(s);
    }
    fn mintings(&mut self, t: &Tid) -> Arc<Vec<osis_engine::retention::Minting>> {
        Arc::new(self.cx.engine.mintings_of(t))
    }
    fn fall_mark(&mut self, _s: &SyncId, c: &BodyId) -> u64 {
        self.cx.engine.body_fall_mark(&c.commit)
    }
    fn credentials(&mut self, s: &SyncId) -> Result<Option<Arc<ReadCredentials>>> {
        Ok(self.cx.engine.read_credentials(s)?)
    }
    fn reads(&mut self, s: &SyncId) -> bool {
        self.cx.store.holding(s).is_some_and(osis_engine::sync::Holding::opens)
    }
    fn holdings_moved(&mut self) -> Vec<SyncId> {
        self.feeds.syncs.as_mut().map(|f| f.added()).unwrap_or_default()
    }
    fn unit_settled(&mut self, s: &SyncId) -> Result<bool> {
        let things = self.things(s);
        for t in &things {
            if !self.cx.engine.unit_settled(t)? {
                return Ok(false);
            }
        }
        Ok(!things.is_empty())
    }
    fn pullable(&mut self, s: &SyncId) -> Result<bool> {
        // a source of S (stamped: moves only as S comes to have one or has none)
        if self.opens.has_sources(s) {
            return Ok(true);
        }
        Ok(self.cx.engine.publishes_dial()?)
    }
    fn first_synced(&mut self, s: &SyncId) -> Result<bool> {
        if self.cx.store.first_synced(s)? {
            return Ok(true);
        }
        // S's thing minted here: nothing to sync first
        let things = self.things(s);
        Ok(things.iter().any(|t| self.cx.engine.minted_here(t)))
    }
    fn may_log(&mut self, s: &SyncId, c: &BodyId) -> Result<bool> {
        // S's own entries first, read by key: what may be logged only grows with the blobs
        // held, so where they do, no other sync ID's entries are read (a commit logged under
        // many sync IDs judges each without the others)
        let mut own = Vec::new();
        for b in self.blobs_at(s, c)?.iter() {
            if self.cx.store.entry(s, b)?.is_some() && self.cx.store.blob_len(b)?.is_some() {
                own.push(*b);
            }
        }
        if !own.is_empty() && self.cx.engine.may_log(s, c, &own)? {
            return Ok(true);
        }
        // nor where every blob of the commit held here logs nothing (S stranded here): whether
        // any other sync ID's entry names one is asked only where it may decide
        let mut bytes = Vec::new();
        for b in self.cx.engine.commit_blobs(&c.commit)?.iter() {
            if self.cx.store.blob_len(b)?.is_some() {
                bytes.push(*b);
            }
        }
        if !self.cx.engine.may_log(s, c, &bytes)? {
            return Ok(false);
        }
        let held: Vec<BlobId> = self.held_blobs(&c.commit)?.into_iter().map(|(b, _, _)| b).collect();
        Ok(self.cx.engine.may_log(s, c, &held)?)
    }
    fn now(&self) -> Time {
        self.cx.now
    }
    fn own(&mut self, s: &SyncId, c: &BodyId) -> Result<Vec<Entry>> {
        let mut out = Vec::new();
        for b in self.blobs_at(s, c)?.iter() {
            out.extend(self.cx.store.entry(s, b)?);
        }
        Ok(out)
    }
    fn stands(&mut self, s: &SyncId, c: &BodyId, e: &Entry) -> Result<bool> {
        // a pinned role commit stands only where it is pinned, whatever the head: an entry under
        // the head (logged as the head moved) is restamped there
        match self.pinned(s, c)? {
            Some((p, _)) => Ok(e.stamp.is_some() && self.cx.store.stamp_under(s, &e.blob, &[p.keys.write])?),
            None => self.under_head(s, e),
        }
    }
    fn holds_body(&mut self, meta: &BodyMeta, b: &BlobId) -> Result<bool> {
        Ok(self.cx.engine.body_held_by(meta, b))
    }
    fn promotion(&mut self, s: &SyncId, c: &BodyId, b: &BlobId) -> Result<crate::inbox::Promotion> {
        // a deposited certificate copy is never stamped in place: a writer holding its parts logs
        // its own (spec/permissions.md §4 Logging certificates)
        if c.on.is_some() {
            return Ok(crate::inbox::Promotion::No);
        }
        crate::inbox::promotion(self.cx.engine, self.cx.store, s, &c.commit, b)
    }
    fn restamp(&mut self, s: &SyncId, b: &BlobId) -> Result<()> {
        let Some(e) = self.cx.store.entry(s, b)? else { return Ok(()) };
        if stamp_key(self.cx, s)?.is_none() {
            return Ok(());
        }
        // a pinned role commit where it is pinned, anything else under the served head
        let mut w = None;
        if let Some(c) = self.cx.engine.blob_body(s, b)? {
            w = self.pinned(s, &c)?.map(|(_, w)| w);
        }
        let Some(w) = w.or(stamp_key(self.cx, s)?) else { return Ok(()) };
        // judged here, whoever logged it first: a pulled entry's row does not say
        let role = self.cx.engine.role_entry(s, b);
        // its claim pages first, under the same key (spec/wire.md §5 Claim pages)
        let mut all = Vec::new();
        for p in self.cx.store.pages_of(s, b)? {
            all.extend(self.cx.store.entry(s, &p)?.map(|e| (p, e)));
        }
        all.push((*b, e));
        for (x, e) in all {
            let stamp = osis_blob::sign_stamp(&w, s, &x, &e.wrap, role);
            let own = e.own;
            self.cx.store.log(s, Entry { stamp: Some(stamp), deposited: false, own: true, role, ..e }, None, None)?;
            if !own {
                self.cx.store.uncharge(s, &x)?;
            }
        }
        Ok(())
    }
    fn own_tombstones(&mut self, s: &SyncId, c: &BodyId) -> Result<Vec<BlobId>> {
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
    fn loses(&mut self, s: &SyncId, b: &BlobId, o: &BlobId, stands: (bool, bool)) -> Result<Option<Loss>> {
        Ok(self.cx.engine.blob_loses(s, b, o, stands)?)
    }
    fn gives_missing(&mut self, b: &BlobId) -> bool {
        self.cx.engine.blob_gives_missing(b)
    }
    fn neither(&mut self, s: &SyncId, c: &BodyId, there: &BTreeSet<BlobId>) -> Result<bool> {
        Ok(self.cx.engine.neither(s, c, there)?)
    }
    fn sources(&mut self, s: &SyncId) -> Arc<Vec<SrcView>> {
        let mut out = Vec::new();
        for at in self.opens.sources_of(s) {
            out.extend(self.source(s, &at));
        }
        Arc::new(out)
    }
    fn reached(&mut self, s: &SyncId) -> Vec<Source> {
        self.opens.sources_of(s)
    }
    fn source(&mut self, s: &SyncId, at: &Source) -> Option<SrcView> {
        let store = self.opens.member_at(*at, s)?.class == crate::types::SourceClass::Store;
        Some(SrcView { at: *at, store, head: self.streams.known().head(*at, s), role_unheld: false })
    }
    fn connected(&mut self, at: &Source) -> Option<ConnId> {
        self.opens.agreed_on(*at)
    }
    fn told_full(&mut self, conn: ConnId, s: &SyncId) -> bool {
        self.streams.known().full(conn, s)
    }
    fn holds(&mut self, c: &CommitId) -> bool {
        self.cx.engine.holds_commit(c)
    }
    fn kept_at(&mut self, s: &SyncId, at: &Source) -> bool {
        self.streams.known().kept(*at, s)
    }
    fn head_at(&mut self, s: &SyncId, at: &Source) -> Option<StepId> {
        self.streams.known().head(*at, s)
    }
    fn shown_at(&mut self, s: &SyncId, c: &BodyId) -> Result<BTreeSet<Source>> {
        let known = self.streams.known();
        Ok(self.body_blobs(s, c)?.iter().flat_map(|b| known.shown_at(s, b)).collect())
    }
    fn sources_added(&mut self) -> Vec<(SyncId, Source)> {
        self.feeds.sources.as_mut().map(|f| f.added()).unwrap_or_default()
    }
    fn seen_added(&mut self) -> Result<Vec<(Source, SyncId, BodyId)>> {
        let mut out = Vec::new();
        let rows = match self.feeds.known.as_mut() {
            Some(f) => f.added(),
            // a start: every row each source showed, present or deleted
            None => {
                self.feeds.known = Some(self.streams.known().feed());
                let mut rows = self.streams.known().rows_all()?;
                rows.extend(self.cx.store.deletes_seen_all()?);
                rows
            }
        };
        // a blob this node never opened or sealed names no commit here: it is pulled, and its
        // commit known, once opened
        for (at, s, b) in rows {
            if let Some(c) = self.cx.engine.blob_body(&s, &b)? {
                out.push((at, s, c));
            }
        }
        Ok(out)
    }
    fn present_anywhere(&mut self, s: &SyncId, c: &BodyId) -> Result<bool> {
        let blobs = self.blobs_at(s, c)?;
        let known = self.streams.known();
        Ok(blobs.iter().any(|b| known.present(s, b)))
    }
    fn seen(&mut self, at: &Source, s: &SyncId, c: &BodyId) -> Result<Seen> {
        let mut seen = Seen::default();
        for b in self.body_blobs(s, c)? {
            if self.streams.known().knows(*at, s, &b) {
                seen.present.insert(b);
            } else if self.cx.store.seen_deleted(*at, s, &b)? {
                seen.deleted.insert(b);
            }
        }
        Ok(seen)
    }
    fn heard_out(&mut self, s: &SyncId) -> Result<bool> {
        self.status.heard_out_or_alone(self.opens, self.cx.engine, self.cx.store, s, &NetView { streams: self.streams, unread: self.unread })
    }
    fn stand(&mut self, at: &Source, s: &SyncId, c: &BodyId) -> Result<Option<Stand>> {
        self.cx.store.stand(*at, s, &stand_key(c))
    }
    fn ts(&mut self, c: &CommitId) -> Option<osis_base::Ts> {
        self.cx.engine.commit_ts(c)
    }
    fn log_own(&mut self, s: &SyncId, c: &BodyId, fresh: bool, skip: &[BlobId]) -> Result<Option<BlobId>> {
        let Some(meta) = self.cx.engine.sync_body(s, c)? else { return Ok(None) };
        let class = Class::Durable;
        if !fresh {
            // a held blob of the commit not tombstoned under S, verbatim under a wrap for S: one
            // holding the body (a certificate copy exactly S's cut, spec/permissions.md §4 Copies)
            for b in self.cx.engine.commit_blobs(&c.commit)?.iter() {
                if self.cx.store.tombstone(s, b)?.is_some() || self.cx.store.blob_len(b)?.is_none() || self.cx.engine.blob_gone(b) || skip.contains(b) || (meta.certificate && !self.cx.engine.body_held_by(&meta, b)) {
                    continue;
                }
                for from in &self.body_ids_naming(b)? {
                    // a peer's deposit under S is stamped only as promoted (`Ground::promotion`)
                    let Some(e) = self.cx.store.entry(from, b)?.filter(|e| from != s || !e.deposited || e.own) else { continue };
                    let Some(wrap) = self.cx.engine.rewrap(c, b, from, &e.wrap, s)? else { continue };
                    let role = self.cx.engine.role_commit(&c.commit);
                    let pages: Vec<_> = self.cx.store.pages_of(from, b)?.into_iter().map(|p| (p, None)).collect();
                    self.log_pages(s, pages, e.class, role)?;
                    let e = own_entry(self.cx, s, *b, wrap, e.class, role)?;
                    let code = self.cx.store.log(s, e, None, None)?;
                    return Ok((code == osis_proto::Code::OK).then_some(*b));
                }
            }
        }
        let Some((sealed, wrap)) = self.fresh(s, c)? else { return Ok(None) };
        let role = self.cx.engine.role_commit(&c.commit);
        let pages: Vec<_> = sealed.pages.into_iter().map(|p| (osis_blob::blob_id(&p), Some(p))).collect();
        self.log_pages(s, pages, class, role)?;
        let e = own_entry(self.cx, s, sealed.id, wrap, class, role)?;
        let code = self.cx.store.log(s, e, Some(sealed.blob), None)?;
        Ok((code == osis_proto::Code::OK).then_some(sealed.id))
    }
    fn drop_own(&mut self, s: &SyncId, b: &BlobId, c: &BodyId) -> Result<()> {
        self.cx.store.drop_entry(s, b, c.commit.0.to_vec())?;
        Ok(())
    }
    fn lift(&mut self, s: &SyncId, b: &BlobId) -> Result<()> {
        self.cx.store.lift_tombstone(s, b)?;
        Ok(())
    }
    fn fetch(&mut self, conn: ConnId, s: &SyncId, b: &BlobId) -> Result<()> {
        self.fetches.push((conn, *s, Ask::Entry(*b)));
        Ok(())
    }
    fn want(&mut self, conn: ConnId, s: &SyncId, c: &CommitId) -> Result<()> {
        self.fetches.push((conn, *s, Ask::Body(*c)));
        Ok(())
    }
    fn delete_item(&mut self, s: &SyncId, head: &StepId, b: &BlobId) -> Result<Option<DeleteItem>> {
        let Some(keys) = self.cx.engine.read_credentials(s)?.and_then(|c| c.keys.get(head).cloned()) else { return Ok(None) };
        if keys.delete.is_some() {
            return Ok(delete_item(&keys, s, *b, true, None));
        }
        let basis = match self.cx.engine.blob_delete_basis(b) {
            Some(x) => Some(x),
            None => self.cx.engine.cert_delete_basis(s, b)?,
        };
        Ok(delete_item(&keys, s, *b, false, basis.as_ref()))
    }
    fn delete(&mut self, conn: ConnId, s: &SyncId, head: &StepId, b: &BlobId) -> Result<Option<RequestId>> {
        let Some(item) = self.delete_item(s, head, b)? else { return Ok(None) };
        Ok(self.sessions.get_mut(conn).map(|session| session.request(To::Read, Msg::Delete { id: 0, sync_id: *s, items: vec![item] })))
    }
    fn deposit(&mut self, conn: ConnId, s: &SyncId, _c: &BodyId, head: &StepId, b: &BlobId) -> Result<bool> {
        let Some(e) = self.cx.store.entry(s, b)? else { return Ok(false) };
        if e.deposited {
            return Ok(false);
        }
        let write = self.cx.store.path(s)?.and_then(|p| p.steps.iter().find(|st| st.id() == *head).map(|st| st.keys.write));
        if let Some(w) = write
            && e.stamp.is_some()
            && self.cx.store.stamp_under(s, b, &[w])?
        {
            return Ok(false);
        }
        self.gives.push((conn, *s, *b, *head));
        Ok(true)
    }
    fn set_stand(&mut self, at: &Source, s: &SyncId, c: &BodyId, stand: &Stand) -> Result<()> {
        self.cx.store.set_stand(*at, s, &stand_key(c), Some(stand))
    }
    fn certificate_records(&mut self, s: &SyncId) -> Result<Arc<BTreeSet<Tid>>> {
        Ok(self.cx.engine.certificate_records(s)?)
    }
    fn cert_blobs_missing(&mut self, s: &SyncId) -> Result<CertBlobsMissing> {
        // per rank, the records S carries there (spec/crypto.md §5 Who wraps under what): a
        // record blob counts for the rank its wrap is under, and for nothing where S's records
        // have no such rank
        let ranks = self.cx.engine.record_ranks(s)?;
        let mut out = CertBlobsMissing::default();
        let rows = self.cx.engine.cert_blobs(s);
        let none = BTreeSet::new();
        let carried_at = |b: &BlobId| rows.get(b).and_then(|c| c.under.as_ref()).and_then(|e| ranks.get(e)).unwrap_or(&none);
        // every certificate blob noted counts, whoever sealed it, by what it carries of S's at
        // its rank; one loses to another carrying all it carries so, and more, or the same with
        // fewer others, or the same under a lower ID (spec/permissions.md §4 Logging
        // certificates). Ranks hold disjoint records, so a blob carrying some loses only to one of
        // its rank, and one carrying none (its rank holds no record of S's any more) to any
        let of: BTreeMap<BlobId, BTreeSet<Tid>> = rows.iter().map(|(b, c)| (*b, c.tids.intersection(carried_at(b)).copied().collect())).collect();
        let at = |b: &BlobId| of.get(b).unwrap_or(&none);
        let all = |b: &BlobId| rows.get(b).map_or(0, |c| c.tids.len());
        let rank = |b: &BlobId| rows.get(b).and_then(|c| c.under);
        let beats = |o: &BlobId, b: &BlobId| o != b && at(o).is_superset(at(b)) && (at(o).len(), std::cmp::Reverse(all(o)), std::cmp::Reverse(*o)) > (at(b).len(), std::cmp::Reverse(all(b)), std::cmp::Reverse(*b));
        // counted: held in the own store or shown at a source; noted and neither, its row goes
        let mut held: BTreeMap<BlobId, Entry> = BTreeMap::new();
        let mut counted = BTreeSet::new();
        for b in rows.keys() {
            match self.cx.store.entry(s, b)? {
                Some(e) => {
                    counted.insert(*b);
                    held.insert(*b, e);
                }
                None if self.streams.known().shown(s, b) => drop(counted.insert(*b)),
                None => drop(out.gone.insert(*b)),
            }
        }
        // the own store converges on the winner of every counted blob: one it lacks is fetched
        // where shown, and a held blob leaves only for a held one beating it, so a source showing
        // a winner it never serves leaves the own store no poorer (spec/permissions.md §4)
        let wins = |b: &BlobId, mut among: &mut dyn Iterator<Item = &BlobId>| !at(b).is_empty() && !Iterator::any(&mut among, |o| beats(o, b));
        let mut whole = BTreeSet::new();
        for (b, e) in &held {
            if !wins(b, &mut held.keys()) {
                out.unneeded.insert(*b);
                continue;
            }
            if let Some(r) = rank(b).filter(|r| rows.get(b).is_some_and(|c| Some(&c.tids) == ranks.get(r))) {
                whole.insert(r);
            }
            if !self.under_head(s, e)? {
                out.stale.insert(*b);
            }
        }
        for b in counted.iter().filter(|b| !held.contains_key(b) && wins(b, &mut counted.iter())) {
            out.fetch.extend(self.streams.known().shown_at(s, b).into_iter().map(|at| (at, *b)));
        }
        // nothing can be sealed under S yet (a rotation owed before encrypting): what is missing
        // is told once it can, so the effect acts then
        if ranks.keys().any(|r| !whole.contains(r)) && self.cx.engine.cert_wrap(s)? {
            out.missing = ranks.iter().filter(|(r, _)| !whole.contains(*r)).map(|(_, x)| x.clone()).collect();
        }
        // at a store, each blob shown there losing to another shown there, once this node's
        // view is S's sources' (spec/sync-ids.md §6 Delete); the sources read only where a blob
        // loses to another, so a source joining or leaving moves nothing else
        let loses = rows.keys().any(|b| rows.keys().any(|o| beats(o, b)));
        let stores: Vec<SrcView> = if loses { self.sources(s).iter().filter(|x| x.store).cloned().collect() } else { Vec::new() };
        let mut deletes = BTreeSet::new();
        for src in &stores {
            let Some(head) = src.head else { continue };
            let shown: Vec<BlobId> = rows.keys().copied().filter(|b| self.blob_shown(&src.at, s, b)).collect();
            for b in &shown {
                if shown.iter().any(|o| beats(o, b)) {
                    deletes.insert((src.at, head, *b));
                }
            }
        }
        if !deletes.is_empty() && self.heard_out(s)? {
            out.deletes = deletes;
        }
        // the harness trace's record-blob line (notes/sync-test-harness.md, Trace)
        osis_base::trace::note(|| {
            let ids = |x: &mut dyn Iterator<Item = &BlobId>| x.map(|b| format!("{b:?}")).collect::<Vec<_>>().join(" ");
            let deletes: Vec<String> = out.deletes.iter().map(|(at, _, b)| format!("{b:?}@{at:?}")).collect();
            format!(
                "record blobs {s:?}: rows [{}] held [{}] shown [{}] unneeded [{}] gone [{}] deletes [{}]",
                ids(&mut rows.keys()),
                ids(&mut held.keys()),
                ids(&mut counted.iter().filter(|b| !held.contains_key(*b))),
                ids(&mut out.unneeded.iter()),
                ids(&mut out.gone.iter()),
                deletes.join(" ")
            )
        });
        Ok(out)
    }
    fn sync_cuts_due(&mut self, s: &SyncId) -> Result<SyncCutsDue> {
        let carried: BTreeSet<[u8; 32]> = self.cx.engine.sync_cuts_carried(s)?.keys().copied().collect();
        let rows = self.cx.engine.sync_cut_rows(s);
        let mut out = SyncCutsDue::default();
        // per content, its log: the lowest blob ID held in the own store (rows in blob order).
        // Keyed by content, so a forged cut never displaces
        // the real one's log
        let mut logs: BTreeMap<[u8; 32], BlobId> = BTreeMap::new();
        for (b, k) in rows.iter() {
            let Some(e) = self.cx.store.entry(s, b)? else { continue };
            if !carried.contains(k) {
                // one carried no more (counted no more, or named no more) leaves the
                // own log; a peer's stays as its stamp or budget keeps it
                if e.own {
                    out.unneeded.insert(*b);
                }
                continue;
            }
            if logs.contains_key(k) {
                out.unneeded.insert(*b);
                continue;
            }
            logs.insert(*k, *b);
            if !self.under_head(s, &e)? {
                out.stale.insert(*b);
            }
        }
        if self.cx.engine.cert_wrap(s)? {
            out.missing = carried.iter().filter(|k| !logs.contains_key(*k)).copied().collect();
        }
        Ok(out)
    }
    fn log_sync_cut(&mut self, s: &SyncId, key: &[u8; 32]) -> Result<()> {
        let Some((blob, bytes, wrap)) = self.cx.engine.seal_sync_cut(s, key, self.cx.rng)? else { return Ok(()) };
        let e = own_entry(self.cx, s, blob, wrap, Class::Durable, true)?;
        self.cx.store.log(s, e, Some(bytes), None)?;
        Ok(())
    }
    fn forget_cert_blobs(&mut self, s: &SyncId, gone: &BTreeSet<osis_base::BlobId>) -> Result<()> {
        for b in gone {
            self.cx.engine.forget_cert_blob(s, b)?;
        }
        Ok(())
    }
    fn step_ready(&mut self, s: &SyncId) -> Result<StepReady> {
        // an endorsement owed is written at once: it registers no epoch (`Engine::endorse_due`)
        let Some(due) = self.cx.engine.due_step(s)? else { return Ok(if self.cx.engine.endorsement_due(s)? { StepReady::Now } else { StepReady::No }) };
        for c in due.needs.iter() {
            let mut logged = false;
            for b in self.cx.engine.commit_blobs(c)?.iter() {
                logged |= self.cx.store.entry(s, b)?.is_some_and(|e| e.stamp.is_some());
            }
            if !logged {
                return Ok(StepReady::No);
            }
        }
        Ok(if due.deposit_only { StepReady::AfterPass } else { StepReady::Now })
    }
    fn issue_step(&mut self, s: &SyncId) -> Result<bool> {
        let stepped = self.cx.engine.issue_due_step(s)?.is_some();
        Ok(self.cx.engine.endorse_due(s)? || stepped)
    }
    fn log_cert_blob(&mut self, s: &SyncId, tids: &BTreeSet<osis_base::Tid>) -> Result<()> {
        let sealed = self.cx.engine.seal_records(s, tids, self.cx.rng)?;
        let Some((blob, bytes, wrap)) = sealed else { return Ok(()) };
        let e = own_entry(self.cx, s, blob, wrap, Class::Durable, true)?;
        self.cx.store.log(s, e, Some(bytes), None)?;
        Ok(())
    }
    fn piece_roots(&mut self, c: &CommitId, parts: &osis_engine::sync::PartSet) -> Result<Arc<Vec<PieceLink>>> {
        Ok(self.cx.engine.piece_roots(c, parts)?)
    }
    fn piece_below(&mut self, p: &PieceLink) -> Result<Option<Arc<Vec<PieceLink>>>> {
        Ok(self.cx.engine.piece_below(p)?)
    }
    fn piece(&mut self, s: &SyncId, b: &BlobId) -> Result<PieceAt> {
        // an own entry stamped under no head this node writes is logged again (stamped in place)
        Ok(match self.cx.store.entry(s, b)? {
            Some(e) if e.own && self.under_head(s, &e)? => PieceAt::Own,
            Some(_) => PieceAt::Peer,
            None if self.cx.store.tombstone(s, b)?.is_some() => PieceAt::Tombstoned,
            None => PieceAt::Absent,
        })
    }
    fn blob_shown(&mut self, at: &Source, s: &SyncId, b: &BlobId) -> bool {
        self.streams.known().knows(*at, s, b)
    }
    fn blob_deleted(&mut self, at: &Source, s: &SyncId, b: &BlobId) -> Result<bool> {
        self.cx.store.seen_deleted(*at, s, b)
    }
    fn log_piece(&mut self, s: &SyncId, b: &BlobId) -> Result<()> {
        if let Some(e) = self.cx.store.entry(s, b)? {
            // stamped in place where this node writes S's head, else a peer's entry of it (its
            // wrap and stamp as they came) becomes own
            if stamp_key(self.cx, s)?.is_some() {
                if !e.own || !self.under_head(s, &e)? {
                    self.restamp(s, b)?;
                }
            } else if !e.own {
                self.cx.store.log(s, Entry { own: true, ..e }, None, None)?;
                self.cx.store.uncharge(s, b)?;
            }
            return Ok(());
        }
        let Some(bytes) = crate::store::blob_bytes(self.cx.engine, self.cx.store, b)? else { return Ok(()) };
        let wrap = osis_crypto::filler_wrap(&mut *self.cx.rng);
        // class and expiry come from the bytes' prefix
        let role = self.cx.engine.role_entry(s, b);
        let e = own_entry(self.cx, s, *b, wrap, Class::Durable, role)?;
        self.cx.store.log(s, e, Some(bytes), None)?;
        Ok(())
    }
    fn take(&mut self, s: &SyncId, b: &BlobId) -> Result<()> {
        let (Some(e), Some(bytes)) = (self.cx.store.entry(s, b)?, crate::store::blob_bytes(self.cx.engine, self.cx.store, b)?) else { return Ok(()) };
        crate::store::open_entry(self.cx.engine, self.cx.store, s, b, &e.wrap, &bytes)?;
        Ok(())
    }
    fn take_piece(&mut self, s: &SyncId, b: &BlobId) -> Result<()> {
        let _ = s;
        if let Some(bytes) = crate::store::blob_bytes(self.cx.engine, self.cx.store, b)? {
            self.cx.engine.take_piece(b, bytes)?;
        }
        Ok(())
    }
    fn repair(&mut self, c: &CommitId, b: &BTreeSet<BlobId>) -> Result<()> {
        let Some(h) = self.cx.engine.header(c) else { return Ok(()) };
        let things: BTreeSet<Tid> = h.aspects.iter().map(|a| a.tid).collect();
        // a rewrite refused (no write here now, a value too large) leaves it: a store failure fails
        match self.cx.engine.relink(b, &things, &mut |_, _| true) {
            Err(e) if osis_base::Classified::class(&e) == osis_base::ErrorClass::Local => Err(e.into()),
            _ => Ok(()),
        }
    }
    fn freed_added(&mut self) -> Vec<(BlobId, Tid)> {
        match self.feeds.freed.as_mut() {
            Some(f) => f.added(),
            None => {
                self.feeds.freed = Some(self.cx.engine.freed_feed());
                self.cx.engine.freed_rows()
            }
        }
    }
    fn freed_link(&mut self, b: &BlobId, t: &Tid) -> bool {
        self.cx.engine.freed_link(b, t).is_some()
    }
    fn carrying(&mut self, t: &Tid) -> Result<BTreeSet<SyncId>> {
        Ok(self.cx.engine.carrying(t)?)
    }
    fn drop_blob(&mut self, s: &SyncId, b: &BlobId) -> Result<()> {
        self.cx.store.drop_entry(s, b, Vec::new())?;
        Ok(())
    }
    fn delete_freed(&mut self, conn: ConnId, s: &SyncId, head: &StepId, b: &BlobId, t: &Tid) -> Result<Option<RequestId>> {
        let Some(f) = self.cx.engine.freed_link(b, t) else { return Ok(None) };
        let Some(keys) = self.cx.engine.read_credentials(s)?.and_then(|c| c.keys.get(head).cloned()) else { return Ok(None) };
        let Some(item) = delete_item(&keys, s, f.link.blob, f.borne, self.cx.engine.freed_delete_basis(&f).as_ref()) else { return Ok(None) };
        Ok(self.sessions.get_mut(conn).map(|session| session.request(To::Read, Msg::Delete { id: 0, sync_id: *s, items: vec![item] })))
    }
    fn freed_done(&mut self, b: &BlobId, t: &Tid) -> Result<()> {
        Ok(self.cx.engine.freed_done(&[(*t, *b)])?)
    }
    fn forgettable(&mut self, c: &CommitId) -> Result<Option<bool>> {
        Ok(self.cx.engine.held_fate(c)?.map(|f| f.forgettable))
    }
    fn known_under(&mut self, c: &CommitId, at: &BTreeSet<SyncId>) -> Result<BTreeSet<(SyncId, BodyId)>> {
        let mut out = BTreeSet::new();
        for b in self.cx.engine.commit_blobs(c)?.iter() {
            let mut ids = at.clone();
            ids.extend(self.cx.store.naming(b)?);
            ids.extend(self.cx.store.tombstoned_under(b)?);
            for s in ids {
                if let Some(id) = self.cx.engine.blob_body(&s, b)? {
                    out.insert((s, id));
                }
            }
        }
        Ok(out)
    }
    fn covered_drops(&mut self, c: &CommitId) -> Result<Vec<(Tid, osis_base::Ak)>> {
        Ok(self.cx.engine.held_fate(c)?.map(|f| f.drops.to_vec()).unwrap_or_default())
    }
    fn drop_body(&mut self, c: &CommitId, t: &Tid, ak: &osis_base::Ak) -> Result<()> {
        Ok(self.cx.engine.drop_body(c, t, ak)?)
    }
    fn forget_commits(&mut self, cs: &[CommitId]) -> Result<()> {
        Ok(self.cx.engine.forget_commits(cs)?)
    }
}

/// The key of body `c`'s stand rows (`Store::stand`): its commit ID, and a certificate copy's
/// thing after it.
fn stand_key(c: &BodyId) -> Vec<u8> {
    let mut k = c.commit.0.to_vec();
    if let Some(x) = &c.on {
        k.extend(x.as_bytes());
    }
    k
}

/// A Delete of blob `b` at a source on head keys `keys` (spec/sync-ids.md §6 Delete): by the
/// head's delete key where held and `by_key` (it deletes every entry there), else by levels over
/// `basis` with the role key they need (`osis_blob::cover_levels`; the sync key only of an
/// established epoch). One rule for every blob a node deletes at a source keeping S unread:
/// commit blobs, freed links and certificate blobs alike.
fn delete_item(keys: &osis_engine::sync_ids::HeadKeys, s: &SyncId, b: BlobId, by_key: bool, basis: Option<&osis_engine::sync::DeleteBasis>) -> Option<DeleteItem> {
    if by_key && let Some(d) = &keys.delete {
        return Some(DeleteItem::sign(d, s, b));
    }
    let basis = basis?;
    let role = |r: osis_crypto::RoleKey| match r {
        osis_crypto::RoleKey::Write => keys.write.clone(),
        osis_crypto::RoleKey::Sync if keys.sync_established => keys.sync.clone(),
        _ => None,
    };
    let dks = osis_blob::cover_levels(&basis.prefix, &basis.blind, &basis.held, |r| role(r).is_some())?;
    let levels: Vec<osis_blob::Level> = dks.iter().map(|x| x.0).collect();
    let key = role(osis_blob::key_for_levels(&levels).ok()?)?;
    DeleteItem::sign_by(&key, &dks, basis.prefix.salt(), &basis.blind, s, b).ok()
}
