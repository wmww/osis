//! The serving side of a stream (spec/sync-streams.md §4 Reading, Pushes, Reports; spec/wire.md
//! §11.2 Pull, Fetch): Pulls answered from the node log filtered by the connection's shared set
//! now, pages by `max_reply`, joins in pages, ephemeral listings, pushes under `follow` with
//! `seq`, Fetches, and what a requester reports applied.

use super::known::Op;
use crate::types::Unit;
use super::{Ctx, Streams};
use crate::types::{ConnId, Cursor, Entry, Holding, Position, Result, SourceClass};
use osis_base::BlobId;
use osis_blob::{Class, Prefix};
use osis_proto::limits::{REPLY_BUDGET, REPORT_WINDOW};
use osis_proto::msg::stream_event_len;
use osis_proto::{Code, Event, Fetched, Id, Msg, Pull, PullReply, Stream};
use osis_store::NodeEvent;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Bytes of a reply's frame body besides its events and joins (kind, id, cursor, flags), and of
/// one join (a unit and a cursor): what paging keeps aside.
const OVERHEAD: usize = 512;
const JOIN_LEN: usize = 300;
/// A Fetch item's entry: the blob, its wrap and stamp.
type Body = super::Given;

/// Log events read at a time while paging.
const CHUNK: usize = 256;

#[derive(Clone, Debug, Default)]
pub(super) struct Serve {
    /// Pushing from here, until the next Pull (`follow`).
    follow: Option<Follow>,
    /// The first Pull came.
    pulled: bool,
    inline: u64,
    /// The ephemeral listing per member: the memory counter read to.
    eph: BTreeMap<Unit, u64>,
    mem_mark: u64,
    /// Messages asking a report sent so far: each one's number, in send order.
    sent: u64,
    /// The cursors of messages asking a report not yet covered, each sealed afresh so an Applied
    /// names one message, with its number. At most `REPORT_WINDOW`.
    asked: VecDeque<Asked>,
    /// Pulls answered on the connection: the Streams sent since the last one follow its reply.
    pulls: u64,
    /// Per member, the number of the last message carrying an event of it that asked a report:
    /// kept until that is reported applied (spec/sync-status.md §1 caught up).
    unapplied: BTreeMap<Unit, u64>,
    /// Members that joined after the first Pull and that no reply has read for the peer since
    /// (its join merged, or a reply from the start): caught up waits for that reply.
    unjoined: BTreeSet<Unit>,
    /// Per member, its last event the log holds past the follow cursor (not pushed yet), and how
    /// far the log was read for them (`Streams::scan_unpushed`): kept while past the cursor.
    unpushed: BTreeMap<Unit, Position>,
    scanned: Option<(Option<Cursor>, Position)>,
    /// The members whose join the last reply left to read on (the peer pulls again for them).
    joins_left: BTreeSet<Unit>,
    /// Durable blobs whose bytes went inline on this connection and that the peer's stream has not shown since: inline no
    /// more here, under any unit. Bound: the blobs so sent.
    pub(super) inlined: BTreeSet<BlobId>,
}

impl Serve {
    /// The follow cursor reached `pos`: what was logged up to it is pushed or skipped.
    fn followed_to(&mut self, pos: Position) {
        self.unpushed.retain(|_, p| *p > pos);
    }

    /// A message carrying `events`, asking a report with `cursor`, went out.
    fn served(&mut self, events: &[(Unit, Event)], cursor: Cursor) {
        self.sent += 1;
        self.asked.push_back(Asked { cursor, n: self.sent });
        for (s, e) in events {
            self.unapplied.insert(*s, self.sent);
            if let Event::Added { blob_id, blob: Some(v), .. } = e
                && Prefix::parse(v).is_ok_and(|p| p.class() == Class::Durable)
            {
                self.inlined.insert(*blob_id);
            }
        }
    }

    /// Whether `REPORT_WINDOW` messages asking a report are not reported applied: none more goes
    /// (spec/sync-streams.md §4 Reports).
    fn window_full(&self) -> bool {
        self.asked.len() >= REPORT_WINDOW
    }

    /// An Applied named `cursor`: the message it was sent with, and every one before it, is applied. A cursor
    /// of no message asking a report here (one dropped from `asked`, or not this connection's) covers nothing.
    fn reported_by(&mut self, cursor: &[u8]) {
        let Some((i, n)) = self.asked.iter().enumerate().find_map(|(i, a)| (a.cursor.as_slice() == cursor).then_some((i, a.n))) else { return };
        self.asked.drain(..=i);
        self.unapplied.retain(|_, x| *x > n);
    }
}

/// A message asking a report (`Serve::asked`).
#[derive(Clone, Debug)]
struct Asked {
    cursor: Cursor,
    n: u64,
}

/// A cursor sealed afresh at the position `c` names, so the message carrying it is the only one
/// with these bytes (an Applied names one message).
fn fresh(ctx: &Ctx, c: Cursor) -> Result<Cursor> {
    Ok(match ctx.store.position(&c)? {
        Some(pos) => ctx.store.cursor_at(pos)?.unwrap_or(c),
        None => c,
    })
}

#[derive(Clone, Debug)]
struct Follow {
    cursor: Option<Cursor>,
    pos: Position,
    seq: u64,
}

/// A message being filled: its events within the budget, and what sending it commits.
struct Page {
    events: Vec<(Unit, Event)>,
    left: usize,
    /// At `REPLY_BUDGET` a page holds at least one event.
    one: bool,
    full: bool,
    /// Blobs whose bytes this page carries: each goes once.
    inlined: BTreeSet<BlobId>,
    eph: BTreeMap<Unit, u64>,
}

impl Page {
    fn new(max_reply: u64, aside: usize) -> Page {
        let max = (max_reply as usize).min(REPLY_BUDGET);
        Page { events: Vec::new(), left: max.saturating_sub(OVERHEAD + aside), one: max >= REPLY_BUDGET, full: false, inlined: BTreeSet::new(), eph: BTreeMap::new() }
    }

    /// Takes the event if it fits; a page that refused one is full.
    fn take(&mut self, s: Unit, e: Event, inlined: bool) -> bool {
        let n = stream_event_len(&e);
        if self.full || (n > self.left && !(self.one && self.events.is_empty())) {
            self.full = true;
            return false;
        }
        self.left = self.left.saturating_sub(n);
        if inlined && let Event::Added { blob_id, .. } = &e {
            self.inlined.insert(*blob_id);
        }
        self.events.push((s, e));
        true
    }
}

/// Whether entry `e` of S is shown the peer on `conn`: one that wants S's thing reads its grants alone, and
/// is served the rest from the start once it holds it.
///
/// Invariant: sharing S is no leave to read it where this node wants S's thing (`Opens::gives`).
fn shown(ctx: &Ctx, conn: ConnId, s: &Unit, e: &Entry) -> bool {
    ctx.shared.members(conn).get(s).is_some_and(|m| e.role() || m.class != SourceClass::Wanted) && ctx.shared.gives(conn, s)
}

/// Whose events a read of the log gives: a join's, by its index, or every member's but those joining.
#[derive(Clone, Copy)]
enum Of<'a> {
    One(Unit),
    AllBut(&'a BTreeSet<Unit>),
}

/// Where a read of the log stopped.
struct Read {
    cursor: Option<Cursor>,
    pos: Position,
    more: bool,
}

fn wire_cursor(c: &Option<Cursor>) -> Option<osis_proto::Cursor> {
    c.clone().and_then(|b| osis_proto::Cursor::new(b).ok())
}

impl Streams {
    /// A Pull (spec/sync-streams.md §4 Reading, Joining; spec/wire.md §11.2 Pull).
    pub(super) fn on_pull(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, p: Pull) {
        if !ctx.shared.agreed(conn) {
            ctx.wire.answer(conn, id, Msg::Error { id, code: Code::DECLINED });
            return;
        }
        let serve = self.serve.entry(conn).or_default();
        serve.pulls += 1;
        if serve.window_full() {
            serve.follow = None;
            ctx.wire.answer(conn, id, Msg::Error { id, code: Code::DECLINED });
            return;
        }
        match self.reply(ctx, conn, id, p) {
            Ok(r) => ctx.wire.answer(conn, id, Msg::PullReply(Box::new(r))),
            Err(_) => ctx.wire.answer(conn, id, Msg::Error { id, code: Code::DECLINED }),
        }
    }

    fn reply(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, p: Pull) -> Result<PullReply> {
        let members: BTreeSet<Unit> = ctx.shared.members(conn).keys().copied().collect();
        self.work.members += members.len() as u64;
        let (_, horizon) = ctx.store.log_bounds()?;
        let own = match &p.cursor {
            Some(c) => Some(ctx.store.position(c.as_bytes())?),
            None => None,
        };
        let mut joins = Vec::with_capacity(p.joins.len());
        // a join naming no unit this node syncs: answered as one it does not share
        let mut unknown = Vec::new();
        for (n, c) in &p.joins {
            let Some(s) = ctx.store.unit_named(n) else {
                unknown.push(*n);
                continue;
            };
            let s = &s;
            let pos = match c {
                Some(c) => Some(ctx.store.position(c.as_bytes())?),
                None => None,
            };
            joins.push((*s, c.as_ref().map(|c| c.as_bytes().to_vec()), pos));
        }
        // a cursor not of this history (or past its end) names no position:
        // every member from the start. A cursor below the deletion horizon: the same, trimmed.
        let named = own.iter().chain(joins.iter().filter_map(|(_, _, p)| p.as_ref()));
        let mut whole = own.is_none() || own == Some(None);
        let mut trimmed = false;
        for pos in named {
            match pos {
                None => whole = true,
                Some(x) if *x < horizon => {
                    whole = true;
                    trimmed = true;
                }
                Some(_) => {}
            }
        }
        let serve = self.serve.entry(conn).or_default();
        serve.follow = None;
        serve.inline = p.inline_limit;
        serve.pulled = true;
        if p.ephemeral {
            serve.eph = members.iter().map(|s| (*s, 0)).collect();
        }
        for (s, ..) in &joins {
            if members.contains(s) {
                serve.eph.insert(*s, 0);
            }
        }
        let mut page = Page::new(p.max_reply, joins.len() * JOIN_LEN);
        // the stream part: every member not joining, after the stream's cursor
        let joining: BTreeSet<Unit> = if whole { BTreeSet::new() } else { joins.iter().map(|(s, ..)| *s).collect() };
        let from = if whole { None } else { p.cursor.as_ref().map(|c| c.as_bytes().to_vec()) };
        let start = if whole { 0 } else { own.flatten().unwrap_or(0) };
        let read = self.read_into(ctx, conn, &mut page, Of::AllBut(&joining), from, start)?;
        // joins: each from its own cursor; one that reaches the log's end merges
        let mut reply_joins = Vec::new();
        let mut joins_left = BTreeSet::new();
        let joins_from_start: Vec<Unit> = joins.iter().filter(|(_, c, _)| c.is_none()).map(|(s, ..)| *s).collect();
        if !whole {
            for (s, c, pos) in joins.clone() {
                if !members.contains(&s) {
                    reply_joins.push((s.name(), None));
                    continue;
                }
                if page.full {
                    joins_left.insert(s);
                    let c = match c {
                        Some(c) => Some(c),
                        None => ctx.store.cursor_at(0)?,
                    };
                    reply_joins.push((s.name(), c.and_then(|c| osis_proto::Cursor::new(c).ok())));
                    continue;
                }
                let r = self.read_into(ctx, conn, &mut page, Of::One(s), c, pos.flatten().unwrap_or(0))?;
                if r.more {
                    joins_left.insert(s);
                    reply_joins.push((s.name(), wire_cursor(&r.cursor)));
                } else {
                    let serve = self.serve.entry(conn).or_default();
                    serve.unjoined.remove(&s);
                }
            }
        } else {
            // joins ignored, but one of a member not shared here is still answered so
            let serve = self.serve.entry(conn).or_default();
            serve.unjoined.clear();
            for (s, ..) in &joins {
                if !members.contains(s) {
                    reply_joins.push((s.name(), None));
                }
            }
        }
        reply_joins.extend(unknown.into_iter().map(|n| (n, None)));
        // ephemeral entries go only in a message with a cursor, so an Applied can report them (a
        // log holding a member's began event always names a position)
        if read.cursor.is_some() {
            self.ephemeral(ctx, conn, &mut page, None)?;
        }
        let serve = self.serve.entry(conn).or_default();
        serve.eph.extend(page.eph.iter().map(|(s, n)| (*s, *n)));
        serve.joins_left = joins_left;
        if p.follow && !read.more {
            serve.follow = Some(Follow { cursor: read.cursor.clone(), pos: read.pos, seq: 0 });
            // a listing the page cut (or not begun) follows in Streams: pushes read on from its
            // least counter
            let mark = ctx.store.memory_mark();
            serve.mem_mark = if page.full || read.cursor.is_none() { serve.eph.values().min().map_or(mark, |n| (*n).min(mark)) } else { mark };
            serve.followed_to(read.pos);
        }
        let report = read.cursor.is_some() && !page.events.is_empty();
        let cursor = match read.cursor {
            Some(c) if report => {
                let c = fresh(ctx, c)?;
                self.serve.entry(conn).or_default().served(&page.events, c.clone());
                Some(c)
            }
            c => c,
        };
        let cursor = wire_cursor(&cursor);
        let from_start: Vec<Unit> = if whole { members.iter().copied().collect() } else { joins_from_start.into_iter().filter(|s| members.contains(s)).collect() };
        self.offered(ctx, conn, &page.events, &from_start);
        Ok(PullReply { id, events: crate::streams::named_events(page.events), cursor, whole, trimmed, more: read.more, report, joins: reply_joins })
    }

    /// Reads the events of `of` after `from` (none: the start) into `page`.
    fn read_into(&mut self, ctx: &mut Ctx, conn: ConnId, page: &mut Page, of: Of, from: Option<Cursor>, start: Position) -> Result<Read> {
        let mut cursor = from;
        let mut pos = start;
        // the shared set now, read per event: a push costs its events, not the members
        let members = ctx.shared.members(conn);
        if matches!(of, Of::AllBut(but) if members.keys().all(|s| but.contains(s))) {
            let (end, _) = ctx.store.log_bounds()?;
            let at = ctx.store.cursor_at(end)?;
            return Ok(Read { cursor: at.or(cursor), pos: end.max(pos), more: false });
        }
        let inline = self.serve.get(&conn).map_or(0, |s| s.inline);
        loop {
            let r = match of {
                Of::One(s) => ctx.store.read_sync(&s, cursor.as_ref(), CHUNK)?,
                Of::AllBut(but) => ctx.store.read_log(|s| members.contains_key(s) && !but.contains(s), cursor.as_ref(), CHUNK)?,
            };
            self.work.served += r.events.len() as u64;
            for e in &r.events {
                if let Some((s, ev, inlined)) = self.event(ctx, conn, page, inline, &e.event)?
                    && !page.take(s, ev, inlined)
                {
                    // ends before the event that would pass the budget
                    let c = if pos == start { cursor } else { ctx.store.cursor_at(pos)? };
                    return Ok(Read { cursor: c, pos, more: true });
                }
                pos = e.pos;
            }
            cursor = r.cursor;
            if !r.more {
                let (end, _) = ctx.store.log_bounds()?;
                return Ok(Read { cursor, pos: end.max(pos), more: false });
            }
        }
    }

    /// A log event as sent: an add carries its entry as held now (none if it left since).
    fn event(&mut self, ctx: &mut Ctx, conn: ConnId, page: &Page, inline: u64, e: &NodeEvent) -> Result<Option<(Unit, Event, bool)>> {
        Ok(match *e {
            NodeEvent::Added(s, b) => {
                let Some(entry) = ctx.store.entry(&s, &b)? else { return Ok(None) };
                if !shown(ctx, conn, &s, &entry) {
                    return Ok(None);
                }
                // its bytes read (made again, where the engine keeps its seal) only to inline them
                let fits = inline > 0 && !page.inlined.contains(&b) && ctx.store.blob_len(&b)?.is_some_and(|n| n <= inline) && !self.serve.get(&conn).is_some_and(|x| x.inlined.contains(&b)) && !self.peer_holds_blob(ctx, conn, &b);
                let blob = if fits { ctx.ground.bytes(ctx.store, &b)? } else { None };
                let inlined = blob.is_some();
                Some((s, Event::Added { blob_id: b, blob, wrap: entry.wrap, stamp: entry.stamp }, inlined))
            }
            // (that this node began holding what it still wants is not a stranger's to know either)
            NodeEvent::Deleted { unit, .. } | NodeEvent::Began(unit) if !ctx.shared.gives(conn, &unit) => None,
            NodeEvent::Deleted { unit, blob, .. } => Some((unit, Event::Deleted(blob), false)),
            NodeEvent::Began(s) => Some((s, Event::Began, false)),
        })
    }

    /// What a message served on `conn` offers its peer again (spec/sync-streams.md §4 Refused):
    /// the refusals the peer's source sent of each entry it carries an event of, and of every
    /// entry of each member listed from the start (`from_start`), end. Reads one row per sync
    /// ID it carries; writes only where a refusal stood.
    fn offered(&mut self, ctx: &mut Ctx, conn: ConnId, events: &[(Unit, Event)], from_start: &[Unit]) {
        let src = self.source(ctx.shared, conn);
        let mut refusing: BTreeMap<Unit, bool> = BTreeMap::new();
        let mut ops = Vec::new();
        for s in from_start {
            if *refusing.entry(*s).or_insert_with(|| self.known.refusing(src, s)) {
                ops.push((src, Op::Lift(*s, None)));
            }
        }
        for (s, e) in events {
            let (Event::Added { blob_id: b, .. } | Event::Deleted(b)) = e else { continue };
            if !from_start.contains(s) && *refusing.entry(*s).or_insert_with(|| self.known.refusing(src, s)) {
                ops.push((src, Op::Lift(*s, Some(*b))));
            }
        }
        if !ops.is_empty() {
            self.save(ctx, src, &[], false, ops);
        }
    }

    /// Whether the peer on `conn` holds blob `b` under some unit: its stream showed it under one
    /// naming the blob here (`known`). Its bytes go to it inline under no unit: a blob several units carry
    /// crosses a connection once; the peer takes another entry of it with the bytes it holds
    /// (spec/sync-streams.md §4 Bodies).
    fn peer_holds_blob(&self, ctx: &mut Ctx, conn: ConnId, b: &BlobId) -> bool {
        let src = self.source(ctx.shared, conn);
        ctx.or_fail(ctx.store.naming(b)).unwrap_or_default().iter().any(|s| self.knows(src, Some(conn), s, b))
    }

    /// The ephemeral listing (spec/sync-streams.md §4 Ephemeral): each listed member's memory
    /// events after where its listing stands, with their bytes, while the page has room. `moved`:
    /// only those members (the ones with memory events since the mark, at a push), else all.
    fn ephemeral(&mut self, ctx: &mut Ctx, conn: ConnId, page: &mut Page, moved: Option<&BTreeSet<Unit>>) -> Result<()> {
        let listing: Vec<(Unit, u64)> = match (self.serve.get(&conn), moved) {
            (None, _) => Vec::new(),
            (Some(x), None) => x.eph.iter().map(|(s, n)| (*s, *n)).collect(),
            (Some(x), Some(m)) => m.iter().filter_map(|s| Some((*s, *x.eph.get(s)?))).collect(),
        };
        let listing: Vec<(Unit, u64)> = listing.into_iter().filter(|(s, _)| ctx.shared.members(conn).contains_key(s)).collect();
        self.work.members += listing.len() as u64;
        for (s, mut at) in listing {
            loop {
                let (evs, last) = ctx.store.read_memory(&s, at, CHUNK);
                if evs.is_empty() {
                    page.eph.insert(s, last);
                    break;
                }
                for (n, b, present) in evs {
                    let ev = if present {
                        let (Some(entry), Some(bytes)) = (ctx.store.entry(&s, &b)?.filter(|e| shown(ctx, conn, &s, e)), ctx.ground.bytes(ctx.store, &b)?) else {
                            at = n;
                            continue;
                        };
                        let shown = page.inlined.contains(&b) || self.peer_holds_blob(ctx, conn, &b);
                        Event::Added { blob_id: b, blob: (!shown).then_some(bytes), wrap: entry.wrap, stamp: entry.stamp }
                    } else {
                        Event::Deleted(b)
                    };
                    let inlined = matches!(&ev, Event::Added { blob: Some(_), .. });
                    if !page.take(s, ev, inlined) {
                        page.eph.insert(s, at);
                        return Ok(());
                    }
                    at = n;
                }
                page.eph.insert(s, at);
            }
        }
        Ok(())
    }

    /// Pushes under `follow` (spec/sync-streams.md §4 Pushes, §2): the later events of the shared
    /// set from the follow cursor, each Stream numbered by `seq`; nothing moves while one does
    /// not fit, or while the peer owes a proof (spec/sync-opens.md §2).
    pub(super) fn push(&mut self, ctx: &mut Ctx, conn: ConnId) -> Result<bool> {
        // Invariant (security): nothing is served on a proof that ended: a push waits for the new one
        if !ctx.shared.agreed(conn) {
            return Ok(false);
        }
        let Some(f) = self.serve.get(&conn).and_then(|s| s.follow.clone()) else { return Ok(false) };
        // every Stream with a cursor asks a report: none past the window, until an Applied
        if self.serve.get(&conn).is_some_and(Serve::window_full) {
            return Ok(false);
        }
        let (end, _) = ctx.store.log_bounds()?;
        let mark = ctx.store.memory_mark();
        // no Stream carries events without a cursor: with no member (no began event, so maybe no
        // position) the memory part is read again once the log moves, not at every call
        let mem_moved = self.serve.get(&conn).is_some_and(|s| s.mem_mark != mark) && (f.cursor.is_some() || end > f.pos);
        let mut acted = false;
        if end > f.pos || mem_moved {
            let mut page = Page::new(REPLY_BUDGET as u64, 0);
            let read = if end > f.pos { self.read_into(ctx, conn, &mut page, Of::AllBut(&BTreeSet::new()), f.cursor.clone(), f.pos)? } else { Read { cursor: f.cursor.clone(), pos: f.pos, more: false } };
            if mem_moved {
                let since = self.serve.get(&conn).map_or(0, |s| s.mem_mark);
                let moved: BTreeSet<Unit> = ctx.store.memory_since(since).into_iter().map(|(_, s)| s).collect();
                self.ephemeral(ctx, conn, &mut page, Some(&moved))?;
            }
            if page.events.is_empty() {
                let s = self.serve.entry(conn).or_default();
                s.follow = Some(Follow { cursor: read.cursor, pos: read.pos, seq: f.seq });
                s.followed_to(read.pos);
                if !page.full {
                    s.mem_mark = mark;
                }
                s.eph.extend(page.eph);
            } else {
                // no Stream carries events without a cursor (a log holding a member's began event
                // names one)
                let Some(at) = read.cursor.clone() else { return Ok(acted) };
                let at = fresh(ctx, at)?;
                let events = page.events.clone();
                let st = Stream { events: crate::streams::named_events(page.events), cursor: wire_cursor(&Some(at.clone())), report: true, seq: f.seq };
                if !ctx.wire.push(conn, Msg::Stream(Box::new(st))) {
                    return Ok(false);
                }
                self.offered(ctx, conn, &events, &[]);
                let s = self.serve.entry(conn).or_default();
                s.follow = Some(Follow { cursor: read.cursor, pos: read.pos, seq: f.seq + 1 });
                s.followed_to(read.pos);
                s.served(&events, at);
                s.eph.extend(page.eph);
                if !page.full && !read.more {
                    s.mem_mark = mark;
                }
                acted = true;
            }
        }
        Ok(acted)
    }

    /// What the peer owes this side's stream on `conn` (spec/sync-streams.md §1 Stall): an
    /// Applied for each message asking a report not reported (by the oldest
    /// one's number); and its next Pull while a member is shared and the stream is not followed,
    /// or a member is not joined or has its join left to read on (by the Pulls answered so far).
    pub fn owed(&self, shared: &dyn super::Shared, conn: ConnId) -> (Option<u64>, Option<u64>) {
        let members = shared.members(conn);
        // no Pull came yet: its first is owed once a member is shared
        let Some(x) = self.serve.get(&conn) else { return (None, (!members.is_empty()).then_some(0)) };
        let shared = |s: &Unit| members.contains_key(s);
        let pull = !members.is_empty() && (x.follow.is_none() || x.unjoined.iter().any(shared) || x.joins_left.iter().any(shared));
        (x.asked.front().map(|a| a.n), pull.then_some(x.pulls))
    }

    /// The connection's part of the peer having pulled this side's stream to its end
    /// (spec/sync-status.md §1): its last Pull was answered to the end and is followed.
    pub(super) fn followed(&self, conn: ConnId) -> bool {
        self.serve.get(&conn).is_some_and(|x| x.follow.is_some())
    }

    /// Reads the log past the follow cursor on `conn` for the members it holds events of
    /// (`unpushed`), from where the last read stopped: O(events logged since).
    pub(super) fn scan_unpushed(&mut self, ctx: &mut Ctx, conn: ConnId) -> Result<()> {
        let Some(x) = self.serve.get(&conn) else { return Ok(()) };
        let Some(f) = &x.follow else { return Ok(()) };
        let (end, _) = ctx.store.log_bounds()?;
        let (mut cursor, mut pos) = match &x.scanned {
            Some((c, p)) if *p > f.pos => (c.clone(), *p),
            _ => (f.cursor.clone(), f.pos),
        };
        if end <= pos {
            return Ok(());
        }
        let members = ctx.shared.members(conn);
        let mut found = Vec::new();
        loop {
            let r = ctx.store.read_log(|s| members.contains_key(s), cursor.as_ref(), CHUNK)?;
            self.work.served += r.events.len() as u64;
            for e in &r.events {
                pos = pos.max(e.pos);
                if let NodeEvent::Added(s, b) = e.event
                    && !ctx.store.entry(&s, &b)?.is_some_and(|x| shown(ctx, conn, &s, &x))
                {
                    continue;
                }
                found.push((e.event.unit(), e.pos));
            }
            cursor = r.cursor;
            if !r.more {
                break;
            }
        }
        let Some(x) = self.serve.get_mut(&conn) else { return Ok(()) };
        x.unpushed.extend(found);
        x.scanned = Some((cursor, end.max(pos)));
        Ok(())
    }

    /// The members the peer on `conn` has not yet applied all of (spec/sync-status.md §1): an
    /// event of S served and not reported applied, logged and not pushed, listed in memory and
    /// not sent, a join of S left to read on, or S joined and not read for the peer since.
    pub(super) fn served_busy(&self, ctx: &Ctx, conn: ConnId, out: &mut BTreeSet<Unit>) {
        let Some(x) = self.serve.get(&conn) else { return };
        out.extend(x.unapplied.keys().copied());
        out.extend(x.unpushed.keys().copied());
        out.extend(x.joins_left.iter().copied());
        out.extend(x.unjoined.iter().copied());
        let members = ctx.shared.members(conn);
        for (n, s) in ctx.store.memory_since(x.mem_mark) {
            if x.eph.get(&s).is_some_and(|at| *at < n) && members.get(&s).is_some_and(|m| m.class != SourceClass::Wanted) {
                out.insert(s);
            }
        }
    }

    /// An Applied: the requester applied the message `cursor` names and every one before it.
    pub(super) fn on_applied(&mut self, conn: ConnId, cursor: &[u8]) {
        if let Some(serve) = self.serve.get_mut(&conn) {
            serve.reported_by(cursor);
        }
    }

    /// A member joined, as server: one opened after the first Pull is not caught up until a
    /// reply reads it for the peer.
    pub(super) fn served_joined(&mut self, conn: ConnId, s: Unit) {
        let serve = self.serve.entry(conn).or_default();
        // the log past the follow cursor is read again for the shared set now (`scan_unpushed`)
        serve.scanned = None;
        if serve.pulled {
            serve.unjoined.insert(s);
        }
    }

    /// A member left, as server: a later join is another, reported afresh.
    pub(super) fn served_left(&mut self, conn: ConnId, s: &Unit) {
        let Some(serve) = self.serve.get_mut(&conn) else { return };
        serve.unapplied.remove(s);
        serve.unpushed.remove(s);
        serve.joins_left.remove(s);
        serve.unjoined.remove(s);
        serve.eph.remove(s);
    }

    /// A Fetch (spec/wire.md §11.2 Fetch; 14 before a shared set): each ID's entry of its unit with its bytes, in
    /// request order, a prefix of them within `max_reply`; none for one not held or of a unit not
    /// shared here.
    pub(super) fn on_fetch(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, max_reply: u64, ids: Vec<(crate::types::UnitName, Vec<BlobId>)>) {
        if !ctx.shared.agreed(conn) {
            ctx.wire.answer(conn, id, Msg::Error { id, code: Code::DECLINED });
            return;
        }
        let mut left = (max_reply as usize).min(REPLY_BUDGET).saturating_sub(OVERHEAD);
        let mut items = Vec::new();
        for (n, b) in ids.into_iter().flat_map(|(s, bs)| bs.into_iter().map(move |b| (s, b))) {
            // a name of no unit synced here: answered as a unit not shared
            let s = ctx.store.unit_named(&n);
            let entry = match s.filter(|s| ctx.shared.members(conn).contains_key(s)) {
                None => None,
                Some(s) => {
                    let r = self.fetchable(ctx, conn, &s, &b);
                    ctx.or_fail(r).flatten()
                }
            };
            let n = entry.as_ref().map_or(40, |(v, ..)| v.len() + 200);
            if n > left && !items.is_empty() {
                break;
            }
            left = left.saturating_sub(n);
            items.push(Fetched { blob_id: b, entry });
        }
        ctx.wire.answer(conn, id, Msg::FetchReply { id, items });
    }

    /// A Want (spec/wire.md §11.2 Want, 14 before a shared set; spec/sync-judgement.md §4 Asked by ID): for each body, in
    /// request order, an entry of it under its unit this node holds or makes, a prefix of
    /// them within `max_reply`; none under a unit not shared here or not read here.
    pub(super) fn on_want(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, max_reply: u64, ids: Vec<(crate::types::UnitName, Vec<osis_proto::WantId>)>) {
        if !ctx.shared.agreed(conn) {
            ctx.wire.answer(conn, id, Msg::Error { id, code: Code::DECLINED });
            return;
        }
        let mut left = (max_reply as usize).min(REPLY_BUDGET).saturating_sub(OVERHEAD);
        let mut items = Vec::new();
        for (n, c) in ids.into_iter().flat_map(|(s, cs)| cs.into_iter().map(move |c| (s, c))) {
            let s = ctx.store.unit_named(&n).filter(|s| ctx.shared.members(conn).contains_key(s) && ctx.store.holding(s) == Some(Holding::Read));
            let entry = match s {
                Some(s) => {
                    let r = ctx.ground.want(ctx.store, &s, &osis_engine::sync::BodyId::of(c.commit, c.ends.map(osis_base::Time)));
                    ctx.or_fail(r).flatten()
                }
                None => None,
            };
            let n = entry.as_ref().map_or(40, |(v, ..)| v.len() + 200);
            if n > left && !items.is_empty() {
                break;
            }
            left = left.saturating_sub(n);
            items.push(osis_proto::WantedItem { commit: c.commit, entry });
        }
        osis_base::costs::count("streams: wanted answered", items.iter().filter(|w| w.entry.is_some()).count() as u64);
        ctx.wire.answer(conn, id, Msg::Wanted { id, items });
    }

    fn fetchable(&self, ctx: &mut Ctx, conn: ConnId, s: &Unit, b: &BlobId) -> Result<Option<Body>> {
        let Some(e) = ctx.store.entry(s, b)? else { return Ok(None) };
        if !shown(ctx, conn, s, &e) {
            return Ok(None);
        }
        Ok(ctx.ground.bytes(ctx.store, b)?.map(|v| (v, e.wrap, e.stamp)))
    }
}
