//! The serving side of a stream (spec/sync-streams.md §4 Reading, Pushes, Reports; spec/wire.md
//! §11.2 Pull, Fetch): Pulls answered from the node log filtered by the connection's shared set
//! now, pages by `max_reply`, joins in pages, ephemeral listings, pushes under `follow` with
//! `seq`, Fetches, and the reported positions a requester gives.

use super::known::Op;
use crate::types::Unit;
use super::{Ctx, Streams};
use crate::opens::Reported;
use crate::store::Members;
use crate::types::{ConnId, Cursor, Entry, Holding, Position, Result, SourceClass};
use osis_base::BlobId;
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
type Body = (Vec<u8>, osis_proto::Wrap, Option<osis_proto::Stamp>);

/// Log events read at a time while paging.
const CHUNK: usize = 256;

#[derive(Clone, Debug, Default)]
pub(super) struct Serve {
    /// Pushing from here, until the next Pull (`follow`).
    follow: Option<Follow>,
    /// The first Pull came: only its cursor is a reported position (spec/sync-opens.md §6).
    pulled: bool,
    /// Joins named before on this connection.
    named: BTreeSet<Unit>,
    /// Joins merged into the stream by a reply, with that reply's message number (the number the
    /// next message asking a report takes, where the reply asks none): awaiting an Applied
    /// covering that message. An Applied of an earlier message covers no merge, whatever
    /// position it names.
    merging: BTreeMap<Unit, u64>,
    inline: u64,
    /// The ephemeral listing per member: the memory counter read to.
    eph: BTreeMap<Unit, u64>,
    mem_mark: u64,
    /// Whether each member is outdated, to tell (spec/sync-streams.md §4 Outdated members), with the
    /// number of the last message it went in (none: not sent yet): sent again in each reply until
    /// an Applied reports that message.
    tell: BTreeMap<Unit, (bool, Option<u64>)>,
    /// Members told outdated on this connection: the requester may stand them, so being whole
    /// again is told.
    told_outdated: BTreeSet<Unit>,
    /// Members told outdated again (what they are served widened), or whose peer told it does not
    /// hold an entry served it: the requester joins them again from where they stand, so they
    /// are served out only once such a join merged. With the least number of a reply whose
    /// merge is such a join's: the reply carrying the tell, or one after the peer's word.
    /// Invariant: a join answered before the peer told an entry not held clears nothing: the
    /// open stays (a Fetch of that entry is answered) until a join read after it merged.
    rejoin: BTreeMap<Unit, u64>,
    /// Outdated members reported served out (`Reported::Served`, with the service's mark), until what they are served moves.
    served_out: BTreeSet<Unit>,
    /// The highest position an Applied reported (reported positions, spec/sync-opens.md §6).
    applied: Option<Position>,
    /// Messages asking a report sent so far: each one's number, in send order.
    sent: u64,
    /// The highest number an Applied named (covering every message before it).
    reported: u64,
    /// The highest number an Applied with `stored` named: the peer stored its cursor.
    stored: u64,
    /// The cursors of messages asking a report not yet covered, each sealed afresh so an Applied
    /// names one message, with its number, the entries its `Added` events carried (counted held
    /// by the peer once an Applied covers it, `Streams::count_applied`) and, for a Stream, the
    /// Pulls this side had answered when it went (`pulls`). At most `REPORT_WINDOW`: no message
    /// asking a report goes past it, so each one an Applied may name is here.
    asked: VecDeque<Asked>,
    /// Pulls answered on the connection: the Streams sent since the last one follow its reply.
    pulls: u64,
    /// Entries of `asked` the peer told it does not hold (a refusal event) since its last
    /// Applied: the next Applied counts none of them held.
    told: BTreeSet<(Unit, BlobId)>,
    /// What the peer counts this node holding: entries it sent that this node holds as sent, each
    /// with this node's log end and memory mark when it applied them, put here as the Applied
    /// reporting them goes (`Streams::run`). No event of one at or below its marks is served
    /// the peer outside a listing from the start (spec/sync-streams.md §4 Reports); one at or below
    /// the position the peer reported applied goes, never served it again on the connection.
    pub(super) counted: BTreeMap<(Unit, BlobId), At>,
    /// Members whose listing from the start (a whole reply's, or a join from the start) is under
    /// way on this connection: served whole, with no entry left out for being counted.
    listing: BTreeSet<Unit>,
    /// Per member, the number of the last message carrying an event of it that asked a report:
    /// S's messages served are applied once `reported` reaches it (spec/sync-status.md §1 caught
    /// up). Kept while above `reported`.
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
    /// Members reported at a position of their own (a join not merged yet).
    own: BTreeSet<Unit>,
    /// Blobs whose bytes went inline in a message asking a report, with the last such message's
    /// number, until an Applied covers it or it leaves `asked`: the peer holds them or is taking
    /// them, so they go inline no more under any unit (`peer_holds_blob`); once applied, its
    /// stream shows them. At most the blobs of the messages in `asked`.
    inlined: BTreeMap<BlobId, u64>,
}

impl Serve {
    /// The follow cursor reached `pos`: what was logged up to it is pushed or skipped.
    fn followed_to(&mut self, pos: Position) {
        self.unpushed.retain(|_, p| *p > pos);
    }

    /// A message carrying `events`, asking a report with `cursor`, went out.
    fn served(&mut self, events: &[(Unit, Event)], cursor: Cursor) {
        self.sent += 1;
        let added = events.iter().filter_map(|(s, e)| if let Event::Added { blob_id, .. } = e { Some((*s, *blob_id)) } else { None }).collect();
        self.asked.push_back(Asked { cursor, n: self.sent, added, stream: None });
        for (s, e) in events {
            self.unapplied.insert(*s, self.sent);
            if let Event::Added { blob_id, blob: Some(_), .. } = e {
                self.inlined.insert(*blob_id, self.sent);
            }
        }
    }

    /// The message `served` last was a Stream, sent after the reply to the last Pull.
    fn streamed(&mut self) {
        let pulls = self.pulls;
        if let Some(a) = self.asked.back_mut() {
            a.stream = Some(pulls);
        }
    }

    /// Whether a message served asking a report is not reported applied with its cursor stored
    /// yet: the next message with a cursor asks one too, so the last is answered whatever it
    /// carries, and the position the peer stores is reported.
    fn owed(&self) -> bool {
        self.sent > self.stored
    }

    /// Whether `REPORT_WINDOW` messages asking a report are not reported applied: none more goes
    /// (spec/sync-streams.md §4 Reports).
    fn window_full(&self) -> bool {
        self.asked.len() >= REPORT_WINDOW
    }

    /// An Applied named `cursor`: the message it was sent with, and every one before it, is
    /// applied; the entries their `Added` events carried, less those the peer told it does not
    /// hold. A cursor of no message asking a report here (one dropped from `asked`, or not this
    /// connection's) covers nothing.
    fn reported_by(&mut self, cursor: &[u8]) -> Vec<(Unit, BlobId)> {
        let told = std::mem::take(&mut self.told);
        let Some((i, n)) = self.asked.iter().enumerate().find_map(|(i, a)| (a.cursor.as_slice() == cursor).then_some((i, a.n))) else { return Vec::new() };
        let sent: BTreeSet<(Unit, BlobId)> = self.asked.drain(..=i).flat_map(|a| a.added).filter(|x| !told.contains(x)).collect();
        self.reported = self.reported.max(n);
        let r = self.reported;
        self.unapplied.retain(|_, x| *x > r);
        self.inlined.retain(|_, x| *x > r);
        self.tell.retain(|_, (_, x)| x.is_none_or(|x| x > r));
        sent.into_iter().collect()
    }

    /// Tests only: what the next Applied of the peer is judged against beyond `asked`.
    pub(super) fn holding(&self) -> usize {
        self.told.len()
    }

    /// The peer told it does not hold entry `b` of S: kept for the next Applied only where a
    /// message it may report carried it. Whether S is an outdated member here, its report of
    /// served out taken back (`Reported::Unserved`).
    pub(super) fn told(&mut self, s: Unit, b: BlobId) -> bool {
        if self.asked.iter().any(|a| a.added.contains(&(s, b))) {
            self.told.insert((s, b));
        }
        // an outdated member left without what it was served (it was no member at the peer as it
        // applied it): served out only once a join of it merged
        if self.told_outdated.contains(&s) {
            // past every reply sent so far, one merging a join of it without a report included
            let after = self.merging.get(&s).map_or(0, |n| n + 1).max(self.sent + 1);
            self.rejoin.entry(s).and_modify(|n| *n = (*n).max(after)).or_insert(after);
            self.served_out.remove(&s);
            return true;
        }
        false
    }

    /// Refusals told of entries no message in `asked` carries any more count for nothing.
    fn keep_told(&mut self) {
        let asked = &self.asked;
        self.told.retain(|x| asked.iter().any(|a| a.added.contains(x)));
    }

    /// A Pull naming `cursor` came: its reply reads again from there, so the Streams sent since
    /// the last reply after the message `cursor` names (each, where it names none of them) report
    /// nothing; the requester applying one does not report it (spec/sync-streams.md §4 Reports).
    fn pulled_at(&mut self, cursor: Option<&[u8]>) {
        let named = cursor.and_then(|c| self.asked.iter().position(|a| a.cursor.as_slice() == c));
        let pulls = self.pulls;
        let mut i = 0;
        self.asked.retain(|a| {
            let keep = a.stream != Some(pulls) || named.is_some_and(|x| i <= x);
            i += 1;
            keep
        });
        self.keep_told();
        self.pulls += 1;
    }

    /// Whether the peer counts this node holding entry `b` of S as of its event at `pos` (its
    /// memory event `mem`, an ephemeral entry's): none served it outside a listing from the start.
    fn counts(&self, s: &Unit, b: &BlobId, at: At) -> bool {
        !self.listing.contains(s)
            && self.counted.get(&(*s, *b)).is_some_and(|m| match (at, m) {
                (At::Log(pos), At::Log(mark)) => pos <= *mark,
                (At::Memory(n), At::Memory(mark)) => n < *mark,
                _ => false,
            })
    }
}

/// An entry an `Added` event carried to the peer: its unit and blob.
pub(super) type Sent = (Unit, BlobId);

/// A message asking a report (`Serve::asked`).
#[derive(Clone, Debug)]
struct Asked {
    cursor: Cursor,
    n: u64,
    added: Vec<Sent>,
    stream: Option<u64>,
}

/// Where an event stands: a log position, or an ephemeral entry's memory counter. As a mark
/// (`Serve::counted`): where this node's log (an ephemeral entry's: its memory part) stood when
/// it applied the entry its peer sent: its end, or the counter its next memory event takes.
#[derive(Clone, Copy, Debug)]
pub(super) enum At {
    Log(Position),
    Memory(u64),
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

/// Whether the peer on `conn` is shown part of S alone (`shown`): it holds S's thing as a stub, as
/// it declared opening S (spec/sync-opens.md §4 Source).
pub(super) fn as_stub(ctx: &Ctx, conn: ConnId, s: &Unit) -> bool {
    ctx.shared.members(conn).get(s).is_some_and(|m| m.class == SourceClass::Stub)
}

/// Whether member S on `conn` is outdated (spec/sync-opens.md §6).
fn outdated(ctx: &Ctx, conn: ConnId, s: &Unit) -> bool {
    ctx.shared.members(conn).get(s).is_some_and(|m| m.outdated.is_some())
}

/// Whether entry `e` of S is shown the peer on `conn`: to an outdated member, an superseding entry of its
/// epoch or one carrying the claim key it proved alone (spec/sync-opens.md §6), judged by what the
/// entry is, never where it sits in the log; to one held as a stub, a role entry alone
/// (`role_entry`).
fn shown(ctx: &mut Ctx, conn: ConnId, s: &Unit, e: &Entry) -> bool {
    match ctx.shared.members(conn).get(s).map(|m| (m.outdated.clone(), m.class)) {
        // Invariant: an outdated member is served nothing but the superseding entries of the
        // epochs its peer proved, each wrapped under an epoch a holder of that one holds, and those
        // boxing the holders whose claim keys it proved (a claim key at the head here: nothing
        // written after a holder's removal boxes it): what it is served depends on no position,
        // so neither this node's arrival order nor when it judged the open lets later writes
        // through
        Some((Some(sv), _)) => {
            sv.at.iter().any(|(role, epoch)| ctx.ground.supersedes_epoch(s, *role, epoch, &e.blob))
                || sv.claims.iter().any(|k| ctx.or_fail(ctx.store.carries_claim(s, &e.blob, k)).unwrap_or(false))
        }
        Some((None, SourceClass::Stub)) => role_entry(ctx, s, e),
        _ => true,
    }
}

/// Whether entry `e` of S is a role entry: by its stamp or deposit signature where this node
/// keeps S in a blind store (`Entry::role`), else by its own judgement of what the blob holds.
fn role_entry(ctx: &mut Ctx, s: &Unit, e: &Entry) -> bool {
    e.role || (ctx.store.holding(s).is_some_and(Holding::opens) && ctx.ground.role_entry(s, &e.blob))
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
        // the Pull ends the reports of the Streams it passed over; a requester holds at most
        // `REPORT_WINDOW` messages in hand, so one pulling past the window is refused
        let serve = self.serve.entry(conn).or_default();
        serve.pulled_at(p.cursor.as_ref().map(|c| c.as_bytes()));
        if serve.window_full() {
            serve.follow = None;
            ctx.wire.answer(conn, id, Msg::Error { id, code: Code::DECLINED });
            return;
        }
        let named: Vec<Unit> = p.joins.iter().filter_map(|(n, _)| ctx.store.unit_named(n)).collect();
        match self.reply(ctx, conn, id, p) {
            Ok(r) => ctx.wire.answer(conn, id, Msg::PullReply(Box::new(r))),
            Err(_) => ctx.wire.answer(conn, id, Msg::Error { id, code: Code::DECLINED }),
        }
        self.unshared_joined(ctx, conn, &named);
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
        // SN_inc, SN_copies: a cursor not of this history (or past its end) names no position:
        // every member from the start. A cursor below the deletion horizon: the same, trimmed.
        // SN_echoanchor: an anchor naming no position of this history (a store restored from
        // before it) the same, whatever the horizon: what the requester counts this node holding
        // stands on a history it lacks (spec/sync-streams.md §4 Reports)
        let lost = match &p.anchor {
            Some(a) => ctx.store.position(a.as_bytes())?.is_none(),
            None => false,
        };
        let named = own.iter().chain(joins.iter().filter_map(|(_, _, p)| p.as_ref()));
        let mut whole = own.is_none() || own == Some(None) || lost;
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
        // the Pull's cursor says where to read on from (what the requester received), never
        // what it applied: only an Applied reports that
        // reported positions: the first Pull's cursor, each join's in the first Pull naming it
        if !serve.pulled {
            serve.pulled = true;
            if !whole && let (Some(c), Some(Some(pos))) = (&p.cursor, own) {
                serve.applied = Some(pos);
                ctx.reported.push(Reported::Stream(conn, pos, c.as_bytes().to_vec()));
            }
        }
        // each join's position in the first Pull naming it (a whole one reads it from the start:
        // none, and it follows the stream once the reply is covered)
        for (s, c, pos) in &joins {
            if members.contains(s) && serve.named.insert(*s) {
                serve.own.insert(*s);
                let at = if whole { None } else { pos.flatten().zip(c.clone()) };
                ctx.reported.push(Reported::Member(conn, *s, at));
            }
        }
        if p.ephemeral {
            serve.eph = members.iter().map(|s| (*s, 0)).collect();
        }
        for (s, ..) in &joins {
            if members.contains(s) {
                serve.eph.insert(*s, 0);
            }
        }
        let mut page = Page::new(p.max_reply, joins.len() * JOIN_LEN);
        // the stream part: every member not joining, after the stream's cursor (SN_gate: the
        // shared set now)
        let joining: BTreeSet<Unit> = if whole { BTreeSet::new() } else { joins.iter().map(|(s, ..)| *s).collect() };
        let stream: BTreeSet<Unit> = members.iter().filter(|s| !joining.contains(*s)).copied().collect();
        let from = if whole { None } else { p.cursor.as_ref().map(|c| c.as_bytes().to_vec()) };
        let start = if whole { 0 } else { own.flatten().unwrap_or(0) };
        // a listing from the start is served whole until its end: its members' and each join's
        // from the start (SN_echocount: the requester's listing replaces presence by what it lists)
        let serve = self.serve.entry(conn).or_default();
        if whole {
            serve.listing = members.iter().copied().collect();
        }
        for (s, c, _) in &joins {
            if c.is_none() && !whole {
                serve.listing.insert(*s);
            }
        }
        let read = self.read_into(ctx, conn, &mut page, &stream, None, from, start)?;
        if !read.more {
            let serve = self.serve.entry(conn).or_default();
            serve.listing.retain(|s| joining.contains(s));
        }
        // joins: each from its own cursor; one that reaches the log's end merges
        let mut reply_joins = Vec::new();
        let mut joins_left = BTreeSet::new();
        let mut merged = Vec::new();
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
                let one = BTreeSet::from([s]);
                let r = self.read_into(ctx, conn, &mut page, &one, Some(s), c, pos.flatten().unwrap_or(0))?;
                if r.more {
                    joins_left.insert(s);
                    reply_joins.push((s.name(), wire_cursor(&r.cursor)));
                } else {
                    merged.push(s);
                    let serve = self.serve.entry(conn).or_default();
                    serve.unjoined.remove(&s);
                    serve.listing.remove(&s);
                }
            }
        } else {
            // joins ignored, but one of a member not shared here is still answered so; every
            // member at a position of its own follows the stream once this reply is covered
            let serve = self.serve.entry(conn).or_default();
            merged.extend(serve.own.iter().copied());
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
            page.events.extend(self.tells(ctx, conn, true));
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
        let report = read.cursor.is_some() && (!page.events.is_empty() || serve.owed());
        let cursor = match read.cursor {
            Some(c) if report => {
                let c = fresh(ctx, c)?;
                self.serve.entry(conn).or_default().served(&page.events, c.clone());
                self.sent_tells(conn, &page.events);
                Some(c)
            }
            c => c,
        };
        // the joins this reply merged follow the stream once an Applied covers it
        let serve = self.serve.entry(conn).or_default();
        let n = if report { serve.sent } else { serve.sent + 1 };
        serve.merging.extend(merged.into_iter().map(|s| (s, n)));
        let cursor = wire_cursor(&cursor);
        let from_start: Vec<Unit> = if whole { members.iter().copied().collect() } else { joins_from_start.into_iter().filter(|s| members.contains(s)).collect() };
        self.offered(ctx, conn, &page.events, &from_start);
        Ok(PullReply { id, events: crate::streams::named_events(page.events), cursor, whole, trimmed, more: read.more, report, joins: reply_joins })
    }

    /// Reads `members`' events after `from` (none: the start) into `page`; `one`: a join's read
    /// of that unit alone (its index), else the log.
    #[allow(clippy::too_many_arguments)]
    fn read_into(&mut self, ctx: &mut Ctx, conn: ConnId, page: &mut Page, members: &impl Members, one: Option<Unit>, from: Option<Cursor>, start: Position) -> Result<Read> {
        let mut cursor = from;
        let mut pos = start;
        if members.is_empty() {
            let (end, _) = ctx.store.log_bounds()?;
            let at = ctx.store.cursor_at(end)?;
            return Ok(Read { cursor: at.or(cursor), pos: end.max(pos), more: false });
        }
        let inline = self.serve.get(&conn).map_or(0, |s| s.inline);
        loop {
            let r = match one {
                Some(s) => ctx.store.read_sync(&s, cursor.as_ref(), CHUNK)?,
                None => ctx.store.read_log(members, cursor.as_ref(), CHUNK)?,
            };
            self.work.served += r.events.len() as u64;
            for e in &r.events {
                if let Some((s, ev, inlined)) = self.event(ctx, conn, page, inline, e.pos, &e.event)?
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

    /// A log event at `pos` as sent: an add carries its entry as held now (none if it left
    /// since, or the peer counts this node holding it as of this event, `Serve::counts`).
    fn event(&mut self, ctx: &mut Ctx, conn: ConnId, page: &Page, inline: u64, pos: Position, e: &NodeEvent) -> Result<Option<(Unit, Event, bool)>> {
        Ok(match *e {
            NodeEvent::Added(s, b) => {
                if self.serve.get(&conn).is_some_and(|x| x.counts(&s, &b, At::Log(pos))) {
                    return Ok(None);
                }
                let Some(entry) = ctx.store.entry(&s, &b)? else { return Ok(None) };
                if !shown(ctx, conn, &s, &entry) {
                    return Ok(None);
                }
                // its bytes read (made again, where the engine keeps its seal) only to inline them
                let fits = inline > 0 && !page.inlined.contains(&b) && ctx.store.blob_len(&b)?.is_some_and(|n| n <= inline) && !self.peer_holds_blob(ctx, conn, &b);
                let blob = if fits { ctx.ground.bytes(ctx.store, &b)? } else { None };
                let inlined = blob.is_some();
                Some((s, Event::Added { blob_id: b, blob, wrap: entry.wrap, stamp: entry.stamp }, inlined))
            }
            // an outdated member is served no deletion, head or began event (spec/sync-streams.md §4
            // Outdated members): the head names the keys after its epoch; it joins once whole again
            NodeEvent::Deleted { unit, .. } | NodeEvent::Head(unit) | NodeEvent::Began(unit) if outdated(ctx, conn, &unit) => None,
            NodeEvent::Deleted { unit, blob, .. } => Some((unit, Event::Deleted(blob), false)),
            NodeEvent::Head(s) => ctx.store.head(&s)?.map(|h| (s, Event::Head(h.wire()), false)),
            // a listing of S from the start lists S's incarnation whole: its began event says
            // nothing there (spec/sync-opens.md §6 Incarnations)
            NodeEvent::Began(s) if self.serve.get(&conn).is_some_and(|x| x.listing.contains(&s)) => None,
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
    /// naming the blob here (`known`), or its bytes went to it inline on this connection in a
    /// message not reported applied yet. Its bytes go to it inline under no unit (spec/wire.md
    /// §11.2 Pull): a blob several units carry (a key record, a commit under its thing's unit
    /// and its admin's) crosses a connection once; the peer takes another entry of it with the
    /// bytes it holds (spec/sync-streams.md §4 Bodies).
    fn peer_holds_blob(&self, ctx: &mut Ctx, conn: ConnId, b: &BlobId) -> bool {
        if self.serve.get(&conn).is_some_and(|x| x.inlined.contains_key(b)) {
            return true;
        }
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
        // no ephemeral entry is a role entry or ends an epoch: a peer holding S's thing as a stub,
        // or an outdated member, is listed none
        let listing: Vec<(Unit, u64)> = listing.into_iter().filter(|(s, _)| ctx.shared.members(conn).contains_key(s) && !outdated(ctx, conn, s) && !as_stub(ctx, conn, s)).collect();
        self.work.members += listing.len() as u64;
        for (s, mut at) in listing {
            loop {
                let (evs, last) = ctx.store.read_memory(&s, at, CHUNK);
                if evs.is_empty() {
                    page.eph.insert(s, last);
                    break;
                }
                for (n, b, present) in evs {
                    if present && self.serve.get(&conn).is_some_and(|x| x.counts(&s, &b, At::Memory(n))) {
                        at = n;
                        continue;
                    }
                    let ev = if present {
                        let (Some(entry), Some(bytes)) = (ctx.store.entry(&s, &b)?, ctx.ground.bytes(ctx.store, &b)?) else {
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
    /// not fit. An event 5 due with nothing else to push goes by a Stream of its own.
    pub(super) fn push(&mut self, ctx: &mut Ctx, conn: ConnId) -> Result<bool> {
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
        // the shared set now, read per event: a push costs its events, not the members
        let members = ctx.shared.members(conn);
        let mut acted = false;
        if end > f.pos || mem_moved {
            let mut page = Page::new(REPLY_BUDGET as u64, 0);
            let read = if end > f.pos { self.read_into(ctx, conn, &mut page, members, None, f.cursor.clone(), f.pos)? } else { Read { cursor: f.cursor.clone(), pos: f.pos, more: false } };
            if mem_moved {
                let since = self.serve.get(&conn).map_or(0, |s| s.mem_mark);
                let moved: BTreeSet<Unit> = ctx.store.memory_since(since).into_iter().map(|(_, s)| s).collect();
                self.ephemeral(ctx, conn, &mut page, Some(&moved))?;
            }
            if read.cursor.is_some() {
                page.events.extend(self.tells(ctx, conn, false));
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
                s.streamed();
                self.sent_tells(conn, &events);
                let s = self.serve.entry(conn).or_default();
                s.eph.extend(page.eph);
                if !page.full && !read.more {
                    s.mem_mark = mark;
                }
                acted = true;
            }
        }
        // a change of whether a member is outdated, told at once
        let Some(f) = self.serve.get(&conn).and_then(|s| s.follow.clone()) else { return Ok(acted) };
        let Some(at) = f.cursor.clone() else { return Ok(acted) };
        let events = self.tells(ctx, conn, false);
        if events.is_empty() {
            return Ok(acted);
        }
        let at = fresh(ctx, at)?;
        let st = Stream { events: crate::streams::named_events(events.clone()), cursor: wire_cursor(&Some(at.clone())), report: true, seq: f.seq };
        if !ctx.wire.push(conn, Msg::Stream(Box::new(st))) {
            // told by the next message instead
            return Ok(acted);
        }
        let serve = self.serve.entry(conn).or_default();
        serve.served(&events, at);
        serve.streamed();
        self.sent_tells(conn, &events);
        let serve = self.serve.entry(conn).or_default();
        if let Some(x) = serve.follow.as_mut() {
            x.seq += 1;
        }
        acted = true;
        Ok(acted)
    }

    /// What the peer owes this side's stream on `conn` (spec/sync-streams.md §1 Stall): an
    /// Applied, or a Pull ending it, for each message asking a report not reported (by the oldest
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
        let shared = ctx.shared;
        let mut found = Vec::new();
        loop {
            let r = ctx.store.read_log(shared.members(conn), cursor.as_ref(), CHUNK)?;
            self.work.served += r.events.len() as u64;
            for e in &r.events {
                pos = pos.max(e.pos);
                // an outdated member's own: only what it is served (`shown`)
                if let NodeEvent::Added(s, b) = e.event
                    && outdated(ctx, conn, &s)
                    && !ctx.store.entry(&s, &b)?.is_some_and(|x| shown(ctx, conn, &s, &x))
                {
                    continue;
                }
                if matches!(e.event, NodeEvent::Deleted { unit, .. } | NodeEvent::Head(unit) | NodeEvent::Began(unit) if outdated(ctx, conn, &unit)) {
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
            if x.eph.get(&s).is_some_and(|at| *at < n) && members.get(&s).is_some_and(|m| m.outdated.is_none()) {
                out.insert(s);
            }
        }
    }

    /// Each outdated member on `conn` the peer applied everything it is served now of, reported to
    /// opens once (spec/sync-opens.md §6 Served out): told outdated and that reported applied, no
    /// event of it served or logged past the follow cursor unapplied, no join of it under way or
    /// due, and the stream following. O(outdated members told on `conn`).
    pub(super) fn served_out(&mut self, ctx: &mut Ctx, conn: ConnId, busy: &BTreeSet<Unit>) {
        let Some(x) = self.serve.get(&conn).filter(|x| x.follow.is_some()) else { return };
        let members = ctx.shared.members(conn);
        let out: Vec<(Unit, [u8; 32])> = x
            .told_outdated
            .iter()
            .filter(|s| !x.served_out.contains(*s) && !busy.contains(*s) && !x.tell.contains_key(*s) && !x.rejoin.contains_key(*s) && !x.merging.contains_key(*s))
            .filter_map(|s| Some((*s, members.get(s)?.outdated.as_ref()?.mark)))
            .collect();
        let Some(x) = self.serve.get_mut(&conn) else { return };
        for (s, mark) in out {
            x.served_out.insert(s);
            ctx.reported.push(Reported::Served(conn, s, mark));
        }
    }

    /// An Applied: the requester applied the message `cursor` names and every one before it, and
    /// holds what they sent it but what it told it does not (`count_applied`); `anchor` is a
    /// position of its own log at or past its events of them. `stored`: it stored that cursor too
    /// (spec/sync-opens.md §6 reported positions), which a page of a listing from the start is not.
    pub(super) fn on_applied(&mut self, ctx: &mut Ctx, conn: ConnId, cursor: Cursor, stored: bool, anchor: Option<Cursor>) {
        let Some(Some(pos)) = ctx.or_fail(ctx.store.position(&cursor)) else { return };
        let serve = self.serve.entry(conn).or_default();
        let sent = serve.reported_by(&cursor);
        if stored {
            if serve.applied.is_none_or(|p| p < pos) {
                serve.applied = Some(pos);
                ctx.reported.push(Reported::Stream(conn, pos, cursor));
            }
            // what the peer counts this node holding at or below where it applied (its ephemeral
            // listing read past) is served it no more on this connection
            let eph = serve.eph.clone();
            serve.counted.retain(|(s, _), m| match m {
                At::Log(mark) => *mark > pos,
                At::Memory(mark) => eph.get(s).is_none_or(|n| *mark > *n + 1),
            });
        }
        self.count_applied(ctx, conn, sent, anchor);
        if !stored {
            return;
        }
        let serve = self.serve.entry(conn).or_default();
        serve.stored = serve.reported;
        // a merge is covered by message order, never by position: an Applied of a message sent
        // before the merging reply may name the very position the merge stood at
        let r = serve.reported;
        let merged: Vec<(Unit, u64)> = serve.merging.iter().filter(|(_, n)| **n <= r).map(|(s, n)| (*s, *n)).collect();
        for (s, n) in merged {
            serve.merging.remove(&s);
            if serve.rejoin.get(&s).is_some_and(|due| *due <= n) {
                serve.rejoin.remove(&s);
            }
            serve.own.remove(&s);
            ctx.reported.push(Reported::Merged(conn, s));
        }
    }

    /// A member joined, as server: one opened after the first Pull is not caught up until a
    /// reply reads it for the peer (it has no reported position until a join names it:
    /// `Positions::opened`).
    pub(super) fn served_joined(&mut self, ctx: &mut Ctx, conn: ConnId, s: Unit) {
        if let Some(serve) = self.serve.get_mut(&conn)
            && serve.pulled
        {
            serve.own.insert(s);
            serve.unjoined.insert(s);
        }
        self.served_outdated(ctx, conn, s);
    }

    /// A member left, as server: a later join is another, reported afresh.
    pub(super) fn served_left(&mut self, conn: ConnId, s: &Unit) {
        let Some(serve) = self.serve.get_mut(&conn) else { return };
        serve.listing.remove(s);
        serve.named.remove(s);
        serve.merging.remove(s);
        serve.unapplied.remove(s);
        serve.unpushed.remove(s);
        serve.joins_left.remove(s);
        serve.unjoined.remove(s);
        serve.own.remove(s);
        serve.eph.remove(s);
        serve.tell.remove(s);
        serve.told_outdated.remove(s);
        serve.rejoin.remove(s);
        serve.served_out.remove(s);
    }

    /// Member S was outdated or became whole again (or joined): the change is told (spec/sync-streams.md
    /// §4 Outdated members). Whole again where it was never told outdated here tells nothing.
    pub(super) fn served_outdated(&mut self, ctx: &mut Ctx, conn: ConnId, s: Unit) {
        let now = outdated(ctx, conn, &s);
        let serve = self.serve.entry(conn).or_default();
        // the log past the follow cursor is read again for the shared set now (`scan_unpushed`)
        serve.scanned = None;
        serve.served_out.remove(&s);
        if now {
            serve.tell.insert(s, (true, None));
        } else if serve.told_outdated.remove(&s) {
            serve.tell.insert(s, (false, None));
        } else {
            serve.tell.remove(&s);
        }
    }

    /// The event 5s due on `conn` in a message with a cursor (spec/sync-streams.md §4 Outdated
    /// members): each change not sent yet, and in a reply (`reply`) each not reported applied
    /// too, since the requester applies no Stream after one it did not apply until that reply.
    /// Invariant: no message the requester applies moves an outdated member's position past where
    /// it stood when it was outdated: the first message after the change carries it, and every
    /// later one it applies follows that one or is a reply carrying it again.
    fn tells(&self, ctx: &Ctx, conn: ConnId, reply: bool) -> Vec<(Unit, Event)> {
        let Some(serve) = self.serve.get(&conn) else { return Vec::new() };
        let members = ctx.shared.members(conn);
        serve.tell.iter().filter(|(s, (_, n))| members.contains_key(*s) && (reply || n.is_none())).map(|(s, (e, _))| (*s, Event::Outdated(*e))).collect()
    }

    /// The message `served` last numbered, carrying `events`, went out: its event 5s are sent.
    fn sent_tells(&mut self, conn: ConnId, events: &[(Unit, Event)]) {
        let Some(serve) = self.serve.get_mut(&conn) else { return };
        let n = serve.sent;
        for (s, e) in events {
            let Event::Outdated(e) = e else { continue };
            if let Some(t) = serve.tell.get_mut(s).filter(|t| t.0 == *e) {
                t.1 = Some(n);
            }
            // told outdated again: the requester joins it again from where it stands
            if *e && !serve.told_outdated.insert(*s) {
                serve.rejoin.entry(*s).and_modify(|x| *x = (*x).max(n)).or_insert(n);
            }
        }
    }

    /// A Fetch (spec/wire.md §11.2 Fetch; 14 before a shared set): each ID's entry of its unit with its bytes, in
    /// request order, a prefix of them within `max_reply`; none for one not held, of a unit not
    /// shared here, or (an outdated member) no superseding entry of its epoch.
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

    /// A Want (spec/wire.md §11.2 Want, 14 before a shared set; spec/sync-judgement.md §4 Asked by ID): for each commit, in
    /// request order, an entry of its body under its unit this node holds or makes, a prefix of
    /// them within `max_reply`; none under a unit not shared here, not read here, open to a peer
    /// holding it as a stub, or outdated (served by the stream alone).
    pub(super) fn on_want(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, max_reply: u64, ids: Vec<(crate::types::UnitName, Vec<osis_base::CommitId>)>) {
        if !ctx.shared.agreed(conn) {
            ctx.wire.answer(conn, id, Msg::Error { id, code: Code::DECLINED });
            return;
        }
        let mut left = (max_reply as usize).min(REPLY_BUDGET).saturating_sub(OVERHEAD);
        let mut items = Vec::new();
        for (n, c) in ids.into_iter().flat_map(|(s, cs)| cs.into_iter().map(move |c| (s, c))) {
            let s = ctx.store.unit_named(&n).filter(|s| ctx.shared.members(conn).contains_key(s) && ctx.store.holding(s) == Some(Holding::Read) && !as_stub(ctx, conn, s) && !outdated(ctx, conn, s));
            let entry = match s {
                Some(s) => {
                    let r = ctx.ground.want(ctx.store, &s, &c);
                    ctx.or_fail(r).flatten()
                }
                None => None,
            };
            let n = entry.as_ref().map_or(40, |(v, ..)| v.len() + 200);
            if n > left && !items.is_empty() {
                break;
            }
            left = left.saturating_sub(n);
            items.push(osis_proto::WantedItem { commit: c, entry });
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
