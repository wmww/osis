//! Records, agreement, opens and the shared set (spec/sync-opens.md §2-§6).
//!
//! **Principle:** each side opens a sharing point P toward a peer only on its own proof, judged
//! on what it holds now, that the peer holds P's secrets, and shares a unit only where an open
//! covers its thing; who dialed proves nothing (model core/test/tla/net/NetOpen.tla).
//!
//! State: records (spec/sync-opens.md §3: pair key, proven claims, the opens with the credential,
//! level and beacon each was opened by, the shared set with the opens each member was found
//! within, `acked_pos`, this side's filter generations and the peer's latest filter, where
//! members that left stopped); per connection its binding, phase, agreement, filter generations
//! in flight, the Hits its filter makes possible, the Offer in flight, the units being found per
//! open, reported positions; `changed_at` per sharing point with the credentials it was advanced
//! for; per unit synced how it is held and the sharing points covering it. Work follows change:
//! a sharing point whose credentials moved advances `changed_at`, judges its opens in every
//! record in memory holding them, connected or not, and makes a filter addition and a test due
//! on each connection; a unit whose holding or covering moved judges its members and is named
//! within each open on a connection that now covers it.
//!
//! Wanted things (spec/sync-opens.md §4 Wanted): each is a held-set log entry, named by address
//! once per record outside any open (Wants, `wants_at` the position told, risen once a Wants is
//! answered); a peer keeps what it was asked in the record (`asks`) and answers each once an open
//! on the connection covers the thing or the public holds a role on it (Found), the ask going
//! once its Found is answered (both answers lost with a connection are made on the record's
//! next), and the asker follows the thing and the chain named until its record arrives
//! (`found`, durable in the store's found rows). A stub's thing unit named within an open that
//! the other side does not share is asked too (`stub_asks`), and named there once it is.
//!
//! Durable (spec/sync-opens.md §3): records live in the store's record rows (`records`), held in
//! memory while a connection holds them and written at the end of each step (`flush`), which
//! also evicts past `RECORD_BUDGET`; `changed_at` per sharing point is the store's
//! (`changed_note`), with the digest of the credentials it was advanced for, so a restart
//! advances it only for a value that moved.

pub mod cred;
pub mod holds;
mod positions;
mod records;

pub use positions::{Positions, Rejoin, Reported};

use crate::session::{Incoming, Proven, Sessions};
use crate::types::Unit;
use crate::store::{Source, Store};
use crate::types::{ConnId, Credential, Cursor, Cx, Holding, Position, RecordId, Result, SourceClass};
use crate::unread::Unread;
use cred::{Bind, Shown, Tested, beacon_of};
use holds::{Creds, Holds, Naming, NodeHolds};
pub use holds::named;
use osis_store::Named;
use osis_base::{Mono, Role, Tid};
use osis_crypto::NodeRng;
use osis_crypto::kdf::{members_digest, pair_key, resume_tag, resumed_tag};
use osis_proto::filter::{Beacons, Run, beacon_value, count_gcs, filter_width, pages};
use osis_proto::limits::{MAX_FILTER_ENTRIES, MAX_FILTER_WIDTH, MAX_MEMBERS, MAX_OFFER_ITEMS, MAX_RESUME_TAGS, MIN_FILTER_WIDTH, NO_RECORD_ID, REPLY_BUDGET};
use osis_proto::{Code, Id, Level, Msg, OfferItem, SharedItem, UnitsKind};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

/// A member of a connection's shared set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// The peer's class, as it declared naming S (spec/sync-opens.md §4 Source).
    pub class: SourceClass,
    /// This side's class as it declared it then: a move closes the member (§6).
    pub own: SourceClass,
    /// The credential of the open it stays by (`derive`).
    pub by: Credential,
    /// Being ended: served up to this position.
    pub until: Option<Position>,
    /// The opens it was found within, by sharing point (spec/sync-opens.md §4 The shared set).
    pub via: BTreeSet<Tid>,
}

/// An open of a sharing point on a connection's record (spec/sync-opens.md §4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub level: Level,
    pub by: Credential,
    /// The beacon it was opened by.
    pub beacon: [u8; 32],
    /// A claim key's: the head sync key its claim was bound to. It is of the head while that is
    /// the head here (spec/sync-opens.md §4 One open rule), whatever this side tests since.
    pub bound: Option<[u8; 32]>,
    /// Being ended: its members served up to this position.
    pub until: Option<Position>,
    /// This side's found position there (spec/sync-opens.md §4 Listing): every held-set log
    /// entry up to it that touches the open was named and answered. None: its units are to be
    /// listed.
    pub found: Option<u64>,
}

/// The open a member found within opens `via` stays by (spec/sync-opens.md §6): a live one where
/// any is, else the ended one with the latest `until`. None: no open of `via` is held.
fn stays_by<'a>(opens: &'a BTreeMap<Tid, Open>, via: &BTreeSet<Tid>) -> Option<(Tid, &'a Open)> {
    let held = || via.iter().filter_map(|p| Some((*p, opens.get(p)?)));
    held().find(|(_, o)| o.until.is_none()).or_else(|| held().max_by_key(|(_, o)| o.until))
}

/// The credential and `until` of the open a member found within `via` stays by (`stays_by`).
pub(crate) fn derive(opens: &BTreeMap<Tid, Open>, via: &BTreeSet<Tid>) -> Option<(Credential, Option<Position>)> {
    stays_by(opens, via).map(|(_, o)| (o.by, o.until))
}

/// The role a unit's open must give for it to be named there, and the open's level: read for a
/// thing unit held read (spec/sync-opens.md §4 Finding units), else sync.
fn need(s: &Unit, holding: Holding) -> (Role, Level) {
    if s.kind == osis_blob::UnitKind::Thing && holding == Holding::Read { (Role::Read, Level::Read) } else { (Role::Sync, Level::Sync) }
}

/// Whether this node may name S (held as `n`) within an open of `p` at `level`: not a stub's
/// thing unit (named in every open), and `p`'s role on S's thing is what S needs, at a level
/// that gives it.
fn nameable(n: &Naming, s: &Unit, p: &Tid, level: Level) -> bool {
    let (role, lv) = need(s, n.holding);
    n.holding != Holding::Stub && level >= lv && n.covering.get(p).is_some_and(|r| *r >= role)
}


/// A change of a connection's shared set: the driver hands each to `Streams::moved`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moved {
    /// S became a member on `conn` (newly open, or open again), rejoining from where opens says.
    Joined(ConnId, Unit, Rejoin),
    /// S stopped being a member on `conn` (closed, or the connection of a record kept nowhere
    /// ended), with where the peer stood then.
    Left(ConnId, Unit, LeftAt),
    /// Member S's `until` was set or cleared.
    Until(ConnId, Unit),
    /// Where S, closed on `conn` earlier, stopped is no longer kept: what its source showed goes
    /// (spec/sync-opens.md §6 Where it stopped).
    Forgot(ConnId, Unit),
    /// Member S of kept record R, which no connection holds, closed (judged in the step of a
    /// change, or S left the sync set): what is kept of S for that source goes.
    Gone(RecordId, Unit),
    /// Kept record R is connected on `conn` (`Opens::conn_of`): its members are that
    /// connection's, standing where the record holds them. No member moves. `true`: the record
    /// was just read from its rows (a restart's), so nothing of its members was followed: the
    /// modules learn them now (`Opens::members`).
    Taken(ConnId, RecordId, bool),
    /// `conn` let kept record R go: the record keeps its members where they stand.
    Released(ConnId, RecordId),
}

/// Where a member's peer stood as it left: what status still counts it holding (spec/sync-status.md
/// §2: a report taken in the step that closed it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeftAt {
    /// The record it left: where its rows live (a record kept nowhere: the connection).
    pub src: Source,
    /// Its reported position (spec/sync-opens.md §6 Lost), as it tells what the peer holds
    /// (spec/sync-status.md §2).
    pub reported: Option<Position>,
    /// Its `until`, an ended member's.
    pub until: Option<Position>,
    /// How it left (spec/sync-opens.md §6 Where it stopped).
    pub how: Leaving,
}

/// How a member left a connection's shared set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    /// Closed, where it stopped kept while the connection lasts.
    Kept,
    /// Closed keeping nothing of where it stopped: what its source showed goes, and its rejoin is
    /// from the start.
    Forgot,
}

/// Why a member closes here (spec/sync-opens.md §6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Close {
    /// Its `until` reached: where its own stream holds it is kept until the peer's Lost.
    Until,
    /// Its credential no longer admissible: nothing kept.
    AtOnce,
    /// S left this node's sync set: nothing kept, and its Lost names no position.
    Left,
    /// This side's class moved: kept as at `Until`, and S opens again by testing. Either, for a
    /// member this side declared a stub that no longer holds S so: as `AtOnce`.
    Class,
}

impl Moved {
    /// The connection it moved on (none for a record no connection holds).
    pub fn conn(&self) -> Option<ConnId> {
        match self {
            Moved::Joined(c, ..) | Moved::Left(c, ..) | Moved::Until(c, _) | Moved::Forgot(c, _) | Moved::Taken(c, ..) | Moved::Released(c, _) => Some(*c),
            Moved::Gone(..) => None,
        }
    }
}

/// How a module that sends reaches a connection: its binding and its sends. The product's is
/// `Sessions`; a test's a recording pair.
pub trait Wire {
    /// The connection's binding and the peer's proofs, once its proofs are done.
    fn bind(&self, c: ConnId) -> Option<(Bind, Proven)>;
    /// Sends a request; its id (top bit set, spec/wire.md §11.2; NoRecord's own) is chosen here.
    fn request(&mut self, c: ConnId, m: Msg) -> Id;
    /// Answers the peer's request `to`.
    fn answer(&mut self, c: ConnId, to: Id, m: Msg);
    /// Pushes Digest or Members: once a connection, never held back.
    fn push(&mut self, c: ConnId, m: Msg);
    /// Closes the connection: the peer broke the protocol.
    fn close(&mut self, c: ConnId, why: &'static str);
}

/// What one step gives opens besides its state: the node, the connections and the time.
pub struct Ctx<'a> {
    pub holds: &'a mut dyn Holds,
    pub wire: &'a mut dyn Wire,
    /// Where records and `changed_at` live.
    pub store: &'a mut Store,
    /// The monotonic clock its waits (resync, retries) run on.
    pub mono: Mono,
}

/// Work done, counted (tests: scaling by counting work, notes/principles.md).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Members re-judged.
    pub rejudged: u64,
    /// Beacons computed (filters and tests).
    pub beacons: u64,
    /// Units tested against a peer's filter.
    pub tested: u64,
    /// `Holds::creds` read.
    pub creds: u64,
}

/// A record (spec/sync-opens.md §3), as a connection holding it sees it. One kept nowhere
/// (`kept` false) serves a connection on which either side proved nothing, and goes with it.
#[derive(Clone, Debug)]
struct Record {
    r: [u8; 32],
    named: Named,
    kept: bool,
    /// The opens, by sharing point.
    opens: BTreeMap<Tid, Open>,
    members: BTreeMap<Unit, Member>,
    /// Where each member closed on the connection holding the record stopped (spec/sync-opens.md
    /// §6 Where it stopped): where this side's stream holds it (closed here at its `until`), or the
    /// peer's Lost's cursor. Memory only: it goes when that connection lets the record go.
    stopped: BTreeMap<Unit, Rejoin>,
    acked_pos: u64,
    own: OwnFilter,
    peer: Option<PeerFilter>,
    /// Its members were told to the modules (an open, a take's `Moved::Taken`); a record the
    /// start read to follow its members is told at its first take.
    told: bool,
    /// The held-set log position up to which this side's wanted things were named to the peer.
    wants_at: u64,
    /// The addresses the peer wants that this side has not answered (spec/sync-opens.md §4
    /// Asks).
    asks: BTreeSet<[u8; 32]>,
    /// The thing units of its stubs the peer named within an open (by sharing point and
    /// address) that this side did not share then: each named there once this side shares it
    /// (spec/sync-opens.md §4 Asks).
    stub_asks: BTreeSet<(Tid, [u8; 32])>,
    /// The things (by address) whose kept unit the peer named declaring the store class, not
    /// shared here: each founds this node's holding of it while a connection holds the record
    /// and this node reads the thing within an open there covering it, whenever it comes to
    /// read it (spec/sync-set.md §2 Kept units at readers), until it is shared or named gone.
    kept_asks: BTreeSet<[u8; 32]>,
}

/// This side's filter as sent through the record.
#[derive(Clone, Debug, Default)]
struct OwnFilter {
    /// The last generation sent, and the last the peer acknowledged.
    generation: u64,
    acked: u64,
    /// The filter as of the last generation sent, and as of the last acknowledged: after a
    /// generation never acknowledged the next counts the entries of both (spec/sync-opens.md §5).
    shape: Shape,
    acked_shape: Shape,
    /// The `changed_at` position the last generation sent covers, and the one the last
    /// acknowledged covers (one generation is in flight at a time).
    sent_reach: u64,
    acked_reach: u64,
}

/// A filter's width, the entries of its whole generation, and of the additions since.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Shape {
    f: u8,
    whole: u64,
    added: u64,
}

#[derive(Clone, Debug)]
struct PeerFilter {
    generation: u64,
    f: u8,
    /// Up to `MAX_FILTER_ENTRIES` and as many added, held while a connection holds the record,
    /// as coded (about what the peer sent: notes/decode-bounds.md).
    values: Arc<Beacons>,
    /// Entries of its whole generation, and of the additions since (at most `whole` in all).
    whole: u64,
    added: u64,
    /// Generations arrived through this record, counted here (the peer's numbering is its word).
    arrived: u64,
    /// `values` holds the entries (else they are in the record's rows: no connection holds it).
    held: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    /// Dialer: Resume sent with these records listed (and their pair keys).
    Resuming { nonce: [u8; 32], listed: Vec<(RecordId, [u8; 32])> },
    /// Listener: waiting for Resume or NoRecord.
    Waiting,
    /// A record or NoRecord: the shared set runs.
    Running,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Agree {
    /// Digest sent, the peer's not read.
    Sent([u8; 32]),
    /// Digests differ: the peer's Members pages so far.
    Members(Vec<(Tid, Level, [u8; 32])>),
    Done,
}

/// A request this side has out on a connection.
#[derive(Clone, Debug)]
enum Req {
    Resume,
    NoRecord,
    Beacons { generation: u64 },
    Offer,
    /// A Lost of these units; `answering` one is the answer to the peer's.
    Lost { units: Vec<Unit>, answering: bool },
    /// A Head of P.
    Head { p: Tid },
    /// A Wants; answered, the record was told every wanted thing up to `upto` (none: it names
    /// none newly wanted, or not the last page).
    Wants { upto: Option<u64> },
    /// A Found of these asks: answered, they go from the record.
    Found { asks: Vec<[u8; 32]> },
}

/// An Offer item sent, to read its answer by.
#[derive(Clone, Debug)]
enum Sent {
    Hit { p: Tid, cred: Box<Tested>, beacon: [u8; 32] },
}

/// A list or name page as sent: each unit with the class this side declared (none: gone).
type Page = Vec<(Unit, Option<SourceClass>)>;

/// A list or name page out, to read its answer by: its units, the held-set log position its
/// naming reaches (none: within a listing, or a name that reaches none), and the round whose
/// list it ends.
#[derive(Clone, Debug)]
struct Out {
    units: Page,
    upto: Option<u64>,
    ends_list: Option<u64>,
}

/// Finding the units of one open on a connection (spec/sync-opens.md §4 Listing): the highest
/// round sent or read there, and within it this side's list until it is sent or the peer lists,
/// and the peer's size. Kept while the connection lasts: a later round is one past it.
#[derive(Clone, Debug, Default)]
struct Listing {
    round: u64,
    /// This side's nameable units there at `round`, its stubs aside (sent as its size).
    own: Option<Vec<(Unit, SourceClass)>>,
    /// The peer's size at `round`.
    peer: Option<u64>,
    /// The held-set log's end when this side began naming in its latest round: its found
    /// position once the round is found.
    start: u64,
    /// The peer listed and its list is answered: found at `start` once this side's pages
    /// naming up to it are answered.
    found_at: Option<u64>,
    /// The units joined within the open while this side's latest round is under way: once it
    /// is found, a member found within the open that is not among them leaves it (spec/
    /// sync-opens.md §4 Listing: the units answered are the open's shared units).
    seen: BTreeSet<Unit>,
}

impl Listing {
    /// The open closed here: this side's round, and the peer's unanswered, are dropped (the
    /// next open begins a later one). Pages out stay, each answered in order.
    fn abandon(&mut self) {
        self.own = None;
        self.peer = None;
        self.found_at = None;
    }
}

/// A filter generation in flight.
#[derive(Clone, Debug)]
struct GenOut {
    generation: u64,
    pages: BTreeSet<Id>,
    refused: bool,
    base_missing: bool,
}

/// A peer's filter generation arriving in pages.
#[derive(Clone, Debug)]
struct PeerGen {
    generation: u64,
    base: Option<u64>,
    f: u8,
    next_lo: u64,
    held_base: bool,
    /// Whole, or additions on the generation held itself (not a later one).
    exact: bool,
    /// The generation's entries so far, as coded.
    values: Run,
}

#[derive(Clone, Debug)]
struct Conn {
    bind: Bind,
    proven: Proven,
    /// The claims of the peer's proofs: what a record of this connection
    /// names (none: no record). Who the peer is now: `counted`.
    named: Named,
    phase: Phase,
    rec: Option<RecordId>,
    agree: Agree,
    peer_digest: bool,
    reqs: BTreeMap<Id, Req>,
    gen_out: Option<GenOut>,
    resync_at: Option<Mono>,
    whole_next: bool,
    /// The first generation of this connection is not sent yet.
    first: bool,
    /// The Hits this side's filter makes possible: expected peer Hit -> (P, credential, beacon).
    /// Built at the connection's first Hit (`indexed`), then kept by each change of P.
    shown: BTreeMap<[u8; 32], (Tid, Shown, [u8; 32])>,
    indexed: bool,
    /// Sharing points whose shown credentials go in the next generation's additions.
    adds: BTreeSet<Tid>,
    /// Per open, its listing under way (spec/sync-opens.md §4 Listing).
    listing: BTreeMap<Tid, Listing>,
    /// Per open, this side's list and name pages not answered yet, in order: each the units it
    /// named with the class it declared.
    pages: BTreeMap<Tid, VecDeque<Out>>,
    peer_gen: Option<PeerGen>,
    tested_pos: u64,
    test_due: bool,
    offer: Option<Vec<Sent>>,
    /// Reported positions (spec/sync-opens.md §6 Lost): streams' word, through `reported`.
    reported: Positions,
    /// Members with an `until`: what a reported position may close.
    ending: BTreeSet<Unit>,
    /// It lost its record to this connection (spec/sync-opens.md §1 One connection per pair):
    /// it closes, and acts on nothing meanwhile.
    lost_to: Option<ConnId>,
    /// Per P, the highest `until` an ended open's member reached on this connection: a Hit on an
    /// older epoch's proof opens P again here only for a later one (spec/sync-opens.md §6).
    served: BTreeMap<Tid, Position>,
    /// Per P, the `changed_at` position at which this side last asked the peer Head: asked once
    /// per change of P, and again after the peer's HeadMoved of P (spec/sync-opens.md §5 Testing).
    asked_head: BTreeMap<Tid, u64>,
    /// Per P, the head the peer's last Head answer gave: claim keys are computed at each
    /// source's head (spec/sync-opens.md §4 Admissible, tests), so two sources at two heads
    /// each keep theirs, and a connection going takes its source's head away.
    heard: BTreeMap<Tid, osis_blob::WireHead>,
    /// The beacons of this side's tested credentials of each P, by beacon, as last tested here:
    /// what a filter arrival's new entries are looked up in (spec/sync-opens.md §5 Testing).
    /// Built at the first arrival that needs it, then kept by each test of P.
    tested_ix: Option<TestedBeacons>,
    /// Sharing points a filter arrival's new entries name: tested at the next test, whatever
    /// their `changed_at`.
    retest: BTreeSet<Tid>,
    /// Units this side sent a Lost for that the peer took: its answering Lost is due, and
    /// closes nothing here.
    lost_due: BTreeSet<Unit>,
}

/// The held-set log in memory (`Opens::log`).
#[derive(Clone, Debug, Default)]
struct HeldLog {
    at: BTreeMap<Unit, u64>,
    by_point: BTreeMap<Tid, BTreeSet<(u64, Unit)>>,
    stubs: BTreeSet<(u64, Unit)>,
    /// The end: the position of the latest change.
    end: u64,
}

impl HeldLog {
    /// The units within an open of P logged past `from`, in log order: those P covers here and
    /// the stubs. O(those units).
    fn past(&self, p: &Tid, from: u64) -> Vec<Unit> {
        let after = |set: &BTreeSet<(u64, Unit)>| set.range((from + 1, Unit::thing(Tid::from_bytes([0; 15])))..).copied().collect::<Vec<_>>();
        let mut out = after(&self.stubs);
        out.extend(self.by_point.get(p).map(after).unwrap_or_default());
        out.sort();
        out.into_iter().map(|(_, s)| s).collect()
    }

    /// S's entry moves to `pos`, held as `now` (none: it left).
    fn set(&mut self, s: Unit, old: Option<&Naming>, now: Option<&Naming>, pos: Option<u64>) {
        if let (Some(x), Some(n)) = (self.at.remove(&s), old) {
            if n.holding == Holding::Stub {
                self.stubs.remove(&(x, s));
            }
            for p in n.covering.keys() {
                if let Some(set) = self.by_point.get_mut(p) {
                    set.remove(&(x, s));
                    if set.is_empty() {
                        self.by_point.remove(p);
                    }
                }
            }
        }
        let (Some(n), Some(pos)) = (now, pos) else { return };
        self.end = self.end.max(pos);
        self.at.insert(s, pos);
        if n.holding == Holding::Stub {
            self.stubs.insert((pos, s));
        } else {
            for p in n.covering.keys() {
                self.by_point.entry(*p).or_default().insert((pos, s));
            }
        }
    }
}

/// `Conn::tested_ix`: beacon -> P, and per P its beacons.
#[derive(Clone, Debug, Default)]
struct TestedBeacons {
    by_beacon: BTreeMap<[u8; 32], Tid>,
    of: BTreeMap<Tid, Vec<[u8; 32]>>,
}

impl TestedBeacons {
    fn set(&mut self, s: Tid, beacons: Vec<[u8; 32]>) {
        for b in self.of.remove(&s).unwrap_or_default() {
            self.by_beacon.remove(&b);
        }
        for b in &beacons {
            self.by_beacon.insert(*b, s);
        }
        if !beacons.is_empty() {
            self.of.insert(s, beacons);
        }
    }

    /// The sharing points with a beacon whose first `f` bits are `v`.
    fn named(&self, v: u64, f: u8) -> impl Iterator<Item = Tid> + '_ {
        let shift = 64 - u32::from(f.clamp(1, 64));
        let key = |x: u64| {
            let mut k = [0u8; 32];
            k[..8].copy_from_slice(&x.to_be_bytes());
            k
        };
        let lo = v.checked_shl(shift).unwrap_or(0);
        let hi = v.checked_add(1).and_then(|x| x.checked_shl(shift)).filter(|x| *x > lo);
        let range = match hi {
            Some(h) => self.by_beacon.range(key(lo)..key(h)),
            None => self.by_beacon.range(key(lo)..),
        };
        range.map(|(_, s)| *s)
    }
}

/// `changed_at` (spec/sync-opens.md §3): per sharing point P a position of this node's own
/// sequence, with the credentials it was advanced for; the store's (`changed_note`), mirrored
/// here as each P comes due.
#[derive(Clone, Debug, Default)]
struct Changed {
    /// The store's sequence end, read at the first settle.
    loaded: bool,
    end: u64,
    at: BTreeMap<Tid, (u64, [u8; 32], Arc<Creds>)>,
    order: BTreeMap<u64, Tid>,
}

impl Changed {
    fn pos(&self, p: &Tid) -> u64 {
        self.at.get(p).map_or(0, |(x, ..)| *x)
    }

    fn after(&self, from: u64) -> Vec<Tid> {
        self.order.range(from.saturating_add(1)..).map(|(_, s)| *s).collect()
    }
}

/// Kept records by acknowledgement position, grouped by the claims each names (a peer is what it
/// proves: two records naming the same claims are not told apart, spec/sync-opens.md §1 One
/// connection per pair, Limit): what `wait_for` reads for a peer the rosters say may hold S none
/// of whose records has acknowledged S's current credentials, each of its records judged by
/// what it names (its account's key included). Loaded from the store at the first
/// settle (O(records)), then kept by each move of a record's `acked_pos` or claims, a record made
/// and a record evicted. Bound: one entry per kept record (`RECORD_BUDGET`).
#[derive(Clone, Debug, Default)]
struct Acks {
    rec: BTreeMap<RecordId, (u64, Named)>,
    by_claims: BTreeMap<Named, BTreeSet<(u64, RecordId)>>,
    /// Per claims, the highest `acked_pos` of their records.
    by_pos: BTreeSet<(u64, Named)>,
}

impl Acks {
    fn set(&mut self, id: RecordId, now: Option<(u64, &Named)>) {
        if let Some((p, n)) = self.rec.remove(&id) {
            self.regroup(&n, |g| {
                g.remove(&(p, id));
            });
        }
        if let Some((p, n)) = now {
            self.regroup(n, |g| {
                g.insert((p, id));
            });
            self.rec.insert(id, (p, n.clone()));
        }
    }

    /// Changes the records naming `a` by `f`, keeping their highest position in `by_pos`.
    fn regroup(&mut self, a: &Named, f: impl FnOnce(&mut BTreeSet<(u64, RecordId)>)) {
        let g = self.by_claims.entry(a.clone()).or_default();
        let was = g.last().map(|(p, _)| *p);
        f(g);
        let now = g.last().map(|(p, _)| *p);
        if g.is_empty() {
            self.by_claims.remove(a);
        }
        if was != now {
            if let Some(p) = was {
                self.by_pos.remove(&(p, a.clone()));
            }
            if let Some(p) = now {
                self.by_pos.insert((p, a.clone()));
            }
        }
    }
}

/// How a peer counts for `Opens::wait_for`, by the claims it proved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Peer {
    /// Never waited for (a peer the caller does not count; a peer no one now).
    Skipped,
    /// Who it may be says it may hold S (`Engine::may_hold`): waited for also while its
    /// record has not acknowledged S's current credentials.
    MayHold,
    /// Waited for only while it has S open or its record holds S.
    Unlisted,
}

#[derive(Clone, Debug)]
pub struct Opens {
    /// The records connections hold (and those released this step, until `flush`).
    records: BTreeMap<RecordId, Record>,
    /// Units the store shredded, from the first settle.
    shreds: Option<osis_base::memo::Feed<Unit>>,
    /// What changed of each kept record since `flush`.
    dirty: BTreeMap<RecordId, records::Dirty>,
    /// A store failure this step met: `settle` and `flush` fail the step with it.
    fault: Option<osis_store::Error>,
    /// `RECORD_BUDGET`, as this node keeps it (tests set it).
    budget: u64,
    conns: BTreeMap<ConnId, Conn>,
    changed: Changed,
    /// How this node holds each unit it syncs (`Holds::naming`).
    naming: BTreeMap<Unit, Naming>,
    /// The things whose kept unit this node's records found it holding while it reads them
    /// (`founding`), and the kept units whose founding may have moved since the last look.
    founded: BTreeSet<Tid>,
    founding_touched: BTreeSet<Unit>,
    /// The things (by address) of the kept asks that moved, or whose record a connection took
    /// or let go, since the last `founding`.
    kept_touched: BTreeSet<[u8; 32]>,
    /// Sharing points whose heads heard (`Conn::heard`) moved by a connection going: handed to
    /// the engine at the next tick.
    heard_touched: BTreeSet<Tid>,
    /// Per sharing point, the units it covers here, stubs' thing units aside.
    covered: BTreeMap<Tid, BTreeSet<Unit>>,
    /// The thing units this node holds as stubs: named in every open.
    stubs: BTreeSet<Unit>,
    /// The held-set log (spec/sync-opens.md §4): per unit synced the position of its latest
    /// change (the store's `held_note`), and by it, per sharing point covering a unit, and for
    /// stubs (named in every open). A unit leaving the sync set leaves the log.
    log: HeldLog,
    /// The records in memory holding each unit as a member, whether a connection holds them
    /// or not (`on` says which): what a change of S judges.
    held: BTreeMap<Unit, BTreeSet<RecordId>>,
    /// The records in memory holding an open of each sharing point: what a change of P judges.
    held_points: BTreeMap<Tid, BTreeSet<RecordId>>,
    /// The memo effects the product's `Holds` settles.
    fx: holds::Fx,
    /// Stamped per connection as its reported positions move (`reported_at`: status follows it).
    reports: osis_base::memo::Stamps,
    /// Stamped per S as a connection or record gains or loses it as a member, as a record's
    /// acknowledgement passes or falls below `changed_at(S)` or S's `changed_at` moves, whole as
    /// records are evicted or `acks` loads (`wait_for`: leave, status and life follow it).
    peers: osis_base::memo::Stamps,
    /// Stamped per (connection, S) as the connection's member S opens, changes (ended) or goes, the connection taking or letting go its record included (`member`:
    /// deposits and read judge by it).
    member_stamps: osis_base::memo::Stamps,
    /// Stamped per (source, S) as the record's member S opens, changes or goes (`member_at`:
    /// what is judged of a record's member whatever connection holds it); never by a take or a
    /// release.
    record_members: osis_base::memo::Stamps,
    /// Stamped per source as a connection takes or lets go its record or its digests agree
    /// (`conn_of`, `agreed_on`).
    connected: osis_base::memo::Stamps,
    /// Stamped per S as the records in memory holding it move, never by a take or a release
    /// (`sources_of`), and fed with each (S, source) coming to be one (`sources_feed`).
    sources: osis_base::memo::Stamps,
    /// Kept records by `acked_pos` (`wait_for`); none before the first settle loads it.
    acks: Option<Acks>,
    /// Other records of a pair one connection took (spec/sync-opens.md §3 One record per pair):
    /// removed at `flush` once no connection holds or lists one.
    dropped: BTreeSet<RecordId>,
    /// The connection holding each record: record R is connected on C.
    on: BTreeMap<RecordId, ConnId>,
    /// Records that left memory since `unloaded` was last read: streams keeps a record's place
    /// in memory as long as opens keeps the record.
    unloaded: Vec<RecordId>,
    /// Every kept record with a member is in memory and judged (read at the first settle).
    following: bool,
    /// The kept records read into memory at the start (`start`), not judged yet.
    unjudged: Option<Vec<RecordId>>,
    /// The things this node wants, each at its held-set log position, by address, and in log
    /// order.
    wanted: BTreeMap<Tid, u64>,
    wanted_by: BTreeMap<[u8; 32], Tid>,
    wanted_log: BTreeSet<(u64, Tid)>,
    /// The wanted things a peer found, each with the chain it was found with (none before the
    /// store's rows are read).
    found: Option<BTreeMap<Tid, Vec<Tid>>>,
    work: Work,
}

impl Default for Opens {
    fn default() -> Opens {
        Opens {
            records: BTreeMap::new(),
            shreds: None,
            dirty: BTreeMap::new(),
            fault: None,
            budget: osis_store::RECORD_BUDGET,
            conns: BTreeMap::new(),
            changed: Changed::default(),
            naming: BTreeMap::new(),
            founded: BTreeSet::new(),
            founding_touched: BTreeSet::new(),
            kept_touched: BTreeSet::new(),
            heard_touched: BTreeSet::new(),
            covered: BTreeMap::new(),
            stubs: BTreeSet::new(),
            log: HeldLog::default(),
            held: BTreeMap::new(),
            held_points: BTreeMap::new(),

            fx: holds::Fx::default(),
            reports: osis_base::memo::Stamps::named("opens: reports"),
            peers: osis_base::memo::Stamps::named("opens: peers"),
            member_stamps: osis_base::memo::Stamps::named("opens: members"),
            record_members: osis_base::memo::Stamps::named("opens: record members"),
            connected: osis_base::memo::Stamps::named("opens: connected"),
            sources: osis_base::memo::Stamps::named("opens: sources"),
            acks: None,
            dropped: BTreeSet::new(),
            on: BTreeMap::new(),
            unloaded: Vec::new(),
            following: false,
            unjudged: None,
            wanted: BTreeMap::new(),
            wanted_by: BTreeMap::new(),
            wanted_log: BTreeSet::new(),
            found: None,
            work: Work::default(),
        }
    }
}

static NO_MEMBERS: BTreeMap<Unit, Member> = BTreeMap::new();

impl crate::store::Members for BTreeMap<Unit, Member> {
    fn until(&self, s: &Unit) -> Option<Option<Position>> {
        self.get(s).map(|m| m.until)
    }
    fn is_empty(&self) -> bool {
        BTreeMap::is_empty(self)
    }
}

/// What a connection may open P by, judged now (spec/sync-opens.md §4 Admissible).
struct Adm {
    /// This node's class for P's unit now (spec/sync-opens.md §4 Source).
    own: SourceClass,
    shows: Vec<Shown>,
    tests: Vec<Tested>,
    step: Option<osis_crypto::SigningSecret>,
    /// The sync key of this node's head (none: no head here).
    head: Option<[u8; 32]>,
    /// The read proofs of its current read epochs.
    read_head: Vec<[u8; 32]>,
}

impl Adm {
    /// Whether `by` is a credential of the head (spec/sync-opens.md §4 One open rule): the sync
    /// proof of the head's sync key or of a sync secret held newer than the head's (a step past
    /// this node's path: the head has not moved past it), or a head claim (shown: bound to the
    /// head here; tested: at the source's step); with no head here, any proof; a read proof of a
    /// current read epoch.
    fn of_head(&self, by: &Credential) -> bool {
        // tested proofs are newest first
        let at = |k: &[u8; 32]| self.tests.iter().position(|t| matches!(t, Tested::Proof(_, x) if x == k));
        match by {
            Credential::ReadProof(m) => self.read_head.contains(m),
            Credential::SyncProof(k) => self.head.is_none_or(|h| h == *k || at(k).zip(at(&h)).is_some_and(|(a, b)| a < b)),
            Credential::ClaimKey(k) => self.shows.contains(&Shown::ClaimKey(*k)) || self.tests.iter().any(|t| matches!(t, Tested::ClaimKey { key, .. } if key.verifying_key().to_bytes() == *k)),
        }
    }
}

/// Whether open `o` is of the head here (spec/sync-opens.md §4 One open rule): a claim key's
/// while the head sync key its claim was bound to is the head (with no head here, as any
/// credential), so gaining P's secrets raises it by testing and never ends it; any other by its
/// credential (`Adm::of_head`).
fn open_of_head(adm: &Adm, o: &Open) -> bool {
    match o.by {
        Credential::ClaimKey(_) => o.bound.is_some() && adm.head.is_none_or(|h| o.bound == Some(h)),
        _ => adm.of_head(&o.by),
    }
}

impl Opens {
    // ---- the product's entry points ----

    /// `Proved` (Resume or NoRecord, then Digest); Resume, Resumed, Digest, Members, Beacons,
    /// Offer, Shared, Lost.
    pub fn on_message(&mut self, cx: &mut Cx, sessions: &mut Sessions, unread: &Unread, conn: ConnId, m: Incoming, moved: &mut Vec<Moved>) {
        self.live(cx, sessions, unread, |o, ctx| o.message(ctx, conn, m, moved));
    }

    /// `f` over the node's own holds, sessions and store.
    fn live<T>(&mut self, cx: &mut Cx, sessions: &mut Sessions, unread: &Unread, f: impl FnOnce(&mut Self, &mut Ctx) -> T) -> T {
        let mono = cx.mono;
        let mut fx = std::mem::take(&mut self.fx);
        let mut store = cx.store.clone();
        let mut holds = NodeHolds { cx, unread, fx: &mut fx };
        let out = osis_base::costs::scoped("opens", || f(self, &mut Ctx { holds: &mut holds, wire: sessions, store: &mut store, mono }));
        self.fx = fx;
        out
    }

    /// The end of the node's step: what changed of each record is written, records past the
    /// budget go (least recently used first, none a connection holds) with what was charged to
    /// them, in one transaction (`Store::write_records`), memory's with them; a kept record no
    /// connection holds stays in memory while it has a member, without its peer's filter entries
    /// (read again at its next take). Returns the records that went (evicted, and others of
    /// a pair dropped). A store failure met during the step fails it here.
    pub fn flush(&mut self, store: &mut Store) -> Result<Vec<RecordId>> {
        if let Some(e) = self.fault.take() {
            self.dirty.clear();
            return Err(e.into());
        }
        // in use: held by a connection, or listed in a Resume whose answer may name it
        let listed = self.conns.values().flat_map(|c| match &c.phase {
            Phase::Resuming { listed, .. } => listed.iter().map(|(id, _)| *id).collect(),
            _ => Vec::new(),
        });
        let in_use: BTreeSet<RecordId> = self.conns.values().filter_map(|c| c.rec).filter(|r| self.records.get(r).is_some_and(|r| r.kept)).chain(listed).collect();
        let dirty = std::mem::take(&mut self.dirty);
        let records = &self.records;
        let budget = self.budget;
        let dropped: BTreeSet<RecordId> = self.dropped.iter().filter(|id| !in_use.contains(*id)).copied().collect();
        let evicted = store.write_records(budget, &in_use, &dropped, |t| {
            for (id, d) in dirty {
                if let Some(r) = records.get(&id).filter(|r| r.kept) {
                    records::write(t, &id, r, d)?;
                }
            }
            Ok(())
        })?;
        for id in evicted.iter().chain(&dropped) {
            self.forget_record(*id, Source::Record(*id));
        }
        if !evicted.is_empty() {
            if let Some(acks) = &mut self.acks {
                for id in &evicted {
                    acks.set(*id, None);
                }
            }
            self.peers.wrote_all();
        }
        self.dropped.retain(|id| !dropped.contains(id));
        let held: BTreeSet<RecordId> = self.conns.values().filter_map(|c| c.rec).collect();
        // a kept record no connection holds stays in memory only for its members (what is judged
        // of them across its connections), without its peer's filter entries: one with none
        // keeps nothing there that its rows do not, so a dialer proving fresh link keys with no
        // role on any S costs memory only while connected
        let unloaded = &mut self.unloaded;
        self.records.retain(|id, r| {
            let stays = !r.kept || held.contains(id) || !r.members.is_empty() || !r.opens.is_empty();
            if !stays {
                unloaded.push(*id);
            }
            stays
        });
        for (_, r) in self.records.iter_mut().filter(|(id, r)| r.kept && !held.contains(*id)) {
            if let Some(p) = r.peer.as_mut().filter(|p| p.held) {
                p.values = Arc::default();
                p.held = false;
            }
        }
        Ok(evicted.into_iter().chain(dropped).collect())
    }

    /// The records that left memory since this was last read (evicted, dropped, let go) and are
    /// not back in it.
    pub fn unloaded(&mut self) -> Vec<RecordId> {
        let records = &self.records;
        std::mem::take(&mut self.unloaded).into_iter().filter(|id| !records.contains_key(id)).collect()
    }

    /// Record `id` leaves memory (evicted, dropped, a record kept nowhere let go): its members
    /// go from `held` and read as gone. `src`: where its rows live.
    fn forget_record(&mut self, id: RecordId, src: Source) -> Option<Record> {
        let r = self.records.remove(&id)?;
        self.unloaded.push(id);
        for s in r.members.keys() {
            self.hold(*s, id, None);
            self.record_members.wrote(&(src, *s), false);
        }
        for p in r.opens.keys() {
            self.hold_point(*p, id, false);
        }
        Some(r)
    }

    /// Record `rid` in memory holds an open of P (`held_points`), or not.
    fn hold_point(&mut self, p: Tid, rid: RecordId, on: bool) {
        if on {
            self.held_points.entry(p).or_default().insert(rid);
        } else if let Some(set) = self.held_points.get_mut(&p) {
            set.remove(&rid);
            if set.is_empty() {
                self.held_points.remove(&p);
            }
        }
    }


    /// Record `rid` in memory holds S as a member at `src` (`Some`), or not (`held`): S's sources
    /// moved (`sources`).
    fn hold(&mut self, s: Unit, rid: RecordId, src: Option<Source>) {
        if s.is_kept() {
            self.founding_touched.insert(s);
        }
        let was = self.held.get(&s).map_or(0, BTreeSet::len);
        match src {
            Some(src) => {
                if self.held.entry(s).or_default().insert(rid) {
                    // a record read from its rows: what read of its members moves too
                    self.record_members.wrote(&(src, s), true);
                    self.sources.wrote_added(&(s, src), true, true);
                }
            }
            None => {
                if let Some(set) = self.held.get_mut(&s) {
                    set.remove(&rid);
                    if set.is_empty() {
                        self.held.remove(&s);
                    }
                }
            }
        }
        let now = self.held.get(&s).map_or(0, BTreeSet::len);
        if now != was {
            self.sources.wrote(&s, true);
        }
        if (now == 0) != (was == 0) {
            self.sources.wrote(&("any", s), true);
        }
    }

    /// The things whose kept unit this node holds while reading them that moved since the last
    /// call, each with whether it is held now (spec/sync-set.md §2 Kept units at readers): held
    /// exactly while a record in memory holds it as a member a peer declared the store class
    /// for, or a connection's record holds it named so and not shared (`kept_asks`) and this
    /// node reads the thing within an open there covering it (`reads_covered`). Founded by
    /// keepers alone: a reader source founds nothing. O(the kept units touched and the kept asks
    /// of the connections).
    pub fn founding(&mut self, store: &Store) -> Vec<(Tid, bool)> {
        let mut out = Vec::new();
        let mut touched = std::mem::take(&mut self.founding_touched);
        touched.extend(std::mem::take(&mut self.kept_touched).into_iter().filter_map(|a| store.unit_named(&thing_name(&a))).map(|u| Unit::kept(u.tid)));
        if touched.is_empty() {
            return out;
        }
        let mut asked: BTreeMap<[u8; 32], Vec<ConnId>> = BTreeMap::new();
        for (c, k) in &self.conns {
            for a in k.rec.and_then(|r| self.records.get(&r)).into_iter().flat_map(|r| r.kept_asks.iter()) {
                asked.entry(*a).or_default().push(*c);
            }
        }
        for s in touched {
            let member = self.held.get(&s).into_iter().flatten().any(|id| self.records.get(id).and_then(|r| r.members.get(&s)).is_some_and(|m| m.class == SourceClass::Store));
            let now = member || asked.get(&address_of(&s.tid)).into_iter().flatten().any(|c| self.reads_covered(*c, &s.tid));
            if now != self.founded.contains(&s.tid) {
                if now {
                    self.founded.insert(s.tid);
                } else {
                    self.founded.remove(&s.tid);
                }
                out.push((s.tid, now));
            }
        }
        out
    }

    /// A restart: the things the engine holds the kept unit of as a reader, judged again at the
    /// next `founding`.
    pub fn founded_before(&mut self, ts: Vec<Tid>) {
        self.founding_touched.extend(ts.iter().map(|t| Unit::kept(*t)));
        self.founded.extend(ts);
    }

    /// The sources of S: each record in memory holding S as a member, whether or not a
    /// connection holds it (a record kept nowhere: its connection). Stamped per S: a take or
    /// release moves nothing of it.
    pub fn sources_of(&self, s: &Unit) -> Vec<Source> {
        self.sources.read(s);
        let of = |id: &RecordId| match self.records.get(id) {
            Some(r) if r.kept => Some(Source::Record(*id)),
            Some(_) => self.conn_on(*id).map(Source::Conn),
            None => None,
        };
        self.held.get(s).into_iter().flatten().filter_map(of).collect()
    }

    /// Whether S has a source (`sources_of`): moves only when that flips.
    pub fn has_sources(&self, s: &Unit) -> bool {
        self.sources.read(&("any", *s));
        self.held.contains_key(s)
    }

    /// A cursor over the (S, source) pairs that come to be sources from now on (a member
    /// opening, a record coming into memory with its members).
    pub fn sources_feed(&self) -> osis_base::memo::Feed<(Unit, Source)> {
        self.sources.feed()
    }

    /// The connection holding the record at `src` once its digests agreed (spec/sync-opens.md §3
    /// Agreement): where what is owed to that source goes. Stamped per source with `conn_of`.
    pub fn agreed_on(&self, src: Source) -> Option<ConnId> {
        self.conn_of(src).filter(|c| self.agreed(*c))
    }

    /// `conn`'s digests agreed: what read follows of its record moves (`agreed_on`).
    fn agreed_moved(&self, conn: ConnId) {
        if let Some(src) = self.source_of(conn) {
            self.connected.wrote(&src, true);
        }
    }

    /// The connection holding record `rid` now, if any.
    fn conn_on(&self, rid: RecordId) -> Option<ConnId> {
        self.on.get(&rid).copied().filter(|c| self.conns.get(c).is_some_and(|k| k.rec == Some(rid)))
    }

    /// Tests only: the records in memory.
    #[doc(hidden)]
    pub fn records_in_memory(&self) -> usize {
        self.records.len()
    }

    /// Tests only: `RECORD_BUDGET` as this node keeps it.
    #[doc(hidden)]
    pub fn set_record_budget(&mut self, budget: u64) {
        self.budget = budget;
    }

    /// `r`'s value; a store failure is noted (the step fails at its end).
    fn ok<T>(&mut self, r: Result<T>) -> Option<T> {
        r.map_err(|e| self.fault.get_or_insert(e.into_store("opens: store"))).ok()
    }

    fn dirty(&mut self, rid: RecordId) -> &mut records::Dirty {
        self.dirty.entry(rid).or_default()
    }

    /// Streams' reported positions (`reported`).
    pub fn on_reported(&mut self, cx: &mut Cx, sessions: &mut Sessions, unread: &Unread, reported: &mut Vec<Reported>, moved: &mut Vec<Moved>) {
        if reported.is_empty() {
            return;
        }
        self.live(cx, sessions, unread, |o, ctx| {
            for r in reported.drain(..) {
                o.reported(ctx, r, moved);
            }
        });
    }

    /// Whether anything acted (a member that moved is in `moved`).
    pub fn settle(&mut self, cx: &mut Cx, sessions: &mut Sessions, unread: &Unread, moved: &mut Vec<Moved>) -> Result<bool> {
        let acted = self.live(cx, sessions, unread, |o, ctx| o.tick(ctx, moved));
        if let Some(e) = self.fault.take() {
            return Err(e.into());
        }
        Ok(acted)
    }

    /// `conn`'s members (stamped whole: a judgement of one reads `member`).
    pub fn members(&self, conn: ConnId) -> &BTreeMap<Unit, Member> {
        self.member_stamps.read_all();
        self.members_unstamped(conn)
    }

    /// `conn`'s member S (stamped per (connection, S)).
    pub fn member(&self, conn: ConnId, s: &Unit) -> Option<&Member> {
        self.member_stamps.read(&(conn, *s));
        self.members_unstamped(conn).get(s)
    }

    /// The record `conn` holds, in memory.
    fn record_on(&self, conn: ConnId) -> Option<&Record> {
        self.records.get(&self.conns.get(&conn)?.rec?)
    }

    fn members_unstamped(&self, conn: ConnId) -> &BTreeMap<Unit, Member> {
        self.record_on(conn).map_or(&NO_MEMBERS, |r| &r.members)
    }

    /// Member S of `conn`'s record opened, changed or went (`member_stamps`, `record_members`).
    fn member_moved(&self, conn: ConnId, s: &Unit, present: bool) {
        self.member_stamps.wrote(&(conn, *s), present);
        if let Some(src) = self.source_of(conn) {
            self.record_members.wrote(&(src, *s), present);
        }
    }

    /// Where `conn`'s record keeps its rows: the record, or the connection for one kept nowhere.
    fn source_of(&self, conn: ConnId) -> Option<Source> {
        let id = self.conns.get(&conn)?.rec?;
        Some(if self.records.get(&id)?.kept { Source::Record(id) } else { Source::Conn(conn) })
    }

    /// Member S of the record at `src`, whether or not a connection holds it now (stamped per
    /// (source, S); a take or release moves nothing of it). A kept record with a member stays in
    /// memory from its first take until it goes (evicted, dropped); before, none.
    pub fn member_at(&self, src: Source, s: &Unit) -> Option<&Member> {
        self.record_members.read(&(src, *s));
        let id = match src {
            Source::Record(id) => id,
            Source::Conn(c) => self.conns.get(&c)?.rec?,
        };
        self.records.get(&id)?.members.get(s)
    }

    /// The connection holding the record at `src` now: record R is connected on C (stamped per
    /// source).
    pub fn conn_of(&self, src: Source) -> Option<ConnId> {
        self.connected.read(&src);
        match src {
            Source::Record(id) => self.on.get(&id).copied(),
            Source::Conn(c) => self.conns.get(&c).and_then(|k| k.rec).map(|_| c),
        }
    }

    /// The peer's record: where streams, read and store keep their per-peer rows (none for a
    /// connection that keeps no record).
    pub fn record(&self, conn: ConnId) -> Option<RecordId> {
        let id = self.conns.get(&conn)?.rec?;
        self.records.get(&id).filter(|r| r.kept).map(|_| id)
    }

    /// The claims of `conn`'s proofs (what its record names,
    /// spec/sync-opens.md §2-§3); who the peer is now is `counted` of these.
    pub fn named(&self, conn: ConnId) -> Named {
        self.conns.get(&conn).map(|c| c.named.clone()).unwrap_or_default()
    }

    /// What `conn`'s peer's filter holds here, entries and heap bytes: its latest filter and the
    /// generation arriving (notes/decode-bounds.md: about what the peer sent of them).
    pub fn peer_filter_held(&self, conn: ConnId) -> (u64, usize) {
        let Some(c) = self.conns.get(&conn) else { return (0, 0) };
        let latest = self.record_on(conn).and_then(|r| r.peer.as_ref()).map_or((0, 0), |p| (p.values.len(), p.values.bytes()));
        let arriving = c.peer_gen.as_ref().map_or((0, 0), |g| (g.values.len(), g.values.bytes()));
        (latest.0 + arriving.0, latest.1 + arriving.1)
    }

    /// How many of the peer's filter generations have arrived through `conn`'s record: moves at
    /// each arrival (spec/sync-deposits.md §1: a refused Deposit item waits for the next).
    pub fn filter_arrivals(&self, conn: ConnId) -> u64 {
        self.record_on(conn).and_then(|r| r.peer.as_ref()).map_or(0, |p| p.arrived)
    }

    /// Whether streams may Pull on `conn`: the digests matched or the peer's last Members page
    /// was read (spec/sync-opens.md §3 Agreement).
    pub fn agreed(&self, conn: ConnId) -> bool {
        self.conns.get(&conn).is_some_and(|c| c.phase == Phase::Running && c.agree == Agree::Done)
    }

    /// The kept records holding S as a member, naming a peer (spec/sync-status.md §1: a complete
    /// pass waits for each while it does). Stamped per S (`peers`). O(records holding S): read as
    /// a pass begins and as it is judged.
    pub fn records_holding(&self, store: &Store, s: &Unit) -> Result<BTreeSet<RecordId>> {
        let mut out = BTreeSet::new();
        for id in self.holders_of(store, s)? {
            if !self.named_of(store, &id)?.is_empty() {
                out.insert(id);
            }
        }
        Ok(out)
    }

    /// Record `id`'s named claims: as a connection holds it, else as written.
    fn named_of(&self, store: &Store, id: &RecordId) -> Result<Named> {
        Ok(match self.records.get(id) {
            Some(r) => r.named.clone(),
            None => store.with_read(|t| t.record(id))?.map(|r| r.named).unwrap_or_default(),
        })
    }

    /// The kept records holding S as a member: as connections hold them, else as written.
    /// Stamped per S (`peers`).
    fn holders_of(&self, store: &Store, s: &Unit) -> Result<BTreeSet<RecordId>> {
        self.peers.read(s);
        let stored = store.with_read(|t| t.records_with_row(s, crate::store::rows::tag::MEMBER, b"", usize::MAX))?;
        let held = |id: &RecordId| self.records.get(id).filter(|r| r.kept).map(|r| r.members.contains_key(s));
        Ok(stored.into_iter().filter(|id| held(id) != Some(false)).chain(self.records.iter().filter(|(_, r)| r.kept && r.members.contains_key(s)).map(|(id, _)| *id)).collect())
    }

    /// Whether some peer is to be waited for on S (spec/sync-set.md §3, spec/permissions.md §3
    /// Lost access: the duties
    /// that act once no peer could still take or tell what S holds): a peer `peer` does not skip
    /// with S open on a connection up now, or whose kept record holds S as a member, or that the
    /// rosters say may hold S (`Peer::MayHold`) no kept record of which (by who it names: a
    /// peer is what it proves) has acknowledged S's current
    /// credentials (`acked_pos` below `changed_at(S)`; every record before S has one), each of
    /// those records judged by `peer` on what it names. A peer whose record acknowledged them
    /// with S not a member does not hold S; one with no record was never met; a record evicted
    /// (`RECORD_BUDGET`) goes with its wait. Before the
    /// records are indexed (the first settle), waited. Stamped per S (`peers`); what `peer`
    /// reads is the caller's to follow. O(connections and records holding S, and records not
    /// acknowledging S). `peer` is also given the connection holding the record, if one does.
    pub fn wait_for(&self, store: &Store, s: &Unit, mut peer: impl FnMut(Option<ConnId>, &Named) -> Peer) -> Result<bool> {
        self.peers.read(s);
        if self.held.get(s).into_iter().flatten().filter_map(|r| self.conn_on(*r)).any(|c| self.conns.get(&c).is_some_and(|k| peer(Some(c), &k.named) != Peer::Skipped)) {
            return Ok(true);
        }
        for id in self.holders_of(store, s)? {
            if peer(self.conn_on(id), &self.named_of(store, &id)?) != Peer::Skipped {
                return Ok(true);
            }
        }
        let Some(acks) = &self.acks else { return Ok(true) };
        let below = self.unit_changed(s);
        // a peer none of whose records reached `below`: every record of it is below
        let records = acks.by_pos.range(..(below, Named::default())).flat_map(|(_, a)| acks.by_claims.get(a).into_iter().flatten());
        Ok(records.filter_map(|(_, id)| acks.rec.get(id).map(|(_, n)| (self.conn_on(*id), n))).any(|(c, n)| peer(c, n) == Peer::MayHold))
    }

    /// The latest `changed_at` of the sharing points followed here that cover S: what a record
    /// acknowledged S's current credentials by (`u64::MAX`, none: no record did). Stamped per
    /// sharing point (`peers`).
    fn unit_changed(&self, s: &Unit) -> u64 {
        let Some(n) = self.naming.get(s) else { return u64::MAX };
        let mut at = None;
        for p in n.covering.keys() {
            self.peers.read(&("p", *p));
            if let Some((x, ..)) = self.changed.at.get(p) {
                at = at.max(Some(*x));
            }
        }
        at.unwrap_or(u64::MAX)
    }

    /// `wait_for` judged by who each peer may be on the rosters held here (`Engine::may_hold` of
    /// what its record names, spec/sync-set.md §3 To be waited for): the one rule every duty
    /// reads (leave, a self-removal's drop, a pass with no source). `own`: a
    /// peer proving this node's own thing counts, and one the rosters say may not hold S is
    /// waited for while it shares S (a self-removal skips both here: neither counts for it,
    /// spec/sync-status.md §2; it waits for the second by `leavers_waited`). A failed read counts
    /// the peer.
    pub fn waited(&self, engine: &mut osis_engine::Engine, store: &Store, s: &Unit, own: bool) -> Result<bool> {
        let me = engine.tid();
        let none = osis_blob::Certificates::default();
        self.wait_for(store, s, |_, named| {
            if !own && named.things().contains(&me) {
                return Peer::Skipped;
            }
            let may = engine.proven(&named.claims, &none).and_then(|p| engine.may_hold(s, &p)).unwrap_or(true);
            match (may, own) {
                (true, _) => Peer::MayHold,
                (false, true) => Peer::Unlisted,
                // a peer holding no role on S's thing never counts for a self-removal
                // (spec/sync-status.md §2): `leavers_waited` waits for it
                (false, false) => Peer::Skipped,
            }
        })
    }

    /// Whether a peer leaving by a self-removal under S is to be waited for there (spec/sync-set.md
    /// §3 To be waited for): one the rosters held here give no role on S's thing (`Engine::may_hold`
    /// of what its record names: it leaves by the removal, or held none) that has S open on a
    /// connection not in `holding` (the sources shown holding the removal), or whose kept record
    /// holds S as a member. One proving this node's own thing is none. A failed read counts the
    /// peer as one that may hold S (`waited`'s, not this).
    pub fn leavers_waited(&self, engine: &mut osis_engine::Engine, store: &Store, s: &Unit, holding: &BTreeSet<ConnId>) -> Result<bool> {
        let me = engine.tid();
        let none = osis_blob::Certificates::default();
        self.wait_for(store, s, |conn, named| {
            if named.things().contains(&me) || conn.is_some_and(|c| holding.contains(&c)) {
                return Peer::Skipped;
            }
            match engine.proven(&named.claims, &none).and_then(|p| engine.may_hold(s, &p)).unwrap_or(true) {
                true => Peer::Skipped,
                false => Peer::Unlisted,
            }
        })
    }

    /// Member S's reported position on `conn` (spec/sync-opens.md §6 Lost): none for a unit
    /// that is no member there.
    pub fn reported_at(&self, conn: ConnId, s: &Unit) -> Option<&(Position, Cursor)> {
        self.reports.read(&conn);
        self.member(conn, s)?;
        self.conns.get(&conn)?.reported.get(s)
    }

    /// Streams' word: the peer reported a position on `conn` (spec/sync-opens.md §6 Lost). An
    /// ended member at or past its `until` closes with a Lost; only ended members are looked at.
    pub fn reported(&mut self, ctx: &mut Ctx, r: Reported, moved: &mut Vec<Moved>) {
        let conn = r.conn();
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let moved_one = c.reported.take(r);
        self.reports.wrote(&conn, true);
        let check: Vec<Unit> = match moved_one {
            Some(s) => c.ending.contains(&s).then_some(s).into_iter().collect(),
            None => c.ending.iter().copied().collect(),
        };
        for s in check {
            self.close_if_reached(ctx, conn, s, moved);
        }
    }

    /// An ended member served everything up to its `until` closes with a Lost (spec/sync-opens.md
    /// §6): its reported position is at or past it, or no event of S lies between the two (none
    /// reported: from the start), so a member with nothing logged after it never holds an ended
    /// open.
    fn close_if_reached(&mut self, ctx: &mut Ctx, conn: ConnId, s: Unit, moved: &mut Vec<Moved>) {
        let Some(m) = self.member(conn, &s) else { return };
        let Some(until) = m.until else { return };
        let reported = self.reported_at(conn, &s);
        let reached = reported.is_some_and(|(p, _)| *p >= until) || !ctx.holds.to_serve(&s, reported.map(|(_, c)| c), until);
        if reached {
            self.close_member(ctx, conn, s, Close::Until, moved);
        }
    }

    pub fn next_wake(&self) -> Option<Mono> {
        self.conns.values().filter_map(|c| c.resync_at).min()
    }

    /// The connection `conn` lost its record to (spec/sync-opens.md §1 One connection per pair),
    /// while `conn` is not closed: a dialer does not dial that peer again while the winner lasts.
    pub fn lost_to(&self, conn: ConnId) -> Option<ConnId> {
        self.conns.get(&conn)?.lost_to
    }

    /// The newest `changed_at` position (spec/sync-opens.md §3): it moves on every change that
    /// could make a peer share something (a unit new here, a credential or role moved), which
    /// is what the redial rule follows (§1 Redial).
    pub fn changed_end(&self) -> u64 {
        self.changed.end
    }

    /// Tests only: the work counted so far.
    #[doc(hidden)]
    pub fn work(&self) -> Work {
        self.work
    }

    /// Tests only: `changed_at` of sharing point P.
    #[doc(hidden)]
    pub fn changed_at(&self, p: &Tid) -> u64 {
        self.changed.pos(p)
    }


    // ---- the core, over `Ctx` ----

    /// Takes one message for opens.
    pub fn message(&mut self, ctx: &mut Ctx, conn: ConnId, m: Incoming, moved: &mut Vec<Moved>) {
        if self.conns.get(&conn).is_some_and(|c| c.lost_to.is_some()) {
            return;
        }
        match m {
            Incoming::Proved => self.proved(ctx, conn, moved),
            Incoming::Request(id, m) => self.request(ctx, conn, id, m, moved),
            Incoming::Reply(_, id, m) => self.reply(ctx, conn, id, m, moved),
            Incoming::Push(m) => self.push(ctx, conn, m, moved),
        }
        self.run(ctx, conn);
    }

    /// A connection ended: each of its members left (its record keeps them).
    pub fn closed(&mut self, conn: ConnId, moved: &mut Vec<Moved>) {
        self.release(conn, moved);
        if let Some(c) = self.conns.remove(&conn) {
            self.heard_touched.extend(c.heard.into_keys());
        }
    }

    /// At the first settle: the store's `changed_at` end and the kept records' `acked_pos`.
    fn load_first(&mut self, store: &Store) -> Result<()> {
        if !self.changed.loaded {
            self.changed.end = store.with_read(|t| t.changed_end())?;
            self.changed.loaded = true;
        }
        if self.acks.is_none() {
            let mut acks = store.with_read(|t| {
                let mut acks = Acks::default();
                for rec in t.records_all()? {
                    let pos = records::acked_pos(t, &rec.id)?;
                    acks.set(rec.id, Some((pos, &rec.named)));
                }
                Ok(acks)
            })?;
            // records in memory are newer than their rows
            for (id, r) in self.records.iter().filter(|(_, r)| r.kept) {
                acks.set(*id, Some((r.acked_pos, &r.named)));
            }
            self.acks = Some(acks);
            self.peers.wrote_all();
        }
        Ok(())
    }

    /// At the start, before anything follows the sync set: every kept record with a member or an
    /// open not in memory is read from its rows (its peer filter left for a take), so what its
    /// members found (`founding`) is known before the sync set is first judged. Once per start.
    pub fn start(&mut self, store: &Store) -> Result<()> {
        if self.unjudged.is_some() {
            return Ok(());
        }
        let records = &self.records;
        let read = store.with_read(|t| {
            let mut out = Vec::new();
            for rec in t.records_all()? {
                if !records.contains_key(&rec.id)
                    && (!t.record_tag_rows(&rec.id, crate::store::rows::tag::MEMBER)?.is_empty() || !t.record_wide_rows(&rec.id, crate::store::rows::tag::OPEN)?.is_empty())
                    && let Some(r) = records::load(t, &rec.id, false)?
                {
                    out.push((rec.id, r));
                }
            }
            Ok(out)
        })?;
        let mut ids = Vec::new();
        for (id, r) in read {
            let members: Vec<Unit> = r.members.keys().copied().collect();
            let opens: Vec<Tid> = r.opens.keys().copied().collect();
            self.records.insert(id, r);
            for s in members {
                self.hold(s, id, Some(Source::Record(id)));
            }
            for p in opens {
                self.hold_point(p, id, true);
            }
            ids.push(id);
        }
        self.unjudged = Some(ids);
        Ok(())
    }

    /// At the first settle, once S's credentials are known: the kept records `start` read have
    /// their opens and members judged, so a member is re-judged at each change whether or not a
    /// connection held its record since the start (spec/sync-opens.md §6). O(kept records and
    /// their members), once per start.
    fn follow_kept(&mut self, ctx: &mut Ctx, moved: &mut Vec<Moved>) -> Result<()> {
        self.start(ctx.store)?;
        self.following = true;
        for id in self.unjudged.take().unwrap_or_default() {
            let Some(r) = self.records.get(&id) else { continue };
            let members: Vec<Unit> = r.members.keys().copied().collect();
            let opens: Vec<Tid> = r.opens.keys().copied().collect();
            for p in opens {
                self.judge_open(ctx, id, p, moved);
            }
            for s in members {
                self.judge(ctx, id, s, moved);
            }
        }
        self.unjudged = Some(Vec::new());
        Ok(())
    }

    /// `conn` lets its record go: a kept one keeps its members where they stand (`Released`);
    /// one kept nowhere goes, each member closing with it.
    fn release(&mut self, conn: ConnId, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        // a Head unanswered tested nothing yet: P is tested again where the record goes next
        let heads: Vec<Tid> = c.reqs.values().filter_map(|r| if let Req::Head { p } = r { Some(*p) } else { None }).collect();
        c.listing.clear();
        c.pages.clear();
        let Some(rid) = c.rec.take() else { return };
        for p in &heads {
            self.unack(rid, p);
        }
        if let Some(r) = self.records.get(&rid) {
            self.kept_touched.extend(r.kept_asks.iter().copied());
        }
        let Some(c) = self.conns.get(&conn) else { return };
        if self.on.get(&rid) == Some(&conn) {
            self.on.remove(&rid);
        }
        let src = if self.records.get(&rid).is_some_and(|r| r.kept) { Source::Record(rid) } else { Source::Conn(conn) };
        self.connected.wrote(&src, false);
        let Some(r) = self.records.get(&rid) else { return };
        for (s, m) in &r.members {
            self.member_stamps.wrote(&(conn, *s), false);
            self.peers.wrote(s, true);
            if let Source::Conn(_) = src {
                moved.push(Moved::Left(conn, *s, LeftAt { src, reported: c.reported.get(s).map(|(p, _)| *p), until: m.until, how: Leaving::Kept }));
            }
        }
        // where members closed on this connection stopped lasts the connection
        moved.extend(r.stopped.keys().map(|s| Moved::Forgot(conn, *s)));
        if let Source::Record(rid) = src {
            moved.push(Moved::Released(conn, rid));
        }
        let Some(r) = self.records.get_mut(&rid) else { return };
        r.stopped.clear();
        // a kept one stays in memory until `flush` writes it (or another connection takes it)
        if !r.kept {
            self.forget_record(rid, src);
        }
    }

    /// spec/sync-opens.md §1 (one connection per pair): `conn` comes to take record `id` while
    /// another connection is of the same pair: it holds that record, or on both the peer proved
    /// the same node. The later stays when one side dialed both, else the one of better route
    /// rank, then the smaller order hash (`Bind::pair_order`, each under its own record's pair
    /// key: the same at both ends whatever order the two arrived in); the other lets its record
    /// go and closes. Whether `conn` stays.
    fn one_per_pair(&mut self, ctx: &mut Ctx, conn: ConnId, id: RecordId, moved: &mut Vec<Moved>) -> bool {
        let Some(r) = self.records.get(&id).map(|r| r.r) else { return true };
        let Some(c) = self.conns.get(&conn) else { return false };
        let node = c.proven.node();
        let kept = self.records.get(&id).is_some_and(|r| r.kept);
        let same = |k: &Conn| k.rec.is_some_and(|o| (o == id && kept) || (node.is_some() && k.proven.node() == node));
        let Some(other) = self.conns.iter().find(|(o, k)| **o != conn && k.lost_to.is_none() && same(k)).map(|(o, _)| *o) else { return true };
        let Some(ours) = self.conns.get(&conn).map(|c| c.bind.pair_order(&r)) else { return false };
        let Some(theirs) = self.conns.get(&other).and_then(|k| Some(k.bind.pair_order(&self.records.get(&k.rec?)?.r))) else { return true };
        // the later stays when one side dialed both (numbered in order at each end), else the one
        // of better route rank, then the smaller order hash: a node dials a peer at most once at a
        // time, so of two it dialed, the earlier is one it gave up (its close not arrived, or an
        // earlier run of the node)
        let stays = if conn.accepted() == other.accepted() { conn > other } else { ours < theirs };
        let (loser, winner) = if stays { (other, conn) } else { (conn, other) };
        self.release(loser, moved);
        if let Some(k) = self.conns.get_mut(&loser) {
            k.lost_to = Some(winner);
        }
        ctx.wire.close(loser, "one connection per pair");
        stays
    }

    /// spec/sync-opens.md §3 One record per pair: record `id`, of the pair `conn` holds, goes
    /// (at `flush`, with its charges, as an eviction), each member it held re-marked on `conn`.
    fn drop_record(&mut self, ctx: &mut Ctx, id: RecordId, conn: ConnId) {
        // in memory, with its members, whether or not a start followed it
        if self.load(ctx, id).is_none() {
            return;
        }
        let opens: Vec<Tid> = self.records.get(&id).map(|r| r.opens.keys().copied().collect()).unwrap_or_default();
        self.forget_record(id, Source::Record(id));
        self.dirty.remove(&id);
        if let Some(acks) = &mut self.acks {
            acks.set(id, None);
        }
        self.peers.wrote_all();
        self.dropped.insert(id);
        for p in opens {
            self.remark(conn, &p);
        }

    }

    /// spec/sync-opens.md §3 One record per pair: `conn` took kept record `id`; every other
    /// record naming the node its peer proved goes, none a connection holds.
    fn drop_others(&mut self, ctx: &mut Ctx, conn: ConnId, id: RecordId) {
        let Some(node) = self.conns.get(&conn).and_then(|c| c.proven.node()) else { return };
        let read = ctx.store.with_read(|t| t.records_of_things(&[node]));
        let others: Vec<RecordId> = self.ok(read).unwrap_or_default().into_iter().filter(|r| r.id != id && r.named.node() == Some(node) && !self.on.contains_key(&r.id)).map(|r| r.id).collect();
        for o in others {
            self.drop_record(ctx, o, conn);
        }
    }

    /// Keep or close (spec/sync-opens.md §1), opens' part: the connection runs its shared set,
    /// which has no member, and nothing of opens is under way on it (no request of its own out,
    /// agreement done, no filter generation out or arriving, no test due, no Offer unanswered,
    /// no member ending). What may still come from the peer is the caller's to rule out.
    pub fn idle(&self, conn: ConnId) -> bool {
        let Some(c) = self.conns.get(&conn) else { return false };
        c.phase == Phase::Running && c.lost_to.is_none() && self.members(conn).is_empty() && c.reqs.is_empty() && c.agree == Agree::Done && c.peer_digest && c.gen_out.is_none() && c.peer_gen.is_none() && !c.test_due && c.offer.is_none() && c.ending.is_empty() && !c.first && c.listing.values().all(|l| l.own.is_none()) && c.pages.values().all(VecDeque::is_empty)
    }

    /// Settles: each sharing point whose credentials moved advances `changed_at`, re-judges its
    /// opens and makes filters and tests due; each unit whose holding or covering moved re-judges
    /// its members and is named where an open now covers it; then each connection's due work runs.
    pub fn tick(&mut self, ctx: &mut Ctx, moved: &mut Vec<Moved>) -> bool {
        let before = moved.len();
        let loaded = self.load_first(ctx.store);
        if self.ok(loaded).is_none() {
            return false;
        }
        // S's rows shredded (spec/sync-set.md §3) left this node even when synced again before
        // this tick saw it leave: it holds S no more, then takes S as new
        let shreds: BTreeSet<Unit> = self.shreds.get_or_insert_with(|| ctx.store.shred_feed()).added().into_iter().collect();
        let due = ctx.holds.due();
        let mut units: BTreeSet<Unit> = due.units.into_iter().collect();
        units.extend(shreds.iter().copied());
        // units first: what the points' opens cover is judged on their naming
        for s in units {
            let now = ctx.holds.naming(&s);
            if !shreds.contains(&s) && now.as_ref() == self.naming.get(&s) {
                continue;
            }
            self.moved_naming(ctx, s, now, shreds.contains(&s), moved);
        }
        self.follow_wanted(ctx);
        for p in std::mem::take(&mut self.heard_touched) {
            self.hear_heads(ctx, p);
        }
        for p in due.points {
            self.work.creds += 1;
            let now = ctx.holds.creds(&p);
            let digest = now.as_ref().map(|c| c.digest());
            if digest == self.changed.at.get(&p).map(|(_, d, _)| *d) {
                continue;
            }
            self.moved_creds(ctx, p, now, moved);
        }
        if !self.following {
            let read = self.follow_kept(ctx, moved);
            if self.ok(read).is_none() {
                return false;
            }
        }
        let conns: Vec<ConnId> = self.conns.keys().copied().collect();
        for c in conns {
            if let Some(k) = self.conns.get_mut(&c)
                && k.resync_at.is_some_and(|t| t <= ctx.mono)
            {
                k.resync_at = None;
                k.whole_next = true;
            }
            self.run(ctx, c);
        }
        moved.len() > before
    }

    /// This node holds S no more (spec/sync-set.md §3 Stopping, spec/sync-opens.md §3, §6 Where it
    /// stopped): S left the sync set, or its rows went with a shred. S drops from every record in
    /// this step: its members on a connection close with a Lost naming none, each connection
    /// whose record keeps where S stopped is told nothing of S is kept here, and what is kept of
    /// S for a record no connection holds goes.
    fn left(&mut self, ctx: &mut Ctx, s: Unit, moved: &mut Vec<Moved>) {
        let on: Vec<ConnId> = self.held.get(&s).into_iter().flatten().filter_map(|r| self.conn_on(*r)).collect();
        for c in on {
            self.close_member(ctx, c, s, Close::Left, moved);
        }
        let kept: Vec<ConnId> = self.conns.iter().filter(|(_, k)| k.rec.and_then(|r| self.records.get(&r)).is_some_and(|r| r.stopped.contains_key(&s))).map(|(c, _)| *c).collect();
        for c in kept {
            self.send_lost(ctx, c, vec![(s, None)], false);
        }
        self.peers.wrote(&s, false);
        // the record rows of S go with S in the store
        for c in self.conns.keys() {
            self.member_stamps.wrote(&(*c, s), false);
            if let Some(src) = self.source_of(*c) {
                self.record_members.wrote(&(src, s), false);
            }
        }
        // a record no connection holds: what is kept of S for it goes too
        let ids = self.held.get(&s).cloned().unwrap_or_default();
        for id in &ids {
            self.hold(s, *id, None);
            if self.records.get(id).is_some_and(|r| r.kept && r.members.contains_key(&s)) {
                self.record_members.wrote(&(Source::Record(*id), s), false);
                moved.push(Moved::Gone(*id, s));
            }
        }
        for r in self.records.values_mut() {
            r.members.remove(&s);
            r.stopped.remove(&s);
        }
        for d in self.dirty.values_mut() {
            d.members.remove(&s);
        }
        for id in ids {
            self.sweep_opens(ctx, id);
        }
        let r = ctx.store.with_tx(|t| t.records_forget_unit(&s));
        self.ok(r);
    }

    /// How this node holds S moved to `now` (none: S left the sync set); `shredded`: S's rows
    /// went meanwhile, so S left this node whatever `now` is. S's members are judged again in
    /// every record holding them, S is named within each open on a connection that now
    /// covers it and does not share it there (spec/sync-opens.md §4 Changes), and the peers'
    /// asks of S's thing are answered where they now can be (Asks).
    fn moved_naming(&mut self, ctx: &mut Ctx, s: Unit, now: Option<Naming>, shredded: bool, moved: &mut Vec<Moved>) {
        if shredded || now.is_none() {
            self.left(ctx, s, moved);
        }
        self.set_naming(ctx, s, now.clone());
        self.peers.wrote(&s, true);
        if s.kind == osis_blob::UnitKind::Thing && now.is_some() {
            let addr = address_of(&s.tid);
            let asked: Vec<ConnId> = self.conns.iter().filter(|(_, k)| k.rec.and_then(|r| self.records.get(&r)).is_some_and(|r| r.asks.contains(&addr))).map(|(c, _)| *c).collect();
            for c in asked {
                self.answer_asks(ctx, c, Some(&[addr]));
            }
            let stub_asked: Vec<ConnId> = self.conns.iter().filter(|(c, k)| self.agreed(**c) && k.rec.and_then(|r| self.records.get(&r)).is_some_and(|r| r.stub_asks.iter().any(|(_, a)| *a == addr))).map(|(c, _)| *c).collect();
            for c in stub_asked {
                self.answer_stub_asks(ctx, c, s);
            }
        }
        let Some(n) = now else { return };
        for rid in self.held.get(&s).cloned().unwrap_or_default() {
            self.judge(ctx, rid, s, moved);
        }
        let conns: Vec<ConnId> = self.conns.iter().filter(|(_, k)| k.phase == Phase::Running).map(|(c, _)| *c).collect();
        for conn in conns {
            if !self.agreed(conn) {
                continue;
            }
            let Some(r) = self.record_on(conn) else { continue };
            let via = r.members.get(&s).map(|m| m.via.clone()).unwrap_or_default();
            let opens: Vec<Tid> = r.opens.iter().filter(|(p, o)| o.until.is_none() && !via.contains(*p) && (n.holding == Holding::Stub || nameable(&n, &s, p, o.level))).map(|(p, _)| *p).collect();
            for p in opens {
                self.send_names(ctx, conn, p, vec![(s, Some(crate::types::class_of(n.holding)))], Some(self.log.end));
            }
        }
    }

    /// Keeps `naming`, `covered`, `stubs` and the held-set log as S is now held: S's log
    /// position moves where how it is held moved since the store last noted it (a restart finds
    /// the rest where they were).
    fn set_naming(&mut self, ctx: &mut Ctx, s: Unit, now: Option<Naming>) {
        let name = s.name();
        let pos = match &now {
            Some(n) => {
                let digest = n.digest();
                self.ok(ctx.store.with_tx(|t| t.held_note(&name.0, &digest)))
            }
            None => {
                let r = ctx.store.with_tx(|t| t.held_forget(&name.0));
                self.ok(r);
                None
            }
        };
        self.log.set(s, self.naming.get(&s), now.as_ref(), pos);
        // how this node reads S's thing moved: a kept ask of it may found its kept unit now
        if !s.is_kept() {
            self.founding_touched.insert(Unit::kept(s.tid));
        }
        if let Some(old) = self.naming.remove(&s) {
            for p in old.covering.keys() {
                if let Some(set) = self.covered.get_mut(p) {
                    set.remove(&s);
                    if set.is_empty() {
                        self.covered.remove(p);
                    }
                }
            }
            self.stubs.remove(&s);
        }
        if let Some(n) = now {
            if n.holding == Holding::Stub {
                self.stubs.insert(s);
            } else {
                for p in n.covering.keys() {
                    self.covered.entry(*p).or_default().insert(s);
                }
            }
            self.naming.insert(s, n);
        }
    }

    /// P's credentials moved to `now` (none: P is followed as a sharing point no more): its
    /// opens in every record are judged again in this step (spec/sync-opens.md §6), and a filter
    /// addition and a test are due on each connection.
    fn moved_creds(&mut self, ctx: &mut Ctx, p: Tid, now: Option<Arc<Creds>>, moved: &mut Vec<Moved>) {
        let known = self.changed.at.remove(&p);
        if let Some((x, ..)) = &known {
            self.changed.order.remove(x);
        }
        match &now {
            Some(c) => {
                // the store's `changed_at` moves only for credentials that moved since it was
                // written: a restart finds the rest as they were
                let digest = c.digest();
                let r = ctx.store.with_tx(|t| match t.changed_note(&p, &digest)? {
                    Some(x) => Ok((x, true)),
                    None => Ok((t.changed_at(&p)?.unwrap_or(0), false)),
                });
                let Some((pos, advanced)) = self.ok(r) else { return };
                // a head move, or a head claim key shown anew: a holder refused before learns it
                // by asking Head again (spec/sync-opens.md §5 HeadMoved)
                let claims = |c: &Creds| c.shows.iter().filter(|s| matches!(s, Shown::ClaimKey(_))).cloned().collect::<Vec<_>>();
                if c.head.is_some() && known.as_ref().is_none_or(|(_, _, k)| k.head != c.head || claims(k) != claims(c)) {
                    self.tell_moved(ctx, p);
                }
                self.changed.end = self.changed.end.max(pos);
                self.changed.at.insert(p, (pos, digest, c.clone()));
                self.changed.order.insert(pos, p);
                if known.as_ref().is_none_or(|(x, ..)| *x != pos) {
                    self.peers.wrote(&("p", p), true);
                }
                if !advanced && known.is_none() {
                    return;
                }
            }
            None => {
                self.peers.wrote(&("p", p), true);
                let r = ctx.store.with_tx(|t| t.changed_forget(&p));
                self.ok(r);
            }
        }
        // spec/sync-opens.md §6: every record holding an open of P, connected or not, in this step
        for rid in self.held_points.get(&p).cloned().unwrap_or_default() {
            self.judge_open(ctx, rid, p, moved);
        }
        for k in self.conns.values_mut() {
            k.adds.insert(p);
            k.test_due = true;
        }
        let conns: Vec<ConnId> = self.conns.iter().filter(|(_, k)| k.indexed).map(|(c, _)| *c).collect();
        for c in conns {
            self.index_shown(c, &p);
        }
    }

    // ---- records and agreement (§3) ----

    fn proved(&mut self, ctx: &mut Ctx, conn: ConnId, moved: &mut Vec<Moved>) {
        let Some((bind, proven)) = ctx.wire.bind(conn) else { return };
        let named = ctx.holds.named(&proven);
        let mut c = Conn {
            bind,
            proven,
            named,
            phase: Phase::Waiting,
            rec: None,
            agree: Agree::Done,
            peer_digest: false,
            reqs: BTreeMap::new(),
            gen_out: None,
            resync_at: None,
            whole_next: false,
            first: true,
            shown: BTreeMap::new(),
            indexed: false,
            adds: BTreeSet::new(),
            listing: BTreeMap::new(),
            pages: BTreeMap::new(),
            peer_gen: None,
            tested_pos: 0,
            test_due: false,
            offer: None,
            reported: Positions::default(),
            ending: BTreeSet::new(),
            lost_to: None,
            served: BTreeMap::new(),
            asked_head: BTreeMap::new(),
            heard: BTreeMap::new(),
            tested_ix: None,
            retest: BTreeSet::new(),
            lost_due: BTreeSet::new(),
        };
        if bind.dialer {
            if !c.named.is_empty() {
                // spec/sync-opens.md §3: Resume lists each record naming a thing proven in this
                // session, most recent first.
                let things = c.named.things();
                let rs = ctx.store.with_read(|t| t.records_of_things(&things));
                let mut listed: Vec<(RecordId, [u8; 32])> = self.ok(rs).unwrap_or_default().into_iter().map(|r| (r.id, r.r)).collect();
                listed.truncate(MAX_RESUME_TAGS);
                let (d, l) = (bind.own_challenge, bind.peer_challenge);
                let tags = listed.iter().map(|(_, r)| resume_tag(r, &bind.listener_key, &d, &l)).collect();
                let nonce = random(ctx.holds.rng());
                c.phase = Phase::Resuming { nonce, listed };
                let id = ctx.wire.request(conn, Msg::Resume { id: 0, nonce, tags });
                c.reqs.insert(id, Req::Resume);
                self.conns.insert(conn, c);
            } else {
                self.conns.insert(conn, c);
                self.no_record(ctx, conn, moved);
            }
        } else {
            self.conns.insert(conn, c);
        }
    }

    /// The dialer keeps no record for this listener: NoRecord, and the set runs under the
    /// connection's own pair key (spec/sync-opens.md §3).
    fn no_record(&mut self, ctx: &mut Ctx, conn: ConnId, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let id = ctx.wire.request(conn, Msg::NoRecord { id: NO_RECORD_ID });
        c.reqs.insert(id, Req::NoRecord);
        self.run_unkept(ctx, conn, moved);
    }

    fn run_unkept(&mut self, ctx: &mut Ctx, conn: ConnId, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get(&conn) else { return };
        let (d, l) = if c.bind.dialer { (c.bind.own_challenge, c.bind.peer_challenge) } else { (c.bind.peer_challenge, c.bind.own_challenge) };
        let r = *pair_key(&d, &l).expose();
        let id = self.new_record(ctx, r, Named::default(), false);
        self.take(ctx, conn, id, false, moved);
    }

    /// A new record: a kept one is written now (before the answer naming it goes, and before
    /// any module writes rows in it); one kept nowhere lives in memory with its connection.
    fn new_record(&mut self, ctx: &mut Ctx, r: [u8; 32], named: Named, kept: bool) -> RecordId {
        let made = if kept { ctx.store.with_tx(|t| t.record_create(r, &named)).map(Some) } else { Ok(None) };
        let id = self.ok(made).flatten().unwrap_or_else(|| random(ctx.holds.rng()));
        self.records.insert(id, Record { r, named, kept, opens: BTreeMap::new(), members: BTreeMap::new(), stopped: BTreeMap::new(), acked_pos: 0, own: OwnFilter::default(), peer: None, told: true, wants_at: 0, asks: BTreeSet::new(), stub_asks: BTreeSet::new(), kept_asks: BTreeSet::new() });
        self.acks_moved(id, None);
        id
    }

    /// Record `id` in memory: as memory holds it (`Some(false)`), else as its rows hold it
    /// (`Some(true)`: nothing of it was followed). None: no such record.
    fn load(&mut self, ctx: &mut Ctx, id: RecordId) -> Option<bool> {
        if let Some(r) = self.records.get(&id) {
            let Some(f) = r.peer.as_ref().filter(|p| !p.held).map(|p| p.f) else { return Some(false) };
            let read = ctx.store.with_read(|t| records::filter_values(t, &id, f));
            let v = self.ok(read)?;
            if let Some(p) = self.records.get_mut(&id).and_then(|r| r.peer.as_mut()) {
                p.values = Arc::new(v);
                p.held = true;
            }
            return Some(false);
        }
        let read = ctx.store.with_read(|t| records::load(t, &id, true));
        let r = self.ok(read)??;
        let members: Vec<Unit> = r.members.keys().copied().collect();
        let opens: Vec<Tid> = r.opens.keys().copied().collect();
        self.records.insert(id, r);
        for s in members {
            self.hold(s, id, Some(Source::Record(id)));
        }
        for p in opens {
            self.hold_point(p, id, true);
        }
        Some(true)
    }

    /// The connection takes record `id`: its members are this connection's, Digest first (with
    /// a record), then the filter. Its members were judged in the step of each change while no
    /// connection held it (spec/sync-opens.md §6), a start's included (`follow_kept`): judged
    /// here only where nothing of them was followed (a record read from its rows for this take)
    /// or what the record names moves.
    fn take(&mut self, ctx: &mut Ctx, conn: ConnId, id: RecordId, digest: bool, moved: &mut Vec<Moved>) {
        let Some(read) = self.load(ctx, id) else { return };
        if !self.one_per_pair(ctx, conn, id, moved) {
            let winner = self.conns.get(&conn).and_then(|c| c.lost_to);
            let theirs = winner.and_then(|w| self.conns.get(&w)).and_then(|k| k.rec);
            match winner {
                // another record of the pair the winner took (spec/sync-opens.md §3 One record per pair)
                Some(w) if theirs != Some(id) && self.records.get(&id).is_some_and(|r| r.kept) => self.drop_record(ctx, id, w),
                // read from its rows for this take, nothing of it judged or followed: it leaves
                // memory as it came, so the next take reads and judges it afresh
                _ if read => {
                    self.forget_record(id, Source::Record(id));
                }
                _ => {}
            }
            return;
        }
        let kept = self.records.get(&id).is_some_and(|r| r.kept);
        if kept {
            self.dirty(id).used = true;
        }
        let mut core = false;
        let was = self.records.get(&id).filter(|r| r.kept).map(|r| (r.acked_pos, r.named.clone()));
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Some(r) = self.records.get_mut(&id) else { return };
        // the modules learn its members now unless they were told (a record the start read)
        let fresh = read || !r.told;
        r.told = true;
        let renamed = r.kept && r.named != c.named;
        if renamed {
            // spec/sync-opens.md §3: a session proving other things than the record names starts
            // with every credential pending and a whole filter (other paths or keys alone prove
            // the same things, named so from now on: written as the record is used).
            if r.named.things() != c.named.things() {
                r.acked_pos = 0;
                r.own.acked = 0;
                c.whole_next = true;
            }
            r.named = c.named.clone();
            core = true;
        }
        c.rec = Some(id);
        self.kept_touched.extend(r.kept_asks.iter().copied());
        self.on.insert(id, conn);
        c.phase = Phase::Running;
        c.tested_pos = r.acked_pos;
        c.test_due = true;
        if digest {
            // spec/sync-opens.md §3 Agreement: Digest first, from the record before anything else.
            let d = members_digest(&r.r, open_digests(r).iter().map(|(p, l, u)| open_item(p, *l, u)).collect::<Vec<_>>().iter().map(|v| &v[..]));
            c.agree = Agree::Sent(d);
            ctx.wire.push(conn, Msg::Digest { digest: d });
        } else {
            c.agree = Agree::Done;
            c.peer_digest = true;
        }
        let members: Vec<Unit> = r.members.keys().copied().collect();
        let opens: Vec<Tid> = r.opens.keys().copied().collect();
        // ended members close on this connection's reported positions
        c.ending = r.members.iter().filter(|(_, m)| m.until.is_some()).map(|(s, _)| *s).collect();
        if core {
            self.dirty(id).core = true;
            self.acks_moved(id, was);
        }
        if let Some(src) = self.source_of(conn) {
            self.connected.wrote(&src, true);
        }
        // a record kept nowhere is new with its connection: no member yet
        debug_assert!(kept || members.is_empty(), "a record kept nowhere taken with members");
        if kept {
            moved.push(Moved::Taken(conn, id, fresh));
        }
        for s in &members {
            self.member_stamps.wrote(&(conn, *s), true);
        }
        if read || renamed {
            for p in opens {
                self.judge_open(ctx, id, p, moved);
            }
            for s in members {
                self.rejudge(ctx, conn, s, moved);
            }
        }
        if kept {
            self.drop_others(ctx, conn, id);
        }
        if self.agreed(conn) {
            self.find_all(ctx, conn);
        }
    }


    fn request(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, m: Msg, moved: &mut Vec<Moved>) {
        let running = self.conns.get(&conn).is_some_and(|c| c.phase == Phase::Running);
        match m {
            Msg::Resume { nonce, tags, .. } => self.resume(ctx, conn, id, nonce, &tags, moved),
            Msg::NoRecord { .. } => {
                if self.conns.get(&conn).is_some_and(|c| c.phase == Phase::Waiting && !c.bind.dialer) {
                    // a Shared holds at least one item (spec/wire.md §11.2): one of code 0
                    ctx.wire.answer(conn, id, Msg::Shared { id, items: vec![SharedItem::code(Code::OK)] });
                    self.run_unkept(ctx, conn, moved);
                } else {
                    ctx.wire.answer(conn, id, Msg::Error { id, code: Code::MALFORMED });
                }
            }
            // spec/sync-opens.md §4: a side keeping no shared set yet answers 14.
            Msg::Beacons { .. } | Msg::Offer { .. } | Msg::Lost { .. } if !running => ctx.wire.answer(conn, id, Msg::Error { id, code: Code::DECLINED }),
            Msg::Beacons { generation, base, f, lo, hi, gcs, more, .. } => self.beacons(ctx, conn, id, generation, base, f, (lo, hi), &gcs, more),
            Msg::Offer { items, .. } => self.offered(ctx, conn, id, items, moved),
            Msg::Lost { items, .. } => self.lost(ctx, conn, id, items, moved),
            Msg::Head { unit_tid, .. } => self.head_answer(ctx, conn, id, &unit_tid),
            Msg::Wants { items, .. } => self.wants(ctx, conn, id, items),
            Msg::Found { items, .. } => {
                self.found(ctx, items);
                ctx.wire.answer(conn, id, Msg::Ok { id });
            }
            _ => {}
        }
    }

    /// Listener: a Resume (spec/sync-opens.md §3).
    fn resume(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, dnonce: [u8; 32], tags: &[[u8; 32]], moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get(&conn).filter(|c| c.phase == Phase::Waiting && !c.bind.dialer) else {
            ctx.wire.answer(conn, id, Msg::Error { id, code: Code::MALFORMED });
            return;
        };
        if c.named.is_empty() {
            // A connection whose dialer proved nothing keeps no record: Error 1, and the dialer
            // sends NoRecord (spec/sync-opens.md §3).
            ctx.wire.answer(conn, id, Msg::Error { id, code: Code::REFUSED });
            return;
        }
        let bind = c.bind;
        let named = c.named.clone();
        let (d, l) = (bind.peer_challenge, bind.own_challenge);
        // A record is honoured only while a thing proven in this session is named by it.
        let held = ctx.store.with_read(|t| t.records_of_things(&named.things()));
        let held = self.ok(held).unwrap_or_default();
        let mine: BTreeMap<[u8; 32], (RecordId, [u8; 32])> = held.into_iter().map(|r| (resume_tag(&r.r, &bind.listener_key, &d, &l), (r.id, r.r))).collect();
        let found = tags.iter().find_map(|t| mine.get(t).copied());
        let lnonce = random(ctx.holds.rng());
        let (rid, tag) = match found {
            Some((rid, r)) => (rid, Some(resumed_tag(&r, &bind.listener_key, &d, &l))),
            // On no match a new record, written before the answer goes.
            None => (self.new_record(ctx, *pair_key(&dnonce, &lnonce).expose(), named, true), None),
        };
        ctx.wire.answer(conn, id, Msg::Resumed { id, nonce: lnonce, tag });
        self.take(ctx, conn, rid, true, moved);
    }

    fn reply(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, m: Msg, moved: &mut Vec<Moved>) {
        let Some(req) = self.conns.get_mut(&conn).and_then(|c| c.reqs.remove(&id)) else { return };
        match (req, m) {
            (Req::Resume, Msg::Resumed { nonce, tag, .. }) => self.resumed(ctx, conn, nonce, tag, moved),
            (Req::Resume, _) => self.no_record(ctx, conn, moved),
            // the source's filter shows its new head's credentials when it moves: nothing to do
            (Req::NoRecord | Req::Lost { answering: true, .. }, _) => {}
            // the peer closed a member for each item it took: its own Lost follows, the answer
            (Req::Lost { units, .. }, Msg::Shared { items, .. }) => {
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.lost_due.extend(units.into_iter().zip(items).filter(|(_, i)| i.code == Code::OK).map(|(s, _)| s));
                }
            }
            (Req::Lost { .. }, _) => {}
            (Req::Beacons { generation }, m) => self.beacons_answered(ctx, conn, id, generation, &m),
            (Req::Offer, Msg::Shared { items, .. }) => self.answered(ctx, conn, items, moved),
            (Req::Offer, _) => self.answered(ctx, conn, Vec::new(), moved),
            // the answerer's word on its own head
            (Req::Head { p }, Msg::HeadReply { head, .. }) => {
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.heard.insert(p, head);
                }
                self.hear_heads(ctx, p);
            }
            (Req::Head { .. }, _) => {}
            (Req::Wants { upto: Some(upto) }, Msg::Ok { .. }) => self.told_wants(conn, upto),
            (Req::Wants { .. }, _) => {}
            (Req::Found { asks }, Msg::Ok { .. }) => self.asks_found(conn, &asks),
            (Req::Found { .. }, _) => {}
        }
    }

    /// Hands the engine the heads of P each connection's source last answered (`Conn::heard`).
    fn hear_heads(&mut self, ctx: &mut Ctx, p: Tid) {
        let mut heads: Vec<osis_blob::WireHead> = Vec::new();
        for h in self.conns.values().filter_map(|c| c.heard.get(&p)) {
            if !heads.contains(h) {
                heads.push(h.clone());
            }
        }
        ctx.holds.hear_heads(&p, heads);
    }

    /// The level P is open at on `conn`, a live open's.
    fn open_level(&self, conn: ConnId, p: &Tid) -> Option<Level> {
        self.record_on(conn).and_then(|r| r.opens.get(p)).filter(|o| o.until.is_none()).map(|o| o.level)
    }

    /// Whether P is open on `conn`.
    fn is_open(&self, conn: ConnId, p: &Tid) -> bool {
        self.record_on(conn).is_some_and(|r| r.opens.contains_key(p))
    }

    /// Whether the peer on `conn` is answered Head of P (spec/sync-opens.md §4 What a request is
    /// answered): P open there, or its proofs or the public holding a role on P by the rosters
    /// here. Invariant (security): toward a peer this refuses, every answer naming P is the one
    /// an unknown thing gets, so knowing P's tid teaches nothing. What it reads: P, the peer's
    /// word (it names, never proves); the open, made only on a credential; the proofs, judged by
    /// the engine on this node's rosters, which only P's admins write.
    fn answers_head(&self, ctx: &mut Ctx, conn: ConnId, p: &Tid) -> bool {
        if self.is_open(conn, p) {
            return true;
        }
        let proven = ctx.wire.bind(conn).map(|(_, p)| p).unwrap_or_default();
        ctx.holds.answers_head(p, &proven)
    }

    /// Answers a Head (spec/sync-store.md §6 Head): this node's head of P's unit synced here
    /// (`Head::wire`) where the peer is answered Head there (`answers_head`); else 13, as for a
    /// thing it does not hold.
    fn head_answer(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, p: &Tid) {
        let unit = [Unit::thing(*p), Unit::kept(*p)].into_iter().find(|s| ctx.store.synced(s).is_some());
        let head = match unit {
            Some(s) if self.answers_head(ctx, conn, p) => ctx.store.head(&s).ok().flatten(),
            _ => None,
        };
        let reply = match head {
            Some(h) => Msg::HeadReply { id, head: h.wire() },
            None => Msg::Error { id, code: Code::UNKNOWN_UNIT },
        };
        ctx.wire.answer(conn, id, reply);
    }

    /// P's head here moved to another step key (its first included), or its head claim keys
    /// moved: each connection where P is not open and the peer is answered Head is told by a
    /// HeadMoved (spec/sync-opens.md §5 HeadMoved). It tells nothing a Head there would not.
    fn tell_moved(&mut self, ctx: &mut Ctx, p: Tid) {
        let conns: Vec<ConnId> = self.conns.iter().filter(|(_, c)| c.phase == Phase::Running).map(|(k, _)| *k).collect();
        for conn in conns {
            if self.is_open(conn, &p) || !self.answers_head(ctx, conn, &p) {
                continue;
            }
            osis_base::costs::count("opens: HeadMoved sent", 1);
            ctx.wire.push(conn, Msg::HeadMoved { unit_tid: p });
        }
    }

    /// Asks the peer on `conn` Head of P (spec/sync-store.md §6 Head), once per change of P here
    /// and once per HeadMoved of P there.
    fn ask_head(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid) {
        let at = self.changed.pos(&p);
        let Some(c) = self.conns.get_mut(&conn) else { return };
        if c.asked_head.get(&p).is_some_and(|x| *x >= at) {
            return;
        }
        osis_base::costs::count("opens: Head asked", 1);
        c.asked_head.insert(p, at);
        let id = ctx.wire.request(conn, Msg::Head { id: 0, unit_tid: p });
        if let Some(c) = self.conns.get_mut(&conn) {
            c.reqs.insert(id, Req::Head { p });
        }
    }

    /// Dialer: the listener's answer to its Resume.
    fn resumed(&mut self, ctx: &mut Ctx, conn: ConnId, lnonce: [u8; 32], tag: Option<[u8; 32]>, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get(&conn) else { return };
        let Phase::Resuming { nonce, listed } = &c.phase else { return };
        let (bind, nonce) = (c.bind, *nonce);
        let (d, l) = (bind.own_challenge, bind.peer_challenge);
        // An absent or unexpected answer finds nothing.
        let found = tag.and_then(|t| listed.iter().find(|(_, r)| resumed_tag(r, &bind.listener_key, &d, &l) == t).map(|(id, _)| *id));
        match found {
            Some(rid) => self.take(ctx, conn, rid, true, moved),
            None => {
                let named = c.named.clone();
                let rid = self.new_record(ctx, *pair_key(&nonce, &lnonce).expose(), named, true);
                self.take(ctx, conn, rid, true, moved);
            }
        }
    }

    fn push(&mut self, ctx: &mut Ctx, conn: ConnId, m: Msg, moved: &mut Vec<Moved>) {
        match m {
            Msg::Digest { digest } => self.digest(ctx, conn, digest),
            Msg::Members { opens, more } => self.members_page(ctx, conn, opens, more, moved),
            Msg::HeadMoved { unit_tid } => self.head_moved(conn, unit_tid),
            Msg::Units { tid, kind, n, round, units, more } => self.units(ctx, conn, tid, kind, n, round, units, more, moved),
            _ => {}
        }
    }

    /// Follows what this node wants (spec/sync-opens.md §4 Wanted): a thing coming to be wanted
    /// takes a held-set log entry and is named on each connection up; one wanted no more leaves
    /// the log, is named so, and what a peer found of it goes. The store's found rows are read
    /// at the first look, and those of things not wanted go.
    fn follow_wanted(&mut self, ctx: &mut Ctx) {
        let first = self.found.is_none();
        if first {
            let rows = ctx.store.with_read(|t| t.found_rows());
            let mut found = BTreeMap::new();
            for (t, v) in self.ok(rows).unwrap_or_default() {
                let chain: Vec<Tid> = v.as_chunks::<15>().0.iter().copied().map(Tid::from_bytes).collect();
                ctx.holds.set_found(t, Some(chain.clone()));
                found.insert(t, chain);
            }
            self.found = Some(found);
        }
        for (t, on) in ctx.holds.wanted_moved() {
            let addr = address_of(&t);
            let key = wanted_key(&addr);
            if on {
                if self.wanted.contains_key(&t) {
                    continue;
                }
                let Some(pos) = self.ok(ctx.store.with_tx(|x| x.held_note(&key, &[0; 32]))) else { continue };
                self.wanted.insert(t, pos);
                self.wanted_by.insert(addr, t);
                self.wanted_log.insert((pos, t));
                self.log.end = self.log.end.max(pos);
            } else {
                let Some(pos) = self.wanted.remove(&t) else { continue };
                self.wanted_by.remove(&addr);
                self.wanted_log.remove(&(pos, t));
                let r = ctx.store.with_tx(|x| x.held_forget(&key));
                self.ok(r);
                self.unfind_wanted(ctx, t);
            }
            // each agreed connection was told every earlier entry (`tell_wants`)
            let upto = on.then_some(self.log.end);
            let conns: Vec<ConnId> = self.conns.keys().copied().filter(|c| self.agreed(*c)).collect();
            for c in conns {
                self.request_wants(ctx, c, vec![(addr, on)], upto);
            }
        }
        if first {
            let gone: Vec<Tid> = self.found.iter().flatten().map(|(t, _)| *t).filter(|t| !self.wanted.contains_key(t)).collect();
            for t in gone {
                self.unfind_wanted(ctx, t);
            }
        }
    }

    /// What a peer found of wanted thing `t` goes.
    fn unfind_wanted(&mut self, ctx: &mut Ctx, t: Tid) {
        if self.found.as_mut().and_then(|f| f.remove(&t)).is_some() {
            let r = ctx.store.with_tx(|x| x.found_forget(&t));
            self.ok(r);
            ctx.holds.set_found(t, None);
        }
    }

    /// A Wants of `items` on `conn`, its answer telling the record every wanted thing up to `upto`.
    fn request_wants(&mut self, ctx: &mut Ctx, conn: ConnId, items: Vec<([u8; 32], bool)>, upto: Option<u64>) {
        let id = ctx.wire.request(conn, Msg::Wants { id: 0, items });
        if let Some(c) = self.conns.get_mut(&conn) {
            c.reqs.insert(id, Req::Wants { upto });
        }
    }

    /// The record on `conn` was told every wanted thing up to `end` (a Wants naming them
    /// answered: one lost with its connection is told again on the record's next).
    fn told_wants(&mut self, conn: ConnId, end: u64) {
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        let Some(r) = self.records.get_mut(&rid) else { return };
        if r.wants_at >= end {
            return;
        }
        r.wants_at = end;
        if r.kept {
            self.dirty(rid).core = true;
        }
    }

    /// Names on `conn` the things this node wants that its record was not told of (spec/sync-opens.md
    /// §4 Wanted: once per record, a Wants answered): those logged past its `wants_at`. O(those).
    fn tell_wants(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(from) = self.record_on(conn).map(|r| r.wants_at) else { return };
        let items: Vec<([u8; 32], bool)> = self.wanted_log.range((from + 1, Tid::from_bytes([0; 15]))..).map(|(_, t)| (address_of(t), true)).collect();
        let pages: Vec<Vec<([u8; 32], bool)>> = items.chunks(MAX_MEMBERS).map(<[_]>::to_vec).collect();
        let last = pages.len().saturating_sub(1);
        for (i, page) in pages.into_iter().enumerate() {
            let upto = (i == last).then_some(self.log.end);
            self.request_wants(ctx, conn, page, upto);
        }
    }

    /// The peer's Wants: each address wanted is an ask kept in the record and answered once an
    /// open covers its thing (spec/sync-opens.md §4 Asks); one wanted no more ends its ask. The
    /// Wants is answered once its asks are kept; with no record, Error 14 (nothing kept).
    fn wants(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, items: Vec<([u8; 32], bool)>) {
        let Some(r) = self.conns.get(&conn).and_then(|c| c.rec).and_then(|rid| self.records.get_mut(&rid).map(|r| (rid, r))) else {
            ctx.wire.answer(conn, id, Msg::Error { id, code: Code::DECLINED });
            return;
        };
        let (rid, r) = r;
        let mut asked = Vec::new();
        for (a, on) in items {
            let moved = if on { r.asks.insert(a) } else { r.asks.remove(&a) };
            if on {
                asked.push(a);
            }
            if moved && r.kept {
                self.dirty.entry(rid).or_default().asks.insert(a);
            }
        }
        ctx.wire.answer(conn, id, Msg::Ok { id });
        self.answer_asks(ctx, conn, Some(&asked));
    }

    /// Answers the peer's asks on `conn` (those of `only`, else every one) whose thing this node
    /// syncs under its thing unit, read or as a stub: Found with a live open there covering it,
    /// else, where the public holds a role on the thing itself, its first sharing point; with the
    /// thing's record chain up to it, by this node's view (spec/sync-opens.md §4 Wanted). An ask
    /// with neither waits. O(the asks looked at).
    /// Invariant (security): what a peer proved counts for nothing here, so a grant nobody told
    /// its holder of is found by no Wants (spec/permissions.md §2 Granting to a thing); and the
    /// public's role is judged on the thing, never on the sharing point, so where a record grant
    /// on the chain is lowered an asker with no role learns nothing of the thing.
    fn answer_asks(&mut self, ctx: &mut Ctx, conn: ConnId, only: Option<&[[u8; 32]]>) {
        let Some(c) = self.conns.get(&conn) else { return };
        let Some(rid) = c.rec else { return };
        let Some(r) = self.records.get(&rid) else { return };
        // a Found unanswered on this connection is not sent again on it
        let out: BTreeSet<[u8; 32]> = c.reqs.values().filter_map(|q| if let Req::Found { asks } = q { Some(asks.iter().copied()) } else { None }).flatten().collect();
        let asks: Vec<[u8; 32]> = match only {
            Some(a) => a.iter().filter(|x| r.asks.contains(*x)).copied().collect(),
            None => r.asks.iter().copied().collect(),
        };
        let asks: Vec<[u8; 32]> = asks.into_iter().filter(|a| !out.contains(a)).collect();
        let mut items = Vec::new();
        for a in asks {
            let mut name = [0; osis_blob::UNIT_NAME_LEN];
            name[1..].copy_from_slice(&a);
            let Some(s) = ctx.store.unit_named(&osis_blob::UnitName(name)) else { continue };
            let Some(n) = self.naming.get(&s).filter(|n| n.holding != Holding::Unread) else { continue };
            let Some(r) = self.records.get(&rid) else { return };
            let covered = r.opens.iter().find(|(p, o)| o.until.is_none() && n.stub_covering.contains(*p)).map(|(p, _)| *p);
            let chain = ctx.holds.chain(&s.tid);
            let first = chain.last().copied().unwrap_or(s.tid);
            let Some(p) = covered.or_else(|| n.public.then_some(first)) else { continue };
            items.push((a, p, chain));
        }
        osis_base::costs::count("opens: wanted found", items.len() as u64);
        for page in items.chunks(MAX_MEMBERS) {
            let id = ctx.wire.request(conn, Msg::Found { id: 0, items: page.to_vec() });
            if let Some(c) = self.conns.get_mut(&conn) {
                c.reqs.insert(id, Req::Found { asks: page.iter().map(|(a, ..)| *a).collect() });
            }
        }
    }

    /// The peer answered a Found of `asks` on `conn`: they go from the record (an ask kept until
    /// its Found is answered, so one lost with its connection is answered on the record's next).
    fn asks_found(&mut self, conn: ConnId, asks: &[[u8; 32]]) {
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        let Some(r) = self.records.get_mut(&rid) else { return };
        let mut gone = Vec::new();
        for a in asks {
            if r.asks.remove(a) {
                gone.push(*a);
            }
        }
        if r.kept && !gone.is_empty() {
            self.dirty.entry(rid).or_default().asks.extend(gone);
        }
    }

    /// The peer's Found: each wanted thing it names is followed, with the chain it names and the
    /// sharing point covering it, as stubs until its record arrives (spec/sync-opens.md §4
    /// Wanted). The peer's word: a false chain costs stubs followed until then.
    fn found(&mut self, ctx: &mut Ctx, items: Vec<([u8; 32], Tid, Vec<Tid>)>) {
        for (a, p, mut chain) in items {
            let Some(t) = self.wanted_by.get(&a).copied() else { continue };
            if p != t && !chain.contains(&p) {
                chain.push(p);
            }
            chain.retain(|x| *x != t);
            if self.found.as_ref().and_then(|f| f.get(&t)) == Some(&chain) {
                continue;
            }
            let bytes: Vec<u8> = chain.iter().flat_map(|x| x.as_bytes().to_vec()).collect();
            let r = ctx.store.with_tx(|x| x.found_note(&t, bytes));
            self.ok(r);
            ctx.holds.set_found(t, Some(chain.clone()));
            self.found.get_or_insert_with(BTreeMap::new).insert(t, chain);
        }
    }

    /// The peer's head of P moved (spec/sync-opens.md §5 HeadMoved): P, followed here and not
    /// open there, is tested again, asking Head again where it would.
    fn head_moved(&mut self, conn: ConnId, p: Tid) {
        if self.is_open(conn, &p) || !self.changed.at.contains_key(&p) {
            return;
        }
        let Some(c) = self.conns.get_mut(&conn) else { return };
        c.asked_head.remove(&p);
        self.remark(conn, &p);
    }


    /// The peer's Digest: compared with the one sent, once a connection.
    fn digest(&mut self, ctx: &mut Ctx, conn: ConnId, digest: [u8; 32]) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Agree::Sent(mine) = c.agree else {
            ctx.wire.close(conn, "Digest out of order");
            return;
        };
        c.peer_digest = true;
        c.test_due = true;
        if mine == digest {
            c.agree = Agree::Done;
            self.agreed_moved(conn);
            self.find_all(ctx, conn);
            return;
        }
        // On a difference each side sends its opens as Members pages, before acting on any later
        // message.
        c.agree = Agree::Members(Vec::new());
        let set = c.rec.and_then(|r| self.records.get(&r)).map(open_digests).unwrap_or_default();
        let mut chunks: Vec<Vec<(Tid, Level, [u8; 32])>> = set.chunks(MAX_MEMBERS).map(<[_]>::to_vec).collect();
        if chunks.is_empty() {
            chunks.push(Vec::new());
        }
        let n = chunks.len();
        for (i, page) in chunks.into_iter().enumerate() {
            ctx.wire.push(conn, Msg::Members { opens: page, more: i + 1 < n });
        }
    }

    /// A Members page; on the last, opens only this side holds close (their members keeping
    /// nothing of where they stopped) and each sharing point in exactly one list is re-marked
    /// (spec/sync-opens.md §3 Agreement). Then the opens' units are found again.
    fn members_page(&mut self, ctx: &mut Ctx, conn: ConnId, opens: Vec<(Tid, Level, [u8; 32])>, more: bool, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Agree::Members(list) = &mut c.agree else {
            ctx.wire.close(conn, "Members out of order");
            return;
        };
        list.extend(opens);
        if more {
            return;
        }
        let theirs: BTreeMap<Tid, [u8; 32]> = std::mem::take(list).into_iter().map(|(p, _, d)| (p, d)).collect();
        c.agree = Agree::Done;
        self.agreed_moved(conn);
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        let digests: BTreeMap<Tid, [u8; 32]> = self.records.get(&rid).map(|r| open_digests(r).into_iter().map(|(p, _, d)| (p, d)).collect()).unwrap_or_default();
        for p in digests.keys().filter(|p| !theirs.contains_key(*p)) {
            self.close_open(ctx, rid, *p, moved);
        }
        let mine: BTreeSet<Tid> = digests.keys().copied().collect();
        let both: BTreeSet<Tid> = theirs.keys().copied().collect();
        for p in mine.symmetric_difference(&both) {
            self.remark(conn, p);
        }
        // an open whose units' digest differs is listed again, each side closing the members
        // found within it, kept where its own stream holds each: a Lost lost with its connection
        // lost what followed it too, so that is no later than where the peer stopped serving it
        for (p, d) in &digests {
            if theirs.get(p).is_some_and(|t| t != d) {
                self.unfound(rid, *p);
                let found: Vec<Unit> = self.records.get(&rid).map(|r| r.members.iter().filter(|(_, m)| m.via.contains(p)).map(|(s, _)| *s).collect()).unwrap_or_default();
                for s in found {
                    self.drop_member(conn, s, Some(Rejoin::Held), moved);
                }
            }
        }
        self.find_all(ctx, conn);
    }

    // ---- finding units (§4) ----

    /// Finds the units of every live open of `conn`'s record (its digests agreed): one found
    /// names the held-set log's entries past its found position (spec/sync-opens.md §4
    /// Changes), any other lists. Cost: O(opens), and the entries named or the units listed.
    fn find_all(&mut self, ctx: &mut Ctx, conn: ConnId) {
        self.tell_wants(ctx, conn);
        self.answer_asks(ctx, conn, None);
        let opens: Vec<(Tid, Option<u64>)> = self.record_on(conn).map(|r| r.opens.iter().map(|(p, o)| (*p, o.found)).collect()).unwrap_or_default();
        for (p, found) in opens {
            match found {
                Some(f) => self.name_past(ctx, conn, p, f),
                None => self.start_find(ctx, conn, p),
            }
        }
        self.answer_stub_asks_in(ctx, conn, None);
    }

    /// Names within the found open of P on `conn` the held-set log's entries past `from` that
    /// it may name there now and does not share there yet, in log order. O(the entries past
    /// `from` touching P).
    fn name_past(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, from: u64) {
        let Some(r) = self.record_on(conn) else { return };
        let Some(level) = r.opens.get(&p).map(|o| o.level) else { return };
        let past = self.log.past(&p, from);
        osis_base::costs::count("opens: log entries named", past.len() as u64);
        let units: Vec<(Unit, Option<SourceClass>)> = past.into_iter().filter_map(|s| {
            let n = self.naming.get(&s)?;
            let shared = r.members.get(&s).is_some_and(|m| m.via.contains(&p));
            (!shared && (n.holding == Holding::Stub || nameable(n, &s, &p, level))).then(|| (s, Some(crate::types::class_of(n.holding))))
        }).collect();
        let end = self.log.end;
        if units.is_empty() {
            if self.conns.get(&conn).is_some_and(|c| c.pages.get(&p).is_none_or(VecDeque::is_empty)) {
                self.set_found(conn, p, end);
            }
            return;
        }
        self.send_names(ctx, conn, p, units, Some(end));
    }

    /// The open of P on `conn` is found up to `pos` (spec/sync-opens.md §4 Listing, Changes).
    fn set_found(&mut self, conn: ConnId, p: Tid, pos: u64) {
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        let Some(r) = self.records.get_mut(&rid) else { return };
        let Some(o) = r.opens.get_mut(&p) else { return };
        if o.found.is_some_and(|f| f >= pos) {
            return;
        }
        o.found = Some(pos);
        let ended = o.until.is_some();
        if r.kept {
            self.dirty(rid).opens.insert(p);
        }
        if ended {
            self.sweep(rid);
        }
    }

    /// The open of P on `conn` is to be listed: it is found nowhere.
    fn unfound(&mut self, rid: RecordId, p: Tid) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        let Some(o) = r.opens.get_mut(&p).filter(|o| o.found.is_some()) else { return };
        o.found = None;
        if r.kept {
            self.dirty(rid).opens.insert(p);
        }
    }

    /// Starts finding the units of the open of P on `conn` (spec/sync-opens.md §4 Listing): this
    /// side's size, then the thing units of its stubs named; the side naming fewer lists once
    /// both sizes of the round are read. A peer's round this side has not answered is answered;
    /// else a round one past the highest sent or read begins. Cost: O(the units P covers here),
    /// and the stubs.
    fn start_find(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid) {
        let Some(l) = self.conns.get(&conn).map(|c| c.listing.get(&p).cloned().unwrap_or_default()) else { return };
        let round = if l.own.is_none() && l.peer.is_some() { l.round } else { l.round + 1 };
        self.size_at(ctx, conn, p, round);
    }

    /// Sends this side's size of P's listing at `round` and names its stubs there.
    fn size_at(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, round: u64) {
        let Some(level) = self.record_on(conn).and_then(|r| r.opens.get(&p)).map(|o| o.level) else { return };
        let own: Vec<(Unit, SourceClass)> = self.covered.get(&p).into_iter().flatten().filter_map(|s| {
            let n = self.naming.get(s)?;
            nameable(n, s, &p, level).then(|| (*s, crate::types::class_of(n.holding)))
        }).collect();
        // kept units held in the store class are named whichever side lists: a reader of their
        // thing holds them only once a store names them (spec/sync-set.md §2 Kept units at
        // readers)
        let (kept, own): (Vec<_>, Vec<_>) = own.into_iter().partition(|(_, c)| *c == SourceClass::Store);
        osis_base::costs::count("opens: units listed", (own.len() + kept.len()) as u64);
        let n = own.len() as u64;
        ctx.wire.push(conn, Msg::Units { tid: p, kind: UnitsKind::Size, n, round, units: Vec::new(), more: false });
        if !kept.is_empty() {
            self.send_names(ctx, conn, p, kept.into_iter().map(|(s, c)| (s, Some(c))).collect(), None);
        }
        let stubs: Vec<(Unit, Option<SourceClass>)> = self.stubs.iter().map(|s| (*s, Some(SourceClass::Stub))).collect();
        if !stubs.is_empty() {
            self.send_names(ctx, conn, p, stubs, None);
        }
        if let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) {
            self.unfound(rid, p);
        }
        let start = self.log.end;
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let l = c.listing.entry(p).or_default();
        if round > l.round {
            l.peer = None;
        }
        l.round = round;
        l.own = Some(own);
        l.start = start;
        l.found_at = None;
        l.seen.clear();
        self.maybe_list(ctx, conn, p);
    }

    /// Both sizes of P's round known: the side naming fewer (equal: the lower Hello challenge)
    /// lists, in one empty page if none.
    fn maybe_list(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Some(l) = c.listing.get_mut(&p) else { return };
        let (Some(own), Some(peer)) = (&l.own, l.peer) else { return };
        let n = own.len() as u64;
        let lists = n < peer || (n == peer && c.bind.lower());
        l.peer = None;
        let round = l.round;
        let Some(own) = l.own.take() else { return };
        if !lists {
            return;
        }
        let units: Vec<(Unit, Option<SourceClass>)> = own.into_iter().map(|(s, c)| (s, Some(c))).collect();
        let mut chunks: Vec<Vec<(Unit, Option<SourceClass>)>> = units.chunks(MAX_MEMBERS).map(<[_]>::to_vec).collect();
        if chunks.is_empty() {
            chunks.push(Vec::new());
        }
        let k = chunks.len();
        for (i, page) in chunks.into_iter().enumerate() {
            let last = i + 1 == k;
            let units = page.iter().map(|(s, c)| (s.name(), *c)).collect();
            ctx.wire.push(conn, Msg::Units { tid: p, kind: UnitsKind::List, n: 0, round, units, more: !last });
            self.page_out(conn, p, Out { units: page, upto: None, ends_list: last.then_some(round) });
        }
    }

    /// Names `units` within the open of P on `conn` (each with this side's class, none: gone),
    /// the naming reaching held-set log position `upto` (none: within a listing).
    fn send_names(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, units: Vec<(Unit, Option<SourceClass>)>, upto: Option<u64>) {
        let chunks: Vec<Vec<(Unit, Option<SourceClass>)>> = units.chunks(MAX_MEMBERS).map(<[_]>::to_vec).collect();
        for page in chunks {
            let units = page.iter().map(|(s, c)| (s.name(), *c)).collect();
            ctx.wire.push(conn, Msg::Units { tid: p, kind: UnitsKind::Name, n: 0, round: 0, units, more: false });
            self.page_out(conn, p, Out { units: page, upto, ends_list: None });
        }
    }

    fn page_out(&mut self, conn: ConnId, p: Tid, out: Out) {
        if let Some(c) = self.conns.get_mut(&conn) {
            c.pages.entry(p).or_default().push_back(out);
        }
    }

    /// The peer's list of P's round `round` on `conn` ended and is answered: where it is the
    /// round under way, this side is found at the round's start once its pages naming up to it
    /// are answered.
    fn peer_listed(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, round: u64, moved: &mut Vec<Moved>) {
        let Some(l) = self.conns.get_mut(&conn).and_then(|c| c.listing.get_mut(&p)) else { return };
        if l.round != round || l.own.is_some() || l.peer.is_some() {
            return;
        }
        l.found_at = Some(l.start);
        self.page_answered(ctx, conn, p, &Out { units: Vec::new(), upto: None, ends_list: None }, moved);
    }

    /// The answer to page `out` of P on `conn` is read: the open is found at its round's start
    /// where it ended this side's list of the round under way, up to its `upto` where found
    /// already, and at the start of a round the peer listed once the pages naming up to it are
    /// answered.
    fn page_answered(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, out: &Out, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let l = c.listing.get(&p).cloned().unwrap_or_default();
        let rest_past = |x: u64| c.pages.get(&p).is_none_or(|q| q.iter().all(|o| o.upto.is_some_and(|u| u > x)));
        let mut to = None;
        let mut round_found = false;
        if out.ends_list == Some(l.round) && l.own.is_none() && l.peer.is_none() {
            to = Some(l.start);
            round_found = true;
        }
        if let Some(x) = l.found_at.filter(|x| rest_past(*x)) {
            to = to.max(Some(x));
            round_found = true;
            if let Some(l) = c.listing.get_mut(&p) {
                l.found_at = None;
            }
        }
        let found = self.record_on(conn).and_then(|r| r.opens.get(&p)).and_then(|o| o.found);
        if let Some(u) = out.upto.filter(|_| found.is_some()) {
            to = to.max(Some(u));
        }
        if round_found {
            self.unfind_unseen(ctx, conn, p, moved);
        }
        if let Some(x) = to {
            self.set_found(conn, p, x);
        }
    }

    /// The round of P on `conn` is found: each member found within P that it did not find leaves
    /// P (the peer, finding the same round, leaves it alike).
    fn unfind_unseen(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, moved: &mut Vec<Moved>) {
        let Some(seen) = self.conns.get_mut(&conn).and_then(|c| c.listing.get_mut(&p)).map(|l| std::mem::take(&mut l.seen)) else { return };
        let Some(r) = self.record_on(conn) else { return };
        let gone: Vec<Unit> = r.members.iter().filter(|(s, m)| m.via.contains(&p) && !seen.contains(*s)).map(|(s, _)| *s).collect();
        for s in gone {
            self.unfind(ctx, conn, s, p, moved);
        }
    }

    /// A Units message within the peer's open of P (spec/sync-opens.md §4 Finding units). A size
    /// of a round past the highest here is answered by this side's size of it where P is open
    /// here (else once it opens), one of an earlier round ignored; each list or name page is
    /// answered by one answer page, empty where P is not open here.
    #[allow(clippy::too_many_arguments)]
    fn units(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, kind: UnitsKind, n: u64, round: u64, units: Vec<(osis_blob::UnitName, Option<SourceClass>)>, more: bool, moved: &mut Vec<Moved>) {
        if !self.agreed(conn) {
            return;
        }
        let open = self.is_open(conn, &p);
        match kind {
            UnitsKind::Size => {
                let Some(c) = self.conns.get_mut(&conn) else { return };
                let l = c.listing.entry(p).or_default();
                if round < l.round || (round == l.round && l.own.is_none() && l.peer.is_none()) {
                    return;
                }
                let new = round > l.round;
                if new {
                    l.round = round;
                    l.own = None;
                }
                l.peer = Some(n);
                if new && open {
                    self.size_at(ctx, conn, p, round);
                } else {
                    self.maybe_list(ctx, conn, p);
                }
            }
            UnitsKind::List | UnitsKind::Name => {
                // each page answered by one page, in order: the units this side shares of it
                let mut answer = Vec::new();
                for (name, class) in units.into_iter().filter(|_| open) {
                    // a kept unit counts as known here only while synced
                    let s = match ctx.store.unit_named(&name).filter(|s| !s.is_kept() || self.naming.contains_key(s)) {
                        Some(s) => s,
                        // a kept unit not synced here, named by a store source: kept, it founds
                        // this node's holding of it once this node reads its thing, then is named
                        // here (spec/sync-set.md §2 Kept units at readers)
                        None => {
                            if let Some(addr) = kept_address(&name).filter(|_| class.is_none_or(|c| c == SourceClass::Store)) {
                                self.ask_kept(conn, addr, class.is_some());
                            // a stub's thing unit not synced here: asked until it is (Asks)
                            } else if let Some(addr) = thing_address(&name).filter(|_| class.is_none_or(|c| c == SourceClass::Stub)) {
                                self.ask_stub(conn, p, addr, class.is_some());
                            }
                            continue;
                        }
                    };
                    match class {
                        Some(peer) => {
                            if let Some(own) = self.shares(conn, &s, &p, peer) {
                                self.join(ctx, conn, s, peer, own, p, moved);
                                answer.push((name, Some(own)));
                            } else if peer == SourceClass::Stub && !s.is_kept() {
                                self.ask_stub(conn, p, address_of(&s.tid), true);
                            }
                        }
                        None => {
                            if s.is_kept() {
                                self.ask_kept(conn, address_of(&s.tid), false);
                            }
                            self.ask_stub(conn, p, address_of(&s.tid), false);
                            if self.member(conn, &s).is_some_and(|m| m.via.contains(&p)) {
                                self.unfind(ctx, conn, s, p, moved);
                                answer.push((name, None));
                            }
                        }
                    }
                }
                ctx.wire.push(conn, Msg::Units { tid: p, kind: UnitsKind::Answer, n: 0, round: 0, units: answer, more: false });
                // the peer's whole list of this round answered: found at this round's start once
                // this side's pages naming up to it are answered
                if open && kind == UnitsKind::List && !more {
                    self.peer_listed(ctx, conn, p, round, moved);
                }
            }
            UnitsKind::Answer => {
                let Some(page) = self.conns.get_mut(&conn).and_then(|c| c.pages.get_mut(&p)).and_then(VecDeque::pop_front) else {
                    return ctx.wire.close(conn, "Units answer to no page");
                };
                let own: BTreeMap<Unit, Option<SourceClass>> = page.units.iter().copied().collect();
                for (name, class) in units {
                    let Some(s) = ctx.store.unit_named(&name) else { continue };
                    let Some(mine) = own.get(&s).copied() else { continue };
                    match (mine, class) {
                        (Some(mine), Some(peer)) if self.naming.get(&s).is_some_and(|n| crate::types::class_of(n.holding) == mine) => self.join(ctx, conn, s, peer, mine, p, moved),
                        (_, None) if self.member(conn, &s).is_some_and(|m| m.via.contains(&p)) => self.unfind(ctx, conn, s, p, moved),
                        _ => {}
                    }
                }
                self.page_answered(ctx, conn, p, &page, moved);
            }
        }
    }

    /// Whether this node holds `t`'s thing unit read and a live open on `conn` covers `t`.
    fn reads_covered(&self, conn: ConnId, t: &Tid) -> bool {
        let Some(n) = self.naming.get(&Unit::thing(*t)).filter(|n| n.holding == Holding::Read) else { return false };
        self.record_on(conn).is_some_and(|r| r.opens.iter().any(|(q, o)| o.until.is_none() && n.covering.get(q).is_some_and(|x| *x >= Role::Sync)))
    }

    /// The peer on `conn` names the kept unit of the thing at address `addr` declaring the store
    /// class (`on`), or names it gone, or it is shared there (`kept_asks`).
    fn ask_kept(&mut self, conn: ConnId, addr: [u8; 32], on: bool) {
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        let Some(r) = self.records.get_mut(&rid) else { return };
        let moved = if on { r.kept_asks.insert(addr) } else { r.kept_asks.remove(&addr) };
        if moved {
            if r.kept {
                self.dirty(rid).kept_asks.insert(addr);
            }
            self.kept_touched.insert(addr);
        }
    }

    /// The peer on `conn` names the thing unit of its stub at address `addr` within the open of
    /// P that this side does not share (`on`), or names it gone (spec/sync-opens.md §4 Asks).
    fn ask_stub(&mut self, conn: ConnId, p: Tid, addr: [u8; 32], on: bool) {
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        let Some(r) = self.records.get_mut(&rid) else { return };
        let moved = if on { r.stub_asks.insert((p, addr)) } else { r.stub_asks.remove(&(p, addr)) };
        if moved && r.kept {
            self.dirty(rid).stub_asks.insert((p, addr));
        }
    }

    /// Answers the peer's stub asks on `conn` (those within the open of `only`, else every one)
    /// whose units this side syncs (`answer_stub_asks`): at an open and once a connection's
    /// records agree, where no change of S's naming may come.
    fn answer_stub_asks_in(&mut self, ctx: &mut Ctx, conn: ConnId, only: Option<Tid>) {
        let Some(r) = self.record_on(conn) else { return };
        let asked: BTreeSet<[u8; 32]> = r.stub_asks.iter().filter(|(q, _)| only.is_none_or(|p| *q == p)).map(|(_, a)| *a).collect();
        for a in asked {
            let mut name = [0; osis_blob::UNIT_NAME_LEN];
            name[1..].copy_from_slice(&a);
            if let Some(s) = ctx.store.unit_named(&osis_blob::UnitName(name)) {
                self.answer_stub_asks(ctx, conn, s);
            }
        }
    }

    /// Answers the peer's stub asks on `conn` for thing unit S that this side now shares: S
    /// named within each open it was asked in (spec/sync-opens.md §4 Asks). O(the asks of S's
    /// address).
    fn answer_stub_asks(&mut self, ctx: &mut Ctx, conn: ConnId, s: Unit) {
        let addr = address_of(&s.tid);
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        let Some(r) = self.records.get(&rid) else { return };
        let asked: Vec<Tid> = r.stub_asks.iter().filter(|(_, a)| *a == addr).map(|(p, _)| *p).collect();
        for p in asked {
            let Some(own) = self.shares(conn, &s, &p, SourceClass::Stub) else { continue };
            if let Some(r) = self.records.get_mut(&rid) {
                r.stub_asks.remove(&(p, addr));
                if r.kept {
                    self.dirty(rid).stub_asks.insert((p, addr));
                }
            }
            self.send_names(ctx, conn, p, vec![(s, Some(own))], Some(self.log.end));
        }
    }

    /// The class this side shares S in, named by the peer within its open of P declaring
    /// `peer` (spec/sync-opens.md §4 The shared set), none where it does not: S synced here, the
    /// classes fit S's kind, and an open covers S by the judging side's word: a stub's thing unit
    /// is judged by the other side (any open), two stubs each judge it, any other within P.
    fn shares(&self, conn: ConnId, s: &Unit, p: &Tid, peer: SourceClass) -> Option<SourceClass> {
        let n = self.naming.get(s)?;
        let own = crate::types::class_of(n.holding);
        let fits = |c: SourceClass| if s.is_kept() { c != SourceClass::Stub } else { c != SourceClass::Store };
        if !fits(own) || !fits(peer) {
            return None;
        }
        let r = self.record_on(conn)?;
        let any = || r.opens.keys().any(|q| self.finds_in(conn, q) && n.stub_covering.contains(q));
        let ok = match (own == SourceClass::Stub, peer == SourceClass::Stub) {
            (true, false) => self.finds_in(conn, p),
            (_, true) => any(),
            (false, false) => self.finds_in(conn, p) && r.opens.get(p).is_some_and(|o| nameable(n, s, p, o.level)),
        };
        ok.then_some(own)
    }

    /// Whether units may be found within the open of P on `conn`: a live one, or an ended one no
    /// member of which reached its `until` there yet (spec/sync-opens.md §6: once one did, what
    /// it would find closes at once, and is found again, for good).
    fn finds_in(&self, conn: ConnId, p: &Tid) -> bool {
        let Some(o) = self.record_on(conn).and_then(|r| r.opens.get(p)) else { return false };
        o.until.is_none_or(|u| self.conns.get(&conn).and_then(|c| c.served.get(p)).is_none_or(|x| *x < u))
    }

    /// S, found within the open of P on `conn`, classes `peer` and `own`: a member (with P among
    /// what it was found within), or one more open it was found within.
    #[allow(clippy::too_many_arguments)]
    fn join(&mut self, ctx: &mut Ctx, conn: ConnId, s: Unit, peer: SourceClass, own: SourceClass, p: Tid, moved: &mut Vec<Moved>) {
        if s.is_kept() {
            self.ask_kept(conn, address_of(&s.tid), false);
        } else {
            self.ask_stub(conn, p, address_of(&s.tid), false);
        }
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        if !self.finds_in(conn, &p) {
            return;
        }
        // a round under way (the open not found): what it finds
        if self.record_on(conn).and_then(|r| r.opens.get(&p)).is_some_and(|o| o.found.is_none())
            && let Some(l) = self.conns.get_mut(&conn).and_then(|c| c.listing.get_mut(&p))
        {
            l.seen.insert(s);
        }
        let Some(r) = self.records.get_mut(&rid) else { return };
        if let Some(m) = r.members.get_mut(&s) {
            let added = m.via.insert(p);
            let crossed = m.until.is_none() && (m.own, m.class) != (own, peer);
            if added {
                self.member_changed(rid, &s);
                self.rederive(ctx, rid, &s, moved);
            }
            // found again declaring other classes: the two sides disagree, and S closes as for a
            // class move (spec/sync-opens.md §4 Source)
            if crossed {
                self.close_member(ctx, conn, s, Close::Class, moved);
            }
            return;
        }
        let via = BTreeSet::from([p]);
        let Some((by, until)) = derive(&r.opens, &via) else { return };
        r.members.insert(s, Member { class: peer, own, by, until, via });
        if let Some(c) = self.conns.get_mut(&conn) {
            c.reported.opened(s);
            if until.is_some() {
                c.ending.insert(s);
            }
        }
        let rejoin = r.stopped.remove(&s).unwrap_or(Rejoin::From(None));
        self.dirty(rid).members.insert(s);
        self.member_moved(conn, &s, true);
        let src = self.source_of(conn);
        self.hold(s, rid, src);
        self.peers.wrote(&s, true);
        moved.push(Moved::Joined(conn, s, rejoin));
    }

    /// S is no longer shared within the open of P on `conn`: P leaves what it was found within,
    /// and with none left it closes keeping nothing of where it stopped (the peer closes it
    /// alike by the same exchange).
    fn unfind(&mut self, ctx: &mut Ctx, conn: ConnId, s: Unit, p: Tid, moved: &mut Vec<Moved>) {
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        let Some(m) = self.records.get_mut(&rid).and_then(|r| r.members.get_mut(&s)) else { return };
        m.via.remove(&p);
        if m.via.is_empty() {
            self.drop_member(conn, s, None, moved);
            self.sweep_opens(ctx, rid);
        } else {
            self.member_changed(rid, &s);
        }
    }

    // ---- filters (§5) ----

    /// The connection's due work: its next filter generation, then a test.
    fn run(&mut self, ctx: &mut Ctx, conn: ConnId) {
        if self.conns.get(&conn).is_none_or(|c| c.lost_to.is_some()) {
            return;
        }
        self.send_generation(ctx, conn);
        self.test(ctx, conn);
    }

    /// Indexes the Hits every credential this side shows on `conn` makes possible, at the
    /// connection's first Hit: a connection the peer Hits nothing on (a reconnect with nothing
    /// changed) computes no beacon of what it does not share.
    fn index_all(&mut self, conn: ConnId) {
        match self.conns.get_mut(&conn) {
            Some(c) if !c.indexed => c.indexed = true,
            _ => return,
        }
        let all: Vec<Tid> = self.changed.at.keys().copied().collect();
        for s in all {
            self.index_shown(conn, &s);
        }
    }

    /// Indexes S's shown credentials on `conn` (spec/sync-opens.md §5 Opening: a Hit names no
    /// unit; the receiver finds it among what its filter shows). Nothing is removed: a stored
    /// filter keeps old entries, and a Hit on one is judged by what is admissible now.
    fn index_shown(&mut self, conn: ConnId, s: &Tid) {
        let Some(adm) = self.admissible(s) else { return };
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Some(r) = c.rec.and_then(|r| self.records.get(&r)) else { return };
        for sh in adm.shows {
            let b = beacon_of(sh.matched(), s, &r.r);
            self.work.beacons += 1;
            c.shown.insert(c.bind.peer_hit(sh.matched(), s, &b), (*s, sh, b));
        }
    }

    /// Sends the next generation of this side's filter when none is in flight (spec/sync-opens.md
    /// §5 Filter): the first of a connection with an acknowledged record is additions of the sync
    /// IDs past `acked_pos` (sent even when empty), else whole; later ones additions of the sync
    /// IDs whose credentials changed; a whole one once additions pass its entries.
    fn send_generation(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(c) = self.conns.get(&conn) else { return };
        if c.phase != Phase::Running || c.gen_out.is_some() || c.resync_at.is_some() {
            return;
        }
        let Some(rid) = c.rec else { return };
        let first = c.first;
        let whole_next = c.whole_next;
        let Some(r) = self.records.get_mut(&rid) else { return };
        // after a generation the peer never acknowledged (its answer lost with a connection; the
        // peer may hold it or not), additions go on the last acknowledged one with the entries of
        // either counted as sent, so the peer never counts more than this side; after a whole one
        // of another width or entry count, whole
        let mut lost_whole = false;
        if r.own.acked != r.own.generation {
            let (s, a) = (&mut r.own.shape, r.own.acked_shape);
            lost_whole = (s.f, s.whole) != (a.f, a.whole);
            s.added = s.added.max(a.added);
        }
        let whole = whole_next || r.own.acked == 0 || lost_whole;
        let ids: Vec<Tid> = if whole {
            Vec::new()
        } else if first {
            self.changed.after(r.acked_pos)
        } else {
            self.conns.get(&conn).map(|c| c.adds.iter().copied().collect()).unwrap_or_default()
        };
        if !whole && !first && ids.is_empty() {
            return;
        }
        let Some(r) = self.records.get(&rid) else { return };
        let (rr, room) = (r.r, r.own.shape.whole.saturating_sub(r.own.shape.added));
        // Additions bring at most the whole one's n entries in all (spec/wire.md §11.2): past it, whole.
        let adds = if whole { None } else { Some(self.shown_beacons(&ids, &rr)).filter(|b| b.len() as u64 <= room) };
        let whole = adds.is_none();
        let beacons = match adds {
            Some(b) => b,
            None => {
                let all: Vec<Tid> = self.changed.at.keys().copied().collect();
                self.shown_beacons(&all, &rr)
            }
        };
        let Some(r) = self.records.get_mut(&rid) else { return };
        let f = if whole { filter_width(beacons.len()).clamp(MIN_FILTER_WIDTH, MAX_FILTER_WIDTH) } else { r.own.shape.f };
        let mut values: Vec<u64> = beacons.iter().map(|b| beacon_value(b, f)).collect();
        values.sort_unstable();
        let generation = r.own.generation + 1;
        let base = if whole { None } else { Some(r.own.acked) };
        r.own.generation = generation;
        r.own.shape.f = f;
        if whole {
            r.own.shape.whole = values.len() as u64;
            r.own.shape.added = 0;
        } else {
            r.own.shape.added += values.len() as u64;
        }
        r.own.sent_reach = self.changed.end;
        self.dirty(rid).core = true;
        let Some(c) = self.conns.get_mut(&conn) else { return };
        c.first = false;
        c.whole_next = false;
        c.adds.clear();
        let mut ids = BTreeSet::new();
        for p in pages(&values, f, REPLY_BUDGET / 2) {
            let id = ctx.wire.request(conn, Msg::Beacons { id: 0, generation, base, f, lo: p.lo, hi: p.hi, gcs: p.gcs, more: p.more });
            ids.insert(id);
            c.reqs.insert(id, Req::Beacons { generation });
        }
        c.gen_out = Some(GenOut { generation, pages: ids, refused: false, base_missing: false });
    }

    /// The beacons of the credentials `ids` show (spec/sync-opens.md §5 Beacon).
    fn shown_beacons(&mut self, ids: &[Tid], r: &[u8; 32]) -> Vec<[u8; 32]> {
        let mut beacons = Vec::new();
        for s in ids {
            if let Some(adm) = self.admissible(s) {
                for sh in &adm.shows {
                    self.work.beacons += 1;
                    beacons.push(beacon_of(sh.matched(), s, r));
                }
            }
        }
        beacons
    }

    /// The peer answered a page of this side's generation `generation`.
    fn beacons_answered(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, generation: u64, m: &Msg) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Some(g) = c.gen_out.as_mut().filter(|g| g.generation == generation) else { return };
        g.pages.remove(&id);
        match m {
            Msg::Shared { items, .. } if items.first().is_some_and(|i| i.code == Code::OK) => {}
            Msg::Shared { items, .. } if items.first().is_some_and(|i| i.code == Code::UNKNOWN_UNIT) => g.base_missing = true,
            _ => g.refused = true,
        }
        if !g.pages.is_empty() {
            return;
        }
        let Some(g) = c.gen_out.take() else { return };
        let Some(rid) = c.rec else { return };
        let Some(r) = self.records.get_mut(&rid) else { return };
        if g.refused {
            // A refused generation is followed, after `resync_ms`, by a whole one.
            c.resync_at = Some(ctx.mono.after(crate::types::RESYNC_MS));
        } else if g.base_missing {
            c.whole_next = true;
        } else {
            r.own.acked = g.generation;
            r.own.acked_shape = r.own.shape;
            r.own.acked_reach = r.own.sent_reach;
            self.dirty(rid).core = true;
            self.rise(conn);
        }
    }

    /// A page of the peer's filter (spec/wire.md §11.2 Beacons).
    #[allow(clippy::too_many_arguments)]
    fn beacons(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, generation: u64, base: Option<u64>, f: u8, (lo, hi): (u64, u64), gcs: &[u8], more: bool) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Some(r) = c.rec.and_then(|r| self.records.get_mut(&r)) else { return };
        let end = 1u64.checked_shl(u32::from(f)).unwrap_or(u64::MAX);
        let fresh = lo == 0;
        let fits = (MIN_FILTER_WIDTH..=MAX_FILTER_WIDTH).contains(&f) && hi <= end && lo < hi;
        let follows = c.peer_gen.as_ref().is_some_and(|p| p.generation == generation && p.f == f && p.base == base && p.next_lo == lo);
        if !fits || !(fresh || follows) || count_gcs(gcs, lo, hi).is_err() || (!more && hi != end) {
            return break_format(ctx, conn, id, "a filter page breaking the format");
        }
        if fresh {
            // additions go on their base or on a later generation held (one whose answer was lost
            // with a connection: it only adds entries, spec/sync-opens.md §5 Filter)
            let held = base.and_then(|b| r.peer.as_ref().filter(|p| p.generation >= b));
            let exact = base.is_none() || held.is_some_and(|p| Some(p.generation) == base);
            // Additions at another width than their base's break the format; than a later
            // generation's, they are taken as on a base not held.
            if exact && held.is_some_and(|p| p.f != f) {
                return break_format(ctx, conn, id, "filter additions at another width");
            }
            let held_base = base.is_none() || held.is_some_and(|p| p.f == f);
            c.peer_gen = Some(PeerGen { generation, base, f, next_lo: lo, held_base, exact, values: Run::default() });
        }
        let Some(p) = c.peer_gen.as_mut() else { return };
        p.next_lo = hi;
        if p.held_base && p.values.extend_from_gcs(gcs, lo, hi).is_err() {
            // checked above; pages come in ascending ranges (`follows`)
            return break_format(ctx, conn, id, "a filter page breaking the format");
        }
        // spec/wire.md §11.2 Beacons: a whole filter of n entries is `filter_width(n)` wide (so
        // at most 2^(f-8) entries); additions bring at most the whole one's n in all.
        let n = p.values.len();
        let cap = match (p.base, &r.peer) {
            (None, _) => MAX_FILTER_ENTRIES.min(1 << (f - MIN_FILTER_WIDTH)),
            (Some(_), Some(old)) => old.whole.saturating_sub(old.added),
            (Some(_), None) => 0,
        };
        let narrow = !more && p.base.is_none() && filter_width(usize::try_from(n).unwrap_or(usize::MAX)).max(MIN_FILTER_WIDTH) != f;
        if p.held_base && (n > cap || narrow) {
            if p.exact {
                return break_format(ctx, conn, id, "a filter breaking its width or entry count");
            }
            p.held_base = false;
        }
        let code = if p.held_base { Code::OK } else { Code::UNKNOWN_UNIT };
        ctx.wire.answer(conn, id, Msg::Shared { id, items: vec![SharedItem::code(code)] });
        if more {
            return;
        }
        let Some(p) = c.peer_gen.take() else { return };
        if !p.held_base {
            return;
        }
        let values = p.values;
        // its entries new against the filter held: a credential tested and refused before may be
        // shown now (a claim written since), so the units they name are tested again
        let fresh: Vec<u64> = values.iter().filter(|v| r.peer.as_ref().is_none_or(|o| o.f != p.f || !o.values.contains(*v))).collect();
        // the generation's row: its run, as the filter's own coding (`encode_gcs`) of its values
        let row = values.gcs().to_vec();
        let whole = match (&mut r.peer, p.base) {
            (Some(old), Some(_)) => {
                old.generation = p.generation;
                old.added += values.len();
                Arc::make_mut(&mut old.values).add(values);
                old.arrived += 1;
                false
            }
            _ => {
                let arrived = r.peer.as_ref().map_or(0, |o| o.arrived) + 1;
                let whole = values.len();
                let mut all = Beacons::default();
                all.add(values);
                r.peer = Some(PeerFilter { generation: p.generation, f: p.f, whole, added: 0, values: Arc::new(all), arrived, held: true });
                true
            }
        };
        // Testing at each filter arrival: from `acked_pos` (spec/sync-opens.md §5 Testing). Other
        // tests (an answer read, a change) go on from the position tested on this connection, so a
        // refused Hit is not sent again at each answer while the peer has not acknowledged a
        // generation.
        c.tested_pos = c.tested_pos.min(r.acked_pos);
        c.test_due = true;
        if let Some(rid) = c.rec {
            let d = self.dirty(rid);
            d.core = true;
            match &mut d.filter {
                Some((_, gens)) if !whole => gens.push((p.generation, row)),
                f => *f = Some((whole, vec![(p.generation, row)])),
            }
        }
        self.retest_named(conn, p.f, &fresh);
    }

    /// The units a filter arrival's new entries `fresh` (`f` bits wide) may show a tested
    /// credential of are tested again (spec/sync-opens.md §5 Testing), from the tested beacons
    /// (built here first: every S this side syncs, one beacon per tested credential).
    fn retest_named(&mut self, conn: ConnId, f: u8, fresh: &[u64]) {
        if fresh.is_empty() {
            return;
        }
        let Some(rr) = self.record_on(conn).map(|r| r.r) else { return };
        if self.conns.get(&conn).is_some_and(|c| c.tested_ix.is_none()) {
            let mut ix = TestedBeacons::default();
            let all: Vec<Tid> = self.changed.at.keys().copied().collect();
            for s in all {
                let Some(adm) = self.admissible(&s) else { continue };
                self.work.beacons += adm.tests.len() as u64;
                ix.set(s, adm.tests.iter().map(|t| beacon_of(&t.matched(), &s, &rr)).collect());
            }
            if let Some(c) = self.conns.get_mut(&conn) {
                c.tested_ix = Some(ix);
            }
        }
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Some(ix) = c.tested_ix.as_ref() else { return };
        let named: BTreeSet<Tid> = fresh.iter().flat_map(|v| ix.named(*v, f)).collect();
        c.retest.extend(named);
    }

    // ---- testing and Offer (§5) ----

    /// What this node may open P by now (spec/sync-opens.md §4 Admissible): P followed here, and
    /// its credentials.
    fn admissible(&self, s: &Tid) -> Option<Adm> {
        let creds = self.changed.at.get(s).map(|(_, _, c)| c.clone())?;
        let own = crate::types::class_of(creds.holding?);
        Some(Adm { own, shows: creds.shows.clone(), tests: creds.tests.clone(), step: creds.step.clone(), head: creds.head, read_head: creds.read_head.clone() })
    }

    /// Tests the pending sharing points against the peer's latest filter and sends one Offer
    /// (spec/sync-opens.md §5 Testing): at most one Offer unanswered.
    fn test(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(c) = self.conns.get(&conn) else { return };
        if !c.test_due || c.phase != Phase::Running || !c.peer_digest || c.agree != Agree::Done && !matches!(c.agree, Agree::Members(_)) || c.offer.is_some() {
            return;
        }
        let Some(rid) = c.rec else { return };
        let Some(r) = self.records.get(&rid) else { return };
        let Some(pf) = r.peer.clone() else { return };
        let (rr, bind, from) = (r.r, c.bind, c.tested_pos);
        let mut pending = self.changed.after(from);
        // those a filter arrival named (`retest_named`) not pending already
        pending.extend(c.retest.iter().filter(|p| self.changed.pos(p) <= from).copied());
        let end = self.changed.end;
        let mut tested: Vec<(Tid, Vec<[u8; 32]>)> = Vec::new();
        let mut sent = Vec::new();
        let mut items = Vec::new();
        let mut cut = false;
        let mut heads = Vec::new();
        for p in pending {
            let Some(adm) = self.admissible(&p) else { continue };
            // an ended open of P stays until its members close; its going re-marks P (§6: a
            // member once ended opens again by testing), so nothing it would refuse is sent
            if self.record_on(conn).and_then(|r| r.opens.get(&p)).is_some_and(|o| o.until.is_some()) {
                continue;
            }
            // open already, unless at sync with a read proof to raise it by
            if let Some(l) = self.open_level(conn, &p)
                && (l == Level::Read || !adm.tests.iter().any(|t| t.level() == Level::Read))
            {
                continue;
            }
            self.work.tested += 1;
            let before = items.len();
            tested.push((p, Vec::new()));
            let at = self.open_level(conn, &p);
            for t in adm.tests.iter().filter(|t| at.is_none_or(|l| t.level() > l)) {
                let m = t.matched();
                let b = beacon_of(&m, &p, &rr);
                self.work.beacons += 1;
                if let Some((_, bs)) = tested.last_mut() {
                    bs.push(b);
                }
                // one it would not open by is not sent (spec/sync-opens.md §6)
                if self.served_past(ctx, conn, &p, &adm, &t.credential()) {
                    continue;
                }
                if !pf.values.contains(beacon_value(&b, pf.f)) {
                    continue;
                }
                let h = bind.hit(&m, &p, &b);
                let level = t.level();
                items.push(match t {
                    Tested::ClaimKey { key, .. } => OfferItem::Hit { hit: h, sig: Some(bind.sign(key, &p)), level },
                    Tested::Proof(..) | Tested::Read(_) => OfferItem::Hit { hit: h, sig: None, level },
                });
                // every credential the filter shows goes, strongest first: an entry may be a
                // false positive, which the peer refuses, and the next may still open P
                sent.push(Sent::Hit { p, cred: Box::new(t.clone()), beacon: b });
            }
            // following P with no path, or by claims the peer's filter does not show: its head
            // is asked (spec/sync-store.md §6 Head)
            if items.len() == before && adm.own != SourceClass::Store && (adm.head.is_none() || adm.tests.iter().any(|t| matches!(t, Tested::ClaimKey { .. }))) {
                heads.push(p);
            }
            if items.len() >= MAX_OFFER_ITEMS {
                cut = true;
                break;
            }
        }
        for p in heads {
            self.ask_head(ctx, conn, p);
        }
        let Some(c) = self.conns.get_mut(&conn) else { return };
        for (p, bs) in tested {
            c.retest.remove(&p);
            if let Some(ix) = c.tested_ix.as_mut() {
                ix.set(p, bs);
            }
        }
        if !cut {
            c.tested_pos = end;
            c.test_due = false;
        }
        items.truncate(MAX_OFFER_ITEMS);
        sent.truncate(MAX_OFFER_ITEMS);
        if items.is_empty() {
            self.rise(conn);
            return;
        }
        let id = ctx.wire.request(conn, Msg::Offer { id: 0, items });
        c.reqs.insert(id, Req::Offer);
        c.offer = Some(sent);
    }

    /// The peer's answers to this side's Offer (spec/sync-opens.md §5 Opening): the tester opens P
    /// on the answer's valid tag or signature, its credential still admissible.
    fn answered(&mut self, ctx: &mut Ctx, conn: ConnId, items: Vec<SharedItem>, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Some(sent) = c.offer.take() else { return };
        let bind = c.bind;
        let mut accepted = BTreeSet::new();
        let mut refused = Vec::new();
        for (i, x) in sent.into_iter().enumerate() {
            let a = items.get(i).cloned().unwrap_or(SharedItem::code(Code::DECLINED));
            let Sent::Hit { p, cred, beacon } = x;
            if a.code != Code::OK {
                // a credential the peer's filter showed once and that opens nothing there now (a
                // claim no longer at its head, an older epoch's proof served to its end): its head
                // is asked (spec/sync-store.md §6 Head), as for claims its filter does not show
                refused.push(p);
                continue;
            }
            let m = cred.matched();
            // The tag: computable only with the credential and P, by the replier's side.
            if a.tag != Some(bind.peer_tag(&m, &p, &beacon)) || a.level != cred.level() {
                continue;
            }
            accepted.insert(p);
            if self.open_level(conn, &p) >= Some(cred.level()) {
                continue;
            }
            let Some(adm) = self.admissible(&p) else { continue };
            // Its credential still admissible.
            if !adm.tests.iter().any(|t| t.matched() == m) {
                continue;
            }
            if !replier_proved(&bind, &p, &cred, &a) {
                continue;
            }
            let by = cred.credential();
            if self.served_past(ctx, conn, &p, &adm, &by) {
                continue;
            }
            let bound = match cred.as_ref() {
                Tested::ClaimKey { sync, .. } => Some(*sync),
                Tested::Proof(..) | Tested::Read(_) => None,
            };
            if self.open_point(ctx, conn, p, Open { level: cred.level(), by, beacon, bound, until: None, found: None }, moved) && self.agreed(conn) {
                self.start_find(ctx, conn, p);
            }
        }
        // a refusal beside a Hit of the same Offer the peer accepted says nothing of its head
        refused.retain(|p| !accepted.contains(p) && self.admissible(p).is_some_and(|a| a.own != SourceClass::Store));
        refused.dedup();
        for p in refused {
            self.ask_head(ctx, conn, p);
        }
        self.rise(conn);
        if let Some(c) = self.conns.get_mut(&conn) {
            c.test_due = true;
        }
    }

    /// The peer's Offer (spec/sync-opens.md §5 Opening): this side opens P on a Hit that is one
    /// of its shown credentials its filter to this peer shows, carrying its proof; the session
    /// learns of the open before the answer goes.
    fn offered(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, items: Vec<OfferItem>, moved: &mut Vec<Moved>) {
        if items.iter().any(|i| matches!(i, OfferItem::Hit { .. })) {
            self.index_all(conn);
        }
        let mut answers = Vec::with_capacity(items.len());
        let mut opened = Vec::new();
        let mut hit = BTreeSet::new();
        for item in items {
            let a = match item {
                OfferItem::Hit { hit: h, sig, level } => {
                    let (a, acc) = self.accept_hit(ctx, conn, &h, sig.as_ref(), level, moved);
                    // a tester Hits only P it holds no live open of at that level (each of its
                    // credentials of P in one Offer): P open here at it before this Offer is this
                    // side's alone (the tester's credential went before an earlier answer), and
                    // what was named within it reached no open, so its units are found again
                    // (spec/sync-opens.md §5 Opening)
                    if let Some(x) = acc {
                        let first = hit.insert(x.p);
                        if (x.opened || first && x.alone) && !opened.contains(&x.p) {
                            opened.push(x.p);
                        }
                    }
                    a
                }
                // taken only for S shared here (spec/sync-opens.md §4 What a request is
                // answered); else 14, as for a unit not synced here
                OfferItem::Deposit(d) if ctx.store.unit_named(&d.unit).is_none_or(|s| self.member(conn, &s).is_none()) => SharedItem::code(Code::DECLINED),
                OfferItem::Deposit(d) => {
                    let src = self.record(conn).map_or(crate::store::Source::Conn(conn), crate::store::Source::Record);
                    SharedItem::code(ctx.holds.deposit(src, &d))
                }
            };
            answers.push(a);
        }
        ctx.wire.answer(conn, id, Msg::Shared { id, items: answers });
        // the opens' units are found once the answer opening them went
        if self.agreed(conn) {
            for p in opened {
                self.start_find(ctx, conn, p);
            }
        }
    }

    /// Whether `by`, an older epoch's proof, opens nothing on `conn`: an ended open's member
    /// reached its `until` there already, and `by`'s is no later (spec/sync-opens.md §6).
    fn served_past(&self, ctx: &mut Ctx, conn: ConnId, p: &Tid, adm: &Adm, by: &Credential) -> bool {
        if adm.of_head(by) {
            return false;
        }
        let Some(reached) = self.conns.get(&conn).and_then(|c| c.served.get(p)).copied() else { return false };
        reached >= ctx.holds.until(p, by)
    }

    /// A Hit (spec/sync-opens.md §5 Opening); `level`: the level the peer declared in it.
    fn accept_hit(&mut self, ctx: &mut Ctx, conn: ConnId, hit: &[u8; 32], sig: Option<&osis_crypto::Signature>, level: Level, moved: &mut Vec<Moved>) -> (SharedItem, Option<Accepted>) {
        let refuse = (SharedItem::code(Code::DECLINED), None);
        let Some(c) = self.conns.get(&conn) else { return refuse };
        // a filter's false positive (spec/sync-opens.md §5 Testing): a Hit on nothing shown
        let Some((p, shown, beacon)) = c.shown.get(hit).cloned() else {
            osis_base::costs::count("opens: hits on nothing shown", 1);
            return refuse;
        };
        let bind = c.bind;
        // Judged on what this side holds now: a credential no longer shown proves nothing.
        let Some(adm) = self.admissible(&p) else { return refuse };
        if !adm.shows.contains(&shown) || shown.level() != level {
            return refuse;
        }
        let by = shown.credential();
        // A proof's Hit is keyed by the proof; a claim's carries an open signature by it, and its
        // answer one by this side's head's sync key (spec/sync-opens.md §5 Proof).
        let answer_sig = match &shown {
            Shown::Proof(..) | Shown::Read(_) => None,
            Shown::ClaimKey(k) => {
                let Some(step) = adm.step.as_ref().filter(|_| sig.is_some_and(|g| bind.peer_signed(k, &p, g))) else { return refuse };
                Some(bind.sign(step, &p))
            }
        };
        if self.served_past(ctx, conn, &p, &adm, &by) {
            return refuse;
        }
        let bound = answer_sig.is_some().then_some(adm.head).flatten();
        let alone = self.record_on(conn).and_then(|r| r.opens.get(&p)).is_some_and(|o| o.until.is_none() && o.level >= level);
        let opened = self.open_point(ctx, conn, p, Open { level, by, beacon, bound, until: None, found: None }, moved);
        (SharedItem { code: Code::OK, tag: Some(bind.tag(shown.matched(), &p, &beacon)), sig: answer_sig, level }, Some(Accepted { p, opened, alone }))
    }

    // ---- opens, members, ending and Lost (§6) ----

    /// Opens P on `conn`'s record, or raises a live open of P at sync to read (spec/sync-opens.md
    /// §4: a rise to read lists its units again). Whether it opened or rose.
    fn open_point(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, o: Open, moved: &mut Vec<Moved>) -> bool {
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return false };
        let Some(r) = self.records.get_mut(&rid) else { return false };
        if r.opens.get(&p).is_some_and(|x| x.until.is_some() || x.level >= o.level) {
            return false;
        }
        let members: Vec<Unit> = r.members.iter().filter(|(_, m)| m.via.contains(&p)).map(|(s, _)| *s).collect();
        r.opens.insert(p, o);
        for s in members {
            self.rederive(ctx, rid, &s, moved);
        }
        if self.records.get(&rid).is_some_and(|r| r.kept) {
            self.dirty(rid).opens.insert(p);
        }
        self.hold_point(p, rid, true);
        self.judge_open(ctx, rid, p, moved);
        self.answer_asks(ctx, conn, None);
        self.answer_stub_asks_in(ctx, conn, Some(p));
        true
    }

    /// Closes the open of P in record `rid` at once (its credential no longer admissible, P
    /// followed no more, the peer holding no such open): P leaves what each member was found
    /// within, and a member found within nothing else closes at once.
    fn close_open(&mut self, ctx: &mut Ctx, rid: RecordId, p: Tid, moved: &mut Vec<Moved>) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        if r.opens.remove(&p).is_none() {
            return;
        }
        let kept = r.kept;
        let members: Vec<Unit> = r.members.iter().filter(|(_, m)| m.via.contains(&p)).map(|(s, _)| *s).collect();
        if kept {
            self.dirty(rid).opens.insert(p);
        }
        self.hold_point(p, rid, false);
        let conn = self.conn_on(rid);
        if let Some(c) = conn.and_then(|c| self.conns.get_mut(&c)) {
            c.listing.entry(p).or_default().abandon();
        }
        for s in members {
            let Some(m) = self.records.get_mut(&rid).and_then(|r| r.members.get_mut(&s)) else { continue };
            m.via.remove(&p);
            if m.via.is_empty() {
                self.end_member(ctx, rid, conn, s, Close::AtOnce, moved);
            } else {
                self.rederive(ctx, rid, &s, moved);
            }
        }
        self.unack_point(rid, &p);
    }

    /// Ended opens of record `rid` no member stays by any more go, and each is re-marked (spec/
    /// sync-opens.md §6: a member once ended opens again by testing).
    fn sweep_opens(&mut self, _ctx: &mut Ctx, rid: RecordId) {
        self.sweep(rid);
    }

    /// `sweep_opens`: an ended open goes once its units were found and no member stays by it.
    /// One found with none to serve counts on its connection as served to its `until` (§6: a Hit
    /// on a proof no later opens nothing there), else it would open again on each re-mark.
    fn sweep(&mut self, rid: RecordId) {
        let Some(r) = self.records.get(&rid) else { return };
        let gone: Vec<(Tid, Position)> = r.opens.iter().filter(|(p, o)| o.found.is_some() && !r.members.values().any(|m| stays_by(&r.opens, &m.via).is_some_and(|(q, _)| q == **p))).filter_map(|(p, o)| Some((*p, o.until?))).collect();
        for (p, until) in gone {
            if let Some(r) = self.records.get_mut(&rid) {
                r.opens.remove(&p);
                // a member found within it stays by another open
                let found: Vec<Unit> = r.members.iter_mut().filter_map(|(s, m)| m.via.remove(&p).then_some(*s)).collect();
                if r.kept {
                    self.dirty(rid).opens.insert(p);
                }
                for s in found {
                    self.member_changed(rid, &s);
                }
            }
            self.hold_point(p, rid, false);
            match self.conn_on(rid) {
                Some(c) => {
                    if let Some(k) = self.conns.get_mut(&c) {
                        k.listing.entry(p).or_default().abandon();
                        let at = k.served.entry(p).or_insert(until);
                        *at = (*at).max(until);
                    }
                    self.remark(c, &p);
                }
                None => self.unack_point(rid, &p),
            }
        }
    }

    /// Judges the open of P in record `rid` again (spec/sync-opens.md §6), whether or not a
    /// connection holds the record: one whose credential is admissible and of the head stays;
    /// one admissible but not of the head is ended (`until`, judged now), its members staying by
    /// no live open ended with it; any other closes at once.
    fn judge_open(&mut self, ctx: &mut Ctx, rid: RecordId, p: Tid, moved: &mut Vec<Moved>) {
        let Some(o) = self.records.get(&rid).and_then(|r| r.opens.get(&p)).cloned() else { return };
        self.work.rejudged += 1;
        osis_base::costs::count("opens: opens judged", 1);
        let Some(adm) = self.admissible(&p) else {
            self.close_open(ctx, rid, p, moved);
            return;
        };
        // a claim opened by its open signature stays admissible here once its block is bound to
        // an older epoch (the head moved): ended, as an older epoch's proof is (§6)
        let claimed = matches!(o.by, Credential::ClaimKey(_)) && adm.head.is_some();
        let admissible = claimed || adm.shows.iter().any(|x| x.credential() == o.by) || adm.tests.iter().any(|t| t.credential() == o.by);
        if !admissible {
            self.close_open(ctx, rid, p, moved);
        } else if !open_of_head(&adm, &o) && o.until.is_none() {
            let until = ctx.holds.until(&p, &o.by);
            let Some(r) = self.records.get_mut(&rid) else { return };
            if let Some(x) = r.opens.get_mut(&p) {
                x.until = Some(until);
            }
            let members: Vec<Unit> = r.members.iter().filter(|(_, m)| m.via.contains(&p)).map(|(s, _)| *s).collect();
            if r.kept {
                self.dirty(rid).opens.insert(p);
            }
            for s in members {
                self.rederive(ctx, rid, &s, moved);
            }
            self.sweep_opens(ctx, rid);
        }
    }

    /// Member S of record `rid` takes the credential and `until` of the opens it was found within
    /// (`derive`).
    fn rederive(&mut self, ctx: &mut Ctx, rid: RecordId, s: &Unit, moved: &mut Vec<Moved>) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        let Some(m) = r.members.get_mut(s) else { return };
        let Some((by, until)) = derive(&r.opens, &m.via) else { return };
        let changed = m.by != by;
        m.by = by;
        if changed {
            self.member_changed(rid, s);
        }
        match until {
            Some(u) => {
                self.set_until(rid, s, u, moved);
                if let Some(c) = self.conn_on(rid) {
                    self.close_if_reached(ctx, c, *s, moved);
                }
            }
            None => self.clear_until(rid, s, moved),
        }
    }

    /// Re-judges member S of `conn` (`judge`).
    fn rejudge(&mut self, ctx: &mut Ctx, conn: ConnId, s: Unit, moved: &mut Vec<Moved>) {
        if let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) {
            self.judge(ctx, rid, s, moved);
        }
    }

    /// Judges member S of record `rid` again (spec/sync-opens.md §6), whether or not a connection
    /// holds the record: S no longer synced closes at once; an open it was found within that no
    /// longer covers it by this side's judgement is left (told the peer as gone where a
    /// connection holds the record), and with none left it closes at once; one that stays, not
    /// ended, closes keeping where it stopped once this side's class is not the one it declared.
    fn judge(&mut self, ctx: &mut Ctx, rid: RecordId, s: Unit, moved: &mut Vec<Moved>) {
        let Some(r) = self.records.get(&rid) else { return };
        let Some(m) = r.members.get(&s).cloned() else { return };
        self.work.rejudged += 1;
        osis_base::costs::count("opens: members judged", 1);
        let conn = self.conn_on(rid);
        let Some(n) = self.naming.get(&s).cloned() else {
            // S left the sync set: closes at once.
            self.end_member(ctx, rid, conn, s, Close::Left, moved);
            return;
        };
        // a stub's thing unit is judged by the other side
        if n.holding != Holding::Stub && m.class != SourceClass::Stub {
            let gone: Vec<Tid> = m.via.iter().filter(|p| r.opens.get(*p).is_some_and(|o| o.until.is_none()) && !r.opens.get(*p).is_some_and(|o| nameable(&n, &s, p, o.level))).copied().collect();
            if !gone.is_empty() {
                if let Some(x) = self.records.get_mut(&rid).and_then(|r| r.members.get_mut(&s)) {
                    for p in &gone {
                        x.via.remove(p);
                    }
                }
                if let Some(c) = conn {
                    for p in &gone {
                        self.send_names(ctx, c, *p, vec![(s, None)], None);
                    }
                }
                if self.records.get(&rid).and_then(|r| r.members.get(&s)).is_some_and(|x| x.via.is_empty()) {
                    self.end_member(ctx, rid, conn, s, Close::AtOnce, moved);
                    return;
                }
                self.member_changed(rid, &s);
                self.rederive(ctx, rid, &s, moved);
            }
        }
        let own = crate::types::class_of(n.holding);
        if m.own != own && m.until.is_none() {
            self.end_member(ctx, rid, conn, s, Close::Class, moved);
        }
    }

    /// Closes member S of record `rid` for `why`: on the connection holding it (`close_member`),
    /// else in the record alone, keeping nothing of where it stopped (a stop lasts only a
    /// connection): its peer finds it closed by the next take's digest (§3 Agreement).
    fn end_member(&mut self, ctx: &mut Ctx, rid: RecordId, conn: Option<ConnId>, s: Unit, why: Close, moved: &mut Vec<Moved>) {
        if let Some(c) = conn {
            self.close_member(ctx, c, s, why, moved);
            return;
        }
        let Some(r) = self.records.get_mut(&rid) else { return };
        let Some(m) = r.members.remove(&s) else { return };
        let kept = r.kept;
        self.hold(s, rid, None);
        self.peers.wrote(&s, true);
        if kept {
            self.record_members.wrote(&(Source::Record(rid), s), false);
            self.dirty(rid).members.insert(s);
            moved.push(Moved::Gone(rid, s));
        }
        // re-marked (§5 Testing): the next connection tests its opens' points again
        for p in &m.via {
            self.unack_point(rid, p);
        }
        self.sweep_opens(ctx, rid);
    }

    /// Record `rid`'s `acked_pos` drops below `changed_at(P)` (§5 Testing): the next connection
    /// taking it tests P again.
    fn unack_point(&mut self, rid: RecordId, p: &Tid) {
        if let Some(pos) = self.changed.at.get(p).map(|(x, ..)| x.saturating_sub(1))
            && self.records.get(&rid).is_some_and(|r| r.acked_pos > pos)
        {
            self.set_acked(rid, pos);
        }
    }

    fn unack(&mut self, rid: RecordId, p: &Tid) {
        self.unack_point(rid, p);
    }

    /// Ends member S of record `rid`: sets its `until`; streams on the connection holding it
    /// hears of it (`Moved::Until`), and a connection taking it later finds it ended.
    fn set_until(&mut self, rid: RecordId, s: &Unit, until: Position, moved: &mut Vec<Moved>) {
        let Some(m) = self.records.get_mut(&rid).and_then(|r| r.members.get_mut(s)) else { return };
        if m.until == Some(until) {
            return;
        }
        m.until = Some(until);
        if let Some(c) = self.conn_on(rid)
            && let Some(k) = self.conns.get_mut(&c)
        {
            k.ending.insert(*s);
            moved.push(Moved::Until(c, *s));
        }
        self.member_changed(rid, s);
    }

    /// Member S of record `rid` stays by a live open again: served whole.
    fn clear_until(&mut self, rid: RecordId, s: &Unit, moved: &mut Vec<Moved>) {
        let Some(m) = self.records.get_mut(&rid).and_then(|r| r.members.get_mut(s)) else { return };
        if m.until.take().is_none() {
            return;
        }
        if let Some(c) = self.conn_on(rid)
            && let Some(k) = self.conns.get_mut(&c)
        {
            k.ending.remove(s);
            moved.push(Moved::Until(c, *s));
        }
        self.member_changed(rid, s);
    }

    /// Member S of record `rid` changed in place: stamped, and written at `flush`.
    fn member_changed(&mut self, rid: RecordId, s: &Unit) {
        match self.conn_on(rid) {
            Some(c) => self.member_moved(c, s, true),
            None => self.record_members.wrote(&(Source::Record(rid), *s), true),
        }
        if self.records.get(&rid).is_some_and(|r| r.kept) {
            self.dirty(rid).members.insert(*s);
        }
    }

    /// Closes member S of `conn` (spec/sync-opens.md §6) with a Lost naming where it stopped for
    /// the peer (the member is closed before its Lost goes); `why` says what of where it stopped
    /// this side keeps. Closed at its `until` or for its class, S is named again within the live
    /// opens covering it, so it is found again from where it stopped.
    fn close_member(&mut self, ctx: &mut Ctx, conn: ConnId, s: Unit, why: Close, moved: &mut Vec<Moved>) {
        let Some(m) = self.member(conn, &s).cloned() else { return };
        let why = if self.stub_moved_on(&m, &s) && matches!(why, Close::Class | Close::Until) { Close::AtOnce } else { why };
        if let (Close::Until, Some(u), Some(c)) = (why, m.until, self.conns.get_mut(&conn)) {
            for p in &m.via {
                let at = c.served.entry(*p).or_insert(u);
                *at = (*at).max(u);
            }
        }
        let cursor = match why {
            Close::Left => None,
            _ => self.stopped_for_peer(ctx, conn, &s, m.until),
        };
        self.drop_member(conn, s, matches!(why, Close::Until | Close::Class).then_some(Rejoin::Held), moved);
        self.send_lost(ctx, conn, vec![(s, cursor)], false);
        if matches!(why, Close::Until | Close::Class) {
            self.rename(ctx, conn, s);
        }
        if let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) {
            self.sweep_opens(ctx, rid);
        }
    }

    /// Whether member S was declared a stub here and this side holds S otherwise now: it was
    /// served S's role entries alone, so where it stopped says nothing of the rest and whatever
    /// closes it keeps nothing (spec/sync-opens.md §6 Where it stopped).
    fn stub_moved_on(&self, m: &Member, s: &Unit) -> bool {
        m.own == SourceClass::Stub && self.naming.get(s).map(|n| crate::types::class_of(n.holding)) != Some(SourceClass::Stub)
    }

    /// Names S again within each live open of `conn` that covers it here.
    fn rename(&mut self, ctx: &mut Ctx, conn: ConnId, s: Unit) {
        let Some(n) = self.naming.get(&s).cloned() else { return };
        let Some(r) = self.record_on(conn) else { return };
        let opens: Vec<Tid> = r.opens.iter().filter(|(p, o)| o.until.is_none() && (n.holding == Holding::Stub || nameable(&n, &s, p, o.level))).map(|(p, _)| *p).collect();
        let class = crate::types::class_of(n.holding);
        for p in opens {
            self.send_names(ctx, conn, p, vec![(s, Some(class))], None);
        }
    }

    /// Where member S stopped for the peer (spec/sync-opens.md §6 Lost): its reported position, or
    /// `until` where lower.
    fn stopped_for_peer(&self, ctx: &mut Ctx, conn: ConnId, s: &Unit, until: Option<Position>) -> Option<Cursor> {
        match (until, self.reported_at(conn, s)) {
            (Some(u), Some((p, _))) if u < *p => ctx.holds.cursor_at(u),
            (_, r) => r.map(|(_, c)| c.clone()),
        }
    }

    /// Removes member S from `conn`'s record, keeping `stop` as where it stopped (none: nothing is
    /// kept, so what its source showed goes and its rejoin is from the start).
    fn drop_member(&mut self, conn: ConnId, s: Unit, stop: Option<Rejoin>, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Some(rid) = c.rec else { return };
        let Some(r) = self.records.get_mut(&rid) else { return };
        let Some(m) = r.members.remove(&s) else { return };
        self.member_stamps.wrote(&(conn, s), false);
        let src = if r.kept { Source::Record(rid) } else { Source::Conn(conn) };
        self.record_members.wrote(&(src, s), false);
        let at = LeftAt { src, reported: c.reported.get(&s).map(|(p, _)| *p), until: m.until, how: if stop.is_some() { Leaving::Kept } else { Leaving::Forgot } };
        c.reported.forget(&s);
        self.reports.wrote(&conn, true);
        c.ending.remove(&s);
        match stop {
            Some(j) => r.stopped.insert(s, j),
            None => r.stopped.remove(&s),
        };
        self.hold(s, rid, None);
        self.peers.wrote(&s, true);
        moved.push(Moved::Left(conn, s, at));
        self.dirty(rid).members.insert(s);
    }

    fn send_lost(&mut self, ctx: &mut Ctx, conn: ConnId, items: Vec<(Unit, Option<Cursor>)>, answering: bool) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        for chunk in items.chunks(MAX_OFFER_ITEMS) {
            let units = chunk.iter().map(|(s, _)| *s).collect();
            let items = chunk.iter().map(|(s, cur)| (s.name(), cur.clone().and_then(|b| osis_proto::Cursor::new(b).ok()))).collect();
            let id = ctx.wire.request(conn, Msg::Lost { id: 0, items });
            c.reqs.insert(id, Req::Lost { units, answering });
        }
    }

    /// The peer's Lost (spec/sync-opens.md §6): each member open here named closes, where it
    /// stopped set to the Lost's cursor (none: nothing kept), and is answered with this side's
    /// own Lost (its item taken, OK), then named again within the live opens covering it; a stop
    /// this side keeps (closed here first: the two crossed) takes the cursor alike. One answering
    /// this side's own Lost (the peer took its item) closes nothing: a member found since stays
    /// (else each side's naming again finds S before the other's answer arrives, which closes
    /// it, and so on).
    fn lost(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, items: Vec<osis_proto::Join>, moved: &mut Vec<Moved>) {
        let mut codes = Vec::with_capacity(items.len());
        let mut answer = Vec::new();
        let mut again = Vec::new();
        for (name, cur) in items {
            // a name of no unit synced here closes nothing
            let Some(s) = ctx.store.unit_named(&name) else {
                codes.push(Code::DECLINED);
                continue;
            };
            let stop = cur.map(|c| Rejoin::From(Some(c.into_bytes())));
            let answers = self.conns.get_mut(&conn).is_some_and(|c| c.lost_due.remove(&s));
            match self.member(conn, &s).cloned() {
                Some(m) if !answers => {
                    codes.push(Code::OK);
                    // where it stopped for the peer, read before the member goes
                    answer.push((s, self.stopped_for_peer(ctx, conn, &s, m.until)));
                    let stop = if self.stub_moved_on(&m, &s) { None } else { stop };
                    self.drop_member(conn, s, stop, moved);
                    again.push(s);
                }
                _ => {
                    codes.push(Code::DECLINED);
                    if let Some(r) = self.conns.get(&conn).and_then(|c| c.rec).and_then(|r| self.records.get_mut(&r))
                        && r.stopped.contains_key(&s)
                    {
                        match stop {
                            Some(j) => drop(r.stopped.insert(s, j)),
                            None => {
                                r.stopped.remove(&s);
                                moved.push(Moved::Forgot(conn, s));
                            }
                        }
                    }
                }
            }
        }
        ctx.wire.answer(conn, id, Msg::Shared { id, items: codes.into_iter().map(SharedItem::code).collect() });
        if !answer.is_empty() {
            self.send_lost(ctx, conn, answer, true);
        }
        if let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) {
            self.sweep_opens(ctx, rid);
        }
        for s in again {
            self.rename(ctx, conn, s);
        }
    }

    /// Re-marks P for `conn`'s record (spec/sync-opens.md §5 Testing): its `acked_pos` and the
    /// tested position drop below `changed_at(P)`, and a test is due. A sharing point not
    /// followed here has no `changed_at`: re-marking it changes nothing.
    fn remark(&mut self, conn: ConnId, p: &Tid) {
        if !self.changed.at.contains_key(p) {
            return;
        }
        let below = self.changed.pos(p).saturating_sub(1);
        let Some(c) = self.conns.get_mut(&conn) else { return };
        c.tested_pos = c.tested_pos.min(below);
        c.test_due = true;
        if let Some(rid) = c.rec
            && self.records.get(&rid).is_some_and(|r| r.acked_pos > below)
        {
            self.set_acked(rid, below);
        }
    }

    /// `acked_pos` rises, with no Offer unanswered, to the lower of the position the peer's last
    /// acknowledged generation reached and the position tested (spec/sync-opens.md §5 Testing).
    fn rise(&mut self, conn: ConnId) {
        let Some(c) = self.conns.get(&conn) else { return };
        if c.offer.is_some() {
            return;
        }
        let tested = c.tested_pos;
        let Some(rid) = c.rec else { return };
        let Some(r) = self.records.get(&rid) else { return };
        let to = r.acked_pos.max(r.own.acked_reach.min(tested));
        if to != r.acked_pos {
            self.set_acked(rid, to);
        }
    }

    /// Record `rid`'s `acked_pos` moves to `to` (written at `flush`).
    fn set_acked(&mut self, rid: RecordId, to: u64) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        let was = r.kept.then(|| (r.acked_pos, r.named.clone()));
        r.acked_pos = to;
        self.dirty(rid).core = true;
        self.acks_moved(rid, was);
    }

    /// Record `rid`'s `acked_pos` or what it names moved from `was` (none: not indexed, a new
    /// record): `acks` follows, and `peers` is stamped for each S whose `changed_at` lies between
    /// the two positions (every S past the lower one, and each S it holds as a member, when what
    /// it names changed, an account's new key included: who may hold S is judged by it, a
    /// removed key not awaited). O(units stamped): what the record's next filter iterates.
    fn acks_moved(&mut self, rid: RecordId, was: Option<(u64, Named)>) {
        let now = self.records.get(&rid).filter(|r| r.kept).map(|r| (r.acked_pos, r.named.clone()));
        if now == was {
            return;
        }
        let (lo, hi) = match (&was, &now) {
            (Some((a, x)), Some((b, y))) if x == y => ((*a).min(*b), (*a).max(*b)),
            _ => (was.iter().chain(&now).map(|(p, _)| *p).min().unwrap_or(0), u64::MAX),
        };
        let points: Vec<Tid> = if lo < hi { self.changed.order.range(lo + 1..=hi).map(|(_, p)| *p).collect() } else { Vec::new() };
        for p in points {
            self.peers.wrote(&("p", p), true);
        }
        if hi == u64::MAX {
            let members: Vec<Unit> = self.records.get(&rid).into_iter().flat_map(|r| r.members.keys().copied()).collect();
            for s in members {
                self.peers.wrote(&s, true);
            }
        }
        if let Some(acks) = &mut self.acks {
            acks.set(rid, now.as_ref().map(|(p, n)| (*p, n)));
        }
    }
}

/// The tester's proof of the replier (spec/sync-opens.md §5 Proof an answer carries): a sync
/// proof's tag is its own proof; a claim's answer carries an open signature by the sync key of
/// the step the claim is at.
/// A Hit accepted on P (`accept_hit`): whether it opened P (or rose), and whether P was open
/// here at its level already.
#[derive(Clone, Copy)]
struct Accepted {
    p: Tid,
    opened: bool,
    alone: bool,
}

fn replier_proved(bind: &Bind, s: &Tid, cred: &Tested, a: &SharedItem) -> bool {
    match cred {
        Tested::Proof(..) | Tested::Read(_) => true,
        Tested::ClaimKey { sync, .. } => a.sig.as_ref().is_some_and(|sig| bind.peer_signed(sync, s, sig)),
    }
}

/// Each open of `r` with its level and units' digest (spec/sync-opens.md §3 Agreement): the xor
/// over the members found within it of `BLAKE3(key = r, unit)`.
fn open_digests(r: &Record) -> Vec<(Tid, Level, [u8; 32])> {
    r.opens
        .iter()
        .map(|(p, o)| {
            let names: Vec<osis_blob::UnitName> = r.members.iter().filter(|(_, m)| m.via.contains(p)).map(|(s, _)| s.name()).collect();
            (*p, o.level, members_digest(&r.r, names.iter().map(|n| &n.0[..])))
        })
        .collect()
}

/// `tid || level || units' digest`, what the record's Digest hashes per open.
fn open_item(p: &Tid, l: Level, u: &[u8; 32]) -> Vec<u8> {
    [&p.as_bytes()[..], &[u8::from(l == Level::Read)], &u[..]].concat()
}

/// Answers a filter page breaking the format and closes the connection (spec/wire.md §11.2).
fn break_format(ctx: &mut Ctx, conn: ConnId, id: Id, why: &'static str) {
    ctx.wire.answer(conn, id, Msg::Error { id, code: Code::MALFORMED });
    ctx.wire.close(conn, why);
}

/// A thing's address (spec/wire.md §8 Unit).
fn address_of(t: &Tid) -> [u8; 32] {
    osis_crypto::kdf::address(t.as_bytes())
}

/// The address a thing unit's name carries; none for any other unit's.
fn thing_address(name: &osis_blob::UnitName) -> Option<[u8; 32]> {
    (name.0[0] == 0).then(|| name.0[1..].try_into().ok()).flatten()
}

/// The address a kept unit's name carries; none for any other unit's.
fn kept_address(name: &osis_blob::UnitName) -> Option<[u8; 32]> {
    (name.0[0] == 1).then(|| name.0[1..].try_into().ok()).flatten()
}

/// The name of the thing unit of the thing at address `addr`.
fn thing_name(addr: &[u8; 32]) -> osis_blob::UnitName {
    let mut n = [0; osis_blob::UNIT_NAME_LEN];
    n[1..].copy_from_slice(addr);
    osis_blob::UnitName(n)
}

/// The held-set log row of a wanted thing: its address under a kind byte no unit name has.
fn wanted_key(addr: &[u8; 32]) -> [u8; 33] {
    let mut k = [2; 33];
    k[1..].copy_from_slice(addr);
    k
}

fn random<const N: usize>(rng: &mut dyn NodeRng) -> [u8; N] {
    let mut b = [0u8; N];
    rng.fill_bytes(&mut b);
    b
}

/// The product's `Wire`: the driver's sessions.
impl Wire for Sessions {
    fn bind(&self, c: ConnId) -> Option<(Bind, Proven)> {
        let s = self.get(c)?;
        let b = s.binding()?;
        let (own, peer) = if s.dialer { (b.dialer_challenge, b.listener_challenge) } else { (b.listener_challenge, b.dialer_challenge) };
        Some((Bind { dialer: s.dialer, own_challenge: own, peer_challenge: peer, listener_key: b.listener_key, rank: s.rank }, s.proven().clone()))
    }

    fn request(&mut self, c: ConnId, m: Msg) -> Id {
        self.get_mut(c).map_or(0, |s| s.request(crate::session::To::Opens, m))
    }

    fn answer(&mut self, c: ConnId, to: Id, m: Msg) {
        if let Some(s) = self.get_mut(c) {
            s.answer(to, m);
        }
    }

    fn push(&mut self, c: ConnId, m: Msg) {
        if let Some(s) = self.get_mut(c) {
            s.push_now(m);
        }
    }

    fn close(&mut self, c: ConnId, why: &'static str) {
        if let Some(s) = self.get_mut(c) {
            s.close(why);
        }
    }
}
