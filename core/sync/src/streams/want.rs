//! Wants per presence row (spec/sync-judgement.md §4 What a source holds, Rows and
//! re-judgement): an entry a source shows that this node neither holds nor tombstoned keeps an
//! announced row (`known::Shown`), and its want is a function of that and of
//! what the node holds now (`judge`), followed by key and judged again whenever something it read
//! moves. A want turning take fetches the entry from a connection whose source shows it; a row
//! shown again, a fetch failing at one source, or a
//! connection lost with its fetch places it again. Nothing is fetched at announcement: messages
//! apply at once (`pull`), and what they show is fetched by its want.
//!
//! Invariant: an entry some source shows is either held, tombstoned, refused by its want, under
//! way at one connection, or waiting for a connection showing it (`unplaced`). Inputs: the rows
//! (written only by what the source's stream showed, so a source can make this node judge only
//! what it shows), the store's entries and tombstones, and the engine's keys and rosters; no peer's word decides beyond its own rows.

use super::{Ctx, Rank, Streams, known::Row, pull::class};
use crate::types::{Unit, opens};
use osis_base::{Actor, BlobId, Tid};
use osis_blob::{Stamp, Wrap};
use osis_base::memo::{Effects, Feed, Stamped, Stamps, StampedSet};
use osis_engine::sync::Holding;
use osis_proto::Code;
use std::collections::{BTreeMap, BTreeSet};

/// What a node does about an entry it is shown and lacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Want {
    No,
    /// Not judged yet: a role entry shown of its unit, or of a permissions unit its thing reaches, is still to come
    /// (spec/sync-store.md §3 Roles first).
    Wait,
    /// Its stamp is none the roster here gives write: the sources showing it are told, and it is judged again
    /// as the roster moves.
    Refused,
    /// Its bytes are held (under another unit) and the entry is wanted: taken with them (as at its
    /// announcement, `pull::stage`, which a start or a failed take may have passed).
    Take,
    /// Fetched, in this fill-order class (`pull::class`).
    Fetch((u8, u64)),
}

impl Want {
    /// Of two announcements of one entry, the want of the lesser counts.
    fn place(&self) -> (u8, u8, u64) {
        match self {
            Want::Take => (0, 0, 0),
            Want::Fetch((c, k)) => (1, *c, *k),
            Want::Wait => (2, 0, 0),
            Want::Refused => (3, 0, 0),
            Want::No => (4, 0, 0),
        }
    }
}

#[derive(Clone)]
pub(super) struct Wants {
    /// Per (S, blob) with an announced row somewhere, its want. Bound: announced rows.
    fx: Effects<(Unit, BlobId), Want>,
    /// Presence rows written since the last step (`Known::feed`).
    rows: Feed<Row>,
    /// Keys to place at the next step.
    retry: BTreeSet<(Unit, BlobId)>,
    /// The role entries to come, per unit: shown, not held, and not waiting for a source. What `roles_in` reads.
    roles: Stamped<Unit, BTreeSet<BlobId>>,
    /// Keys wanting a fetch that no connection up shows: placed again as S joins a connection.
    /// Bound: as `fx`.
    unplaced: BTreeMap<Unit, BTreeSet<BlobId>>,
    /// Per S, the keys whose want is not `No`, stamped per S (as are the sources' marks of what
    /// they answered none, `Pulling::failed`): what a delete or a logging again at a source waits
    /// for while that source shows one it has not answered none (`Streams::shows_wanted`). Bound:
    /// as `fx`.
    wanted: BTreeMap<Unit, BTreeSet<BlobId>>,
    wanted_at: Stamps,
    /// The role commits given and refused here, each with the grants that lacked a write (`Opening::Refused`): wanted by
    /// nothing until one comes on one of them. In memory: a start tries each once more. Bound: as `fx`.
    ///
    /// Invariant: a write wakes those waiting on its grant alone, so no stranger sets what a write costs.
    refused: Stamped<(Unit, BlobId), Lacks>,
    by_grant: BTreeMap<(Actor, Tid), BTreeSet<(Unit, BlobId)>>,
    grants: Option<Feed<(Actor, Tid)>>,
    /// The blobs commits here wait for, as they come to, and those to ask for (`Streams::ask_pieces`).
    awaited: Option<Feed<BlobId>>,
    pieces: BTreeSet<BlobId>,
}

type Lacks = BTreeSet<(Actor, Tid)>;

impl std::fmt::Debug for Wants {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wants").field("retry", &self.retry.len()).field("unplaced", &self.unplaced.len()).finish_non_exhaustive()
    }
}

impl Wants {
    /// Wants over `rows` from now on, and over `announced` (what a start finds announced).
    pub(super) fn new(rows: Feed<Row>, announced: BTreeSet<(Unit, BlobId)>) -> Wants {
        let mut fx = Effects::new("streams: wants");
        for k in &announced {
            fx.want(*k);
        }
        Wants { fx, rows, retry: announced, roles: Stamped::new("streams: role entries to come"), unplaced: BTreeMap::new(), wanted: BTreeMap::new(), wanted_at: Stamps::named("streams: wanted"), refused: Stamped::new("streams: role commits refused"), by_grant: BTreeMap::new(), grants: None, awaited: None, pieces: BTreeSet::new() }
    }

    /// S's keys that waited for a connection showing them, to place again.
    pub(super) fn joined(&mut self, s: &Unit) {
        if let Some(bs) = self.unplaced.remove(s) {
            self.retry.extend(bs.into_iter().map(|b| (*s, b)));
        }
    }

    /// The stamps a source's marks of what it answered none are written to, per S.
    pub(super) fn failed_at(&self) -> Stamps {
        self.wanted_at.clone()
    }

    /// Entry `b` of S is to be placed again (failed at a source, or its connection went).
    pub(super) fn again(&mut self, s: Unit, b: BlobId) {
        self.retry.insert((s, b));
    }

    /// Whether role entry `b` of S is to come.
    pub(super) fn role(&mut self, s: Unit, b: BlobId, on: bool) {
        if self.roles.get(&s).is_some_and(|x| x.contains(&b)) == on {
            return;
        }
        self.roles.update(s, |x| {
            let mut x = x.unwrap_or_default();
            if on { x.insert(b) } else { x.remove(&b) };
            Some(x).filter(|x| !x.is_empty())
        });
    }

    /// The want of entry `b` of S is now `v`.
    fn note(&mut self, s: Unit, b: BlobId, v: Want) {
        let moved = match v {
            Want::No | Want::Wait | Want::Refused => {
                let set = self.wanted.get_mut(&s);
                let was = set.is_some_and(|x| x.remove(&b));
                if self.wanted.get(&s).is_some_and(BTreeSet::is_empty) {
                    self.wanted.remove(&s);
                }
                was
            }
            _ => self.wanted.entry(s).or_default().insert(b),
        };
        if moved {
            self.wanted_at.wrote(&s, true);
        }
    }

    /// From before anything is opened, so that no write is missed.
    pub(super) fn follow_grants(&mut self, ctx: &mut Ctx) {
        if self.grants.is_none() {
            ctx.ground.grants_written(&mut self.grants);
        }
    }

    /// Role entry `b` of S was given and is not taken, as these grants lack a write.
    pub(super) fn refuse(&mut self, s: Unit, b: BlobId, lacks: Lacks) {
        self.unrefuse(&(s, b));
        osis_base::trace::note(|| format!("streams: role commit in {b:?} of {s:?} refused, lacking {lacks:?}"));
        for g in &lacks {
            self.by_grant.entry(*g).or_default().insert((s, b));
        }
        self.refused.insert((s, b), lacks);
        self.role(s, b, false);
    }

    fn unrefuse(&mut self, k: &(Unit, BlobId)) {
        for g in self.refused.remove(k).into_iter().flatten() {
            if let Some(x) = self.by_grant.get_mut(&g) {
                x.remove(k);
                if x.is_empty() {
                    self.by_grant.remove(&g);
                }
            }
        }
    }

    /// Entry `b` of S is held now: wanted no more.
    pub(super) fn held(&mut self, s: Unit, b: BlobId) {
        self.unrefuse(&(s, b));
        self.note(s, b, Want::No);
        self.role(s, b, false);
        self.fx.unwant(&(s, b));
        self.retry.remove(&(s, b));
        if let Some(bs) = self.unplaced.get_mut(&s) {
            bs.remove(&b);
        }
    }
}

/// The want of entry `b` of S, from its announced rows' announcements and what this node holds now: the best that
/// one of them calls for. `roles_in`: whether every role entry shown that judges S is here.
///
/// Invariant: an announcement is its source's word on the wrap and stamp, so each is judged for itself: a false one
/// hides no entry another source gives.
fn judge(ctx: &mut Ctx, known: &super::Known, refused: &Stamped<(Unit, BlobId), Lacks>, mut roles_in: impl FnMut(&mut Ctx) -> bool, s: &Unit, b: &BlobId) -> Want {
    if refused.contains_key(&(*s, *b)) || ctx.store.holding(s).is_none() || ctx.or_fail(ctx.store.entry(s, b)).flatten().is_some() || ctx.or_fail(ctx.store.tombstone(s, b)).flatten().is_some() {
        return Want::No;
    }
    let all = known.announcements(s, b);
    all.iter().map(|(_, (wrap, stamp))| judge_one(ctx, &mut roles_in, s, b, wrap, stamp.as_ref())).min_by_key(Want::place).unwrap_or(Want::No)
}

/// What one announcement of entry `b` of S, neither held nor tombstoned here, calls for.
fn judge_one(ctx: &mut Ctx, roles_in: &mut dyn FnMut(&mut Ctx) -> bool, s: &Unit, b: &BlobId, wrap: &Wrap, stamp: Option<&Stamp>) -> Want {
    let Some(holding) = ctx.store.holding(s) else { return Want::No };
    // a blob the engine knows (of a commit it holds or judged, or linked) is judged by its
    // commit's body (`read`) where this node opens S; one keeping S in a blind store judges no
    // body, so knowing the blob (a role entry under S's thing unit) says nothing of S's entry
    if opens(holding) && ctx.ground.holds(b) {
        return Want::No;
    }
    let bytes_held = ctx.or_fail(ctx.store.blob_len(b)).flatten().is_some();
    let take = |rank| match bytes_held {
        true => Want::Take,
        false => class(rank).map_or(Want::No, Want::Fetch),
    };
    match holding {
        // a role entry on its own signature; any other by its stamp, as `take_body` takes it, so one refused
        // wants nothing until the roster that refused it moves
        _ if wrap.is_open() => match ctx.ground.counted(s, b) && !bytes_held && opens(holding) {
            true => Want::No,
            false => take(Rank::Role),
        },
        // what a role commit links goes with it, unstamped (spec/sync-store.md §3)
        Holding::Kept | Holding::Open | Holding::Wanted if ctx.ground.awaited(b) => take(Rank::Role),
        Holding::Open | Holding::Wanted => Want::No,
        Holding::Kept if !roles_in(ctx) => Want::Wait,
        Holding::Kept => match stamp.is_some_and(|st| ctx.ground.stamp_taken(s, b, wrap, st)) {
            true => take(Rank::Unopened),
            false => Want::Refused,
        },
        // a record blob opened before counts while a source shows it: a fetch would only open it again
        Holding::Read if ctx.ground.counted(s, b) && !bytes_held => Want::No,
        Holding::Read => take(ctx.ground.rank(s, b, wrap)),
    }
}

/// Whether a connection showing entry `b` of S has shown its role entries whole, those of S and of the permissions units its
/// thing reaches, and each of them is here (spec/sync-store.md §3 Roles first).
///
/// Invariant: a stamp is judged by the roster its source's own role entries make, so one of a writer removed
/// there is taken by nobody who was shown the removal. An entry its sources do not give holds back nothing
/// (`Wants::unplaced`), and a source that lists without end only what it shows.
fn roles_in(ctx: &mut Ctx, at: &Roles, s: &Unit, b: &BlobId) -> bool {
    let mut units = ctx.ground.permissions(s);
    units.push(*s);
    at.holders.get(s).into_iter().flatten().any(|(c, src)| {
        let shows = |u: &Unit, b: &BlobId| at.known.knows(*src, u, b) || at.known.knows(crate::store::Source::Conn(*c), u, b);
        units.iter().all(|u| !at.listing.contains(&(*c, *u)) && !at.roles.get(u).is_some_and(|rs| rs.iter().any(|r| shows(u, r) || !at.known.present(u, r)))) && (shows(s, b) || !at.known.present(s, b))
    })
}

/// What `roles_in` reads of streams: stamped, each of them, as a want rests on it.
pub(super) struct Roles<'a> {
    roles: &'a Stamped<Unit, BTreeSet<BlobId>>,
    known: &'a super::Known,
    listing: &'a StampedSet<(crate::types::ConnId, Unit)>,
    holders: &'a Stamped<Unit, BTreeMap<crate::types::ConnId, crate::store::Source>>,
}

impl Streams {
    /// Wants follow the rows written since; each key turned take, and each due to be placed
    /// again, is placed. O(the rows written and the keys whose reads moved).
    pub(super) fn wants_step(&mut self, ctx: &mut Ctx) {
        for (_, s, b) in self.wants.rows.added() {
            let k = (s, b);
            if self.known.announcements(&s, &b).is_empty() {
                self.wants.held(s, b);
            } else {
                self.wants.fx.want(k);
                self.wants.retry.insert(k);
            }
        }
        for g in ctx.ground.grants_written(&mut self.wants.grants) {
            for k in self.wants.by_grant.get(&g).cloned().unwrap_or_default() {
                osis_base::trace::note(|| format!("streams: {k:?} wanted again, {g:?} written"));
                self.wants.unrefuse(&k);
                self.wants.retry.insert(k);
            }
        }
        let Streams { wants, known, listing, holders, .. } = self;
        let mut refused = Vec::new();
        for k in wants.fx.due() {
            // one held now is wanted no more (`Known::settle` tells it too, later in the step)
            if ctx.or_fail(ctx.store.entry(&k.0, &k.1)).flatten().is_some() {
                wants.held(k.0, k.1);
                continue;
            }
            if let Some((_, now)) = wants.fx.settle(&k, || judge(ctx, known, &wants.refused, |ctx| roles_in(ctx, &Roles { roles: &wants.roles, known, listing: &listing.set, holders }, &k.0, &k.1), &k.0, &k.1)) {
                wants.note(k.0, k.1, now);
                wants.role(k.0, k.1, matches!(now, Want::Fetch((0, _))) || now == Want::Take && known.announcements(&k.0, &k.1).iter().any(|(_, (w, _))| w.is_open()));
                if now == Want::Refused {
                    refused.push(k);
                }
                if matches!(now, Want::Take | Want::Fetch(_)) {
                    wants.retry.insert(k);
                }
            }
        }
        for (s, b) in refused {
            self.tell_refused(s, b);
        }
        let mut placed = BTreeSet::new();
        for k in std::mem::take(&mut self.wants.retry) {
            let v = self.want_of(ctx, k);
            placed.extend(self.place_want(ctx, k, v));
        }
        placed.extend(self.ask_pieces(ctx));
        // fetched once every key is queued, so a Fetch goes in fill order
        for conn in placed {
            self.fetch(ctx, conn);
        }
    }

    /// Queues what role commits of wanted things wait for, at each connection sharing the thing whose source shows the
    /// commit: a source shows one that wants a thing its role entries alone, so no row names a page. Each is
    /// asked for once a source, while one shows the commit. The connections.
    fn ask_pieces(&mut self, ctx: &mut Ctx) -> BTreeSet<crate::types::ConnId> {
        let mut placed = BTreeSet::new();
        let mut pieces = ctx.ground.awaited_added(&mut self.wants.awaited);
        if pieces.is_empty() && self.wants.pieces.is_empty() {
            return placed;
        }
        pieces.extend(&self.wants.pieces);
        self.wants.pieces.clear();
        let wanted: Vec<_> = self.holders.iter().filter(|(s, _)| ctx.store.holding(s) == Some(Holding::Wanted)).collect();
        // what else waits for blobs is judged by its rows
        for b in pieces.into_iter().filter(|_| !wanted.is_empty()) {
            if !ctx.ground.awaited(&b) {
                continue;
            }
            let by = ctx.ground.awaited_by(&b);
            for (s, conns) in &wanted {
                for (c, _) in conns.iter().filter(|(_, src)| by.iter().any(|x| self.known.knows(**src, s, x))) {
                    self.wants.pieces.insert(b);
                    if let Some(p) = self.pull.get_mut(c).filter(|p| !p.failed(s, &b) && !p.has(s, &b)) {
                        p.enqueue((0, 0), **s, b, None);
                        placed.insert(*c);
                    }
                }
            }
        }
        placed
    }

    /// `roles_in`, as the wants stand.
    pub(super) fn roles_in(&self, ctx: &mut Ctx, s: &Unit, b: &BlobId) -> bool {
        let at = Roles { roles: &self.wants.roles, known: &self.known, listing: &self.listing.set, holders: &self.holders };
        roles_in(ctx, &at, s, b)
    }

    /// Entry `b` of S, refused for its stamp, told to every connection showing it.
    fn tell_refused(&mut self, s: Unit, b: BlobId) {
        let conns: Vec<_> = self.holders.get(&s).into_iter().flatten().filter(|(c, src)| self.known.knows(**src, &s, &b) || self.known.knows(crate::store::Source::Conn(**c), &s, &b)).map(|x| *x.0).collect();
        for c in conns {
            self.refused(c, s, b, Code::NO_STAMP);
        }
    }

    /// Whether `at` shows an entry of S this node wants and lacks and `at` has not answered none
    /// (spec/sync-judgement.md §4 Inputs first). Reads S's wanted keys and the sources' failed
    /// marks (stamped per S) and their rows at `at`.
    /// Invariant: no source holds a delete or a logging again toward it by showing an entry it
    /// does not give (answered none, wrong or bad bytes): the wait lasts one fetch from it.
    pub fn shows_wanted(&self, at: crate::store::Source, s: &Unit) -> bool {
        self.wants.wanted_at.read(s);
        let failed = |b: &BlobId| self.pull.iter().any(|(c, p)| (p.src == at || crate::store::Source::Conn(*c) == at) && p.failed(s, b));
        self.wants.wanted.get(s).is_some_and(|bs| bs.iter().any(|b| self.known.knows(at, s, b) && !failed(b)))
    }

    /// `k`'s want as it holds now.
    fn want_of(&mut self, ctx: &mut Ctx, k: (Unit, BlobId)) -> Want {
        let Streams { wants, known, listing, holders, .. } = self;
        if !wants.fx.wants(&k) {
            return Want::No;
        }
        if let Some(v) = wants.fx.current(&k) {
            return v;
        }
        match wants.fx.settle(&k, || judge(ctx, known, &wants.refused, |ctx| roles_in(ctx, &Roles { roles: &wants.roles, known, listing: &listing.set, holders }, &k.0, &k.1), &k.0, &k.1)) {
            Some((_, v)) => {
                wants.note(k.0, k.1, v);
                v
            }
            None => wants.fx.current(&k).unwrap_or(Want::No),
        }
    }

    /// Queues entry `b` of S where a connection's source shows it as it may be taken and has not failed to give it so,
    /// unless under way already; with none, waits for one (`Wants::joined`). The connection it
    /// was queued on.
    fn place_want(&mut self, ctx: &mut Ctx, (s, b): (Unit, BlobId), v: Want) -> Option<crate::types::ConnId> {
        // Invariant: a source that counts for nothing holds no entry back (spec/sync-opens.md §4 Answering): one asked there
        // is asked of another that shows it all the same
        if !matches!(v, Want::Take | Want::Fetch(_)) || self.pull.values().any(|p| p.has(&s, &b) && ctx.shared.counts(p.src, &s)) {
            return None;
        }
        let shows: Vec<(crate::types::ConnId, (Wrap, Option<Stamp>))> = self.holders.get(&s).into_iter().flat_map(BTreeMap::keys).filter_map(|c| {
            let p = self.pull.get(c).filter(|p| !p.failed(&s, &b) && !p.has(&s, &b))?;
            Some((*c, [p.src, crate::store::Source::Conn(*c)].into_iter().find_map(|src| self.known.announced(src, &s, &b))?))
        }).collect();
        // each source's own showing says whether it gives what may be taken
        let judged = shows.into_iter().map(|(c, x)| (judge_one(ctx, &mut |ctx| self.roles_in(ctx, &s, &b), &s, &b, &x.0, x.1.as_ref()), c, x));
        let judged: Vec<_> = judged.filter(|x| matches!(x.0, Want::Take | Want::Fetch(_))).collect();
        let Some((v, conn, (wrap, stamp))) = judged.into_iter().min_by_key(|x| (!self.pull.get(&x.1).is_some_and(|p| ctx.shared.counts(p.src, &s)), x.0.place())) else {
            if self.pull.values().any(|p| p.has(&s, &b)) {
                return None;
            }
            self.wants.unplaced.entry(s).or_default().insert(b);
            // no source gives it: nothing waits for it
            self.wants.role(s, b, false);
            return None;
        };
        match v {
            Want::Take => {
                let r = ctx.ground.bytes(ctx.store, &b);
                if let Some(bytes) = ctx.or_fail(r).flatten() {
                    self.take_body(ctx, conn, s, b, wrap, stamp, &bytes);
                }
                None
            }
            Want::Fetch(c) => {
                if c.0 == 0 {
                    let counts = self.pull.get(&conn).is_some_and(|p| ctx.shared.counts(p.src, &s));
                    self.wants.role(s, b, counts);
                }
                self.pull.get_mut(&conn)?.enqueue(c, s, b, Some((wrap, stamp)));
                Some(conn)
            }
            _ => None,
        }
    }
}
