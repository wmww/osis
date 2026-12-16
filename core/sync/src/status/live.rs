//! The product's ground: the engine's facade, the store, opens, streams, read and unread.

use super::{Ground, Net};
use crate::types::FromEngine;
use crate::types::Unit;
use crate::opens::Opens;
use crate::read::{Read, Verdict};
use crate::store::Source;
use crate::streams::Streams;
use crate::types::{ConnId, Cx, Position, RecordId, Result};
use crate::unread::Unread;
use osis_base::{BlobId, CommitId, Time};
use osis_store::Shred;
use osis_engine::sync::{BodyId, SyncSet};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What status reads when asked: streams' caught up, full and refusals, unread's stranded.
#[derive(Clone, Copy)]
pub struct NetView<'a> {
    pub streams: &'a Streams,
    pub unread: &'a Unread,
}

impl Net for NetView<'_> {
    fn caught_since(&self, conn: ConnId, s: &Unit) -> Option<u64> {
        self.streams.caught_since(conn, s)
    }
    fn pull_seq(&self) -> u64 {
        self.streams.pull_seq()
    }
    fn full(&self, conn: ConnId, s: &Unit) -> bool {
        self.streams.known().full(conn, s)
    }
    fn refusing(&self, at: Source, s: &Unit) -> bool {
        self.streams.known().refusing(at, s)
    }
    fn stranded(&self, s: &Unit) -> bool {
        self.unread.stranded(s)
    }
}

/// The sync store's rows `Z/p/ s`: the wall time a pass of S under way began (8 bytes).
const BEGUN: &[u8] = b"Z/p/";

pub struct Live<'a, 'b> {
    pub cx: &'a mut Cx<'b>,
    pub opens: &'a Opens,
    pub streams: &'a Streams,
    pub read: &'a Read,
    pub unread: &'a Unread,
    pub leave: &'a crate::leave::Leave,
    pub reports: &'a crate::stranded::Reports,
}

impl Live<'_, '_> {
    fn net(&self) -> NetView<'_> {
        NetView { streams: self.streams, unread: self.unread }
    }
}

impl Net for Live<'_, '_> {
    fn caught_since(&self, conn: ConnId, s: &Unit) -> Option<u64> {
        self.net().caught_since(conn, s)
    }
    fn pull_seq(&self) -> u64 {
        self.net().pull_seq()
    }
    fn full(&self, conn: ConnId, s: &Unit) -> bool {
        self.net().full(conn, s)
    }
    fn refusing(&self, at: Source, s: &Unit) -> bool {
        self.net().refusing(at, s)
    }
    fn stranded(&self, s: &Unit) -> bool {
        self.net().stranded(s)
    }
}

impl Ground for Live<'_, '_> {
    fn mono(&self) -> osis_base::Mono {
        self.cx.mono
    }
    fn now(&self) -> Time {
        self.cx.now
    }
    fn passes_begun(&mut self) -> Result<BTreeMap<Unit, Time>> {
        let rows = self.cx.store.with_read(|t| t.scan_local(BEGUN, b"", usize::MAX))?;
        let mut out = BTreeMap::new();
        for (k, v) in rows {
            let s = k.get(BEGUN.len()..).and_then(Unit::from_bytes);
            let at = v.as_slice().try_into().ok().map(u64::from_be_bytes).map(Time);
            let (Some(s), Some(at)) = (s, at) else { return Err(crate::types::Error::Store(osis_store::Error::Corrupt("status pass start row"))) };
            out.insert(s, at);
        }
        Ok(out)
    }
    fn set_pass_begun(&mut self, s: &Unit, at: Option<Time>) -> Result<()> {
        let key = [BEGUN, &s.to_bytes()].concat();
        self.cx.store.with_tx(|t| match at {
            Some(at) => t.put_local(&key, &at.0.to_be_bytes(), Shred::No),
            None => t.remove_local(&key, Shred::No).map(drop),
        })
    }
    fn syncs(&mut self) -> Arc<SyncSet> {
        Arc::new(SyncSet { ids: self.cx.store.syncs(), ..SyncSet::default() })
    }
    fn stamped(&mut self, s: &Unit) -> Result<Vec<BlobId>> {
        Ok(self.cx.store.entries(s)?.into_iter().filter(|e| e.stamp.is_some()).map(|e| e.blob).collect())
    }
    fn knows(&self, at: Source, conn: ConnId, s: &Unit, b: &BlobId) -> bool {
        self.streams.knows(at, Some(conn), s, b)
    }
    fn lacks(&mut self, at: Source, s: &Unit, b: &BlobId) -> Result<bool> {
        // the connection is read only for an entry the record's rows do not show
        let known = self.streams.known();
        if known.knows(at, s, b) || self.cx.store.seen_deleted(at, s, b)? {
            return Ok(false);
        }
        Ok(!self.opens.conn_of(at).is_some_and(|c| Source::Conn(c) != at && known.knows(Source::Conn(c), s, b)))
    }
    fn reported(&self, conn: ConnId, s: &Unit) -> Option<Position> {
        self.opens.reported_at(conn, s).map(|(p, _)| *p)
    }
    fn outdated(&self, conn: ConnId, s: &Unit) -> bool {
        self.opens.member(conn, s).is_some_and(|m| m.outdated.is_some())
    }
    fn records_holding(&mut self, s: &Unit) -> Result<BTreeSet<RecordId>> {
        self.opens.records_holding(self.cx.store, s)
    }
    fn own_commits(&mut self, s: &Unit) -> Result<Arc<BTreeSet<CommitId>>> {
        self.cx.engine.own_commits(s).local()
    }
    fn own_feed(&mut self) -> osis_engine::sync::OwnFeed {
        self.cx.engine.own_feed()
    }
    fn follow_own(&mut self) -> Result<()> {
        self.cx.engine.follow_own().local()
    }
    fn own_has(&mut self, s: &Unit, c: &CommitId) -> bool {
        self.cx.engine.own_has(s, c)
    }
    fn self_removals(&mut self) -> Arc<BTreeSet<CommitId>> {
        self.cx.engine.waiting_removals()
    }
    fn bodies(&mut self, s: &Unit, c: &CommitId) -> Result<Vec<BodyId>> {
        Ok(self.cx.engine.unit_bodies(s, c).local()?.iter().map(|(id, _)| *id).filter(|id| id.on.is_none()).collect())
    }
    fn verdict(&self, s: &Unit, c: &BodyId) -> Option<Verdict> {
        self.read.verdict(s, c)
    }
    fn body_entries(&mut self, s: &Unit, c: &BodyId) -> Result<Vec<BlobId>> {
        let mut out = Vec::new();
        for b in self.cx.engine.commit_blobs(&c.commit).local()?.iter() {
            if self.cx.store.entry(s, b)?.is_some() && self.cx.engine.blob_of(b).is_some_and(|o| o.ends == c.ends) {
                out.push(*b);
            }
        }
        Ok(out)
    }
    fn other_bodies(&mut self, s: &Unit, c: &BodyId) -> Result<Vec<BlobId>> {
        let mut out = Vec::new();
        for b in self.cx.engine.commit_blobs(&c.commit).local()?.iter() {
            if self.cx.store.entry(s, b)?.is_none() && self.cx.engine.blob_of(b).is_some_and(|o| o.ends == c.ends) && self.cx.engine.holds_body(s, b).local()? {
                out.push(*b);
            }
        }
        Ok(out)
    }
    fn first_logged(&mut self, s: &Unit, b: &BlobId) -> Result<Option<Position>> {
        self.cx.store.first_logged(s, b)
    }
    fn elsewhere(&mut self, s: &Unit, b: &BlobId) -> Result<bool> {
        self.cx.store.elsewhere(s, b)
    }
    fn set_elsewhere(&mut self, s: &Unit, b: &BlobId) -> Result<()> {
        self.cx.store.set_elsewhere(s, b)
    }
    fn waited(&mut self, s: &Unit, own: bool) -> Result<bool> {
        self.opens.waited(self.cx.engine, self.cx.store, s, own)
    }
    fn leavers_waited(&mut self, s: &Unit, holding: &std::collections::BTreeSet<ConnId>) -> Result<bool> {
        self.opens.leavers_waited(self.cx.engine, self.cx.store, s, holding)
    }
    fn others_hold(&mut self, s: &Unit, c: &CommitId) -> bool {
        s.is_kept() || self.cx.engine.role_commit(c) || self.cx.engine.others_may_read(&s.tid)
    }
    fn counts_for(&mut self, c: &CommitId, node: Option<osis_base::Tid>) -> bool {
        self.cx.engine.counts_for_leave(c, node.as_ref())
    }
    fn removal_done(&mut self, c: &CommitId) -> Result<()> {
        self.cx.engine.removal_done(c).local()
    }
    fn pass_wanted(&mut self, s: &Unit) -> Result<Option<u64>> {
        self.cx.engine.pass_wanted(s).local()
    }
    fn module_passes(&mut self) -> Arc<BTreeMap<Unit, u64>> {
        Arc::new(self.read.passes_wanted())
    }
    fn leave_passes(&mut self) -> Arc<BTreeMap<Unit, u64>> {
        Arc::new(self.leave.passes_wanted())
    }
    fn stranding(&mut self, s: &Unit) -> Result<Option<Arc<osis_engine::sync::Stranding>>> {
        Ok(self.cx.engine.stranded(s).local()?.map(Arc::new))
    }
    fn stranded_now(&mut self, s: &Unit, by: &std::collections::BTreeSet<osis_schema::core_types::StrandedBy>) {
        self.cx.engine.notify(osis_engine::Note::stranded(s.tid, by));
    }
    fn begin_pass(&mut self) -> u64 {
        self.cx.engine.begin_pass()
    }
    fn reported_from(&mut self, s: &Unit, st: &osis_engine::sync::Stranding) -> Option<u64> {
        self.reports.reported_from(s, st)
    }
    fn note_complete_pass(&mut self, s: &Unit, began: u64) -> Result<()> {
        self.cx.engine.note_complete_pass(s, began).local()?;
        // what a complete pass's end decides (spec/keys.md §14 Complete pass): the
        // engine re-seals, adds history and makes S's thing's owed rotations once every unit
        // of it had one
        // a refusal (a holder's keys as a peer sent them) is that upkeep's alone: the next complete
        // pass runs it again
        if let Some(t) = self.cx.engine.unit_thing(s).local()? {
            self.cx.engine.upkeep(&t).isolate()?;
        }
        Ok(())
    }
    fn passes_in_flight(&mut self, at: &BTreeSet<u64>) -> Result<()> {
        self.cx.engine.passes_in_flight(at).local()
    }
}
