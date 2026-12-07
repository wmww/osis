//! Wants per presence row (spec/sync-judgement.md §4 What a source holds, Rows and
//! re-judgement): an entry a source shows that this node neither holds nor tombstoned keeps a
//! charged row with its announcement (`known::Shown`), and its want is a function of that and of
//! what the node holds now (`judge`), followed by key and judged again whenever something it read
//! moves. A want turning take fetches the entry from a connection whose source shows it; a row
//! shown again, a fetch failing at one source, or a
//! connection lost with its fetch places it again. Nothing is fetched at announcement: messages
//! apply at once (`pull`), and what they show is fetched by its want.
//!
//! Invariant: an entry some source shows is either held, tombstoned, refused by its want, under
//! way at one connection, or waiting for a connection showing it (`unplaced`). Inputs: the rows
//! (written only by what the source's stream showed, so a source can make this node judge only
//! what it shows, within its peer budget), the store's entries, tombstones and head, and the
//! engine's secrets and certificate blobs; no peer's word decides beyond its own rows.
//!
//! A row refused for its source's budget marks the source (`Store::row_refused`); the mark is
//! owed once a charged row of that source goes (`Store::rows_freed`) or the digest of what S's
//! wants read moves (`Ground::inputs`, followed per marked S here), so an entry not kept as a row
//! is still judged again: either trigger alone fails (notes/convergence-design.md point 4).

use super::{Ctx, Rank, Streams, known::Row, pull::class};
use crate::types::Unit;
use osis_base::BlobId;
use osis_base::memo::{Effects, Feed};
use osis_engine::sync::Holding;
use osis_proto::Code;
use std::collections::{BTreeMap, BTreeSet};

/// What a node does about an entry it is shown and lacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Want {
    No,
    /// Its bytes are held (under another unit) and the engine does not know the blob: taken with
    /// them (as at its announcement, `pull::stage`, which a start or a failed take may have
    /// passed).
    Take,
    /// Fetched, in this fill-order class (`pull::class`).
    Fetch((u8, u64)),
}

#[derive(Clone)]
pub(super) struct Wants {
    /// Per (S, blob) with a charged row somewhere, its want. Bound: charged rows, each source's
    /// within its peer budget.
    fx: Effects<(Unit, BlobId), Want>,
    /// Presence rows written since the last step (`Known::feed`).
    rows: Feed<Row>,
    /// Keys to place at the next step.
    retry: BTreeSet<(Unit, BlobId)>,
    /// Keys wanting a fetch that no connection up shows: placed again as S joins a connection.
    /// Bound: as `fx`.
    unplaced: BTreeMap<Unit, BTreeSet<BlobId>>,
    /// Per S with a source marked for a refused row, what its wants read beside the rows: the
    /// engine's digest (`Ground::inputs`) and the head the store serves.
    inputs: Effects<Unit, (u64, Option<osis_blob::HeadId>)>,
}

impl std::fmt::Debug for Wants {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wants").field("retry", &self.retry.len()).field("unplaced", &self.unplaced.len()).finish_non_exhaustive()
    }
}

impl Wants {
    /// Wants over `rows` from now on, and over `charged` (what a start finds charged).
    pub(super) fn new(rows: Feed<Row>, charged: BTreeSet<(Unit, BlobId)>) -> Wants {
        let mut fx = Effects::new("streams: wants");
        for k in &charged {
            fx.want(*k);
        }
        Wants { fx, rows, retry: charged, unplaced: BTreeMap::new(), inputs: Effects::new("streams: want inputs") }
    }

    /// S's keys that waited for a connection showing them, to place again.
    pub(super) fn joined(&mut self, s: &Unit) {
        if let Some(bs) = self.unplaced.remove(s) {
            self.retry.extend(bs.into_iter().map(|b| (*s, b)));
        }
    }

    /// Entry `b` of S is to be placed again (failed at a source, or its connection went).
    pub(super) fn again(&mut self, s: Unit, b: BlobId) {
        self.retry.insert((s, b));
    }

    /// Entry `b` of S is held now: wanted no more.
    pub(super) fn held(&mut self, s: Unit, b: BlobId) {
        self.fx.unwant(&(s, b));
        self.retry.remove(&(s, b));
        if let Some(bs) = self.unplaced.get_mut(&s) {
            bs.remove(&b);
        }
    }

    /// A row of S was refused at some source: S's inputs are followed while it has marks.
    pub(super) fn marked(&mut self, s: Unit) {
        self.inputs.want(s);
    }
}

/// The want of entry `b` of S, from its charged rows' announcement and what this node holds now.
fn judge(ctx: &mut Ctx, known: &super::Known, s: &Unit, b: &BlobId) -> Want {
    let Some(holding) = ctx.store.holding(s) else { return Want::No };
    if ctx.store.entry(s, b).ok().flatten().is_some() || ctx.store.tombstone(s, b).ok().flatten().is_some() {
        return Want::No;
    }
    // a blob the engine knows (of a commit it holds or judged, or linked) is judged by its
    // commit's body (`read`)
    if ctx.ground.holds(b) {
        return Want::No;
    }
    let Some((_, (wrap, stamp))) = known.charged(s, b).into_iter().next() else { return Want::No };
    if ctx.store.blob_len(b).ok().flatten().is_some() {
        return Want::Take;
    }
    let fetch = |c: Option<(u8, u64)>| c.map_or(Want::No, Want::Fetch);
    match holding {
        // a node keeping S unread takes stamped entries its head's write key verifies, and role
        // entries it opens on their own signature (spec/sync-store.md §6)
        Holding::Unread => {
            let takes = match &stamp {
                Some(st) => ctx.store.stamp_refusal(s, b, &wrap, Some(st)).is_ok_and(|c| c == Code::OK),
                None => ctx.ground.unread_opens(s, b, &wrap),
            };
            if takes { fetch(class(Rank::Unopened, false)) } else { Want::No }
        }
        // a record or list blob opened before counts while a source shows it: a fetch would
        // only open it again
        Holding::Read | Holding::Stub if ctx.ground.counted(s, b) => Want::No,
        Holding::Read | Holding::Stub => fetch(class(ctx.ground.rank(s, b, &wrap), stamp.is_none())),
    }
}

impl Streams {
    /// Wants follow the rows written since and the inputs moved since; each key turned take, and
    /// each due to be placed again, is placed. O(the rows written and the keys whose reads moved).
    pub(super) fn wants_step(&mut self, ctx: &mut Ctx) {
        for (_, s, b) in self.wants.rows.added() {
            let k = (s, b);
            if self.known.charged(&s, &b).is_empty() {
                self.wants.held(s, b);
            } else {
                self.wants.fx.want(k);
                self.wants.retry.insert(k);
            }
        }
        let Streams { wants, known, .. } = self;
        for k in wants.fx.due() {
            // one held now is wanted no more (`Known::settle` tells it too, later in the step)
            if ctx.store.entry(&k.0, &k.1).ok().flatten().is_some() {
                wants.held(k.0, k.1);
                continue;
            }
            if let Some((_, now)) = wants.fx.settle(&k, || judge(ctx, known, &k.0, &k.1))
                && now != Want::No
            {
                wants.retry.insert(k);
            }
        }
        let mut moved = Vec::new();
        for s in wants.inputs.due() {
            if let Some((Some(_), _)) = wants.inputs.settle(&s, || (ctx.ground.inputs(&s), ctx.store.head_id(&s).ok().flatten())) {
                moved.push(s);
            }
            if ctx.store.room_marks(&s).is_ok_and(|m| m.is_empty()) {
                wants.inputs.unwant(&s);
            }
        }
        for s in moved {
            let r = ctx.store.marks_owed(&s);
            self.failed(r);
        }
        let mut placed = BTreeSet::new();
        for k in std::mem::take(&mut self.wants.retry) {
            let v = self.want_of(ctx, k);
            placed.extend(self.place_want(ctx, k, v));
        }
        // fetched once every key is queued, so a Fetch goes in fill order
        for conn in placed {
            self.fetch(ctx, conn);
        }
    }

    /// `k`'s want as it holds now.
    fn want_of(&mut self, ctx: &mut Ctx, k: (Unit, BlobId)) -> Want {
        let Streams { wants, known, .. } = self;
        if !wants.fx.wants(&k) {
            return Want::No;
        }
        if let Some(v) = wants.fx.current(&k) {
            return v;
        }
        match wants.fx.settle(&k, || judge(ctx, known, &k.0, &k.1)) {
            Some((_, v)) => v,
            None => wants.fx.current(&k).unwrap_or(Want::No),
        }
    }

    /// Queues entry `b` of S where a connection's source shows it and has not answered it none,
    /// unless under way already; with none, waits for one (`Wants::joined`). The connection it
    /// was queued on.
    fn place_want(&mut self, ctx: &mut Ctx, (s, b): (Unit, BlobId), v: Want) -> Option<crate::types::ConnId> {
        if v == Want::No || self.pull.values().any(|p| p.has(&s, &b)) {
            return None;
        }
        let shows: Vec<_> = self.holders.get(&s).into_iter().flatten().filter_map(|c| {
            let p = self.pull.get(c)?;
            let src = [p.src, crate::store::Source::Conn(*c)].into_iter().find(|src| self.known.knows(*src, &s, &b))?;
            (!p.failed(&s, &b)).then_some((*c, self.known.announced(src, &s, &b)))
        }).collect();
        let Some((conn, shown)) = shows.into_iter().find(|(_, x)| x.is_some()) else {
            self.wants.unplaced.entry(s).or_default().insert(b);
            return None;
        };
        let (wrap, stamp) = shown?;
        match v {
            Want::Take => {
                if let Some(bytes) = ctx.ground.bytes(ctx.store, &b).ok().flatten() {
                    self.take_body(ctx, conn, s, b, wrap, stamp, &bytes);
                }
                None
            }
            Want::Fetch(c) => {
                self.pull.get_mut(&conn)?.enqueue(c, s, b, Some((wrap, stamp)));
                Some(conn)
            }
            Want::No => None,
        }
    }
}
