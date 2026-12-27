//! Streams and flow control (spec/sync-streams.md §3-§5, spec/wire.md §11.2 Pull, PullReply,
//! Stream, Applied, Fetch; spec/sync-judgement.md §4 `known`).
//!
//! **Principle:** every node pulls each member of a connection's shared set from its peer by one
//! stream over that peer's node log; a push only continues a pull, and a gap is repaired by
//! reading again, never by trusting order. A position is stored only once what it covers is
//! applied, so a lost or replayed message costs a re-read, never a wrong view (retired
//! model: NetStream, notes/testing.md, Retired models).
//!
//! Both sides of a connection serve (`serve`: answering Pulls and Fetches, pushing under
//! `follow`) and pull (`pull`: Pulls, joins, applying in order, fetching bodies one source at a
//! time). What each source showed is `known`, a row per entry (stamped, so `read`, `unread` and
//! `status` follow it by key); what this node wants of an entry it lacks is `want`'s, judged again
//! as its inputs move. Members come and go by `Moved` from opens, a kept record's all at once as it is taken
//! or released (`Moved::Taken`, `Released`); the reported positions a requester gives
//! this side as server go back to opens as `Reported`.
//!
//! The core runs over `Ctx` (the store, the engine's part as `Ground`, the connections as `Wire`,
//! opens' shared set as `Shared`), so its rules run against scripted peers; the product's entry
//! points build it from `Cx`, `Sessions` and `Opens`.
//!
//! State: per connection, as server, the follow cursor and `seq`, the
//! ephemeral listing, the joins awaiting their merge's report, the messages asking a report not
//! yet reported (by cursor), the members joined and not read for the peer since; as requester, the Pull out, the
//! received cursors, `seq` applied, gaps, messages in hand awaiting an Applied, the fetch queue
//! and the fetches out; per source (a peer's record, or the connection) the stored cursor, the
//! members at the stream, joins in pages and where members that left stopped; `known` per source
//! (a row per entry shown, those of entries not held keeping their announcement); the wants of
//! entries lacked; the blobs asked from some source.
//!
//! Durable (spec/sync-streams.md §3 Durability): a record source's place (the stream's cursor,
//! members at it, joins, where members that left stopped) and what it showed (`known`) are rows of
//! its record, written by the transaction that applies what they cover; a connection's are in
//! memory and go with it. A record's place is held in memory as long as opens holds the record
//! (`record_left`), so a reconnect reads and writes nothing of it per member.
//!
//! Relay-only entries: `relay` (notes/ephemeral.md, In osis-sync).
//!
mod known;
mod pull;
mod relay;
mod serve;
mod want;

pub use known::{Known, Row as KnownRow};

use crate::opens::{Member, Moved, Opens, Reported};
use crate::types::Unit;
use crate::types::Ask;
use crate::session::{Incoming, Sessions, To};
use crate::store::{Source, Store};
use crate::types::{ConnId, Cx, Entry, Error, FromEngine, OrFail, Position, RecordId, Result, Wrap};
use osis_base::memo::{Effects, Stamped, StampedSet};
use osis_base::{BlobId, Mono, Time};
use osis_engine::Engine;
use osis_blob::Stamp;
use osis_engine::sync::{BodyId, HeldBlob, Opened};
use osis_proto::{Id, Msg};
use std::collections::{BTreeMap, BTreeSet};

/// Bytes a requester lets a server inline per body while a member has no other source
/// (spec/sync-streams.md §4 Bodies; local policy). At 0 every body costs a Fetch round trip; at
/// infinity whole blobs come inline, and each again from every source once a second one joins.
pub const INLINE_LIMIT: u64 = 16 * 1024;

/// Fetches a requester keeps out per connection (spec/sync-streams.md §5: how many are asked at
/// a time is local policy). At 0 nothing is fetched; at infinity the window alone bounds them.
pub const FETCHES_OUT: usize = 2;

/// How long a blob counts as asked at one source before another that has it is asked too
/// (spec/sync-streams.md §4 Bodies: the Stall rule's wait).
pub const ASKED_MS: u64 = crate::session::STALL_TIMEOUT_MS;

/// What opening a pulled body did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    /// It opened to what no entry keeps: a piece a held body waits for.
    Taken,
    /// It opened to a commit held here, or to records: the entry is kept as it came (spec/sync-judgement.md §4
    /// Own store: a held blob goes on verbatim).
    Held,
    NotOpen,
    /// It opened to a commit that pends here (spec/commits.md §4 Pending storage): the entry is
    /// kept as its carrier (`store::Follow`).
    Pends,
    /// It opened to a role commit no part of which could have applied by what is held here (spec/sync-store.md §3): as
    /// one never received, and wanted again once a write comes on one of these grants.
    Refused(BTreeSet<(osis_base::Actor, osis_base::Tid)>),
    /// It opened and is bad, or its bytes are not its ID's: asked again elsewhere.
    Bad,
}

/// A body's place in the fill order (spec/sync-streams.md §4 Fill order, §5 First sync).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rank {
    /// A role entry.
    Role,
    /// It opens, at this fetch order (order 0 first).
    Order(u64),
    /// It does not open (yet): kept, and opened by the store as a key of S's thing arrives
    /// (`store::Follow`, shut).
    Unopened,
}

/// The engine's part of a pull.
pub trait Ground {
    /// The step failed where its caller could not return the failure (`Ctx::or_fail`): the
    /// node closes (`Engine::close`).
    fn fail(&mut self) {}
    /// Opens the entry's wrap and takes what the blob holds (`Engine::open_entry`).
    fn open(&mut self, s: &Unit, e: &Entry, bytes: &[u8]) -> Result<Opening>;
    /// The body's place in the fill order, at a node opening S.
    fn rank(&mut self, s: &Unit, b: &BlobId, wrap: &Wrap) -> Rank;
    /// Whether a store of S takes `stamp` of entry `b` under `wrap` now: it verifies, and its path gives write
    /// by the roster held here (`Engine::stamp_taken`).
    fn stamp_taken(&mut self, s: &Unit, b: &BlobId, wrap: &Wrap, stamp: &Stamp) -> bool;
    /// The permissions units of the actors S's thing reaches, by which its stamps are judged beside its own role entries.
    fn permissions(&mut self, _s: &Unit) -> Vec<Unit> {
        Vec::new()
    }
    /// Whether record blob `b` was opened here: it counts while held here or shown at a source, and a fetch
    /// would only open it again.
    fn counted(&mut self, _s: &Unit, _b: &BlobId) -> bool {
        false
    }
    /// Whether a commit here waits for blob `b`: a page of its parts, or a piece of its header's lists.
    fn awaited(&mut self, _b: &BlobId) -> bool {
        false
    }
    /// The blobs commits here came to wait for since the last call, the first naming every one.
    fn awaited_added(&mut self, _f: &mut Option<osis_base::memo::Feed<BlobId>>) -> Vec<BlobId> {
        Vec::new()
    }
    /// The blobs of the commits here that wait for blob `b`.
    fn awaited_by(&mut self, _b: &BlobId) -> BTreeSet<BlobId> {
        BTreeSet::new()
    }
    /// The grants a write of which came or went since the last call: a role commit refused for one is wanted again.
    fn grants_written(&mut self, _f: &mut Option<osis_base::memo::Feed<(osis_base::Actor, osis_base::Tid)>>) -> Vec<(osis_base::Actor, osis_base::Tid)> {
        Vec::new()
    }
    /// Whether the engine knows blob `b`: of a commit it holds or judged (its checked rows), or a
    /// linked blob it took (`Opening::Taken`). Such a blob's want is its commit body's (`read`).
    fn holds(&mut self, _b: &BlobId) -> bool {
        false
    }
    /// This node's own relay-only commits not sent yet, sealed per unit, each with this node's stamp
    /// (`Engine::take_relays`).
    fn own_relays(&mut self) -> Result<Vec<(Unit, Relay)>> {
        Ok(Vec::new())
    }
    /// A relay-only blob received under read S, opened and delivered: whether it was new here; none where it does
    /// not open as given.
    fn open_relay(&mut self, _s: &Unit, _e: &Entry, _bytes: &[u8]) -> Result<Option<bool>> {
        Ok(None)
    }
    /// An entry that opened to a pending commit was not kept: the records it carried loose go
    /// (its entry carrier is the store follow's verdict).
    fn unkept(&mut self, _store: &Store, _b: &BlobId) -> Result<()> {
        Ok(())
    }
    /// Blob `b`'s bytes held here (`store::blob_bytes`: made again where the engine keeps its
    /// seal).
    fn bytes(&mut self, store: &Store, b: &BlobId) -> Result<Option<Vec<u8>>> {
        store.kept_bytes(b)
    }
    /// An entry of body `id` under S this node holds or makes, whatever its own judgement
    /// of the body (spec/sync-judgement.md §4 Asked by ID): its store's entry holding the body,
    /// else a fresh encryption of the body under S; none where it holds no whole body.
    fn want(&mut self, _store: &Store, _s: &Unit, _id: &BodyId) -> Result<Option<Given>> {
        Ok(None)
    }
}

/// An entry given outside any stream (a Want's answer): the blob, its wrap and stamp.
pub type Given = (Vec<u8>, Wrap, Option<Stamp>);

/// A relay-only blob of this node's.
pub struct Relay {
    pub blob: BlobId,
    pub bytes: Vec<u8>,
    pub wrap: Wrap,
    pub stamp: Option<Stamp>,
}

/// How streams reaches a connection. The product's is `Sessions`.
pub trait Wire {
    /// Sends a request (its id chosen there); none when the connection is gone.
    fn request(&mut self, c: ConnId, m: Msg) -> Option<Id>;
    fn answer(&mut self, c: ConnId, id: Id, m: Msg);
    /// A push under spec/sync-streams.md §2: `false` when it does not fit now.
    fn push(&mut self, c: ConnId, m: Msg) -> bool;
}

/// What streams reads of opens: the shared set, agreement, the record, reported positions.
pub trait Shared {
    fn members(&self, c: ConnId) -> &BTreeMap<Unit, Member>;
    /// Whether the connection runs its shared set (`Opens::agreed`): this side pulls on it, and serves it.
    fn agreed(&self, c: ConnId) -> bool;
    fn record(&self, c: ConnId) -> Option<RecordId>;
    /// Member S's reported position (spec/sync-opens.md §6), as opens folded streams' reports.
    fn reported(&self, c: ConnId, s: &Unit) -> Option<Position>;
    /// Whether anything waits for the source `at` on S (`Opens::counts`).
    fn counts(&self, _at: Source, _s: &Unit) -> bool {
        true
    }
    /// Whether member S is served on `c`, not only pulled (`Opens::gives`).
    fn gives(&self, c: ConnId, s: &Unit) -> bool;
}

/// What one step gives streams.
pub struct Ctx<'a> {
    pub store: &'a mut Store,
    pub ground: &'a mut dyn Ground,
    pub wire: &'a mut dyn Wire,
    pub shared: &'a dyn Shared,
    /// The wall clock: a relay's expiry and `ts` are judged by it.
    pub now: Time,
    /// The monotonic clock streams' waits run on.
    pub mono: Mono,
    /// Reported positions for opens (`Opens::reported`).
    pub reported: &'a mut Vec<Reported>,
}

impl Ctx<'_> {
    /// `r`'s value; its error fails the step (`types::OrFail`): the ground and the store close.
    pub(crate) fn or_fail<T>(&mut self, r: Result<T>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(e) => {
                debug_assert!(e.is_store(), "a sync step failed on a fault: {e}");
                self.ground.fail();
                self.store.fail();
                None
            }
        }
    }
}

/// Work done, counted (tests: scaling by counting work, notes/principles.md).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Log events a server read.
    pub served: u64,
    /// Events a requester applied.
    pub applied: u64,
    /// Members a step looked at.
    pub members: u64,
}

/// Members per connection, stamped per (connection, S): S's traffic moves no other member.
#[derive(Clone, Debug, Default)]
struct PerConn {
    set: StampedSet<(ConnId, Unit)>,
    of: BTreeMap<ConnId, BTreeSet<Unit>>,
}

impl PerConn {
    /// `conn`'s members are `now`: O(those that moved).
    fn put(&mut self, conn: ConnId, now: BTreeSet<Unit>) {
        let was = self.of.remove(&conn).unwrap_or_default();
        for s in was.difference(&now) {
            self.set.remove(&(conn, *s));
        }
        for s in now.difference(&was) {
            self.set.insert((conn, *s));
        }
        if !now.is_empty() {
            self.of.insert(conn, now);
        }
    }
}

/// Per member on a connection of a unit not past its first sync, whether it ends that first sync
/// (`first_ends`).
#[derive(Clone)]
struct First {
    fx: Effects<(ConnId, Unit), bool>,
    /// Units found past their first sync (the store's `F/` row) since they last joined anew or
    /// were shredded: their members are followed no more, so a reconnect reads nothing of them.
    /// Bound: units held.
    past: BTreeSet<Unit>,
}

impl std::fmt::Debug for First {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("First").field("followed", &self.fx.len()).field("past", &self.past.len()).finish()
    }
}

impl First {
    /// Member S joined `conn`.
    fn joined(&mut self, conn: ConnId, s: Unit) {
        if !self.past.contains(&s) {
            self.fx.want((conn, s));
        }
    }

    /// S may be in a first sync again (its places moved to the start, or it was shredded): each
    /// member of it is followed again.
    fn again<'a>(&mut self, s: Unit, conns: impl Iterator<Item = &'a ConnId>) {
        self.past.remove(&s);
        for c in conns {
            self.fx.want((*c, s));
        }
    }

    /// S is past its first sync: its members are followed no more.
    fn past<'a>(&mut self, s: Unit, conns: impl Iterator<Item = &'a ConnId>) {
        self.past.insert(s);
        for c in conns {
            self.fx.unwant(&(*c, s));
        }
    }
}

#[derive(Clone, Debug)]
pub struct Streams {
    serve: BTreeMap<ConnId, serve::Serve>,
    pull: BTreeMap<ConnId, pull::Pulling>,
    /// Where this node stands in each source's log.
    places: BTreeMap<Source, pull::Place>,
    /// Units the store shredded: dropped from every place kept in memory.
    shreds: osis_base::memo::Feed<Unit>,
    /// Units fetched anew (`Store::anew_feed`).
    anew: osis_base::memo::Feed<Unit>,
    known: Known,
    /// What this node wants of each entry a source shows that it lacks (`want`).
    wants: want::Wants,
    /// Entries refused for a cap this step: they keep the room marks it set and get no row
    /// (spec/sync-streams.md §4 Full), the messages applying now included. Emptied as they apply.
    no_row: BTreeSet<(Unit, BlobId)>,
    /// Blobs asked from some source, and when (one source at a time).
    asked: BTreeMap<BlobId, (ConnId, Mono)>,
    /// The connections each unit is a member on, with the source each is. Stamped: a want judged with no source
    /// up is judged again as one comes.
    holders: Stamped<Unit, BTreeMap<ConnId, Source>>,
    /// Per member on a connection, whether it ends S's first sync (`first_ends`). Bound: the
    /// members on connections up.
    first: First,
    /// The connections whose streams stand at their ends both ways (this side's last Pull there
    /// answered to the end with nothing of it in hand, the peer's followed): the part of caught
    /// up that is the connection's (`caught_up`).
    caught: StampedSet<ConnId>,
    /// The members busy on a connection (spec/sync-status.md §1): an event of S in hand there,
    /// or served to the peer and not reported applied, or logged and not pushed, or a join of S
    /// left to read on. Kept per (connection, S), so S's traffic moves no other member's caught
    /// up.
    busy: PerConn,
    /// What S's first sync waits on at a connection (`first_ends`): a body of S queued or asked
    /// there, an event of S in hand there (this side's part of `busy`), or a listing of S from the
    /// start not read to its end there.
    pulling: PerConn,
    /// The members a listing of which from the start is not read to its end on a connection (`want::roles_in`).
    listing: PerConn,
    /// Per caught-up connection, the place (`pulls_sent`) of the Pull the last reply answered:
    /// status's passes alone read it (`caught_since`), so a Pull answered moves no one else.
    caught_at: Stamped<ConnId, u64>,
    /// Pulls sent so far, on every connection: each Pull's place, strictly increasing, so a pass
    /// tells a Pull sent after it began from one before in the same millisecond.
    pulls_sent: u64,
    /// Relay-only blobs taken, per unit until their expiry, and each S's relay rate.
    relays: osis_proto::RelayGate,
    /// A local fault this step met: `settle` fails the step with it.
    fault: Option<Error>,
    work: Work,
    /// Sources whose connection ended keeping stops of members closed on it, which go at the
    /// next tick (spec/sync-opens.md §5 Positions).
    unkept: Vec<(Source, Vec<Unit>)>,
    /// The delivery this step takes, by its pass place (`set_delivery`): the messages it holds
    /// and what this side asks while taking it are that delivery's (`deliveries`).
    delivery: Option<u64>,
}

impl Streams {
    /// Streams over the node's store: where a record source's place and word live.
    /// A store failure reading what it owes fails its first step (`fault`).
    pub fn new(store: Store) -> Streams {
        let (anew, owed) = store.anew_feed();
        let unkept = pull::forget_unkept(store.clone());
        let known = Known::new(store.clone());
        let announced = known.announced_all();
        let wants = want::Wants::new(known.feed(), announced.as_ref().cloned().unwrap_or_default());
        let mut st = Streams { serve: BTreeMap::new(), pull: BTreeMap::new(), places: BTreeMap::new(), shreds: store.shred_feed(), anew, known, wants, no_row: BTreeSet::new(), asked: BTreeMap::new(), holders: Stamped::new("streams: holders"), first: First { fx: Effects::new("streams: first sync"), past: BTreeSet::new() }, caught: StampedSet::default(), busy: PerConn::default(), pulling: PerConn::default(), listing: PerConn::default(), caught_at: Stamped::default(), pulls_sent: 0, relays: osis_proto::RelayGate::default(), fault: None, work: Work::default(), unkept: Vec::new(), delivery: None };
        st.failed(owed);
        st.failed(unkept);
        st.failed(announced.map(drop));
        st
    }

    /// Tests only (world copies): reads the copy's store.
    #[doc(hidden)]
    pub fn set_store(&mut self, store: Store) {
        self.known.set_store(store);
    }

    // ---- the product's entry points ----

    /// A member joined (its join is due) or left (its stream stops where it stands) a
    /// connection's shared set; the connection may be gone already.
    pub fn moved(&mut self, cx: &mut Cx, sessions: &mut Sessions, opens: &Opens, m: Moved, reported: &mut Vec<Reported>) {
        product(cx, sessions, opens, reported, |ctx| self.member_moved(ctx, m));
    }

    /// Pull, PullReply, Stream, Applied, Fetch, FetchReply.
    pub fn on_message(&mut self, cx: &mut Cx, sessions: &mut Sessions, opens: &Opens, conn: ConnId, m: Incoming, reported: &mut Vec<Reported>) {
        product(cx, sessions, opens, reported, |ctx| self.message(ctx, conn, m));
    }

    /// Whether anything acted.
    pub fn settle(&mut self, cx: &mut Cx, sessions: &mut Sessions, opens: &Opens, reported: &mut Vec<Reported>) -> Result<bool> {
        let mut out = Ok(false);
        product(cx, sessions, opens, reported, |ctx| out = self.tick(ctx));
        out
    }

    /// A complete pass wants a fresh Pull on `conn` (`again`).
    pub fn pull_again(&mut self, cx: &mut Cx, sessions: &mut Sessions, opens: &Opens, conn: ConnId, reported: &mut Vec<Reported>) {
        product(cx, sessions, opens, reported, |ctx| self.again(ctx, conn));
    }

    /// Read's ask of the source on `conn` outside any message (spec/sync-judgement.md §4): an
    /// entry of S its stream showed present, fetched again while it counts missing (Dropped
    /// bodies), or a body asked for by its commit ID whatever the stream shows (Asked by ID).
    #[allow(clippy::too_many_arguments)]
    pub fn ask(&mut self, cx: &mut Cx, sessions: &mut Sessions, opens: &Opens, conn: ConnId, s: Unit, ask: Ask, reported: &mut Vec<Reported>) {
        product(cx, sessions, opens, reported, |ctx| self.ask_in(ctx, conn, s, ask));
    }

    /// `ask` over `Ctx`.
    pub fn ask_in(&mut self, ctx: &mut Ctx, conn: ConnId, s: Unit, ask: Ask) {
        match ask {
            Ask::Entry(b) => self.refetch(ctx, conn, s, b),
            Ask::Body(c) => self.want_body(ctx, conn, s, c),
        }
    }

    pub fn next_wake(&self) -> Option<Mono> {
        let asked = self.asked.values().map(|(_, at)| at.after(ASKED_MS)).min();
        self.pull.values().filter_map(pull::Pulling::wake).chain(asked).min()
    }

    // ---- reads (stamped: memo-safe) ----

    /// The source a connection is: its record, else itself.
    pub fn source(&self, shared: &dyn Shared, conn: ConnId) -> Source {
        shared.record(conn).map_or(Source::Conn(conn), Source::Record)
    }

    /// What sources showed of S (spec/sync-judgement.md §4 `known`).
    pub fn known(&self) -> &Known {
        &self.known
    }

    /// Whether `src` showed `b` present under S: its durable entries by the record (or the
    /// connection), its ephemeral ones by the connection up now.
    pub fn knows(&self, src: Source, conn: Option<ConnId>, s: &Unit, b: &BlobId) -> bool {
        self.known.knows(src, s, b) || conn.is_some_and(|c| Source::Conn(c) != src && self.known.knows(Source::Conn(c), s, b))
    }

    /// Whether the source on `conn` is caught up on S (spec/sync-status.md §1): this side's
    /// stream of S there at the stream, its last reply the end, no gap, no reply or push of S in hand and no Pull out
    /// (spec/sync-streams.md §4), and the peer followed this side's stream with
    /// every event of S logged here pushed and reported applied.
    pub fn caught_up(&self, conn: ConnId, s: &Unit) -> bool {
        self.caught.contains(&conn) && !self.busy.set.contains(&(conn, *s)) && self.pull.get(&conn).is_some_and(|p| self.places.get(&p.src).is_some_and(|pl| pl.at_stream.contains(s) && !pl.joining.contains_key(s)))
    }

    /// Whether the peer's entries of S on `conn` were read to their end: nothing of them listed, in hand or asked for.
    pub fn read_out(&self, conn: ConnId, s: &Unit) -> bool {
        self.pull.get(&conn).is_some_and(pull::Pulling::caught_up) && first_ends(&self.pulling.set, &self.pull, &self.places, conn, s)
    }

    /// S's first sync ends where a member's verdict says so (`first_ends`): O(members whose
    /// reads moved).
    fn first_step(&mut self, ctx: &mut Ctx) {
        let Streams { first, pulling, pull, places, .. } = self;
        let mut ended = BTreeSet::new();
        let mut past = BTreeSet::new();
        for (conn, s) in first.fx.due() {
            if ctx.or_fail(ctx.store.first_synced(&s)) == Some(true) {
                past.insert(s);
                continue;
            }
            if let Some((_, true)) = first.fx.settle(&(conn, s), || first_ends(&pulling.set, pull, places, conn, &s)) {
                ended.insert(s);
            }
        }
        for s in &ended {
            let r = ctx.store.set_first_synced(s);
            self.failed(r);
        }
        for s in ended.into_iter().chain(past) {
            self.first.past(s, self.holders.get(&s).into_iter().flat_map(BTreeMap::keys));
        }
    }

    /// The place (`pull_seq`) of the Pull whose reply S's caught up on `conn` rests on: none
    /// while not caught up. Stamped per connection and per (source, S).
    pub fn caught_since(&self, conn: ConnId, s: &Unit) -> Option<u64> {
        let t = *self.caught_at.get(&conn)?;
        self.caught_up(conn, s).then_some(t)
    }

    /// The Pulls sent so far: a Pull sent after this reads a greater place (`caught_since`).
    pub fn pull_seq(&self) -> u64 {
        self.pulls_sent
    }

    /// The step takes delivery `p` (a read of a connection, `Node::bytes`), or none (spec/history.md
    /// §12 The passes).
    pub fn set_delivery(&mut self, p: Option<u64>) {
        self.delivery = p;
    }

    /// The deliveries under way at `now`: each with a message it brought in hand, or a Fetch or
    /// Want its step asked not answered and asked less than `ASKED_MS` ago (`Driver::delivering`).
    /// What later steps ask is theirs, so no peer extends a delivery past that, however slowly
    /// it answers. O(messages in hand + asks out).
    pub fn deliveries(&mut self, now: Mono) -> BTreeSet<u64> {
        self.pull.values_mut().flat_map(|p| p.deliveries(now)).collect()
    }

    /// Tests only: what a connection holds for its peer (messages in hand, queued and failed
    /// bodies, refusals to tell, what a listing under way keeps, what the next Applied reports
    /// either way).
    #[doc(hidden)]
    pub fn holding(&self, conn: ConnId) -> usize {
        self.pull.get(&conn).map_or(0, pull::Pulling::holding) + self.serve.get(&conn).map_or(0, serve::Serve::holding)
    }

    /// Tests only: the sources whose place is held in memory.
    #[doc(hidden)]
    pub fn places(&self) -> usize {
        self.places.len()
    }

    /// Tests only: the work counted so far.
    #[doc(hidden)]
    pub fn work(&self) -> Work {
        self.work
    }

    // ---- the core, over `Ctx` ----

    /// Takes one message for streams.
    pub fn message(&mut self, ctx: &mut Ctx, conn: ConnId, m: Incoming) {
        match m {
            Incoming::Request(id, Msg::Pull(p)) => self.on_pull(ctx, conn, id, *p),
            Incoming::Request(id, Msg::Fetch { max_reply, ids, .. }) => self.on_fetch(ctx, conn, id, max_reply, ids),
            Incoming::Request(id, Msg::Want { max_reply, ids, .. }) => self.on_want(ctx, conn, id, max_reply, ids),
            Incoming::Push(Msg::Applied { cursor, stored, anchor }) => self.on_applied(ctx, conn, cursor.into_bytes(), stored, anchor.map(osis_proto::Cursor::into_bytes)),
            Incoming::Push(Msg::Stream(st)) => self.on_stream(ctx, conn, *st),
            Incoming::Reply(To::Streams, id, m) => self.on_reply(ctx, conn, id, m),
            _ => {}
        }
        self.run(ctx, conn);
        self.track(ctx, conn);
    }

    /// A member moved.
    pub fn member_moved(&mut self, ctx: &mut Ctx, m: Moved) {
        let conn = m.conn();
        match m {
            Moved::Taken(conn, rid, _) => {
                self.taken(ctx, conn, rid);
                self.run(ctx, conn);
            }
            Moved::Released(conn, _) => self.closed(conn),
            Moved::Joined(conn, s) => {
                self.first.joined(conn, s);
                self.served_joined(conn, s);
                self.joined(ctx, conn, s);
                self.wants.joined(&s);
                // a member gaining another source: its other streams ask inline 0 again
                for c in self.holders.get(&s).into_iter().flat_map(BTreeMap::keys) {
                    if let Some(p) = self.pull.get_mut(c) {
                        p.inline_check = true;
                    }
                }
                self.run(ctx, conn);
            }
            Moved::Left(conn, s, at) => {
                self.first.fx.unwant(&(conn, s));
                self.held_on(s, conn, None);
                self.served_left(conn, &s);
                self.left(ctx, conn, s, at.forgot);
            }
            // what the record's source showed of S goes with the member (spec/sync-opens.md §5)
            Moved::Gone(rid, s) => self.forget_stops(ctx, Source::Record(rid), &[s]),
            // an entry shown there alone may be fetched there, or from another now
            Moved::Counts(_, _, s) => self.wants.joined(&s),
        }
        if let Some(conn) = conn {
            self.track(ctx, conn);
        }
    }

    /// A held ephemeral part fell on a thing of each of `units` (`Engine::fell_feed`): each
    /// stream carrying one asks the peer's live ephemeral entries again (a Pull with
    /// `ephemeral`), so what the fallen part superseded comes back from any holder
    /// (spec/sync-compaction.md §2 Superseded parts, §1 A snapshot turning invalid).
    pub fn ephemeral_again(&mut self, cx: &mut Cx, sessions: &mut Sessions, opens: &Opens, units: &BTreeSet<Unit>, reported: &mut Vec<Reported>) {
        product(cx, sessions, opens, reported, |ctx| {
            let conns: Vec<ConnId> = self.pull.keys().copied().filter(|c| ctx.shared.members(*c).keys().any(|s| units.contains(s))).collect();
            for conn in conns {
                if let Some(p) = self.pull.get_mut(&conn) {
                    p.ask_ephemeral();
                }
                self.run(ctx, conn);
                self.track(ctx, conn);
            }
        });
    }

    /// The units some stream carries.
    pub fn units(&self, opens: &Opens) -> BTreeSet<Unit> {
        self.pull.keys().flat_map(|c| opens.members(*c).keys().copied()).collect()
    }

    /// Wants a Pull from the stream's cursor on `conn` though nothing else is due, sent once any
    /// under way ends (a complete pass, spec/sync-status.md §1; spec/keys.md §6 Re-seal).
    pub fn again(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(p) = self.pull.get_mut(&conn) else { return };
        p.again = true;
        self.run(ctx, conn);
        self.track(ctx, conn);
    }

    /// Keeps `caught` and `busy` for `conn` as its pulling and serving now stand: O(members
    /// busy there, and events logged since the last).
    fn track(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let scanned = self.scan_unpushed(ctx, conn);
        self.failed(scanned);
        let mut busy = BTreeSet::new();
        if let Some(p) = self.pull.get(&conn) {
            busy.extend(p.in_hand().copied());
            // a body of S to fetch here keeps S busy: what the source shows is not held yet
            busy.extend(p.units_under_way());
        }
        let listing = self.pull.get(&conn).map(|p| p.listing_now()).unwrap_or_default();
        self.pulling.put(conn, busy.iter().copied().chain(listing.iter().copied()).collect());
        self.listing.put(conn, listing.into_iter().collect());
        self.served_busy(ctx, conn, &mut busy);
        self.busy.put(conn, busy);
        let now = self.pull.get(&conn).filter(|p| p.caught_up() && self.followed(conn)).map(|p| p.answered_at);
        match now {
            Some(t) => {
                self.caught.insert(conn);
                self.caught_at.insert(conn, t);
            }
            None => {
                self.caught.remove(&conn);
                self.caught_at.remove(&conn);
            }
        }
    }

    /// A connection ended (before opens reports its members left): what lasted it alone goes,
    /// its members' places stay with the record.
    pub fn closed(&mut self, conn: ConnId) {
        self.serve.remove(&conn);
        if let Some(mut p) = self.pull.remove(&conn) {
            p.forget_failed();
            // a role entry a message in hand showed, and no row does
            for (s, b) in p.roles_in_hand() {
                if !self.known.present(&s, &b) {
                    self.wants.role(s, b, false);
                }
            }
            // what was to be fetched here is placed again where another source shows it
            for (s, b) in p.under_way() {
                self.wants.again(s, b);
            }
            match p.src {
                // a record's place stays with the record (`record_left`); where members closed on
                // this connection stopped lasts the connection: gone at the next tick (a start
                // finds those a crash left)
                Source::Record(_) => {
                    if let Some(place) = self.places.get(&p.src).filter(|pl| !pl.closed.is_empty()) {
                        self.unkept.push((p.src, place.closed.iter().copied().collect()));
                    }
                }
                Source::Conn(_) => {
                    self.places.remove(&p.src);
                }
            }
        }
        self.asked.retain(|_, (c, _)| *c != conn);
        let r = self.known.forget_source(Source::Conn(conn));
        self.failed(r);
        let members: Vec<Unit> = self.holders.iter().filter(|(_, at)| at.contains_key(&conn)).map(|(s, _)| *s).collect();
        for s in members {
            self.first.fx.unwant(&(conn, s));
            self.held_on(s, conn, None);
        }
        self.caught.remove(&conn);
        self.caught_at.remove(&conn);
        self.busy.put(conn, BTreeSet::new());
        self.pulling.put(conn, BTreeSet::new());
        self.listing.put(conn, BTreeSet::new());
    }

    /// S is a member on `conn`, whose source is `at`, or no more.
    fn held_on(&mut self, s: Unit, conn: ConnId, at: Option<Source>) {
        if self.holders.get(&s).and_then(|x| x.get(&conn)) == at.as_ref() {
            return;
        }
        self.holders.update(s, |x| {
            let mut x = x.unwrap_or_default();
            match at {
                Some(src) => x.insert(conn, src),
                None => x.remove(&conn),
            };
            Some(x).filter(|x| !x.is_empty())
        });
    }

    /// Record `rid` left opens' memory: its place goes from memory (its rows stay).
    pub fn record_left(&mut self, rid: RecordId) {
        let src = Source::Record(rid);
        if !self.pull.values().any(|p| p.src == src) {
            self.places.remove(&src);
        }
    }

    /// Settles every connection: pushes under `follow`, Pulls and Fetches due, room regained.
    pub fn tick(&mut self, ctx: &mut Ctx) -> Result<bool> {
        self.forget_shredded();
        for (src, ss) in std::mem::take(&mut self.unkept) {
            // a member opened again since (on the record's next connection) keeps its place
            let ss: Vec<Unit> = ss.into_iter().filter(|s| self.places.get(&src).is_none_or(|p| p.closed.contains(s))).collect();
            if !ss.is_empty() {
                self.forget_stops(ctx, src, &ss);
            }
        }
        match self.known.settle() {
            Ok(held) => {
                for (s, b) in held {
                    self.wants.held(s, b);
                }
            }
            Err(e) => self.failed(Err(e)),
        }
        self.wants_step(ctx);
        let mut acted = self.send_relays(ctx)?;
        let roomy = ctx.store.room_grew()?;
        acted |= !roomy.is_empty();
        self.untell_full(&roomy);
        acted |= self.fetch_anew(ctx);
        let conns: BTreeSet<ConnId> = self.serve.keys().chain(self.pull.keys()).copied().collect();
        for c in conns {
            acted |= self.push(ctx, c)?;
            self.run(ctx, c);
            self.track(ctx, c);
        }
        // an ask holds back no other source past its time, and wakes the node once for that (`next_wake`)
        self.asked.retain(|_, (_, at)| at.after(ASKED_MS) > ctx.mono);
        self.first_step(ctx);
        if let Some(e) = self.fault.take() {
            return Err(e);
        }
        Ok(acted)
    }

    /// S left this node (spec/sync-set.md §3): what places hold of it in memory goes (every
    /// source's rows of it went with the shred), so a later join reads it from the start.
    /// Run before any place is read (`place`): a member leaving S later in the step of its shred
    /// must find no position to keep, else it writes S's rows back after the shred. S full
    /// (its wait went with the shred) is told full no longer on each connection still sharing it.
    pub(super) fn forget_shredded(&mut self) {
        let shredded = self.shreds.added();
        for s in &shredded {
            for place in self.places.values_mut() {
                place.forget(s);
            }
            self.first.again(*s, self.holders.get(s).into_iter().flat_map(BTreeMap::keys));
        }
        self.untell_full(&shredded);
    }

    /// Notes a local fault: the step fails at the next settle.
    fn failed(&mut self, r: Result<()>) {
        if let Err(e) = r {
            self.fault.get_or_insert(e);
        }
    }
}

/// Whether member S on `conn` ends S's first sync here (spec/sync-streams.md §5), S not past it
/// (`first_step` reads that first): S at the stream in its place there, and nothing of S to fetch, in hand or listed in
/// pages there (`pulling`: a whole listing's first page puts S at the stream in memory).
/// Invariant: a place holds S at the stream past a listing's pages only once a listing of S from
/// the start there was read to its end (a join from the start or a whole listing, its cursor
/// stored at its end), every change of S's class here moves it back to the start (`pull_anew`,
/// run in a tick before this is judged), and one at that source is a leave and a join from the start
/// (`Place::listed`): so it stands for a listing ended under the class held
/// now, durably, and a restart part way loses nothing (what it showed is wanted again
/// from its rows, and placed on the connection by `wants_step` before this is judged). The peer's
/// pull of this side says nothing of what this side holds. Every read is stamped (`pulling`, the
/// place's sets) but the pulling and place of a member's connection, which last as long as its
/// key.
fn first_ends(pulling: &StampedSet<(ConnId, Unit)>, pull: &BTreeMap<ConnId, pull::Pulling>, places: &BTreeMap<Source, pull::Place>, conn: ConnId, s: &Unit) -> bool {
    !pulling.contains(&(conn, *s)) && pull.get(&conn).and_then(|p| places.get(&p.src)).is_some_and(|pl| pl.at_stream.contains(s) && !pl.joining.contains_key(s))
}

/// Runs `f` over the product's `Ctx`.
fn product(cx: &mut Cx, sessions: &mut Sessions, opens: &Opens, reported: &mut Vec<Reported>, f: impl FnOnce(&mut Ctx)) {
    let (now, mono) = (cx.now, cx.mono);
    let mut ground = EngineGround { engine: cx.engine, store: cx.store.clone(), rng: &mut *cx.rng };
    let mut ctx = Ctx { store: cx.store, ground: &mut ground, wire: sessions, shared: opens, now, mono, reported };
    osis_base::costs::scoped("streams", || f(&mut ctx));
}

/// What opening entry `e` of S with `bytes` does here (the product's `Ground::open`, over
/// `Engine::open_entry`).
pub fn opening(engine: &mut Engine, s: &Unit, e: &Entry, bytes: &[u8]) -> Result<Opening> {
    // a page, chunk or list a held body waits for: no wrap says what it is
    if engine.wants_blob(&e.blob) {
        engine.put_blobs(vec![(e.blob, bytes.to_vec())]).local()?;
        return Ok(Opening::Taken);
    }
    let o = crate::store::open_entry(engine, s, &e.wrap, bytes)?;
    Ok(match o {
        Opened::Commit(_, osis_engine::Ingested::Refused(_, lacks)) => Opening::Refused(lacks),
        o if crate::store::pends(engine, &e.blob, &o) => Opening::Pends,
        // a commit held, a duplicate included: kept as it came, read's judgement decides which
        // blob of it stays (spec/sync-judgement.md §3 Per blob)
        Opened::Commit(..) | Opened::Records(_) => Opening::Held,
        // relay-only, in a stream with a cursor: held by nobody
        Opened::Relayed(_) => Opening::Bad,
        Opened::Shut => Opening::NotOpen,
        Opened::Bad => Opening::Bad,
    })
}

/// The product's `Ground`: the engine's facade.
struct EngineGround<'a> {
    engine: &'a mut Engine,
    store: Store,
    rng: &'a mut dyn osis_crypto::NodeRng,
}

impl Ground for EngineGround<'_> {
    fn fail(&mut self) {
        self.engine.close();
    }

    fn open(&mut self, s: &Unit, e: &Entry, bytes: &[u8]) -> Result<Opening> {
        opening(self.engine, s, e, bytes)
    }

    fn rank(&mut self, s: &Unit, b: &BlobId, wrap: &Wrap) -> Rank {
        if wrap.is_open() {
            return Rank::Role;
        }
        self.engine.entry_order(s, b, wrap).map_or(Rank::Unopened, Rank::Order)
    }

    fn stamp_taken(&mut self, s: &Unit, b: &BlobId, wrap: &Wrap, stamp: &Stamp) -> bool {
        self.engine.stamp_taken(s, b, wrap, stamp)
    }

    fn permissions(&mut self, s: &Unit) -> Vec<Unit> {
        self.engine.permissions_of(&s.tid)
    }

    fn counted(&mut self, _s: &Unit, b: &BlobId) -> bool {
        self.engine.record_blob(b).is_some()
    }

    fn grants_written(&mut self, f: &mut Option<osis_base::memo::Feed<(osis_base::Actor, osis_base::Tid)>>) -> Vec<(osis_base::Actor, osis_base::Tid)> {
        match f {
            Some(f) => f.added(),
            None => {
                *f = Some(self.engine.could_feed());
                Vec::new()
            }
        }
    }

    fn awaited(&mut self, b: &BlobId) -> bool {
        self.engine.wants_blob(b)
    }

    fn awaited_added(&mut self, f: &mut Option<osis_base::memo::Feed<BlobId>>) -> Vec<BlobId> {
        match f {
            Some(f) => f.added(),
            None => {
                *f = Some(self.engine.wants_feed());
                self.engine.blob_wants().local().or_fail(self.engine, &self.store).unwrap_or_default().missing.into_iter().collect()
            }
        }
    }

    fn awaited_by(&mut self, b: &BlobId) -> BTreeSet<BlobId> {
        let mut out = BTreeSet::new();
        for c in self.engine.waiting_for(b) {
            out.extend(self.engine.commit_blobs(&c).local().or_fail(self.engine, &self.store).iter().flat_map(|x| x.iter().copied()));
        }
        out
    }

    fn holds(&mut self, b: &BlobId) -> bool {
        self.engine.blob_commit(b).is_some() || self.engine.holds_blob(b).local().or_fail(self.engine, &self.store).unwrap_or(false)
    }

    fn own_relays(&mut self) -> Result<Vec<(Unit, Relay)>> {
        let mut out = Vec::new();
        for (_, made) in self.engine.take_relays(&mut *self.rng).local()? {
            for (s, m) in made {
                let stamp = self.engine.signs_as(&s.tid).map(|w| Stamp::sign(&w.key, w.by, &s.name(), &m.id, &m.wrap));
                out.push((s, Relay { blob: m.id, bytes: m.bytes, wrap: m.wrap, stamp }));
            }
        }
        Ok(out)
    }

    fn open_relay(&mut self, s: &Unit, e: &Entry, bytes: &[u8]) -> Result<Option<bool>> {
        Ok(match crate::store::open_entry(self.engine, s, &e.wrap, bytes)? {
            Opened::Relayed(new) => Some(new),
            _ => None,
        })
    }

    fn unkept(&mut self, _store: &Store, b: &BlobId) -> Result<()> {
        self.engine.record_blob_gone(b).local()
    }

    fn bytes(&mut self, store: &Store, b: &BlobId) -> Result<Option<Vec<u8>>> {
        crate::store::blob_bytes(self.engine, store, b)
    }

    fn want(&mut self, store: &Store, s: &Unit, id: &BodyId) -> Result<Option<Given>> {
        let Some(body) = self.engine.unit_body(s, id).local()? else { return Ok(None) };
        let blobs = self.engine.commit_blobs(&id.commit).local()?;
        let mut held = Vec::new();
        for b in blobs.iter() {
            let Some(bytes) = crate::store::blob_bytes(self.engine, store, b)? else { continue };
            if let Some(e) = store.entry(s, b)?
                && self.engine.holds_entry(&body, b)
            {
                return Ok(Some((bytes, e.wrap, e.stamp)));
            }
            // a genuine blob under any unit: its sections go into a fresh encryption as they came
            if let Some(x) = store.naming(b)?.first()
                && let Some(e) = store.entry(x, b)?
            {
                held.push(HeldBlob { unit: *x, wrap: e.wrap, bytes });
            }
        }
        // sections as peers sent them: a refusal (one too large, say) gives nothing
        Ok(self.engine.seal_body(s, id, &held, &mut *self.rng).isolate()?.flatten().map(|m| (m.bytes, m.wrap, None)))
    }
}

impl Wire for Sessions {
    fn request(&mut self, c: ConnId, m: Msg) -> Option<Id> {
        Some(self.get_mut(c)?.request(To::Streams, m))
    }
    fn answer(&mut self, c: ConnId, id: Id, m: Msg) {
        if let Some(s) = self.get_mut(c) {
            s.answer(id, m);
        }
    }
    fn push(&mut self, c: ConnId, m: Msg) -> bool {
        self.get_mut(c).is_some_and(|s| s.push(m))
    }
}

impl Shared for Opens {
    fn members(&self, c: ConnId) -> &BTreeMap<Unit, Member> {
        Opens::members(self, c)
    }
    fn agreed(&self, c: ConnId) -> bool {
        Opens::agreed(self, c)
    }
    fn record(&self, c: ConnId) -> Option<RecordId> {
        Opens::record(self, c)
    }
    fn reported(&self, c: ConnId, s: &Unit) -> Option<Position> {
        self.reported_at(c, s).map(|(p, _)| *p)
    }
    fn counts(&self, at: Source, s: &Unit) -> bool {
        Opens::counts(self, at, s)
    }
    fn gives(&self, c: ConnId, s: &Unit) -> bool {
        Opens::gives(self, c, s)
    }
}

/// Events as the wire names their units (spec/wire.md §8).
pub(crate) fn named_events(es: Vec<(Unit, osis_proto::Event)>) -> Vec<(crate::types::UnitName, osis_proto::Event)> {
    es.into_iter().map(|(s, e)| (s.name(), e)).collect()
}

/// Wire events read back as the units this node syncs: one naming no unit synced here is
/// dropped, as an event of a unit not held.
pub(crate) fn unit_events(store: &crate::store::Store, es: Vec<(crate::types::UnitName, osis_proto::Event)>) -> Vec<(Unit, osis_proto::Event)> {
    es.into_iter().filter_map(|(n, e)| Some((store.unit_named(&n)?, e))).collect()
}
