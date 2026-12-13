//! Records, statements, opens and the shared set (spec/sync-opens.md §2-§6).
//!
//! **Principle:** each side opens a sharing point P toward a peer only on its own proof, judged
//! on what it holds now, that the peer holds P's secrets, and shares a unit only where an open
//! covers its thing; who dialed proves nothing (model the NetOpen TLA model (removed; git history)). Membership
//! is never negotiated: each side states its own naming (its opens, and the units it names within
//! each) in the step that changes it, keeps the peer's latest statements in the record, and
//! computes the shared set from the two (model the NetMember TLA model (removed; git history)).
//!
//! State: records (spec/sync-opens.md §3: pair key, proven claims, per sharing point the
//! credentials the peer proved (`proven`) and the service mark it was served out at (`served`),
//! the opens judged from them (`judge_open`) with each one's found position, this side's open
//! statements the peer acknowledged, the peer's statements, the shared set as computed from them,
//! `acked_pos`, this side's filter generations and the peer's latest filter); per connection its binding, phase,
//! filter generations in flight, the Hits its filter makes possible, the Offer in flight, the
//! units being found per open, reported positions; `changed_at` per sharing point with the
//! credentials it was advanced for; per unit synced how it is held and the sharing points
//! covering it. Work follows change: a sharing point whose credentials moved advances
//! `changed_at`, judges its opens in every record in memory holding them, connected or not, and
//! makes a filter addition and a test due on each connection; a unit whose holding or covering
//! moved is stated within each open on a connection, and its membership computed again in every
//! record whose peer named it.
//!
//! Wanted things (spec/sync-opens.md §4 Wanted): each is a held-set log entry, named by address
//! once per record outside any open (Wants, `wants_at` the position told, risen once a Wants is
//! answered); one wanted no more leaves the log at a new position (`unwanted_at`), and a record
//! told only up to a position below it is named every wanted thing anew, in place of what its
//! peer holds (`tell_wants`); a peer keeps what it was asked in the record (`asks`) and answers each once an open
//! on the connection covers the thing or the public holds a role on it (Found), the ask going
//! once its Found is answered (both answers lost with a connection are made on the record's
//! next), and the asker follows the thing and the chain named until its record arrives
//! (`found`, durable in the store's found rows).
//!
//! Durable (spec/sync-opens.md §3): records live in the store's record rows (`records`), held in
//! memory while a connection holds them or they hold an open, and written at the end of each step
//! (`flush`, before the step's sends go: an answer acknowledges only what the record holds), which
//! also evicts past `RECORD_BUDGET`; `changed_at` per sharing point is the store's
//! (`changed_note`), with the digest of the credentials it was advanced for, so a restart
//! advances it only for a value that moved.

pub mod cred;
pub mod holds;
mod positions;
mod records;

pub use positions::{Positions, Reported};

use crate::session::{Incoming, Proven, Sessions};
use crate::types::Unit;
use crate::store::{Source, Store};
use crate::types::{ConnId, Credential, Cursor, Cx, Holding, Position, RecordId, Result, SourceClass, UnitName};
use crate::unread::Unread;
use cred::{Bind, Shown, Tested, beacon_of};
use holds::{Creds, Holds, Naming, NodeHolds};
pub use holds::named;
use osis_store::Named;
use osis_base::{Mono, Role, Tid};
use osis_crypto::{Epoch, NodeRng};
use osis_crypto::kdf::{pair_key, resume_tag, resumed_tag};
use osis_proto::filter::{Beacons, Run, beacon_value, count_gcs, filter_width, pages};
use osis_proto::limits::{MAX_FILTER_ENTRIES, MAX_FILTER_WIDTH, MAX_UNITS, MAX_OFFER_ITEMS, MAX_RESUME_TAGS, MIN_FILTER_WIDTH, NO_RECORD_ID, REPLY_BUDGET};
use osis_proto::{Code, Id, Level, Msg, OfferItem, RecordAt, SharedItem, UnitsKind};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

/// A member of a connection's shared set (spec/sync-opens.md §4 The shared set), as computed from
/// this side's naming and the peer's statements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// The peer's class, as its statement names it, or a stub where this side names it so
    /// (spec/sync-opens.md §4 Source).
    pub class: SourceClass,
    /// This side's class, or a stub where the peer names it so.
    pub own: SourceClass,
    /// The head credential it is served whole by (`derive`); none: outdated.
    pub by: Option<Credential>,
    /// Outdated (spec/sync-opens.md §6 Outdated member): what it is served; none: whole.
    pub outdated: Option<Outdated>,
    /// The opens it is shared within, by sharing point.
    pub via: BTreeSet<Tid>,
}

/// A credential of P this side holds that the peer proved it holds too (spec/sync-opens.md §4 One
/// open rule: `proven`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Proof {
    pub by: Credential,
    /// A claim key's: the sync key its claim is bound to (shown: this side's head's then; tested:
    /// the source's head's it was computed at).
    pub bound: Option<[u8; 32]>,
    /// This side showed it (the peer Hit it), else tested it (its Hit answered): what holding a
    /// claim key means differs by side (spec/sync-opens.md §4 Held). False for a proof.
    pub shown: bool,
    /// A claim key this side tested: the X25519 key of the claimant keyset it derives from (none:
    /// the public's), held while that keyset is.
    pub holder: Option<[u8; 32]>,
}

/// What an open serves a unit it does not serve whole (spec/sync-opens.md §6 Service): the
/// superseding entries of each epoch of a held proven credential (their union, an epoch known
/// here; a credential whose epoch is not is served nothing by it), and the entries whose claim
/// blocks carry a proven claim key. `mark`: the service mark, what decides it (with
/// `Engine::superseding_mark` per epoch), so a member is told outdated again as it moves
/// (spec/sync-streams.md §4 Outdated members) and the open is served out only at it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Service {
    pub at: Vec<(Role, Epoch)>,
    pub claims: Vec<[u8; 32]>,
    pub mark: [u8; 32],
}

/// An open of a sharing point in a record (spec/sync-opens.md §4 One open rule, §6): this side's
/// verdict on the record's `proven` and what it holds now (`Opens::judge_open`), and where its
/// listing stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub level: Level,
    /// A held proven credential of the head (any level), what a unit needing sync is served whole
    /// by (a proof before a claim key: a blind store takes Deletes by no public claim key); none:
    /// such units are outdated.
    pub whole: Option<Credential>,
    /// A held proven read proof is of the head: a unit needing read is served whole.
    pub read_whole: bool,
    /// What a unit not served whole is served.
    pub service: Service,
    /// This side's found position there (spec/sync-opens.md §4 Listing): every held-set log
    /// entry up to it that touches the open was named and answered. None: its units are being (or
    /// are to be) listed, and nothing is shared within it meanwhile: this side's naming there is
    /// stated by the listing alone (spec/sync-opens.md §3 Statements: stated before acted on).
    pub found: Option<u64>,
    /// Its units are listed again when a connection next takes the record (a naming the peer's
    /// statement holds ended while none held it, spec/sync-opens.md §4 Held-set log).
    pub relist: bool,
}

impl Open {
    /// Whether a unit needing `level` is served whole.
    fn whole_at(&self, level: Level) -> bool {
        if level == Level::Read { self.read_whole } else { self.whole.is_some() }
    }

    /// The verdict alone, found and relist aside: what a judgement compares.
    fn same_verdict(&self, o: &Open) -> bool {
        (self.level, self.whole, self.read_whole, &self.service) == (o.level, o.whole, o.read_whole, &o.service)
    }
}

/// What an outdated member is served (spec/sync-opens.md §6 Outdated member): the service of the
/// open of its own thing.
pub type Outdated = Service;

/// One credential's epoch as held here (none known: it serves nothing) and what decides its
/// superseding entries (`Engine::superseding_mark`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CredEpoch {
    pub at: Option<(Role, Epoch)>,
    pub mark: [u8; 32],
}

impl CredEpoch {
    pub const NONE: CredEpoch = CredEpoch { at: None, mark: [0; 32] };
}

/// The credential and service of member `s` (`classes`: the peer's and this side's) shared within
/// opens `via` (spec/sync-opens.md §6): whole where an open of `via` serves it whole at the level
/// it needs (read for a thing unit both sides read, else sync), by that open's head credential;
/// else outdated, served the service of the open of its own thing (superseding entries are of P's
/// units alone), or nothing where it is shared within no such open. None: no open of `via` is held.
pub(crate) fn derive(opens: &BTreeMap<Tid, Open>, via: &BTreeSet<Tid>, s: &Unit, classes: (SourceClass, SourceClass)) -> Option<(Option<Credential>, Option<Outdated>)> {
    let level = if s.kind == osis_blob::UnitKind::Thing && classes == (SourceClass::Reader, SourceClass::Reader) { Level::Read } else { Level::Sync };
    let held: Vec<&Open> = via.iter().filter_map(|p| opens.get(p)).collect();
    if held.is_empty() {
        return None;
    }
    if let Some(o) = held.iter().find(|o| o.whole_at(level)) {
        return Some((o.whole, None));
    }
    let service = via.get(&s.tid).and_then(|p| opens.get(p)).map(|o| o.service.clone()).unwrap_or_default();
    Some((None, Some(service)))
}

/// The role a unit's open must give for it to be named there, and the open's level: read for a
/// thing unit held read (spec/sync-opens.md §4 Finding units), else sync.
fn need(s: &Unit, holding: Holding) -> (Role, Level) {
    if s.kind == osis_blob::UnitKind::Thing && holding == Holding::Read { (Role::Read, Level::Read) } else { (Role::Sync, Level::Sync) }
}

/// Whether this node may name S (held as `n`) within an open of `p` at `level` by `p`'s role on
/// S's thing alone: not a stub's thing unit, and `p`'s role on S's thing is what S needs, at a
/// level that gives it.
fn nameable(n: &Naming, s: &Unit, p: &Tid, level: Level) -> bool {
    let (role, lv) = need(s, n.holding);
    n.holding != Holding::Stub && level >= lv && n.covering.get(p).is_some_and(|r| *r >= role)
}

/// This side's naming of S (held as `n`) within its open of `p` at `level`, the peer's statement
/// there naming it `peer` (spec/sync-opens.md §4 Finding units): its class, none where it does not name
/// it. A unit is named in its own class where `p`'s role on its thing is what it needs at a level
/// that gives it (`nameable`); else a thing unit where `p` covers its thing in the stub class here,
/// in the stub class: a stub's always, one held read where `p` covers its thing below read, or
/// where the peer names it there (so a reader serves its role entries, a lowering among them, to
/// a peer `p` gives no more than them).
/// Invariant (privacy): a unit is named within an open only where this side judges the open
/// covers it, never on the peer's word alone, and in no class above the one the open gives it, so
/// a peer naming a thing it holds no role on through the open learns nothing of it.
fn naming_of(n: Option<&Naming>, s: &Unit, p: &Tid, level: Level, peer: Option<SourceClass>) -> Option<SourceClass> {
    let n = n?;
    if nameable(n, s, p, level) {
        return Some(crate::types::class_of(n.holding));
    }
    let names = s.kind == osis_blob::UnitKind::Thing
        && n.stub_covering.contains(p)
        && match n.holding {
            Holding::Stub => true,
            Holding::Read => peer.is_some() || n.covering.get(p).is_none_or(|r| *r < Role::Read),
            _ => false,
        };
    names.then_some(SourceClass::Stub)
}

/// Whether class `c` fits S's kind (spec/sync-opens.md §4 The shared set): a kept unit's store or
/// reader, a thing unit's reader or stub.
fn fits(s: &Unit, c: SourceClass) -> bool {
    if s.is_kept() { c != SourceClass::Stub } else { c != SourceClass::Store }
}

/// Whether a statement of `name` declaring `class` is kept for a unit this node does not sync
/// (spec/sync-opens.md §3): the thing unit of a stub, or a kept unit a store keeps in a blind store.
fn asked(name: &UnitName, class: SourceClass) -> bool {
    (thing_address(name).is_some() && class == SourceClass::Stub) || (kept_address(name).is_some() && class == SourceClass::Store)
}

/// A level as an open statement carries it (spec/wire.md §11.2 Units open): 0 closed.
fn open_code(l: Option<Level>) -> u64 {
    match l {
        None => 0,
        Some(Level::Sync) => 1,
        Some(Level::Read) => 2,
    }
}

/// A change of a connection's shared set: the driver hands each to `Streams::moved`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moved {
    /// S became a member on `conn`, joining from where it stands (spec/sync-opens.md §6
    /// Positions).
    Joined(ConnId, Unit),
    /// S stopped being a member on `conn` (no longer shared, or the connection of a record kept
    /// nowhere outdated), with where the peer stood then.
    Left(ConnId, Unit, LeftAt),
    /// Member S was outdated or became whole again (spec/sync-opens.md §6).
    Outdated(ConnId, Unit),
    /// Member S of kept record R, which no connection holds, is no longer shared: what is kept
    /// of S for that source goes.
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
    /// Its reported position, as it tells what the peer holds (spec/sync-status.md §2).
    pub reported: Option<Position>,
    /// Whether it was outdated.
    pub outdated: bool,
    /// How it left (spec/sync-opens.md §6 Positions).
    pub how: Leaving,
}

/// How a member left a connection's shared set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    /// Where it stands kept while the connection lasts.
    Kept,
    /// Keeping nothing of where it stood: what its source showed goes, and its next join is from
    /// the start (this side holds S no more).
    Forgot,
}

impl Moved {
    /// The connection it moved on (none for a record no connection holds).
    pub fn conn(&self) -> Option<ConnId> {
        match self {
            Moved::Joined(c, _) | Moved::Left(c, ..) | Moved::Outdated(c, _) | Moved::Taken(c, ..) | Moved::Released(c, _) => Some(*c),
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
    /// Pushes Units: never held back.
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

impl Ctx<'_> {
    /// `r`'s value; its error fails the step (`types::OrFail`): the node and the store close.
    pub(crate) fn or_fail<T>(&mut self, r: crate::types::Result<T>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(e) => {
                debug_assert!(e.is_store(), "a sync step failed on a fault: {e}");
                self.holds.fail();
                self.store.fail();
                None
            }
        }
    }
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
    /// Per sharing point, the credentials of it this side holds that the peer proved it holds
    /// (spec/sync-opens.md §4 One open rule), and the service mark the peer was last served out at
    /// (§6 `served`): the inputs, beside what this node holds, of its opens.
    proven: BTreeMap<Tid, BTreeSet<Proof>>,
    served: BTreeMap<Tid, [u8; 32]>,
    /// The opens, by sharing point: the verdict on `proven` (`Opens::judge_open`).
    opens: BTreeMap<Tid, Open>,
    /// The shared set, as computed from this side's naming and the peer's statements.
    members: BTreeMap<Unit, Member>,
    /// What the peer holds of this side's open of each sharing point, as far as this side
    /// knows (none: closed, acknowledged).
    stated: BTreeMap<Tid, Stated>,
    /// The sharing points whose open here the peer is not known to hold (`restate`): stated on
    /// the connection holding the record, and at each take until acknowledged.
    unstated: BTreeSet<Tid>,
    /// The peer's statements (spec/sync-opens.md §3): its open per sharing point.
    peer_opens: BTreeMap<Tid, Level>,
    /// The sharing points whose head the peer told moved (HeadMoved) and this side has not asked
    /// and tested at since (spec/sync-opens.md §5 HeadMoved): Head is owed there (`moved_followed`
    /// ends it).
    moved: BTreeSet<Tid>,
    /// Within each open of this side's, the units the peer names there with its class: kept
    /// while this side's open stands (one opened again lists anew).
    said: BTreeMap<Tid, BTreeMap<UnitName, SourceClass>>,
    /// `said` by unit: the sharing points the peer names each unit within.
    said_in: BTreeMap<UnitName, BTreeSet<Tid>>,
    /// Per found open of this side's, the units it stated there (named or gone) with the answer
    /// to its latest such statement unread: what the peer holds of each is unknown, so it is
    /// stated again as it is now when a connection next takes the record (spec/sync-opens.md §3
    /// Statements). A unit synced no more stays here by its name until the answer to its
    /// statement gone is read. An open being listed keeps none: its round states it whole.
    unanswered: BTreeMap<Tid, BTreeSet<UnitName>>,
    acked_pos: u64,
    own: OwnFilter,
    peer: Option<PeerFilter>,
    /// Its members were told to the modules (an open, a take's `Moved::Taken`); a record the
    /// start read to follow its members is told at its first take.
    told: bool,
    /// The held-set log position up to which the peer was told what this side wants: each
    /// thing that came to be wanted, and each that is wanted no more.
    wants_at: u64,
    /// The addresses the peer wants that this side has not answered (spec/sync-opens.md §4
    /// Wanted).
    asks: BTreeSet<[u8; 32]>,
    /// The record position (spec/sync-opens.md §3 Record position).
    pos: RecPos,
}

/// What the peer holds of this side's open of a sharing point (`Record::stated`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stated {
    /// The level it acknowledged.
    At(Level),
    /// A statement went and its answer was not read: the peer holds the open as stated then or
    /// as acknowledged before, so this side's open is owed whatever it is (spec/sync-opens.md §3
    /// Statements).
    Unknown,
}

/// Earlier incarnations of a record's position kept (spec/wire.md §2 `RECORD_INCARNATIONS_KEPT`).
/// Resource bound: 0 makes a peer whose last answer was lost before a restart find the record
/// lost (a first contact); infinity grows the record by each appending start.
const RECORD_INCARNATIONS_KEPT: usize = 8;

/// A record's position (spec/sync-opens.md §3 Record position): this side's, the incarnations
/// before it with the count each ended at (oldest first), and the latest the peer gave.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RecPos {
    pub own: Option<RecordAt>,
    pub ends: Vec<RecordAt>,
    pub peer: Option<RecordAt>,
}

impl RecPos {
    /// Whether `at` is of this record: its incarnation this one's, or a kept one, at or below
    /// where that stands or ended. Invariant: a position the peer was given at a write this
    /// record still holds is of it; one given at a write a restore or a copy lost is not, as its
    /// count passes the record's, or its incarnation was drawn by a start this store never had
    /// (16 random bytes: a forged one is a guess).
    fn names(&self, at: &RecordAt) -> bool {
        self.own.iter().chain(&self.ends).any(|x| x.inc == at.inc && at.count <= x.count)
    }
}

impl Record {
    fn new(r: [u8; 32], named: Named, kept: bool) -> Record {
        Record { r, named, kept, proven: BTreeMap::new(), served: BTreeMap::new(), opens: BTreeMap::new(), members: BTreeMap::new(), stated: BTreeMap::new(), unstated: BTreeSet::new(), peer_opens: BTreeMap::new(), moved: BTreeSet::new(), said: BTreeMap::new(), said_in: BTreeMap::new(), unanswered: BTreeMap::new(), acked_pos: 0, own: OwnFilter::default(), peer: None, told: true, wants_at: 0, asks: BTreeSet::new(), pos: RecPos::default() }
    }

    /// The peer's statement of `name` within this side's open of P.
    fn said_of(&self, p: &Tid, name: &UnitName) -> Option<SourceClass> {
        self.said.get(p)?.get(name).copied()
    }

    /// The peer's statement of `name` within P becomes `class` (none: it names it there no
    /// more). Whether it moved.
    fn set_said(&mut self, p: Tid, name: UnitName, class: Option<SourceClass>, said: &osis_base::memo::Stamps) -> bool {
        let moved = match class {
            Some(c) => self.said.entry(p).or_default().insert(name, c) != Some(c),
            None => {
                let was = self.said.get_mut(&p).and_then(|m| m.remove(&name)).is_some();
                if self.said.get(&p).is_some_and(BTreeMap::is_empty) {
                    self.said.remove(&p);
                }
                was
            }
        };
        if moved {
            said.wrote(&name, true);
            match class {
                Some(_) => drop(self.said_in.entry(name).or_default().insert(p)),
                None => {
                    if let Some(set) = self.said_in.get_mut(&name) {
                        set.remove(&p);
                        if set.is_empty() {
                            self.said_in.remove(&name);
                        }
                    }
                }
            }
        }
        moved
    }

    /// Every statement of the peer's within P goes; the units they named.
    fn clear_said(&mut self, p: &Tid, said: &osis_base::memo::Stamps) -> Vec<UnitName> {
        let names: Vec<UnitName> = self.said.get(p).map(|m| m.keys().copied().collect()).unwrap_or_default();
        for n in &names {
            self.set_said(*p, *n, None, said);
        }
        names
    }

    /// This side's statement of `name` within P is unanswered (`on`) or answered. Whether it
    /// moved.
    fn set_unanswered(&mut self, p: Tid, name: UnitName, on: bool) -> bool {
        if on {
            return self.unanswered.entry(p).or_default().insert(name);
        }
        let Some(names) = self.unanswered.get_mut(&p) else { return false };
        let was = names.remove(&name);
        if names.is_empty() {
            self.unanswered.remove(&p);
        }
        was
    }

    /// This side's open of P now, as stated: none closed.
    fn open_level(&self, p: &Tid) -> Option<Level> {
        self.opens.get(p).map(|o| o.level)
    }

    /// Whether this side's open of P is not known to be the one the peer holds (`unstated`).
    fn restate(&mut self, p: Tid) {
        let told = match self.stated.get(&p) {
            None => Some(None),
            Some(Stated::At(l)) => Some(Some(*l)),
            Some(Stated::Unknown) => None,
        };
        if told == Some(self.open_level(&p)) {
            self.unstated.remove(&p);
        } else {
            self.unstated.insert(p);
        }
    }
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

/// A request this side has out on a connection.
#[derive(Clone, Debug)]
enum Req {
    Resume,
    NoRecord,
    Beacons { generation: u64 },
    Offer,
    /// A Head of P.
    Head { p: Tid },
    /// A Wants; answered, the record was told what this side wants up to `upto` (none: not the
    /// last page).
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
type Page = Vec<(UnitName, Option<SourceClass>)>;

/// A page out, to read its answer by: a list or name page's units, the held-set log position its
/// naming reaches (none: within a listing, or a name that reaches none), and the round whose
/// list it ends; or an open statement (`open`: the level stated, none closed).
#[derive(Clone, Debug, Default)]
struct Out {
    units: Page,
    upto: Option<u64>,
    ends_list: Option<u64>,
    open: Option<Option<Level>>,
}

/// Finding the units of one open on a connection (spec/sync-opens.md §4 Listing): the highest
/// round sent or read there, and within it this side's list until it is sent or the peer lists,
/// and the peer's size. Kept while the connection lasts: a later round is one past it.
#[derive(Clone, Debug, Default)]
struct Listing {
    round: u64,
    /// This side's size sent at `round` (its nameable units there then, its stubs and blind
    /// stores aside), until it lists or the peer does. Only the number is kept: it decides which
    /// side lists, and a list names what this side names in the step that sends it.
    own: Option<u64>,
    /// The peer's size at `round`.
    peer: Option<u64>,
    /// The held-set log's end when this side began naming in its latest round: its found
    /// position once the round is found.
    start: u64,
    /// The peer listed and its list is answered: found at `start` once this side's pages
    /// naming up to it are answered.
    found_at: Option<u64>,
    /// The highest held-set log position a name page answered within the round reached: every
    /// change past `start` was named as logged, so the round is found up to it.
    reached: u64,
    /// The units the peer stated within the open while this side's latest round is under way:
    /// once it is found, the peer's statements there are those of the round (spec/sync-opens.md
    /// §4 Listing), and any other goes.
    seen: BTreeSet<UnitName>,
    /// The peer lists the round under way and its list has not ended: it owes it. The units of
    /// its size not listed yet: each page within them is an answer (`owed`).
    awaits_list: Option<u64>,
}

impl Listing {
    /// The open closed here: this side's round, and the peer's unanswered, are dropped (the
    /// next open begins a later one). Pages out stay, each answered in order.
    fn abandon(&mut self) {
        self.own = None;
        self.peer = None;
        self.found_at = None;
        self.awaits_list = None;
    }

    /// Whether the peer owes this side's round its part: its list, or its size of the round
    /// (this side's sent and not answered) where its open stands (`open`: one with none keeps
    /// only the round's number).
    fn owed(&self, open: bool) -> bool {
        self.awaits_list.is_some() || (open && self.own.is_some())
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
    /// Hits a test made past what one Offer carries (`MAX_OFFER_ITEMS`): they go in the Offers
    /// that follow, before anything is tested again, so each is sent once.
    hits: VecDeque<(OfferItem, Sent)>,
    /// Reported positions: streams' word, through `reported` (status reads them).
    reported: Positions,
    /// It lost its record to this connection (spec/sync-opens.md §1 One connection per pair):
    /// it closes, and acts on nothing meanwhile.
    lost_to: Option<ConnId>,
    /// Per P, the `changed_at` position at which this side last asked the peer Head here: asked
    /// once per change of P, and again after the peer's HeadMoved of P (spec/sync-opens.md §5
    /// Testing).
    asked_head: BTreeMap<Tid, u64>,
    /// Sharing points whose Head answer was read with no settle since: what this side tests at
    /// the head it gave is not read yet (`Opens::tick` makes their test due).
    heard_new: BTreeSet<Tid>,
    /// Per P, the `changed_at` position at which this side last told the peer a HeadMoved: owed
    /// once per head (spec/sync-opens.md §5 HeadMoved).
    told_moved: BTreeMap<Tid, u64>,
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
    /// Proven credentials the peer's new filter entries may show: its copy of the proof went (it
    /// stopped holding it, or following P), so they are Hit again (spec/sync-opens.md §5
    /// Testing), each leaving `proven` unless its Hit is accepted on this connection: refused, not
    /// sent, or unanswered when the connection lets the record go.
    again: BTreeSet<(Tid, Credential)>,
    /// Members streams reported served out (`Reported::Served`), each with the mark of the
    /// service it was served out at: one counts while that is its service now (`served_out`).
    /// Kept while it is a member here, as streams keeps its own (a join is reported afresh).
    served: BTreeMap<Unit, [u8; 32]>,
    /// What the peer owes of statements answered so far: a page's answer, its size of a round
    /// this side's size waits on, its list's end (`owed`).
    answered: u64,
    /// This side answered additions of the peer's as on a base it does not hold: the whole
    /// generation that follows is tested whole (spec/sync-opens.md §5 Testing).
    base_missed: bool,
}

/// The held-set log in memory (`Opens::log`).
#[derive(Clone, Debug, Default)]
struct HeldLog {
    at: BTreeMap<Unit, u64>,
    by_point: BTreeMap<Tid, BTreeSet<(u64, Unit)>>,
    /// The end: the position of the latest change.
    end: u64,
}

impl HeldLog {
    /// The units within an open of P logged past `from`, in log order: those P covers here, in
    /// the stub class included. O(those units).
    fn past(&self, p: &Tid, from: u64) -> Vec<Unit> {
        let Some(set) = self.by_point.get(p) else { return Vec::new() };
        set.range((from + 1, Unit::thing(Tid::from_bytes([0; 15])))..).map(|(_, s)| *s).collect()
    }

    /// The units within an open of P logged past `from` up to `to`. O(those units).
    fn between(&self, p: &Tid, from: u64, to: u64) -> Vec<Unit> {
        let Some(set) = self.by_point.get(p) else { return Vec::new() };
        set.range((from + 1, Unit::thing(Tid::from_bytes([0; 15])))..).take_while(|(at, _)| *at <= to).map(|(_, s)| *s).collect()
    }

    /// S's entry moves to `pos`, held as `now` (none: it left).
    fn set(&mut self, s: Unit, old: Option<&Naming>, now: Option<&Naming>, pos: Option<u64>) {
        if let (Some(x), Some(n)) = (self.at.remove(&s), old) {
            for p in points(n) {
                if let Some(set) = self.by_point.get_mut(&p) {
                    set.remove(&(x, s));
                    if set.is_empty() {
                        self.by_point.remove(&p);
                    }
                }
            }
        }
        let (Some(n), Some(pos)) = (now, pos) else { return };
        self.end = self.end.max(pos);
        self.at.insert(s, pos);
        for p in points(n) {
            self.by_point.entry(p).or_default().insert((pos, s));
        }
    }
}

/// The sharing points whose opens a unit held as `n` may be named within: those covering its
/// thing, in the stub class included (spec/sync-opens.md §4 Finding units).
fn points(n: &Naming) -> BTreeSet<Tid> {
    n.covering.keys().chain(n.stub_covering.iter()).copied().collect()
}

/// The sharing points whose opens a unit held as `n` may be named within unasked (`naming_of`): a
/// stub's thing unit those covering it in the stub class, a thing unit held read those and those
/// covering its thing, any other those covering its thing.
fn covered_by(n: &Naming) -> BTreeSet<Tid> {
    match n.holding {
        Holding::Stub => n.stub_covering.iter().copied().collect(),
        Holding::Read if !n.stub_covering.is_empty() => points(n),
        _ => n.covering.keys().copied().collect(),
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
    /// A local fault this step met: `settle` and `flush` fail the step with it.
    fault: Option<crate::types::Error>,
    /// `RECORD_BUDGET`, as this node keeps it (tests set it).
    budget: u64,
    conns: BTreeMap<ConnId, Conn>,
    changed: Changed,
    /// How this node holds each unit it syncs (`Holds::naming`).
    naming: osis_base::memo::Stamped<Unit, Naming>,
    /// Stamped per unit name as the records in memory whose peer names it within an open move
    /// (`said_by`) or one's statements of it do (`Record::set_said`).
    said: osis_base::memo::Stamps,
    /// Stamped per (record, P) as the record's open of P opens or closes.
    opened: osis_base::memo::Stamps,
    /// The things this node's records may found the kept unit of (`founds`): each it reads, and
    /// each whose kept unit a record in memory holds as a member.
    may_found: osis_base::memo::StampedSet<Tid>,
    /// The things whose kept unit this node's records found it holding while it reads them,
    /// as `founding` last acted.
    founded: osis_base::memo::StampedSet<Tid>,
    /// `founds` per thing of `may_found` and `founded` (`founding` acts on it).
    founding: Option<osis_base::memo::Verdicts<Tid, bool>>,
    /// Stamped per P as a connection's head heard of P (`Conn::heard`) moves.
    heard_at: osis_base::memo::Stamps,
    /// The sharing points some connection heard a head of.
    heard_points: osis_base::memo::StampedSet<Tid>,
    /// The heads of each P as last handed to `Holds::hear_heads` (none: none).
    handed: osis_base::memo::Stamped<Tid, Vec<osis_blob::WireHead>>,
    /// `heads_heard` per P of `heard_points` and `handed` (`hand_heard` acts on it).
    hearing: Option<osis_base::memo::Verdicts<Tid, Vec<osis_blob::WireHead>>>,
    /// Per sharing point, the units it covers here: a stub's thing unit in the stub class, any
    /// other as its holding needs.
    covered: BTreeMap<Tid, BTreeSet<Unit>>,
    /// The held-set log (spec/sync-opens.md §4): per unit synced the position of its latest
    /// change (the store's `held_note`), and by it, per sharing point covering a unit. A unit
    /// leaving the sync set leaves the log.
    log: HeldLog,
    /// The records in memory holding each unit as a member, whether a connection holds them
    /// or not (`on` says which): what a change of S judges.
    held: BTreeMap<Unit, BTreeSet<RecordId>>,
    /// The records in memory holding an open of each sharing point: what a change of P judges.
    held_points: BTreeMap<Tid, BTreeSet<RecordId>>,
    /// The records in memory whose peer names each unit within an open: what a change of S's
    /// naming computes again.
    said_by: BTreeMap<UnitName, BTreeSet<RecordId>>,
    /// Opens whose found state moved this step: what they share is computed again at the step's
    /// end of opens' part (`settle_pending`).
    pending: BTreeSet<(RecordId, Tid)>,
    /// Opens whose `proven` moved outside a step that judges them: judged at the step's end of
    /// opens' part (`settle_pending`).
    rejudge: BTreeSet<(RecordId, Tid)>,
    /// Members streams reported served out since the last tick, each with its service's mark.
    served_q: Vec<(ConnId, Unit, [u8; 32])>,
    /// Opens a member of which, or whose found state, moved this step: whether each is served
    /// out is judged at the step's end of opens' part (`settle_pending`).
    serving: BTreeSet<(RecordId, Tid)>,
    /// The memo effects the product's `Holds` settles.
    fx: holds::Fx,
    /// Stamped per connection as its reported positions move (`reported_at`: status follows it).
    reports: osis_base::memo::Stamps,
    /// Stamped per S as a connection or record gains or loses it as a member, as a record's
    /// acknowledgement passes or falls below `changed_at(S)` or S's `changed_at` moves, whole as
    /// records are evicted or `acks` loads (`wait_for`: leave, status and life follow it).
    peers: osis_base::memo::Stamps,
    /// Stamped per (connection, S) as the connection's member S opens, changes (outdated) or goes, the connection taking or letting go its record included (`member`:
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
    /// Records whose position drew its incarnation since this start (spec/sync-opens.md §3
    /// Record position).
    drawn: BTreeSet<RecordId>,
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
    /// The held-set log position at which a wanted thing last left the log (the store's
    /// `held_unwanted`), read at the first look.
    unwanted_at: u64,
    /// The wanted things a peer found, each with the chain it was found with (none before the
    /// store's rows are read).
    found: Option<BTreeMap<Tid, Vec<Tid>>>,
    work: Work,
}

impl Default for Opens {
    fn default() -> Opens {
        let (may_found, founded) = (osis_base::memo::StampedSet::default(), osis_base::memo::StampedSet::default());
        let (heard_points, handed) = (osis_base::memo::StampedSet::default(), osis_base::memo::Stamped::named("opens: heads handed"));
        Opens {
            records: BTreeMap::new(),
            shreds: None,
            dirty: BTreeMap::new(),
            fault: None,
            budget: osis_store::RECORD_BUDGET,
            conns: BTreeMap::new(),
            changed: Changed::default(),
            naming: osis_base::memo::Stamped::named("opens: naming"),
            said: osis_base::memo::Stamps::named("opens: said"),
            opened: osis_base::memo::Stamps::named("opens: record opens"),
            may_found: may_found.clone(),
            founded: founded.clone(),
            founding: Some(osis_base::memo::Verdicts::new("opens: kept units at readers", 0, may_found.feed(), may_found.removals()).also(founded.feed(), founded.removals())),
            heard_at: osis_base::memo::Stamps::named("opens: heads heard"),
            heard_points: heard_points.clone(),
            handed: handed.clone(),
            hearing: Some(osis_base::memo::Verdicts::new("opens: heads handed", 0, heard_points.feed(), heard_points.removals()).also(handed.feed(), handed.removals())),
            covered: BTreeMap::new(),
            log: HeldLog::default(),
            held: BTreeMap::new(),
            held_points: BTreeMap::new(),
            said_by: BTreeMap::new(),
            pending: BTreeSet::new(),
            rejudge: BTreeSet::new(),
            served_q: Vec::new(),
            serving: BTreeSet::new(),

            fx: holds::Fx::default(),
            reports: osis_base::memo::Stamps::named("opens: reports"),
            peers: osis_base::memo::Stamps::named("opens: peers"),
            member_stamps: osis_base::memo::Stamps::named("opens: members"),
            record_members: osis_base::memo::Stamps::named("opens: record members"),
            connected: osis_base::memo::Stamps::named("opens: connected"),
            sources: osis_base::memo::Stamps::named("opens: sources"),
            acks: None,
            dropped: BTreeSet::new(),
            drawn: BTreeSet::new(),
            on: BTreeMap::new(),
            unloaded: Vec::new(),
            following: false,
            unjudged: None,
            wanted: BTreeMap::new(),
            wanted_by: BTreeMap::new(),
            wanted_log: BTreeSet::new(),
            unwanted_at: 0,
            found: None,
            work: Work::default(),
        }
    }
}

static NO_MEMBERS: BTreeMap<Unit, Member> = BTreeMap::new();

impl crate::store::Members for BTreeMap<Unit, Member> {
    fn has(&self, s: &Unit) -> bool {
        self.contains_key(s)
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
    /// Every sync key of its head (`Creds::heads`).
    heads: Vec<[u8; 32]>,
    /// The read proofs of its current read epochs.
    read_head: Vec<[u8; 32]>,
}

impl Adm {
    /// Whether this side holds proven credential `x` (spec/sync-opens.md §4 Held): a proof while
    /// it holds its epoch's secret; a claim key it showed while it holds the secret of the sync
    /// key its claim is bound to; one it tested while it tests it (else while it holds the
    /// claimant keyset it derives from, which the caller asks the engine).
    fn holds(&self, x: &Proof) -> bool {
        let sync = |k: &[u8; 32]| self.shows.iter().any(|s| matches!(s, Shown::Proof(_, y) if y == k)) || self.tests.iter().any(|t| matches!(t, Tested::Proof(_, y) if y == k));
        match &x.by {
            Credential::ReadProof(m) => self.shows.iter().any(|s| matches!(s, Shown::Read(y) if y == m)) || self.tests.iter().any(|t| matches!(t, Tested::Read(y) if y == m)),
            Credential::SyncProof(k) => sync(k),
            Credential::ClaimKey(_) if x.shown => x.bound.as_ref().is_some_and(sync),
            // tested now, or derived from a keyset still held (`Opens::judge_open` asks)
            Credential::ClaimKey(k) => self.tests.iter().any(|t| matches!(t, Tested::ClaimKey { key, .. } if key.verifying_key().to_bytes() == *k)),
        }
    }

    /// Whether `by` is a credential of the head (spec/sync-opens.md §4 One open rule): the sync
    /// proof of the head's sync key or of a sync secret held newer than the head's (a step past
    /// this node's path: the head has not moved past it), or a head claim (shown: bound to the
    /// head here; tested: at the source's step); with no head here, any sync proof; a read proof of
    /// a current read epoch.
    fn of_head(&self, by: &Credential) -> bool {
        // tested proofs are newest first
        let at = |k: &[u8; 32]| self.tests.iter().position(|t| matches!(t, Tested::Proof(_, x) if x == k));
        match by {
            Credential::ReadProof(m) => self.read_head.contains(m),
            Credential::SyncProof(k) => match self.head {
                Some(h) => h == *k || self.heads.contains(k) || at(k).zip(at(&h)).is_some_and(|(a, b)| a < b),
                // the heads Head answers gave, else any
                None => {
                    let mut heard = self.tests.iter().filter_map(|t| match t {
                        Tested::ClaimKey { sync, .. } => Some(sync),
                        _ => None,
                    });
                    heard.clone().next().is_none() || heard.any(|x| x == k)
                }
            },
            Credential::ClaimKey(k) => self.shows.contains(&Shown::ClaimKey(*k)) || self.tests.iter().any(|t| matches!(t, Tested::ClaimKey { key, .. } if key.verifying_key().to_bytes() == *k)),
        }
    }
}

/// Whether proven credential `x` is of the head here (spec/sync-opens.md §4 One open rule): a
/// claim key while the sync key its claim is bound to is a head sync key (with no head here, any),
/// so gaining P's secrets never ends it; with no head here, any read proof (a node meeting P's
/// open before its head serves it whole); any other by its credential (`Adm::of_head`).
fn proof_of_head(adm: &Adm, x: &Proof) -> bool {
    match x.by {
        Credential::ClaimKey(_) => x.bound.is_some() && adm.head.is_none_or(|h| x.bound == Some(h) || x.bound.is_some_and(|b| adm.heads.contains(&b))),
        Credential::ReadProof(_) if adm.head.is_none() => true,
        _ => adm.of_head(&x.by),
    }
}

impl Opens {
    // ---- the product's entry points ----

    /// `Proved` (Resume or NoRecord); Resume, Resumed, NoRecord, Beacons, Offer, Shared, Head,
    /// HeadReply, HeadMoved, Units, Wants, Found.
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
    /// budget go (least recently used first, none a connection holds), in one transaction (`Store::write_records`), memory's with them; a kept record no
    /// connection holds stays in memory while it has a member, without its peer's filter entries
    /// (read again at its next take). Returns the records that went (evicted, and others of
    /// a pair dropped). A store failure met during the step fails it here.
    pub fn flush(&mut self, store: &mut Store) -> Result<Vec<RecordId>> {
        if let Some(e) = self.fault.take() {
            self.dirty.clear();
            return Err(e);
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
        let leave: Vec<RecordId> = self.records.iter().filter(|(id, r)| r.kept && !held.contains(*id) && r.members.is_empty() && r.opens.is_empty()).map(|(id, _)| *id).collect();
        for id in leave {
            // with what indexes it: its proofs of an open served out (`held_points`)
            self.forget_record(id, Source::Record(id));
        }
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
        for p in r.proven.keys() {
            self.hold_point(*p, id, false);
        }
        for name in r.said_in.keys() {
            self.said_index(*name, id, false);
        }
        Some(r)
    }

    /// Record `rid` in memory has a statement of the peer's naming `name` (`said_by`), or not.
    fn said_index(&mut self, name: UnitName, rid: RecordId, on: bool) {
        self.said.wrote(&name, true);
        if on {
            self.said_by.entry(name).or_default().insert(rid);
        } else if let Some(set) = self.said_by.get_mut(&name) {
            set.remove(&rid);
            if set.is_empty() {
                self.said_by.remove(&name);
            }
        }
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
            if s.is_kept() {
                self.may_found_moved(s.tid);
            }
        }
    }

    /// Thing T is one this node's records may found the kept unit of (`may_found`), or not.
    fn may_found_moved(&mut self, t: Tid) {
        let now = self.naming.get(&Unit::thing(t)).is_some_and(|n| n.holding == Holding::Read) || self.held.contains_key(&Unit::kept(t));
        if now {
            self.may_found.insert(t);
        } else {
            self.may_found.remove(&t);
        }
    }

    /// Whether this node holds T's kept unit while reading T (spec/sync-set.md §2 Kept units at
    /// readers): exactly while a record in memory holds it as a member a peer declared the store
    /// class for, or a connection's record holds the peer's statement naming it so within an
    /// open and this node reads T within an open there covering it. Founded by blind stores
    /// alone: a reader source founds nothing. A pure function of stamped state: `naming`,
    /// `said`, `opened`, the sources and members, and `connected`.
    fn founds(&self, t: &Tid) -> bool {
        osis_base::costs::count("opens: kept units at readers judged", 1);
        let s = Unit::kept(*t);
        if self.sources_of(&s).into_iter().any(|src| self.member_at(src, &s).is_some_and(|m| m.class == SourceClass::Store)) {
            return true;
        }
        let Some(n) = self.naming.get(&Unit::thing(*t)).filter(|n| n.holding == Holding::Read) else { return false };
        let name = s.name();
        self.said.read(&name);
        self.said_by.get(&name).into_iter().flatten().any(|id| {
            let Some(r) = self.records.get(id) else { return false };
            if r.kept {
                self.connected.read(&Source::Record(*id));
            }
            self.conn_on(*id).is_some()
                && r.said_in.get(&name).into_iter().flatten().any(|p| r.said_of(p, &name) == Some(SourceClass::Store))
                && n.covering.keys().any(|q| {
                    self.opened.read(&(*id, *q));
                    r.opens.contains_key(q)
                })
        })
    }

    /// The things whose kept unit this node holds while reading them (`founds`) that moved
    /// since the last call, each with whether it is held now: the table's due keys.
    pub fn founding(&mut self) -> Vec<(Tid, bool)> {
        let Some(mut table) = self.founding.take() else { return Vec::new() };
        let due = table.due(self, |o, t| o.may_found.contains(t) || o.founded.contains(t), |o, t| o.founds(t), |o, t, v| o.founded.contains(t) == *v);
        let mut out = Vec::new();
        for t in due {
            let Some(now) = table.verdict(&t) else { continue };
            if now {
                self.founded.insert(t);
            } else {
                self.founded.remove(&t);
            }
            out.push((t, now));
        }
        self.founding = Some(table);
        out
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

    /// The connection holding the record at `src` once it runs the shared set (spec/sync-opens.md
    /// §3): where what is owed to that source goes. Stamped per source with `conn_of`.
    pub fn agreed_on(&self, src: Source) -> Option<ConnId> {
        self.conn_of(src).filter(|c| self.agreed(*c))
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

    /// Tests only: the records an index names (`held`, `held_points`, `said_by`) that are not in
    /// memory. Invariant: none.
    #[doc(hidden)]
    pub fn records_indexed_gone(&self) -> usize {
        let ids: BTreeSet<&RecordId> = self.held.values().chain(self.held_points.values()).chain(self.said_by.values()).flatten().collect();
        ids.into_iter().filter(|id| !self.records.contains_key(*id)).count()
    }

    /// Tests only: `RECORD_BUDGET` as this node keeps it.
    #[doc(hidden)]
    pub fn set_record_budget(&mut self, budget: u64) {
        self.budget = budget;
    }

    /// `r`'s value; a local fault is noted (the step fails at its end).
    fn ok<T>(&mut self, r: Result<T>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(e) => {
                self.fault.get_or_insert(e);
                None
            }
        }
    }

    fn dirty(&mut self, rid: RecordId) -> &mut records::Dirty {
        self.dirty.entry(rid).or_default()
    }

    /// Streams' reported positions (`reported`); whether one is left to act on at the next
    /// settle (an outdated member served out).
    pub fn on_reported(&mut self, reported: &mut Vec<Reported>) -> bool {
        for r in reported.drain(..) {
            self.reported(r);
        }
        !self.served_q.is_empty()
    }

    /// Whether anything acted (a member that moved is in `moved`).
    pub fn settle(&mut self, cx: &mut Cx, sessions: &mut Sessions, unread: &Unread, moved: &mut Vec<Moved>) -> Result<bool> {
        let acted = self.live(cx, sessions, unread, |o, ctx| o.tick(ctx, moved));
        if let Some(e) = self.fault.take() {
            return Err(e);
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

    /// Whether `conn` runs its shared set (a record taken, or NoRecord): this side's statements
    /// not acknowledged went first (spec/sync-opens.md §3 Statements), so streams may Pull.
    pub fn agreed(&self, conn: ConnId) -> bool {
        self.conns.get(&conn).is_some_and(|c| c.phase == Phase::Running && c.lost_to.is_none())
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

    /// Whether some peer is to be waited for on S (spec/sync-set.md §3, spec/keys.md §15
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
        if self.unanswered(s, &mut peer) {
            return Ok(true);
        }
        let Some(acks) = &self.acks else { return Ok(true) };
        let below = self.unit_changed(s);
        // a peer none of whose records reached `below`: every record of it is below
        let records = acks.by_pos.range(..(below, Named::default())).flat_map(|(_, a)| acks.by_claims.get(a).into_iter().flatten());
        Ok(records.filter_map(|(_, id)| acks.rec.get(id).map(|(_, n)| (self.conn_on(*id), n))).any(|(c, n)| peer(c, n) == Peer::MayHold))
    }

    /// Whether a peer the rosters say may hold S (`Peer::MayHold`), on a connection up, has an
    /// open there within which this side may name S and has not answered its naming of S: the
    /// open is being listed, or S's held-set log entry is past this side's found position there
    /// (spec/sync-opens.md §4 Changes). Once answered, the peer shares S there or names it not.
    /// Stamped per sharing point (`("f", P)`), and per unit for a found position's rise
    /// (`("f", P, S)`). O(connections and the sharing points covering S). The answer is owed
    /// (`owed`), so a peer that never gives it holds this only to its stall.
    fn unanswered(&self, s: &Unit, peer: &mut impl FnMut(Option<ConnId>, &Named) -> Peer) -> bool {
        let (Some(n), Some(at)) = (self.naming.get(s), self.log.at.get(s)) else { return false };
        for p in covered_by(n) {
            self.peers.read(&("f", p));
            self.peers.read(&("f", p, *s));
            for (c, k) in &self.conns {
                let Some(r) = k.rec.and_then(|id| self.records.get(&id)) else { continue };
                if r.opens.get(&p).is_some_and(|o| o.found.is_none_or(|f| f < *at)) && r.peer_opens.contains_key(&p) && peer(Some(*c), &r.named) == Peer::MayHold {
                    return true;
                }
            }
        }
        false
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
    /// spec/sync-status.md §2; it waits for the second by `leavers_waited`). A refused judgement
    /// of a peer's proofs counts the peer; a store failure fails the call.
    pub fn waited(&self, engine: &mut osis_engine::Engine, store: &Store, s: &Unit, own: bool) -> Result<bool> {
        let me = engine.tid();
        let none = osis_blob::Certificates::default();
        let mut failed = None;
        let r = self.wait_for(store, s, |_, named| {
            if !own && named.things().contains(&me) {
                return Peer::Skipped;
            }
            let may = may_hold(engine, &named.claims, &none, s, &mut failed);
            match (may, own) {
                (true, _) => Peer::MayHold,
                (false, true) => Peer::Unlisted,
                // a peer holding no role on S's thing never counts for a self-removal
                // (spec/sync-status.md §2): `leavers_waited` waits for it
                (false, false) => Peer::Skipped,
            }
        })?;
        failed.map_or(Ok(r), Err)
    }

    /// Whether a peer leaving by a self-removal under S is to be waited for there (spec/sync-set.md
    /// §3 To be waited for): one the rosters held here give no role on S's thing (`Engine::may_hold`
    /// of what its record names: it leaves by the removal, or held none) that has S open on a
    /// connection not in `holding` (the sources shown holding the removal), or whose kept record
    /// holds S as a member. One proving this node's own thing is none. A refused judgement counts
    /// the peer as one that may hold S (`waited`'s, not this); a store failure fails the call.
    pub fn leavers_waited(&self, engine: &mut osis_engine::Engine, store: &Store, s: &Unit, holding: &BTreeSet<ConnId>) -> Result<bool> {
        let me = engine.tid();
        let none = osis_blob::Certificates::default();
        let mut failed = None;
        let r = self.wait_for(store, s, |conn, named| {
            if named.things().contains(&me) || conn.is_some_and(|c| holding.contains(&c)) {
                return Peer::Skipped;
            }
            match may_hold(engine, &named.claims, &none, s, &mut failed) {
                true => Peer::Skipped,
                false => Peer::Unlisted,
            }
        })?;
        failed.map_or(Ok(r), Err)
    }

    /// Member S's reported position on `conn` (spec/sync-status.md §2): none for a unit that is
    /// no member there.
    pub fn reported_at(&self, conn: ConnId, s: &Unit) -> Option<&(Position, Cursor)> {
        self.reports.read(&conn);
        self.member(conn, s)?;
        self.conns.get(&conn)?.reported.get(s)
    }

    /// Streams' word: the peer reported a position on `conn`.
    pub fn reported(&mut self, r: Reported) {
        let conn = r.conn();
        if let Reported::Served(_, s, mark) = r {
            if self.conns.contains_key(&conn) {
                self.served_q.push((conn, s, mark));
            }
            return;
        }
        let Some(c) = self.conns.get_mut(&conn) else { return };
        c.reported.take(r);
        self.reports.wrote(&conn, true);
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
        self.settle_pending(ctx, moved);
    }

    /// A connection ended: each of its members left (its record keeps them).
    pub fn closed(&mut self, conn: ConnId, moved: &mut Vec<Moved>) {
        self.release(conn, moved);
        if let Some(c) = self.conns.remove(&conn) {
            for p in c.heard.keys() {
                self.heard_at.wrote(p, true);
                if !self.conns.values().any(|k| k.heard.contains_key(p)) {
                    self.heard_points.remove(p);
                }
            }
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
                    && (!t.record_tag_rows(&rec.id, crate::store::rows::tag::MEMBER)?.is_empty() || records::has_open(t, &rec.id)?)
                    && let Some(r) = records::load(t, &rec.id, false)?
                {
                    out.push((rec.id, r));
                }
            }
            Ok(out)
        })?;
        let mut ids = Vec::new();
        for (id, r) in read {
            self.insert_record(id, r);
            ids.push(id);
        }
        self.unjudged = Some(ids);
        Ok(())
    }

    /// Record `id`, read from its rows, comes into memory with its members (as last written),
    /// opens and the peer's statements indexed.
    fn insert_record(&mut self, id: RecordId, r: Record) {
        let members: Vec<Unit> = r.members.keys().copied().collect();
        let opens: Vec<Tid> = r.proven.keys().copied().collect();
        let said: Vec<UnitName> = r.said_in.keys().copied().collect();
        for p in r.opens.keys() {
            self.opened.wrote(&(id, *p), true);
        }
        self.records.insert(id, r);
        for s in members {
            self.hold(s, id, Some(Source::Record(id)));
        }
        for p in opens {
            self.hold_point(p, id, true);
        }
        for name in said {
            self.said_index(name, id, true);
        }
    }

    /// At the first settle, once S's credentials are known: the kept records `start` read have
    /// their opens judged and their shared set computed, so a change is followed whether or not a
    /// connection held its record since the start (spec/sync-opens.md §6). O(kept records, their
    /// opens and the peer's statements), once per start.
    fn follow_kept(&mut self, ctx: &mut Ctx, moved: &mut Vec<Moved>) -> Result<()> {
        self.start(ctx.store)?;
        self.following = true;
        // the held-set log holds an entry per unit synced and per thing wanted, no other
        // (spec/sync-opens.md §4 Held-set log): one a step left behind (its work here lost after
        // the sync set moved) goes. O(entries), once per start
        let names: BTreeSet<UnitName> = self.naming.keys().map(Unit::name).collect();
        let wanted: BTreeSet<[u8; 33]> = self.wanted_by.keys().map(wanted_key).collect();
        let stale = |k: &Vec<u8>| !k.as_slice().try_into().is_ok_and(|n| names.contains(&UnitName(n))) && !k.as_slice().try_into().is_ok_and(|w| wanted.contains::<[u8; 33]>(&w));
        let keys: Vec<Vec<u8>> = ctx.store.with_read(|t| t.held_keys())?.into_iter().filter(stale).collect();
        if !keys.is_empty() {
            ctx.store.with_tx(|t| keys.iter().try_for_each(|k| t.held_forget(k)))?;
        }
        for id in self.unjudged.take().unwrap_or_default() {
            self.judge_record(ctx, id, moved);
        }
        self.unjudged = Some(Vec::new());
        Ok(())
    }

    /// Judges every open of record `id` and computes its shared set again: a record read from
    /// its rows, or one whose peer's proofs moved.
    fn judge_record(&mut self, ctx: &mut Ctx, id: RecordId, moved: &mut Vec<Moved>) {
        self.judge_left(ctx, id, moved);
        let Some(r) = self.records.get(&id) else { return };
        let opens: BTreeSet<Tid> = r.opens.keys().chain(r.proven.keys()).copied().collect();
        let mut units: BTreeSet<Unit> = r.members.keys().copied().collect();
        units.extend(r.said_in.keys().filter_map(|n| ctx.store.unit_named(n)));
        for p in opens {
            self.judge_open(ctx, id, p, moved);
        }
        for s in units {
            self.compute(ctx, id, s, moved);
        }
    }

    /// `conn` lets its record go: a kept one keeps its members where they stand (`Released`);
    /// one kept nowhere goes, each member closing with it.
    fn release(&mut self, conn: ConnId, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        // a Head unanswered, a test due (`retest`: those of heard heads and of a filter
        // arrival's new entries, at a `changed_at` the record may have acknowledged) and a Hit
        // unanswered tested nothing yet: P is tested again where the record goes next
        let mut again: BTreeSet<Tid> = c.reqs.values().filter_map(|r| if let Req::Head { p } = r { Some(*p) } else { None }).collect();
        again.extend(c.retest.iter().copied());
        again.extend(c.offer.iter().flatten().chain(c.hits.iter().map(|(_, x)| x)).map(|Sent::Hit { p, .. }| *p));
        c.hits.clear();
        c.listing.clear();
        c.pages.clear();
        let unconfirmed = std::mem::take(&mut c.again);
        let Some(rid) = c.rec.take() else { return };
        for p in &again {
            self.unack_point(rid, p);
        }
        // a proof the peer showed anew and this side did not prove again on this connection
        // goes, P tested again where the record goes next
        for (p, x) in unconfirmed {
            self.unprove(rid, p, |y| y.by == x);
            self.unack_point(rid, &p);
            self.rejudge.insert((rid, p));
        }
        let Some(c) = self.conns.get(&conn) else { return };
        if self.on.get(&rid) == Some(&conn) {
            self.on.remove(&rid);
        }
        let src = if self.records.get(&rid).is_some_and(|r| r.kept) { Source::Record(rid) } else { Source::Conn(conn) };
        self.connected.wrote(&src, false);
        let Some(r) = self.records.get(&rid) else { return };
        for p in r.opens.keys() {
            self.peers.wrote(&("f", *p), true);
        }
        for (s, m) in &r.members {
            self.member_stamps.wrote(&(conn, *s), false);
            self.peers.wrote(s, true);
            if let Source::Conn(_) = src {
                moved.push(Moved::Left(conn, *s, LeftAt { src, reported: c.reported.get(s).map(|(p, _)| *p), outdated: m.outdated.is_some(), how: Leaving::Kept }));
            }
        }
        if let Source::Record(rid) = src {
            moved.push(Moved::Released(conn, rid));
        }
        let Some(r) = self.records.get(&rid) else { return };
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
    /// (at `flush`, as an eviction), each member it held re-marked on `conn`.
    fn drop_record(&mut self, ctx: &mut Ctx, id: RecordId, conn: ConnId) {
        // in memory, with its members, whether or not a start followed it
        if self.load(ctx, id).is_none() {
            return;
        }
        let opens: Vec<Tid> = self.records.get(&id).map(|r| r.proven.keys().copied().collect()).unwrap_or_default();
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
    /// no filter generation out or arriving, no test due, no Offer unanswered, no statement
    /// unanswered). What may still come from the peer is the caller's to rule out.
    pub fn idle(&self, conn: ConnId) -> bool {
        let Some(c) = self.conns.get(&conn) else { return false };
        c.phase == Phase::Running && c.lost_to.is_none() && self.members(conn).is_empty() && c.reqs.is_empty() && c.gen_out.is_none() && c.peer_gen.is_none() && !c.test_due && c.offer.is_none() && c.hits.is_empty() && !c.first && c.listing.values().all(|l| l.own.is_none()) && c.pages.values().all(VecDeque::is_empty)
    }

    /// What the peer owes this side of statements on `conn` (spec/sync-streams.md §1 Stall): an
    /// answer to each statement page out, its size of a round this side began where its open
    /// stands, its list of a round it lists. Some count of those answered so far while any is
    /// owed; none else. O(opens on the connection).
    pub fn owed(&self, conn: ConnId) -> Option<u64> {
        let c = self.conns.get(&conn)?;
        let open = |p: &Tid| self.record_on(conn).is_some_and(|r| r.peer_opens.contains_key(p));
        (c.pages.values().any(|q| !q.is_empty()) || c.listing.iter().any(|(p, l)| l.owed(open(p)))).then_some(c.answered)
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
        self.hand_heard(ctx);
        for p in due.points {
            self.work.creds += 1;
            let now = ctx.holds.creds(&p);
            let settled = now.as_ref().map(|c| c.settled());
            if settled == self.changed.at.get(&p).map(|(_, d, _)| *d) {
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
        for (conn, s, mark) in std::mem::take(&mut self.served_q) {
            self.served(ctx, conn, s, mark, moved);
        }
        let conns: Vec<ConnId> = self.conns.keys().copied().collect();
        for c in conns {
            if let Some(k) = self.conns.get_mut(&c) {
                if k.resync_at.is_some_and(|t| t <= ctx.mono) {
                    k.resync_at = None;
                    k.whole_next = true;
                }
                // what a Head answer gave is in the credentials read above: tested now
                if !k.heard_new.is_empty() {
                    k.retest.append(&mut k.heard_new);
                    k.test_due = true;
                }
            }
            self.run(ctx, c);
        }
        self.settle_pending(ctx, moved);
        moved.len() > before
    }

    /// This node holds S no more (spec/sync-set.md §3 Stopping, spec/sync-opens.md §3): S left the
    /// sync set, or its rows went with a shred. Its naming ends in this step: on each connection
    /// it is stated gone within each open the peer names it in or a page out there states it
    /// in; a record no connection holds lists that open again at its next take; the peer's
    /// statements of S go but an ask; and S's member row goes in the step's write (`flush`),
    /// with what its leaving owes each record: the store's shred leaves that row to this write
    /// (`Store::shred`), every other row of S in a record going with the shred.
    fn left(&mut self, ctx: &mut Ctx, s: Unit, moved: &mut Vec<Moved>) {
        self.unnamed(ctx, s.name());
        let ids = self.held.get(&s).cloned().unwrap_or_default();
        for id in ids {
            self.set_member(id, s, None, true, moved);
        }
        self.peers.wrote(&s, false);
        for c in self.conns.keys() {
            self.member_stamps.wrote(&(*c, s), false);
            if let Some(src) = self.source_of(*c) {
                self.record_members.wrote(&(src, s), false);
            }
        }
    }

    /// What record `id` holds of units this node syncs no more leaves it (spec/sync-opens.md §3
    /// The peer's statements): a member, or a statement of the peer's that is no ask, is there
    /// only while this side's statement gone is not owed by the record, so each such unit
    /// leaves here as in the step it left the sync set (`left`). That step's work may be lost
    /// (a store failure, a crash after the unit's shred), or the unit stopped before this
    /// start's first settle, so this is judged of every record read from its rows.
    /// Invariant (convergence): a member row, and a statement of the peer's that is no ask, go
    /// only in the write that makes the record owe the leaving, so whatever step is lost the
    /// peer is told; nothing a peer writes makes or keeps either for a unit this node never
    /// synced (a member needs this side's naming). O(its members and the peer's statements).
    fn judge_left(&mut self, ctx: &mut Ctx, id: RecordId, moved: &mut Vec<Moved>) {
        let Some(r) = self.records.get(&id) else { return };
        let units: Vec<Unit> = r.members.keys().filter(|s| ctx.store.unit_named(&s.name()).is_none()).copied().collect();
        let names: Vec<UnitName> = r.said.values().flatten().filter(|(n, c)| !asked(n, **c) && ctx.store.unit_named(n).is_none()).map(|(n, _)| *n).collect();
        for s in units {
            self.left(ctx, s, moved);
        }
        for name in names {
            self.unnamed(ctx, name);
        }
    }

    /// This node syncs no unit named `name` any more: its naming ends in every record (`left`).
    fn unnamed(&mut self, ctx: &mut Ctx, name: UnitName) {
        osis_base::trace::note(|| format!("opens: {name:?} left, stated by the peers of {:?}", self.said_by.get(&name).map(|x| x.iter().map(rid_name).collect::<Vec<_>>())));
        // a page out on a connection states S: the peer may hold that statement, and this
        // record holds none of the peer's naming S to say so. O(connections and their pages out)
        let stated: Vec<(ConnId, Vec<Tid>)> = self.conns.iter().filter(|(c, _)| self.agreed(**c)).map(|(c, k)| {
            let said = k.rec.and_then(|rid| self.records.get(&rid)).and_then(|r| r.said_in.get(&name));
            let ps = k.pages.iter().filter(|(p, q)| !said.is_some_and(|x| x.contains(*p)) && q.iter().any(|o| o.units.iter().any(|(n, _)| *n == name)));
            (*c, ps.map(|(p, _)| *p).collect())
        }).collect();
        for (c, ps) in stated {
            for p in ps {
                self.send_names(ctx, c, p, vec![(name, None)], None);
            }
        }
        for rid in self.said_by.get(&name).cloned().unwrap_or_default() {
            let Some(r) = self.records.get(&rid) else { continue };
            let ps: Vec<Tid> = r.said_in.get(&name).into_iter().flatten().copied().collect();
            let conn = self.conn_on(rid).filter(|c| self.agreed(*c));
            for p in ps {
                match conn {
                    Some(c) => self.send_names(ctx, c, p, vec![(name, None)], None),
                    None => self.relist(rid, p),
                }
                let Some(r) = self.records.get_mut(&rid) else { continue };
                if r.said_of(&p, &name).is_some_and(|c| !asked(&name, c)) {
                    r.set_said(p, name, None, &self.said);
                    if r.kept {
                        self.dirty(rid).said.insert((p, name));
                    }
                }
            }
            if self.records.get(&rid).is_some_and(|r| !r.said_in.contains_key(&name)) {
                self.said_index(name, rid, false);
            }
        }
    }

    /// How this node holds S moved to `now` (none: S left the sync set); `shredded`: S's rows
    /// went meanwhile, so S left this node whatever `now` is. S's naming is stated within each
    /// open on a connection where it moved (spec/sync-opens.md §3 Statements); a record no
    /// connection holds whose peer names S where this side names it no more lists that open
    /// again (§4 Held-set log); S's membership is computed again in every record whose peer
    /// names it; and the peers' wanted things it answers are answered.
    fn moved_naming(&mut self, ctx: &mut Ctx, s: Unit, now: Option<Naming>, shredded: bool, moved: &mut Vec<Moved>) {
        let old = if shredded { None } else { self.naming.get(&s).cloned() };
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
        }
        if now.is_none() {
            return;
        }
        let name = s.name();
        // each connection's record: S stated where its naming moved; each record whose peer names
        // S: with no connection, an open it names S in where this side names it no more lists
        // again. O(connections and their opens, and the records whose peer names S)
        let mut rids: BTreeSet<RecordId> = self.conns.values().filter_map(|c| c.rec).collect();
        rids.extend(self.said_by.get(&name).into_iter().flatten().copied());
        for rid in rids {
            let conn = self.conn_on(rid).filter(|c| self.agreed(*c));
            let Some(r) = self.records.get(&rid) else { continue };
            if conn.is_none() && !r.said_in.contains_key(&name) {
                continue;
            }
            let mut names = Vec::new();
            let mut lists = Vec::new();
            let listing = conn.and_then(|c| self.conns.get(&c)).map(|c| &c.listing);
            for (p, o) in &r.opens {
                // within a round under way the peer's statements are those it made in the round
                // (`size_at` named by none): one of the round before is no statement of it, or a
                // unit this side came to name unasked would count as named already
                let stale = o.found.is_none() && listing.is_some_and(|l| l.get(p).is_none_or(|l| !l.seen.contains(&name)));
                let peer = r.said_of(p, &name).filter(|_| !stale);
                let was = naming_of(old.as_ref(), &s, p, o.level, peer);
                let is = naming_of(now.as_ref(), &s, p, o.level, peer);
                match conn {
                    Some(_) if was != is => names.push((*p, is)),
                    None if peer.is_some() && was.is_some() && is.is_none() => lists.push(*p),
                    _ => {}
                }
            }
            for (p, is) in names {
                if let Some(c) = conn {
                    self.send_names(ctx, c, p, vec![(name, is)], Some(self.log.end));
                }
            }
            if let Some(c) = conn {
                let ps: Vec<Tid> = self.records.get(&rid).map(|r| r.opens.keys().copied().collect()).unwrap_or_default();
                for p in ps {
                    self.caught_up(c, p);
                }
            }
            for p in lists {
                self.relist(rid, p);
            }
            self.compute(ctx, rid, s, moved);
        }
    }

    /// Keeps `naming`, `covered` and the held-set log as S is now held: S's log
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
        if let Some(old) = self.naming.remove(&s) {
            for p in covered_by(&old) {
                if let Some(set) = self.covered.get_mut(&p) {
                    set.remove(&s);
                    if set.is_empty() {
                        self.covered.remove(&p);
                    }
                }
            }
        }
        if let Some(n) = now {
            for p in covered_by(&n) {
                self.covered.entry(p).or_default().insert(s);
            }
            self.naming.insert(s, n);
        }
        if s.kind == osis_blob::UnitKind::Thing {
            self.may_found_moved(s.tid);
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
                // written, and not for tests of heard heads alone (`Creds::digest`): a start
                // finds the rest as they were
                let digest = c.digest();
                let r = ctx.store.with_tx(|t| match t.changed_note(&p, &digest)? {
                    Some(x) => Ok((x, true)),
                    None => Ok((t.changed_at(&p)?.unwrap_or(0), false)),
                });
                let Some((pos, advanced)) = self.ok(r) else { return };
                // a head move, or a head claim key shown anew: a holder refused before learns it
                // by asking Head again (spec/sync-opens.md §5 HeadMoved)
                let claims = |c: &Creds| c.shows.iter().filter(|s| matches!(s, Shown::ClaimKey(_))).cloned().collect::<Vec<_>>();
                let head_moved = c.head.is_some() && known.as_ref().is_none_or(|(_, _, k)| k.head != c.head || claims(k) != claims(c));
                self.changed.end = self.changed.end.max(pos);
                self.changed.at.insert(p, (pos, c.settled(), c.clone()));
                self.changed.order.insert(pos, p);
                if head_moved {
                    self.tell_moved(ctx, p);
                }
                if known.as_ref().is_none_or(|(x, ..)| *x != pos) {
                    self.peers.wrote(&("p", p), true);
                }
                if !advanced && known.is_none() {
                    return;
                }
                // tests of heard heads alone moved: tested again on each connection, at the
                // same `changed_at`
                if !advanced {
                    for k in self.conns.values_mut() {
                        k.retest.insert(p);
                    }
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

    // ---- records and statements (§3) ----

    fn proved(&mut self, ctx: &mut Ctx, conn: ConnId, moved: &mut Vec<Moved>) {
        let Some((bind, proven)) = ctx.wire.bind(conn) else { return };
        let named = ctx.holds.named(&proven);
        let mut c = Conn {
            bind,
            proven,
            named,
            phase: Phase::Waiting,
            rec: None,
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
            hits: VecDeque::new(),
            reported: Positions::default(),
            lost_to: None,
            asked_head: BTreeMap::new(),
            told_moved: BTreeMap::new(),
            heard: BTreeMap::new(),
            tested_ix: None,
            retest: BTreeSet::new(),
            heard_new: BTreeSet::new(),
            again: BTreeSet::new(),
            served: BTreeMap::new(),
            answered: 0,
            base_missed: false,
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
                // each with the latest record position the peer gave it (spec/sync-opens.md §3)
                let tags = listed.iter().map(|(id, r)| (resume_tag(r, &bind.listener_key, &d, &l), self.rec_pos(ctx, *id).peer)).collect();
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
        self.take(ctx, conn, id, moved);
    }

    /// A new record: a kept one is written now (before the answer naming it goes, and before
    /// any module writes rows in it); one kept nowhere lives in memory with its connection.
    fn new_record(&mut self, ctx: &mut Ctx, r: [u8; 32], named: Named, kept: bool) -> RecordId {
        let made = if kept { ctx.store.with_tx(|t| t.record_create(r, &named)).map(Some) } else { Ok(None) };
        let id = self.ok(made).flatten().unwrap_or_else(|| random(ctx.holds.rng()));
        self.records.insert(id, Record::new(r, named, kept));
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
        self.insert_record(id, r);
        Some(true)
    }

    /// The connection takes record `id`: its members are this connection's, standing where the
    /// record holds them, and this side first states every change the peer did not acknowledge
    /// (spec/sync-opens.md §3 Statements): its opens not acknowledged, then within each open the
    /// held-set log past its found position (`find_all`). Its opens and shared set were judged in
    /// the step of each change while no connection held it (spec/sync-opens.md §6), a start's
    /// included (`follow_kept`): judged here only where nothing of them was followed (a record
    /// read from its rows for this take) or what the record names moves.
    fn take(&mut self, ctx: &mut Ctx, conn: ConnId, id: RecordId, moved: &mut Vec<Moved>) {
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
        for p in r.opens.keys() {
            self.peers.wrote(&("f", *p), true);
        }
        self.on.insert(id, conn);
        c.phase = Phase::Running;
        c.tested_pos = r.acked_pos;
        c.test_due = true;
        // a head move the peer told and this side did not follow up: Head is owed here
        c.retest.extend(r.moved.iter().copied());
        let members: Vec<Unit> = r.members.keys().copied().collect();
        // what it brings to the connection changes no member, so `set_member` notes none of it
        osis_base::trace::note(|| format!("opens: {} taken on {conn:?}: members {:?}", rid_name(&id), r.members.iter().map(|(s, m)| (s, m.class, m.own, &m.via)).collect::<Vec<_>>()));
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
        // statements first: nothing else of the shared set goes before them
        let unstated: Vec<Tid> = self.records.get(&id).map(|r| r.unstated.iter().copied().collect()).unwrap_or_default();
        for p in unstated {
            self.state_open(ctx, conn, p);
        }
        if read || renamed {
            self.judge_record(ctx, id, moved);
        }
        if kept {
            self.drop_others(ctx, conn, id);
            if let Some(acked) = self.records.get(&id).map(|r| r.acked_pos) {
                self.tell_moved_since(conn, ctx, acked);
            }
        }
        self.find_all(ctx, conn);
    }

    fn request(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, m: Msg, moved: &mut Vec<Moved>) {
        let running = self.conns.get(&conn).is_some_and(|c| c.phase == Phase::Running);
        match m {
            Msg::Resume { nonce, tags, .. } => self.resume(ctx, conn, id, nonce, &tags, moved),
            Msg::NoRecord { .. } => {
                if self.conns.get(&conn).is_some_and(|c| c.phase == Phase::Waiting && !c.bind.dialer) {
                    // a Shared holds at least one item (spec/wire.md §11.2): one of code 0
                    ctx.wire.answer(conn, id, Msg::Shared { id, items: vec![SharedItem::code(Code::OK)], at: None });
                    self.run_unkept(ctx, conn, moved);
                } else {
                    ctx.wire.answer(conn, id, Msg::Error { id, code: Code::MALFORMED });
                }
            }
            // spec/sync-opens.md §4: a side keeping no shared set yet answers 14.
            Msg::Beacons { .. } | Msg::Offer { .. } if !running => ctx.wire.answer(conn, id, Msg::Error { id, code: Code::DECLINED }),
            Msg::Beacons { generation, base, f, lo, hi, gcs, more, .. } => self.beacons(ctx, conn, id, generation, base, f, (lo, hi), &gcs, more),
            Msg::Offer { items, .. } => self.offered(ctx, conn, id, items, moved),
            Msg::Head { unit_tid, .. } => self.head_answer(ctx, conn, id, &unit_tid),
            Msg::Wants { whole, items, .. } => self.wants(ctx, conn, id, whole, items),
            Msg::Found { items, .. } => {
                self.found(ctx, items);
                ctx.wire.answer(conn, id, Msg::Ok { id });
            }
            _ => {}
        }
    }

    /// Listener: a Resume (spec/sync-opens.md §3).
    fn resume(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, dnonce: [u8; 32], tags: &[([u8; 32], Option<RecordAt>)], moved: &mut Vec<Moved>) {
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
        let found = tags.iter().find_map(|(t, at)| mine.get(t).map(|x| (*x, *at)));
        // spec/sync-opens.md §6 Incarnations (of the record): a position the dialer was given
        // that is not of this record shows the record older than what the dialer was told: it
        // counts as lost, as one not held. The dialer writes the position it names: a dishonest
        // one costs only its own pair a first contact, which it could ask by listing nothing.
        let found = found.filter(|((rid, _), at)| at.is_none_or(|at| self.rec_pos(ctx, *rid).names(&at))).map(|(x, _)| x);
        let lnonce = random(ctx.holds.rng());
        let (rid, tag, at) = match found {
            Some((rid, r)) => (rid, Some(resumed_tag(&r, &bind.listener_key, &d, &l)), self.rec_pos(ctx, rid).peer),
            // On no match a new record, written before the answer goes.
            None => (self.new_record(ctx, *pair_key(&dnonce, &lnonce).expose(), named, true), None, None),
        };
        ctx.wire.answer(conn, id, Msg::Resumed { id, nonce: lnonce, tag, at });
        self.take(ctx, conn, rid, moved);
    }

    fn reply(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, m: Msg, moved: &mut Vec<Moved>) {
        let Some(req) = self.conns.get_mut(&conn).and_then(|c| c.reqs.remove(&id)) else { return };
        match (req, m) {
            (Req::Resume, Msg::Resumed { nonce, tag, at, .. }) => self.resumed(ctx, conn, nonce, tag, at, moved),
            (Req::Resume, _) => self.no_record(ctx, conn, moved),
            // the source's filter shows its new head's credentials when it moves: nothing to do
            (Req::NoRecord, _) => {}
            (Req::Beacons { generation }, m) => self.beacons_answered(ctx, conn, id, generation, &m),
            (Req::Offer, Msg::Shared { items, at, .. }) => {
                // the position a Hit's proof moved the peer's record to (spec/sync-opens.md §3
                // Record position)
                if let Some((rid, at)) = self.conns.get(&conn).and_then(|c| c.rec).zip(at) {
                    self.peer_gave(rid, at);
                }
                self.answered(ctx, conn, items, moved)
            }
            (Req::Offer, _) => self.answered(ctx, conn, Vec::new(), moved),
            // the answerer's word on its own head
            (Req::Head { p }, Msg::HeadReply { head, .. }) => {
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.heard.insert(p, head);
                    c.heard_new.insert(p);
                    self.heard_at.wrote(&p, true);
                    self.heard_points.insert(p);
                }
                self.hand_heard(ctx);
            }
            (Req::Head { p }, _) => {
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.heard_new.insert(p);
                }
            }
            (Req::Wants { upto: Some(upto) }, Msg::Ok { .. }) => self.told_wants(conn, upto),
            (Req::Wants { .. }, _) => {}
            (Req::Found { asks }, Msg::Ok { .. }) => self.asks_found(conn, &asks),
            (Req::Found { .. }, _) => {}
        }
    }

    /// The heads of P each connection's source last answered (`Conn::heard`), each once: a pure
    /// function of `heard_at`'s stamps. O(connections).
    fn heads_heard(&self, p: &Tid) -> Vec<osis_blob::WireHead> {
        osis_base::costs::count("opens: heads heard judged", 1);
        self.heard_at.read(p);
        let mut heads: Vec<osis_blob::WireHead> = Vec::new();
        for h in self.conns.values().filter_map(|c| c.heard.get(p)) {
            if !heads.contains(h) {
                heads.push(h.clone());
            }
        }
        heads
    }

    /// Hands the engine the heads heard of each P where they differ from those last handed
    /// (`heads_heard`, `handed`).
    fn hand_heard(&mut self, ctx: &mut Ctx) {
        let Some(mut table) = self.hearing.take() else { return };
        let due = table.due(self, |o, p| o.heard_points.contains(p) || o.handed.contains_key(p), |o, p| o.heads_heard(p), |o, p, v| o.handed.get(p).map_or(v.is_empty(), |h| h == v));
        for p in due {
            let heads = table.verdict(&p).unwrap_or_default();
            if heads.is_empty() {
                self.handed.remove(&p);
            } else {
                self.handed.insert(p, heads.clone());
            }
            ctx.holds.hear_heads(&p, heads);
        }
        self.hearing = Some(table);
    }

    /// Whether both sides state P open on `conn` (spec/sync-opens.md §4 Open: open at both
    /// sides; an open at one side answers nothing).
    fn is_open(&self, conn: ConnId, p: &Tid) -> bool {
        self.record_on(conn).is_some_and(|r| r.opens.contains_key(p) && r.peer_opens.contains_key(p))
    }

    /// Whether the peer on `conn` is answered Head of P (spec/sync-opens.md §4 What a request is
    /// answered): P open at both sides there, or its proofs or the public holding a role on P by the rosters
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
            Some(s) if self.answers_head(ctx, conn, p) => ctx.or_fail(ctx.store.head(&s)).flatten(),
            _ => None,
        };
        let reply = match head {
            Some(h) => Msg::HeadReply { id, head: h.wire() },
            None => Msg::Error { id, code: Code::UNKNOWN_UNIT },
        };
        ctx.wire.answer(conn, id, reply);
    }

    /// P's head here moved to another step key (its first included), or its head claim keys
    /// moved: each connection owed a HeadMoved of P is told (`tell_moved_on`). A connection with
    /// no record is told at the move alone.
    fn tell_moved(&mut self, ctx: &mut Ctx, p: Tid) {
        let conns: Vec<ConnId> = self.conns.iter().filter(|(_, c)| c.phase == Phase::Running).map(|(k, _)| *k).collect();
        for conn in conns {
            self.tell_moved_on(ctx, conn, p, true);
        }
    }

    /// Tells the peer on `conn` a HeadMoved of P where one is owed (spec/sync-opens.md §5
    /// HeadMoved): P's credentials here moved past the record's `acked_pos` (`moving`: at the move
    /// itself), a head is held, the peer is answered Head, and P is not served whole to it (no
    /// proven credential of the head here, or the peer states P closed: a peer holding no head may
    /// judge an outdated open whole, and one that stopped following P holds nothing to ask Head
    /// by); once per `changed_at` of P. Judged at the move, at a take, and as the open's verdict
    /// or the peer's statement moves. It tells nothing a Head there would not.
    fn tell_moved_on(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, moving: bool) {
        let Some(c) = self.conns.get(&conn).filter(|c| c.phase == Phase::Running) else { return };
        let at = self.changed.pos(&p);
        if !self.changed.at.get(&p).is_some_and(|(_, _, x)| x.head.is_some()) || c.told_moved.get(&p).is_some_and(|x| *x >= at) {
            return;
        }
        let rec = self.record_on(conn);
        if !moving && !rec.is_some_and(|r| r.acked_pos < at) {
            return;
        }
        if rec.is_some_and(|r| r.opens.get(&p).is_some_and(|o| o.whole.is_some()) && r.peer_opens.contains_key(&p)) || !self.answers_head(ctx, conn, &p) {
            return;
        }
        osis_base::costs::count("opens: HeadMoved sent", 1);
        if let Some(c) = self.conns.get_mut(&conn) {
            c.told_moved.insert(p, at);
        }
        ctx.wire.push(conn, Msg::HeadMoved { unit_tid: p });
    }

    /// A connection taking a record is told a HeadMoved of each P owed one (`tell_moved_on`): a
    /// head or claim key that moved while no connection held the record reaches a peer refused
    /// before (a holder removed and granted again), which has nothing of its own moving to ask
    /// Head again by.
    fn tell_moved_since(&mut self, conn: ConnId, ctx: &mut Ctx, acked: u64) {
        for p in self.changed.after(acked) {
            self.tell_moved_on(ctx, conn, p, false);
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
    fn resumed(&mut self, ctx: &mut Ctx, conn: ConnId, lnonce: [u8; 32], tag: Option<[u8; 32]>, at: Option<RecordAt>, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get(&conn) else { return };
        let Phase::Resuming { nonce, listed } = &c.phase else { return };
        let (bind, nonce) = (c.bind, *nonce);
        let (d, l) = (bind.own_challenge, bind.peer_challenge);
        // An absent or unexpected answer finds nothing.
        let found = tag.and_then(|t| listed.iter().find(|(_, r)| resumed_tag(r, &bind.listener_key, &d, &l) == t).map(|(id, _)| *id));
        let named = c.named.clone();
        let older = found.is_some_and(|rid| at.is_some_and(|at| !self.rec_pos(ctx, rid).names(&at)));
        match found {
            // spec/sync-opens.md §6 Incarnations (of the record): the listener was given a
            // position this record does not hold: it counts as lost, dropped with the connection,
            // so the pair's next connection is a first contact. The listener writes the position:
            // a dishonest one costs only its own pair a first contact (and a dial), which it could
            // force by answering no record
            Some(rid) if older => {
                osis_base::trace::note(|| format!("opens: record {rid:?} older than its peer was told: dropped"));
                self.drop_record(ctx, rid, conn);
                ctx.wire.close(conn, "record older than its peer was told");
            }
            Some(rid) => self.take(ctx, conn, rid, moved),
            None => {
                let rid = self.new_record(ctx, *pair_key(&nonce, &lnonce).expose(), named, true);
                self.take(ctx, conn, rid, moved);
            }
        }
    }

    fn push(&mut self, ctx: &mut Ctx, conn: ConnId, m: Msg, moved: &mut Vec<Moved>) {
        match m {
            Msg::HeadMoved { unit_tid } => self.head_moved(conn, unit_tid),
            Msg::Units { tid, kind, n, round, units, more, at } => self.units(ctx, conn, tid, kind, n, round, units, more, at, moved),
            _ => {}
        }
    }

    /// Follows what this node wants (spec/sync-opens.md §4 Wanted): a thing coming to be wanted
    /// takes a held-set log entry and is named on each connection up; one wanted no more leaves
    /// the log, is named so, and what a peer found of it goes. At the first look the store's
    /// found rows are read, those of things not wanted go, and so does each log entry of a
    /// thing wanted no more (the step that saw it go was lost).
    /// Invariant (convergence): a wanted thing's entry leaves the log only in the write that
    /// moves `unwanted_at` past every record's `wants_at`, so whatever is lost after it (the
    /// Wants naming it wanted no more, its answer, the step itself) each record told of it is
    /// named the wanted things whole at its next take (`tell_wants`). Both are this node's own.
    fn follow_wanted(&mut self, ctx: &mut Ctx) {
        let first = self.found.is_none();
        let mut gone: Vec<[u8; 32]> = Vec::new();
        if first {
            let rows = ctx.store.with_read(|t| Ok((t.found_rows()?, t.held_unwanted()?, t.held_keys()?)));
            let (rows, unwanted_at, keys) = self.ok(rows).unwrap_or_default();
            let mut found = BTreeMap::new();
            for (t, v) in rows {
                let chain: Vec<Tid> = v.as_chunks::<15>().0.iter().copied().map(Tid::from_bytes).collect();
                ctx.holds.set_found(t, Some(chain.clone()));
                found.insert(t, chain);
            }
            self.found = Some(found);
            self.unwanted_at = unwanted_at;
            self.log.end = self.log.end.max(unwanted_at);
            gone = keys.iter().filter_map(|k| wanted_address(k)).collect();
        }
        for (t, on) in ctx.holds.wanted_moved() {
            let addr = address_of(&t);
            if !on {
                let Some(pos) = self.wanted.remove(&t) else { continue };
                self.wanted_by.remove(&addr);
                self.wanted_log.remove(&(pos, t));
                self.unfind_wanted(ctx, t);
                gone.push(addr);
                continue;
            }
            gone.retain(|a| *a != addr);
            if self.wanted.contains_key(&t) {
                continue;
            }
            let Some(pos) = self.ok(ctx.store.with_tx(|x| x.held_note(&wanted_key(&addr), &[0; 32]))) else { continue };
            self.wanted.insert(t, pos);
            self.wanted_by.insert(addr, t);
            self.wanted_log.insert((pos, t));
            self.log.end = self.log.end.max(pos);
            // each agreed connection was told every earlier entry (`tell_wants`)
            self.name_wanted(ctx, addr, true);
        }
        for addr in gone {
            let Some(pos) = self.ok(ctx.store.with_tx(|x| x.held_unwant(&wanted_key(&addr)))) else { continue };
            self.unwanted_at = pos;
            self.log.end = self.log.end.max(pos);
            self.name_wanted(ctx, addr, false);
        }
        if first {
            let gone: Vec<Tid> = self.found.iter().flatten().map(|(t, _)| *t).filter(|t| !self.wanted.contains_key(t)).collect();
            for t in gone {
                self.unfind_wanted(ctx, t);
            }
        }
    }

    /// Names `addr` wanted, or wanted no more, on each agreed connection: its answer tells the
    /// record what this side wants up to the log's end now (answers come in order, so every
    /// Wants before it on the connection was answered).
    fn name_wanted(&mut self, ctx: &mut Ctx, addr: [u8; 32], on: bool) {
        let upto = Some(self.log.end);
        let conns: Vec<ConnId> = self.conns.keys().copied().filter(|c| self.agreed(*c)).collect();
        for c in conns {
            self.request_wants(ctx, c, false, vec![(addr, on)], upto);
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

    /// A Wants of `items` on `conn` (`whole`: in place of every address named before it), its
    /// answer telling the record what this side wants up to `upto`.
    fn request_wants(&mut self, ctx: &mut Ctx, conn: ConnId, whole: bool, items: Vec<([u8; 32], bool)>, upto: Option<u64>) {
        let id = ctx.wire.request(conn, Msg::Wants { id: 0, whole, items });
        if let Some(c) = self.conns.get_mut(&conn) {
            c.reqs.insert(id, Req::Wants { upto });
        }
    }

    /// The record on `conn` was told what this side wants up to `end` (a Wants answered: one
    /// lost with its connection is told again on the record's next).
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

    /// Tells `conn`'s record, as it is taken, what this node wants that it was not told
    /// (spec/sync-opens.md §4 Wanted), judged from the record's `wants_at` and the log: the things
    /// logged past it; or, where a wanted thing left the log past it (`unwanted_at`), every
    /// wanted thing, whole: the log keeps no entry of what left, so the peer may hold an ask of
    /// a thing wanted no more, and the whole naming is what ends it. O(those named).
    fn tell_wants(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(told) = self.record_on(conn).map(|r| r.wants_at) else { return };
        let whole = told < self.unwanted_at;
        let from = if whole { 0 } else { told };
        let items: Vec<([u8; 32], bool)> = self.wanted_log.range((from + 1, Tid::from_bytes([0; 15]))..).map(|(_, t)| (address_of(t), true)).collect();
        let mut pages: Vec<Vec<([u8; 32], bool)>> = items.chunks(MAX_UNITS).map(<[_]>::to_vec).collect();
        if whole && pages.is_empty() {
            pages.push(Vec::new());
        }
        let last = pages.len().saturating_sub(1);
        for (i, page) in pages.into_iter().enumerate() {
            let upto = (i == last).then_some(self.log.end);
            // the first page stands in place of what was named before; the rest add to it
            self.request_wants(ctx, conn, whole && i == 0, page, upto);
        }
    }

    /// The peer's Wants: each address wanted is an ask kept in the record and answered once an
    /// open covers its thing (spec/sync-opens.md §4 Asks); one wanted no more ends its ask, and
    /// a whole Wants ends every ask it does not name. The Wants is answered once its asks are
    /// kept; with no record, Error 14 (nothing kept).
    fn wants(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, whole: bool, items: Vec<([u8; 32], bool)>) {
        let Some(r) = self.conns.get(&conn).and_then(|c| c.rec).and_then(|rid| self.records.get_mut(&rid).map(|r| (rid, r))) else {
            ctx.wire.answer(conn, id, Msg::Error { id, code: Code::DECLINED });
            return;
        };
        let (rid, r) = r;
        if whole {
            let named: BTreeSet<[u8; 32]> = items.iter().filter(|(_, on)| *on).map(|(a, _)| *a).collect();
            let ended: Vec<[u8; 32]> = r.asks.iter().filter(|a| !named.contains(*a)).copied().collect();
            for a in &ended {
                r.asks.remove(a);
            }
            if r.kept {
                self.dirty.entry(rid).or_default().asks.extend(ended);
            }
        }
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
    /// its holder of is found by no Wants (spec/permissions.md §2.5 Granting to a thing); and the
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
            let covered = r.opens.keys().find(|p| n.stub_covering.contains(*p)).copied();
            let chain = ctx.holds.chain(&s.tid);
            let first = chain.last().copied().unwrap_or(s.tid);
            let Some(p) = covered.or_else(|| n.public.then_some(first)) else { continue };
            items.push((a, p, chain));
        }
        osis_base::costs::count("opens: wanted found", items.len() as u64);
        for page in items.chunks(MAX_UNITS) {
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

    /// The peer's head of P moved (spec/sync-opens.md §5 HeadMoved): the record of `conn` holds
    /// it for a P followed here, so Head is owed (`ask_head_where_due`) until asked and tested at
    /// (`moved_followed`), whatever becomes of this connection; P is tested now.
    fn head_moved(&mut self, conn: ConnId, p: Tid) {
        if !self.changed.at.contains_key(&p) {
            return;
        }
        let Some(c) = self.conns.get_mut(&conn) else { return };
        c.asked_head.remove(&p);
        c.retest.insert(p);
        c.test_due = true;
        let Some(rid) = c.rec else { return };
        let Some(r) = self.records.get_mut(&rid) else { return };
        if r.moved.insert(p) && r.kept {
            self.dirty(rid).moved.insert(p);
        }
    }

    /// The peer's head move of P leaves the record of `conn` (spec/sync-opens.md §5 HeadMoved)
    /// once a Head of P asked after it on this connection is answered and what this side tests
    /// at that head is tested: no Head of P unanswered, no test of P due, no Hit of P unanswered.
    /// A side that asks no Head of P (not followed, or kept in a blind store) keeps none.
    /// Invariant: while this side has not tested at the peer's head as told, the record says so;
    /// a head heard and lost with its connection before its claim keys were Hit is asked again.
    fn moved_followed(&mut self, conn: ConnId, p: Tid) {
        let Some(c) = self.conns.get(&conn) else { return };
        let Some(rid) = c.rec else { return };
        if !self.records.get(&rid).is_some_and(|r| r.moved.contains(&p)) {
            return;
        }
        let asks = self.admissible(&p).is_some_and(|a| a.own != SourceClass::Store);
        let answered = c.asked_head.contains_key(&p) && !c.heard_new.contains(&p) && !c.reqs.values().any(|r| matches!(r, Req::Head { p: q } if *q == p));
        let tested = !c.retest.contains(&p) && self.changed.pos(&p) <= c.tested_pos && !c.offer.iter().flatten().chain(c.hits.iter().map(|(_, x)| x)).any(|Sent::Hit { p: q, .. }| *q == p);
        if asks && !(answered && tested) {
            return;
        }
        let Some(r) = self.records.get_mut(&rid) else { return };
        r.moved.remove(&p);
        if r.kept {
            self.dirty(rid).moved.insert(p);
        }
    }


    // ---- finding units (§4) ----

    /// Finds the units of every open of `conn`'s record as it takes the record: one found names
    /// the held-set log's entries past its found position (spec/sync-opens.md §4 Changes), any
    /// other lists. Cost: O(opens), and the entries named or the units listed.
    fn find_all(&mut self, ctx: &mut Ctx, conn: ConnId) {
        self.tell_wants(ctx, conn);
        self.answer_asks(ctx, conn, None);
        let opens: Vec<(Tid, Option<u64>)> = self.record_on(conn).map(|r| r.opens.iter().map(|(p, o)| (*p, o.found.filter(|_| !o.relist))).collect()).unwrap_or_default();
        for (p, found) in opens {
            match found {
                Some(f) => self.name_past(ctx, conn, p, f),
                None => self.start_find(ctx, conn, p),
            }
        }
    }

    /// States within the found open of P on `conn` the held-set log's entries past `from`, each
    /// with this side's naming there now: its class, or gone where the peer names it there and
    /// this side does not. In log order; O(the entries past `from` touching P).
    fn name_past(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, from: u64) {
        let Some(r) = self.record_on(conn) else { return };
        let Some(level) = r.opens.get(&p).map(|o| o.level) else { return };
        let past = self.log.past(&p, from);
        osis_base::costs::count("opens: log entries named", past.len() as u64);
        osis_base::trace::note(|| format!("opens: naming within {p:?} the log past {from} to {}: {} entries", self.log.end, past.len()));
        let mut units: Page = past
            .into_iter()
            .filter_map(|s| {
                let name = s.name();
                let peer = r.said_of(&p, &name);
                match naming_of(self.naming.get(&s), &s, &p, level, peer) {
                    Some(c) => Some((name, Some(c))),
                    None => peer.map(|_| (name, None)),
                }
            })
            .collect();
        // Invariant: a unit statement the peer may hold with its answer unread is stated again
        // as it is now, gone included, whatever the log holds: a unit that left the sync set
        // since has no entry there, and the peer would share it alone.
        let named: BTreeSet<UnitName> = units.iter().map(|(n, _)| *n).collect();
        for name in r.unanswered.get(&p).into_iter().flatten().filter(|n| !named.contains(*n)).copied() {
            let s = ctx.store.unit_named(&name);
            let now = s.and_then(|s| naming_of(self.naming.get(&s), &s, &p, level, r.said_of(&p, &name)));
            units.push((name, now));
        }
        let end = self.log.end;
        if units.is_empty() {
            if self.conns.get(&conn).is_some_and(|c| c.pages.get(&p).is_none_or(|q| q.iter().all(|o| o.open.is_some()))) {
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
        let was = o.found.replace(pos);
        if r.kept {
            self.dirty(rid).opens.insert(p);
        }
        // a rise moves `unanswered` only for the units logged in between: work in proportion
        // to the units answered, not to those waiting under P
        match was {
            Some(w) => {
                for s in self.log.between(&p, w, pos) {
                    self.peers.wrote(&("f", p, s), true);
                }
            }
            None => self.peers.wrote(&("f", p), true),
        }
        if was.is_none() {
            self.pending.insert((rid, p));
            // found with pages still out: each is owed from here like any page of a found open
            let out: Vec<UnitName> = self.conns.get(&conn).and_then(|c| c.pages.get(&p)).into_iter().flatten().flat_map(|o| o.units.iter().map(|(n, _)| *n)).collect();
            self.names_unanswered(rid, p, out, true);
        }
    }

    /// The open of P in record `rid` is being listed: found nowhere, so nothing is shared
    /// within it until it is (`member_of`).
    fn unfound(&mut self, rid: RecordId, p: Tid) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        let Some(o) = r.opens.get_mut(&p).filter(|o| o.found.is_some() || o.relist) else { return };
        o.found = None;
        o.relist = false;
        if r.kept {
            self.dirty(rid).opens.insert(p);
        }
        self.peers.wrote(&("f", p), true);
        self.pending.insert((rid, p));
        self.answered_within(rid, &p);
    }

    /// The open of P in record `rid`, which no connection holds, is listed again at its next
    /// take; what it shares stands meanwhile.
    fn relist(&mut self, rid: RecordId, p: Tid) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        let Some(o) = r.opens.get_mut(&p).filter(|o| !o.relist) else { return };
        osis_base::trace::note(|| format!("opens: {p:?} of {} lists again at its next take", rid_name(&rid)));
        o.relist = true;
        if r.kept {
            self.dirty(rid).opens.insert(p);
        }
    }

    /// What the step left to judge: the opens whose `proven` moved, the memberships within the
    /// opens whose found state moved, then whether each open a member or the found state of
    /// which moved is served out; until none is left (an open served out closes, moving its
    /// members).
    fn settle_pending(&mut self, ctx: &mut Ctx, moved: &mut Vec<Moved>) {
        loop {
            if let Some((rid, p)) = self.rejudge.pop_first() {
                self.judge_open(ctx, rid, p, moved);
            } else if let Some((rid, p)) = self.pending.pop_first() {
                self.compute_in(ctx, rid, p, moved);
                self.serving.insert((rid, p));
            } else if let Some((rid, p)) = self.serving.pop_first() {
                if let Some(c) = self.conn_on(rid) {
                    self.served_out(ctx, c, p, moved);
                }
            } else {
                break;
            }
        }
    }

    /// Starts finding the units of the open of P on `conn` (spec/sync-opens.md §4 Listing): this
    /// side's size, then the thing units of the stubs P covers named; the side naming fewer lists
    /// once both sizes of the round are read. A peer's round this side has not answered is
    /// answered; else a round one past the highest sent or read begins. Cost: O(the units P
    /// covers here).
    /// Only within an open both sides state open: one this side alone holds lists nothing.
    fn start_find(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid) {
        if !self.is_open(conn, &p) {
            return;
        }
        let Some(l) = self.conns.get(&conn).map(|c| c.listing.get(&p).cloned().unwrap_or_default()) else { return };
        let round = if l.own.is_none() && l.peer.is_some() { l.round } else { l.round + 1 };
        self.size_at(ctx, conn, p, round);
    }

    /// The units P covers here that this side names within its open of P at `level`, each with
    /// its class: those a list names, the kept units held in the store class, and the stubs'
    /// thing units. The last two are named whichever side lists: a reader of a kept unit's
    /// thing holds it only once a store names it (spec/sync-set.md §2 Kept units at readers).
    fn listable(&self, p: &Tid, level: Level) -> (Page, Page, Page) {
        let (mut own, mut kept, mut stubs) = (Vec::new(), Vec::new(), Vec::new());
        for s in self.covered.get(p).into_iter().flatten() {
            match naming_of(self.naming.get(s), s, p, level, None) {
                Some(SourceClass::Stub) => stubs.push((s.name(), Some(SourceClass::Stub))),
                Some(SourceClass::Store) => kept.push((s.name(), Some(SourceClass::Store))),
                Some(c) => own.push((s.name(), Some(c))),
                None => {}
            }
        }
        (own, kept, stubs)
    }

    /// Sends this side's size of P's listing at `round` and names the stubs P covers there.
    fn size_at(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, round: u64) {
        let Some(level) = self.record_on(conn).and_then(|r| r.opens.get(&p)).map(|o| o.level) else { return };
        let (own, kept, stubs) = self.listable(&p, level);
        osis_base::costs::count("opens: units listed", (own.len() + kept.len()) as u64);
        let n = own.len() as u64;
        ctx.wire.push(conn, Msg::Units { tid: p, kind: UnitsKind::Size, n, round, units: Vec::new(), more: false, at: None });
        if !kept.is_empty() {
            self.send_names(ctx, conn, p, kept, None);
        }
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
        l.own = Some(n);
        l.start = start;
        l.found_at = None;
        l.awaits_list = None;
        l.reached = 0;
        l.seen.clear();
        self.maybe_list(ctx, conn, p);
    }

    /// Both sizes of P's round known: the side naming fewer (equal: the lower Hello challenge)
    /// lists, in one empty page if none.
    fn maybe_list(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Some(l) = c.listing.get_mut(&p) else { return };
        let (Some(n), Some(peer)) = (l.own, l.peer) else { return };
        let lists = n < peer || (n == peer && c.bind.lower());
        l.peer = None;
        l.own = None;
        let round = l.round;
        if !lists {
            l.awaits_list = Some(peer);
            return;
        }
        // Invariant: a page states this side's naming as it is in the step that sends it, so
        // the list is read from the naming now, never from the one the size counted: a unit
        // that left between the two would be stated named after its statement gone, and the
        // peer would share it alone.
        let Some(level) = self.record_on(conn).and_then(|r| r.opens.get(&p)).map(|o| o.level) else { return };
        let units = self.listable(&p, level).0;
        let mut chunks: Vec<Page> = units.chunks(MAX_UNITS).map(<[_]>::to_vec).collect();
        if chunks.is_empty() {
            chunks.push(Vec::new());
        }
        let k = chunks.len();
        for (i, page) in chunks.into_iter().enumerate() {
            let last = i + 1 == k;
            self.unit_page(ctx, conn, p, Some((round, !last)), Out { units: page, ends_list: last.then_some(round), ..Out::default() });
        }
    }

    /// Sends page `out` of P on `conn`: a list page (`list`: its round, and whether more
    /// follow) or a name page.
    /// Invariant: within a found open, a unit statement the peer may hold otherwise than this
    /// side knows is in the record's `unanswered`: each unit of the page is, from the step that
    /// states it (written before the page goes) until the answer to this side's latest page
    /// stating it there is read, so a connection lost in between leaves it owed as it is then,
    /// gone included. An open being listed owes its round instead: it stays unfound until the
    /// round is found, and the pages still out then are owed from that step (`set_found`).
    fn unit_page(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, list: Option<(u64, bool)>, out: Out) {
        let rid = self.conns.get(&conn).and_then(|c| c.rec);
        if let Some(rid) = rid
            && self.records.get(&rid).and_then(|r| r.opens.get(&p)).is_some_and(|o| o.found.is_some())
        {
            self.names_unanswered(rid, p, out.units.iter().map(|(n, _)| *n), true);
        }
        let at = rid.and_then(|rid| self.record_write(ctx, rid));
        let (kind, (round, more)) = (if list.is_some() { UnitsKind::List } else { UnitsKind::Name }, list.unwrap_or((0, false)));
        ctx.wire.push(conn, Msg::Units { tid: p, kind, n: 0, round, units: out.units.clone(), more, at });
        self.page_out(conn, p, out);
    }

    /// This side's statements of `names` within P in record `rid` are unanswered (`on`) or
    /// answered.
    fn names_unanswered(&mut self, rid: RecordId, p: Tid, names: impl IntoIterator<Item = UnitName>, on: bool) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        let kept = r.kept;
        let moved: Vec<UnitName> = names.into_iter().filter(|n| r.set_unanswered(p, *n, on)).collect();
        if kept {
            self.dirty(rid).unanswered.extend(moved.into_iter().map(|n| (p, n)));
        }
    }

    /// Nothing this side stated within P in record `rid` is owed any more: its open there
    /// closed, or a round states it whole.
    fn answered_within(&mut self, rid: RecordId, p: &Tid) {
        let names: Vec<UnitName> = self.records.get(&rid).and_then(|r| r.unanswered.get(p)).into_iter().flatten().copied().collect();
        self.names_unanswered(rid, *p, names, false);
    }

    /// Names `units` within the open of P on `conn` (each with this side's class, none: gone),
    /// the naming reaching held-set log position `upto` (none: within a listing).
    fn send_names(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, units: Page, upto: Option<u64>) {
        let chunks: Vec<Page> = units.chunks(MAX_UNITS).map(<[_]>::to_vec).collect();
        for page in chunks {
            self.unit_page(ctx, conn, p, None, Out { units: page, upto, ..Out::default() });
        }
    }

    /// States this side's open of P to `conn`'s peer (spec/sync-opens.md §3 Statements): its
    /// level, or closed; acknowledged by an empty answer.
    /// Invariant: an open the peer may hold otherwise than this side knows is in `unstated`. A
    /// statement the peer may have written with its answer unread is one, so what the peer holds
    /// is unknown from the step that states it (written before the statement goes) until the
    /// answer to this side's latest statement of P is read (`open_stated`): a connection lost in
    /// between leaves it owed, though the open returns to the one acknowledged before.
    fn state_open(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid) {
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        let Some(r) = self.records.get_mut(&rid) else { return };
        let l = r.open_level(&p);
        let known = r.stated.insert(p, Stated::Unknown) != Some(Stated::Unknown);
        r.unstated.insert(p);
        if known && r.kept {
            self.dirty(rid).stated.insert(p);
        }
        let at = self.record_write(ctx, rid);
        ctx.wire.push(conn, Msg::Units { tid: p, kind: UnitsKind::Open, n: open_code(l), round: 0, units: Vec::new(), more: false, at });
        self.page_out(conn, p, Out { open: Some(l), ..Out::default() });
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
        l.awaits_list = None;
        if let Some(c) = self.conns.get_mut(&conn) {
            c.answered += 1;
        }
        self.page_answered(ctx, conn, p, &Out::default(), moved);
    }

    /// The answer to page `out` of P on `conn` is read: the open is found at its round's start
    /// where it ended this side's list of the round under way, up to its `upto` where found
    /// already, and at the start of a round the peer listed once the pages naming up to it are
    /// answered.
    fn page_answered(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, out: &Out, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let l = c.listing.get(&p).cloned().unwrap_or_default();
        let rest_past = |x: u64| c.pages.get(&p).is_none_or(|q| q.iter().all(|o| o.open.is_some() || o.upto.is_some_and(|u| u > x)));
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
        match out.upto {
            Some(u) if found.is_some() => to = to.max(Some(u)),
            Some(u) => {
                if let Some(l) = self.conns.get_mut(&conn).and_then(|c| c.listing.get_mut(&p)) {
                    l.reached = l.reached.max(u);
                }
            }
            None => {}
        }
        if round_found {
            let reached = self.conns.get(&conn).and_then(|c| c.listing.get(&p)).map_or(0, |l| l.reached);
            to = to.max(Some(reached));
            self.round_found(ctx, conn, p, moved);
        }
        if let Some(x) = to {
            self.set_found(conn, p, x);
        }
        self.caught_up(conn, p);
    }

    /// The open of P on `conn`, found and with no page naming its units unanswered, is found to
    /// the held-set log's end: on a connection every change is named as it is logged, so what is
    /// logged since needs naming there no more.
    fn caught_up(&mut self, conn: ConnId, p: Tid) {
        let Some(c) = self.conns.get(&conn) else { return };
        if c.pages.get(&p).is_some_and(|q| q.iter().any(|o| o.open.is_none())) || c.listing.get(&p).is_some_and(|l| l.own.is_some() || l.found_at.is_some()) {
            return;
        }
        if self.record_on(conn).and_then(|r| r.opens.get(&p)).is_some_and(|o| o.found.is_some() && !o.relist) {
            self.set_found(conn, p, self.log.end);
        }
    }

    /// The round of P on `conn` is found: the peer's statements there are those of the round, so
    /// each it did not make goes (the peer, finding the same round, does alike).
    fn round_found(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, moved: &mut Vec<Moved>) {
        let Some(seen) = self.conns.get_mut(&conn).and_then(|c| c.listing.get_mut(&p)).map(|l| std::mem::take(&mut l.seen)) else { return };
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        let gone: Vec<UnitName> = self.records.get(&rid).and_then(|r| r.said.get(&p)).map(|m| m.keys().filter(|n| !seen.contains(*n)).copied().collect()).unwrap_or_default();
        for name in gone {
            self.said(ctx, rid, p, name, None, moved);
        }
    }

    /// The peer's statement of `name` within this side's open of P in record `rid` is now
    /// `class` (none: it names it there no more): kept where this side syncs the unit or it is
    /// an ask (spec/sync-opens.md §3), and the unit's membership computed again.
    fn said(&mut self, ctx: &mut Ctx, rid: RecordId, p: Tid, name: UnitName, class: Option<SourceClass>, moved: &mut Vec<Moved>) {
        let s = ctx.store.unit_named(&name).filter(|s| self.naming.contains_key(s));
        let class = class.filter(|c| s.is_some() || asked(&name, *c));
        let Some(r) = self.records.get_mut(&rid) else { return };
        if !r.opens.contains_key(&p) || !r.set_said(p, name, class, &self.said) {
            return;
        }
        osis_base::trace::note(|| format!("opens: the peer states {s:?} within {p:?}: {class:?}"));
        let kept = r.kept;
        let indexed = r.said_in.contains_key(&name);
        if kept {
            self.dirty(rid).said.insert((p, name));
        }
        self.said_index(name, rid, indexed);
        if let Some(s) = s {
            self.compute(ctx, rid, s, moved);
        }
    }

    /// A Units message within the peer's open of P (spec/sync-opens.md §3 Statements, §4 Finding
    /// units). An open statement is kept and answered; a size of a round past the highest here
    /// is answered by this side's size of it where P is open here (else once it opens), one of
    /// an earlier round ignored; each list or name page is kept, as the peer's statements where
    /// P is open here, and answered by one answer page of this side's naming of its units there.
    #[allow(clippy::too_many_arguments)]
    fn units(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, kind: UnitsKind, n: u64, round: u64, units: Vec<(osis_blob::UnitName, Option<SourceClass>)>, more: bool, at: Option<RecordAt>, moved: &mut Vec<Moved>) {
        if !self.agreed(conn) {
            return;
        }
        let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) else { return };
        // the sender's record position after the write its page rests on: its statement made,
        // or the page it answers written
        if let Some(at) = at {
            self.peer_gave(rid, at);
        }
        let level = self.records.get(&rid).and_then(|r| r.opens.get(&p)).map(|o| o.level);
        match kind {
            UnitsKind::Open => {
                let peer = match n {
                    1 => Some(Level::Sync),
                    2 => Some(Level::Read),
                    _ => None,
                };
                self.peer_open(ctx, rid, p, peer, moved);
                let at = self.record_write(ctx, rid);
                ctx.wire.push(conn, Msg::Units { tid: p, kind: UnitsKind::Answer, n: 0, round: 0, units: Vec::new(), more: false, at });
            }
            UnitsKind::Size => {
                let Some(c) = self.conns.get_mut(&conn) else { return };
                let l = c.listing.entry(p).or_default();
                if round < l.round || (round == l.round && l.own.is_none() && l.peer.is_none()) {
                    return;
                }
                // with no open here the round's statements go unkept: only its number counts, and
                // this side begins the next round once it opens (`start_find`)
                if level.is_none() {
                    (l.round, l.own, l.peer, l.awaits_list) = (round, None, None, None);
                    return;
                }
                // the peer's size of the round this side's size began answers it
                let answers = round == l.round && l.own.is_some();
                let new = round > l.round;
                if new {
                    l.round = round;
                    l.own = None;
                }
                l.peer = Some(n);
                if answers {
                    c.answered += 1;
                }
                if new && level.is_some() {
                    self.size_at(ctx, conn, p, round);
                } else {
                    self.maybe_list(ctx, conn, p);
                }
            }
            UnitsKind::List | UnitsKind::Name => {
                // a page of the list this side awaits, within the peer's size: an answer it owed
                if kind == UnitsKind::List
                    && more
                    && let Some(c) = self.conns.get_mut(&conn)
                    && let Some(l) = c.listing.get_mut(&p).filter(|l| l.round == round)
                    && let Some(left) = l.awaits_list.and_then(|left| left.checked_sub(units.len() as u64)).filter(|_| !units.is_empty())
                {
                    l.awaits_list = Some(left);
                    c.answered += 1;
                }
                let mut answer = Vec::new();
                for (name, class) in units.into_iter().filter(|_| level.is_some()) {
                    // a round under way here: the peer's statements of it
                    if class.is_some()
                        && self.records.get(&rid).and_then(|r| r.opens.get(&p)).is_some_and(|o| o.found.is_none())
                        && let Some(l) = self.conns.get_mut(&conn).and_then(|c| c.listing.get_mut(&p))
                    {
                        l.seen.insert(name);
                    }
                    self.said(ctx, rid, p, name, class, moved);
                    let Some((s, level)) = ctx.store.unit_named(&name).zip(level) else { continue };
                    if let Some(own) = naming_of(self.naming.get(&s), &s, &p, level, class) {
                        answer.push((name, Some(own)));
                    }
                }
                let at = self.record_write(ctx, rid);
                ctx.wire.push(conn, Msg::Units { tid: p, kind: UnitsKind::Answer, n: 0, round: 0, units: answer, more: false, at });
                // the peer's whole list of this round answered: found at this round's start once
                // this side's pages naming up to it are answered
                if level.is_some() && kind == UnitsKind::List && !more {
                    self.peer_listed(ctx, conn, p, round, moved);
                }
            }
            UnitsKind::Answer => {
                let Some(c) = self.conns.get_mut(&conn) else { return };
                let Some(page) = c.pages.get_mut(&p).and_then(VecDeque::pop_front) else {
                    return ctx.wire.close(conn, "Units answer to no page");
                };
                c.answered += 1;
                if let Some(l) = page.open {
                    // an answer to an earlier statement of P than the latest says nothing of
                    // what the peer holds once that one is written
                    if !c.pages.get(&p).is_some_and(|q| q.iter().any(|o| o.open.is_some())) {
                        self.open_stated(rid, p, l);
                    }
                    self.rise(conn);
                    return;
                }
                let theirs: BTreeMap<UnitName, SourceClass> = units.into_iter().filter_map(|(n, c)| Some((n, c?))).collect();
                let finding = self.records.get(&rid).and_then(|r| r.opens.get(&p)).is_some_and(|o| o.found.is_none());
                // answered, but a unit a later page out states again: the peer holds that one
                // once written, and its answer is still to come
                let later: BTreeSet<UnitName> = self.conns.get(&conn).and_then(|c| c.pages.get(&p)).into_iter().flatten().flat_map(|o| o.units.iter().map(|(n, _)| *n)).collect();
                self.names_unanswered(rid, p, page.units.iter().map(|(n, _)| *n).filter(|n| !later.contains(n)), false);
                for (name, _) in &page.units {
                    let name = *name;
                    let class = theirs.get(&name).copied();
                    if finding && class.is_some() && let Some(l) = self.conns.get_mut(&conn).and_then(|c| c.listing.get_mut(&p)) {
                        l.seen.insert(name);
                    }
                    self.said(ctx, rid, p, name, class, moved);
                }
                self.page_answered(ctx, conn, p, &page, moved);
            }
        }
    }

    /// Kept record `rid` makes a write the peer's copy of it rests on (the peer's statements
    /// written, a statement of this side's made, a proof a Hit added): its position moves, drawing
    /// a new incarnation at the first such write since this start, the one before kept
    /// (spec/sync-opens.md §3 Record position). The position after the write, for the message
    /// that tells the peer of it; none for a record kept nowhere (it never resumes).
    /// Invariant: the peer holds nothing of this record made at a write the record lacks, but
    /// holds a position past the record's: a statement of this side's the peer wrote and a
    /// restore here lost is then found at Resume as a record lost, like an acknowledgement lost
    /// so (§6 Incarnations).
    fn record_write(&mut self, ctx: &mut Ctx, rid: RecordId) -> Option<RecordAt> {
        let fresh = !self.drawn.contains(&rid);
        let r = self.records.get_mut(&rid).filter(|r| r.kept)?;
        if fresh {
            let inc = random(ctx.holds.rng());
            let count = r.pos.own.map_or(0, |o| o.count);
            if let Some(o) = r.pos.own.take() {
                r.pos.ends.push(o);
                let extra = r.pos.ends.len().saturating_sub(RECORD_INCARNATIONS_KEPT);
                r.pos.ends.drain(..extra);
            }
            r.pos.own = Some(RecordAt { inc, count });
            self.drawn.insert(rid);
        }
        let r = self.records.get_mut(&rid)?;
        let own = r.pos.own.as_mut()?;
        own.count += 1;
        let at = *own;
        self.dirty(rid).pos = true;
        Some(at)
    }

    /// The peer gave record `rid` its position `at`, in a statement or an answer
    /// (spec/sync-opens.md §3 Record position): the latest, named at the next Resume.
    fn peer_gave(&mut self, rid: RecordId, at: RecordAt) {
        let Some(r) = self.records.get_mut(&rid).filter(|r| r.kept && r.pos.peer != Some(at)) else { return };
        r.pos.peer = Some(at);
        self.dirty(rid).pos = true;
    }

    /// Record `rid`'s position: as memory holds it, else as its rows do.
    fn rec_pos(&mut self, ctx: &mut Ctx, rid: RecordId) -> RecPos {
        if let Some(r) = self.records.get(&rid) {
            return r.pos.clone();
        }
        let read = ctx.store.with_read(|t| records::pos(t, &rid));
        self.ok(read).unwrap_or_default()
    }

    /// The peer acknowledged this side's latest open statement of P (`l`, none closed).
    fn open_stated(&mut self, rid: RecordId, p: Tid, l: Option<Level>) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        let now = l.map(Stated::At);
        let was = match now {
            Some(x) => r.stated.insert(p, x),
            None => r.stated.remove(&p),
        };
        r.restate(p);
        if r.kept && was != now {
            self.dirty(rid).stated.insert(p);
        }
    }

    /// The peer's open statement of P in record `rid` is `l` (none: closed). Closed, its
    /// statements within P go; either way the units it names there are computed again.
    fn peer_open(&mut self, ctx: &mut Ctx, rid: RecordId, p: Tid, l: Option<Level>, moved: &mut Vec<Moved>) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        let was = match l {
            Some(l) => r.peer_opens.insert(p, l),
            None => r.peer_opens.remove(&p),
        };
        if was == l {
            return;
        }
        if r.kept {
            self.dirty(rid).peer_opens.insert(p);
        }
        self.peers.wrote(&("f", p), true);
        // the peer's verdict, never this side's: a close closes nothing here (spec/sync-opens.md
        // §3 Statements); it ends what the peer named there, and may make a HeadMoved owed
        if l.is_none() {
            let names = self.records.get(&rid).and_then(|r| r.said.get(&p)).map(|m| m.keys().copied().collect::<Vec<_>>()).unwrap_or_default();
            for name in names {
                self.said(ctx, rid, p, name, None, moved);
            }
            self.tell_moved_owed(ctx, rid, p);
        }
        // open at both sides now: this side's units there are listed where not found
        if was.is_none()
            && let Some(c) = self.conn_on(rid).filter(|c| self.agreed(*c))
            && self.records.get(&rid).and_then(|r| r.opens.get(&p)).is_some_and(|o| o.found.is_none())
        {
            self.start_find(ctx, c, p);
        }
        self.compute_in(ctx, rid, p, moved);
    }

    // ---- the shared set (§4) ----

    /// Member S of record `rid` as this side's naming and the peer's statements make it
    /// (spec/sync-opens.md §4 The shared set): shared within each P where this side's open of P
    /// stands and names S, and the peer's open of P stands and its statement names S, the two
    /// classes fitting S's kind. A thing unit either side names in the stub class within P is
    /// a stub at both there (spec/sync-opens.md §4 Source); the member's classes are those of the
    /// opens naming it in no stub class where there are any, and it is shared within those.
    fn member_of(&self, rid: RecordId, s: &Unit) -> Option<Member> {
        let r = self.records.get(&rid)?;
        let n = self.naming.get(s)?;
        let name = s.name();
        // the opens naming it in no stub class, with their classes; those naming it as a stub
        let (mut wide, mut stub) = ((BTreeSet::new(), None), BTreeSet::new());
        for p in r.said_in.get(&name)? {
            let (Some(o), Some(c)) = (r.opens.get(p).filter(|o| o.found.is_some()), r.said_of(p, &name)) else { continue };
            if !r.peer_opens.contains_key(p) || !fits(s, c) {
                continue;
            }
            let Some(own) = naming_of(Some(n), s, p, o.level, Some(c)).filter(|own| fits(s, *own)) else { continue };
            if c == SourceClass::Stub || own == SourceClass::Stub {
                stub.insert(*p);
            } else {
                wide.0.insert(*p);
                wide.1 = Some((c, own));
            }
        }
        let (via, (class, own)) = match wide {
            (via, Some(pair)) => (via, pair),
            _ if !stub.is_empty() => (stub, (SourceClass::Stub, SourceClass::Stub)),
            _ => return None,
        };
        let (by, outdated) = derive(&r.opens, &via, s, (class, own))?;
        Some(Member { class, own, by, outdated, via })
    }

    /// Computes member S of record `rid` again.
    fn compute(&mut self, ctx: &mut Ctx, rid: RecordId, s: Unit, moved: &mut Vec<Moved>) {
        let _ = ctx;
        let m = self.member_of(rid, &s);
        self.set_member(rid, s, m, false, moved);
    }

    /// Computes again, in record `rid`, each unit the peer names within P and each member
    /// shared within P.
    fn compute_in(&mut self, ctx: &mut Ctx, rid: RecordId, p: Tid, moved: &mut Vec<Moved>) {
        let Some(r) = self.records.get(&rid) else { return };
        let mut units: BTreeSet<Unit> = r.members.iter().filter(|(_, m)| m.via.contains(&p)).map(|(s, _)| *s).collect();
        units.extend(r.said.get(&p).into_iter().flat_map(|m| m.keys()).filter_map(|n| ctx.store.unit_named(n)));
        for s in units {
            self.compute(ctx, rid, s, moved);
        }
    }

    /// Member S of record `rid` becomes `now` (none: not shared): the modules hear the change
    /// (spec/sync-opens.md §6): on the connection holding the record a member joining, leaving
    /// (`gone`: this node holds S no more, so nothing of where it stood is kept) or changing its
    /// classes (it leaves and joins again) or whether it is outdated; with no connection, a member that goes, or whose position says
    /// nothing any more, is `Gone`.
    fn set_member(&mut self, rid: RecordId, s: Unit, now: Option<Member>, gone: bool, moved: &mut Vec<Moved>) {
        let conn = self.conn_on(rid);
        let Some(r) = self.records.get_mut(&rid) else { return };
        let old = r.members.get(&s).cloned();
        if old == now {
            return;
        }
        let kept = r.kept;
        // served out is judged again wherever a member of the open moved (`settle_pending`)
        if conn.is_some() {
            let via = old.iter().chain(&now).flat_map(|m| m.via.iter().copied());
            self.serving.extend(via.map(|p| (rid, p)));
        }
        let Some(src) = (if kept { Some(Source::Record(rid)) } else { conn.map(Source::Conn) }) else { return };
        osis_base::trace::note(|| format!("opens: member {s:?} of {} on {conn:?}: {:?} -> {:?}", rid_name(&rid), old.as_ref().map(|m| (m.class, m.own, &m.outdated, &m.via)), now.as_ref().map(|m| (m.class, m.own, &m.outdated, &m.via))));
        match &now {
            Some(m) => drop(r.members.insert(s, m.clone())),
            None => drop(r.members.remove(&s)),
        }
        if kept {
            self.dirty(rid).members.insert(s);
        }
        self.peers.wrote(&s, true);
        match (old, now) {
            (None, Some(_)) => {
                self.hold(s, rid, Some(src));
                match conn {
                    Some(c) => self.joined(c, s, moved),
                    // the modules learn it at the record's next take
                    None => self.untold(rid),
                }
            }
            (Some(m), None) => {
                self.hold(s, rid, None);
                self.record_members.wrote(&(src, s), false);
                match conn {
                    Some(c) => self.left_conn(c, s, &m, if gone { Leaving::Forgot } else { Leaving::Kept }, moved),
                    None if kept => moved.push(Moved::Gone(rid, s)),
                    None => {}
                }
            }
            // its classes moving: where it stood is judged by the class it was listed under
            // (streams' `stands_under`, spec/sync-opens.md §6 Of the class) at its join
            (Some(a), Some(b)) if (a.class, a.own) != (b.class, b.own) => match conn {
                Some(c) => {
                    self.left_conn(c, s, &a, Leaving::Kept, moved);
                    self.joined(c, s, moved);
                }
                None => {
                    self.member_changed(rid, &s);
                    self.untold(rid);
                }
            },
            (Some(a), Some(b)) => {
                self.member_changed(rid, &s);
                // outdated, what it is served moving (a proof added, a mark moved): told as a
                // change of outdated (spec/sync-streams.md §4 Outdated members)
                if let Some(c) = conn.filter(|_| a.outdated != b.outdated) {
                    moved.push(Moved::Outdated(c, s));
                }
            }
            (None, None) => {}
        }
    }

    /// Kept record `rid`, no connection holding it, gained a member or one changed: the modules
    /// learn its members at its next take (`Moved::Taken`).
    fn untold(&mut self, rid: RecordId) {
        if let Some(r) = self.records.get_mut(&rid) {
            r.told = false;
        }
    }

    /// S became a member on `conn`.
    fn joined(&mut self, conn: ConnId, s: Unit, moved: &mut Vec<Moved>) {
        if let Some(c) = self.conns.get_mut(&conn) {
            c.reported.opened(s);
            c.served.remove(&s);
        }
        self.member_moved(conn, &s, true);
        moved.push(Moved::Joined(conn, s));
    }

    /// Member S (was `m`) left `conn`, `how`.
    fn left_conn(&mut self, conn: ConnId, s: Unit, m: &Member, how: Leaving, moved: &mut Vec<Moved>) {
        let Some(src) = self.source_of(conn) else { return };
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let at = LeftAt { src, reported: c.reported.get(&s).map(|(p, _)| *p), outdated: m.outdated.is_some(), how };
        c.reported.forget(&s);
        c.served.remove(&s);
        self.reports.wrote(&conn, true);
        self.member_stamps.wrote(&(conn, s), false);
        self.record_members.wrote(&(src, s), false);
        moved.push(Moved::Left(conn, s, at));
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
        let adds = if whole { None } else { Some(self.shown_beacons(&ids, &rr, Some(rid))).filter(|b| b.len() as u64 <= room) };
        let whole = adds.is_none();
        let beacons = match adds {
            Some(b) => b,
            None => {
                let all: Vec<Tid> = self.changed.at.keys().copied().collect();
                self.shown_beacons(&all, &rr, None)
            }
        };
        let Some(r) = self.records.get_mut(&rid) else { return };
        let f = if whole { filter_width(beacons.len()).clamp(MIN_FILTER_WIDTH, MAX_FILTER_WIDTH) } else { r.own.shape.f };
        let mut values: Vec<u64> = beacons.iter().map(|b| beacon_value(b, f)).collect();
        values.sort_unstable();
        let generation = r.own.generation + 1;
        let base = if whole { None } else { Some(r.own.acked) };
        // a whole generation shows no change (spec/sync-opens.md §5 Filter): the sharing points
        // changed since the last one acknowledged go as additions after it, and its own
        // acknowledgement reaches none of them: `acked_pos` passes a change only once the peer
        // holds its additions, so those lost with the connection go again on the next
        let after = (whole && r.own.acked != 0).then(|| self.changed.after(r.own.acked_reach)).filter(|a| !a.is_empty());
        let reach = if after.is_some() { r.own.acked_reach } else { self.changed.end };
        if after.is_some() {
            osis_base::costs::count("opens: additions after a whole filter", 1);
        }
        r.own.generation = generation;
        r.own.shape.f = f;
        if whole {
            r.own.shape.whole = values.len() as u64;
            r.own.shape.added = 0;
        } else {
            r.own.shape.added += values.len() as u64;
        }
        r.own.sent_reach = reach;
        self.dirty(rid).core = true;
        let Some(c) = self.conns.get_mut(&conn) else { return };
        c.first = false;
        c.whole_next = false;
        c.adds.clear();
        c.adds.extend(after.into_iter().flatten());
        let mut ids = BTreeSet::new();
        for p in pages(&values, f, REPLY_BUDGET / 2) {
            let id = ctx.wire.request(conn, Msg::Beacons { id: 0, generation, base, f, lo: p.lo, hi: p.hi, gcs: p.gcs, more: p.more });
            ids.insert(id);
            c.reqs.insert(id, Req::Beacons { generation });
        }
        c.gen_out = Some(GenOut { generation, pages: ids, refused: false, base_missing: false });
    }

    /// The beacons of the credentials `ids` show (spec/sync-opens.md §5 Beacon); with `rid`,
    /// those not in its `proven` alone (§5 Filter: additions).
    fn shown_beacons(&mut self, ids: &[Tid], r: &[u8; 32], rid: Option<RecordId>) -> Vec<[u8; 32]> {
        let mut beacons = Vec::new();
        for s in ids {
            if let Some(adm) = self.admissible(s) {
                let proven: BTreeSet<Credential> = rid.and_then(|x| self.records.get(&x)).and_then(|x| x.proven.get(s)).into_iter().flatten().map(|x| x.by).collect();
                for sh in adm.shows.iter().filter(|x| !proven.contains(&x.credential())) {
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
        ctx.wire.answer(conn, id, Msg::Shared { id, items: vec![SharedItem::code(code)], at: None });
        if more {
            return;
        }
        let Some(p) = c.peer_gen.take() else { return };
        if !p.held_base {
            c.base_missed = true;
            return;
        }
        let values = p.values;
        // its new entries: a credential tested and refused before may be shown now (a claim
        // written since), so the units they name are tested again. Additions are new entries
        // each, a value an entry held already has among them (that Hit refused, a false positive
        // then); a whole one has none (spec/sync-opens.md §5 Filter: what changed follows it as
        // additions).
        let fresh: Vec<u64> = if p.base.is_some() { values.iter().collect() } else { Vec::new() };
        let whole_arrived = p.base.is_none();
        // the generation's row: its run, as the filter's own coding (`encode_gcs`) of its values
        let row = values.gcs().to_vec();
        let none = values.is_empty();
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
        // Invariant: every tested credential the peer's filter shows and `proven` lacks is
        // tested against it. A whole generation answering additions on a base this record
        // lacks (restored from before them, or kept for a connection only) holds entries no
        // arrival here tested and has no new entry of its own: it is tested whole, from no
        // position, lowered in the write that stores it (spec/sync-opens.md §5 Testing).
        let test_whole = whole_arrived && std::mem::take(&mut c.base_missed);
        if test_whole {
            c.tested_pos = 0;
        }
        let rec = c.rec;
        if let Some(rid) = rec {
            let d = self.dirty(rid);
            d.core = true;
            // additions bringing no entry write no row (an idle take's: a row per connection
            // otherwise, read at every later take)
            match &mut d.filter {
                _ if !whole && none => {}
                Some((_, gens)) if !whole => gens.push((p.generation, row)),
                f => *f = Some((whole, vec![(p.generation, row)])),
            }
        }
        if let Some(rid) = rec.filter(|_| test_whole) {
            self.set_acked(rid, 0);
        }
        if whole_arrived {
            self.index_tested(conn);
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
        self.index_tested(conn);
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Some(ix) = c.tested_ix.as_ref() else { return };
        let named: BTreeSet<Tid> = fresh.iter().flat_map(|v| ix.named(*v, f)).collect();
        c.retest.extend(named.iter().copied());
        let Some(rid) = c.rec else { return };
        // a proven credential the peer shows anew: the peer's copy of the proof went (it stopped
        // holding it, or following P), so this side's goes too and it is Hit again
        // (spec/sync-opens.md §5 Testing); a false positive costs one Hit
        let fresh: BTreeSet<u64> = fresh.iter().copied().collect();
        let mut again = Vec::new();
        for p in named {
            let Some(adm) = self.admissible(&p) else { continue };
            let Some(proven) = self.records.get(&rid).and_then(|r| r.proven.get(&p)) else { continue };
            again.extend(adm.tests.iter().filter(|t| proven.iter().any(|x| x.by == t.credential()) && fresh.contains(&beacon_value(&beacon_of(&t.matched(), &p, &rr), f))).map(|t| (p, t.credential())));
        }
        if let Some(c) = self.conns.get_mut(&conn) {
            c.again.extend(again);
        }
    }

    /// Builds `conn`'s tested beacons (`Conn::tested_ix`) where none are: every S this side
    /// syncs, one beacon per tested credential. Built at a whole generation's arrival (O(its
    /// units), as the filter itself), then kept by each test of P.
    fn index_tested(&mut self, conn: ConnId) {
        let Some(rr) = self.record_on(conn).map(|r| r.r) else { return };
        if !self.conns.get(&conn).is_some_and(|c| c.tested_ix.is_none()) {
            return;
        }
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

    // ---- testing and Offer (§5) ----

    /// What this node may open P by now (spec/sync-opens.md §4 Admissible): P followed here, and
    /// its credentials.
    fn admissible(&self, s: &Tid) -> Option<Adm> {
        let creds = self.changed.at.get(s).map(|(_, _, c)| c.clone())?;
        let own = crate::types::class_of(creds.holding?);
        Some(Adm { own, shows: creds.shows.clone(), tests: creds.tests.clone(), step: creds.step.clone(), head: creds.head, heads: creds.heads.clone(), read_head: creds.read_head.clone() })
    }

    /// Tests the pending sharing points against the peer's latest filter and sends one Offer
    /// (spec/sync-opens.md §5 Testing): at most one Offer unanswered. Each tested credential not
    /// in the record's `proven` is Hit where the filter may show it, whatever is open; where no
    /// Hit of P goes and its open here is whole at no level, Head is asked.
    fn test(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(c) = self.conns.get(&conn) else { return };
        if c.phase != Phase::Running || c.offer.is_some() {
            return;
        }
        // the Hits the last test left over go first
        if !c.hits.is_empty() {
            return self.offer_hits(ctx, conn);
        }
        if !c.test_due {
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
        let mut items: VecDeque<(OfferItem, Sent)> = VecDeque::new();
        let mut heads = Vec::new();
        let mut judged = Vec::new();
        for p in pending {
            judged.push(p);
            let Some(adm) = self.admissible(&p) else { continue };
            let again: BTreeSet<Credential> = self.conns.get(&conn).map(|c| c.again.range((p, Credential::SyncProof([0; 32]))..).take_while(|(q, _)| *q == p).map(|(_, x)| *x).collect()).unwrap_or_default();
            let proven: BTreeSet<Credential> = self.record_on(conn).and_then(|r| r.proven.get(&p)).into_iter().flatten().map(|x| x.by).filter(|x| !again.contains(x)).collect();
            let mut hit_again = BTreeSet::new();
            // everything it tests proven already: nothing to Hit, no beacon to compute
            if again.is_empty() && adm.tests.iter().all(|t| proven.contains(&t.credential())) {
                heads.push(p);
                continue;
            }
            self.work.tested += 1;
            let before = items.len();
            let mut bs = Vec::with_capacity(adm.tests.len());
            for t in &adm.tests {
                let m = t.matched();
                let b = beacon_of(&m, &p, &rr);
                self.work.beacons += 1;
                bs.push(b);
                if proven.contains(&t.credential()) || !pf.values.contains(beacon_value(&b, pf.f)) {
                    continue;
                }
                let h = bind.hit(&m, &p, &b);
                let level = t.level();
                let item = match t {
                    Tested::ClaimKey { key, .. } => OfferItem::Hit { hit: h, sig: Some(bind.sign(key, &p)), level },
                    Tested::Proof(..) | Tested::Read(_) => OfferItem::Hit { hit: h, sig: None, level },
                };
                // every credential the filter shows goes, strongest first: an entry may be a
                // false positive, which the peer refuses
                items.push_back((item, Sent::Hit { p, cred: Box::new(t.clone()), beacon: b }));
                hit_again.insert(t.credential());
            }
            // a proof the peer shows anew that goes unhit here (no longer tested) leaves
            let gone: Vec<Credential> = again.difference(&hit_again).copied().collect();
            if !gone.is_empty() {
                self.unprove(rid, p, |x| gone.contains(&x.by));
                self.rejudge.insert((rid, p));
                if let Some(c) = self.conns.get_mut(&conn) {
                    for x in gone {
                        c.again.remove(&(p, x));
                    }
                }
            }
            tested.push((p, bs));
            if items.len() == before {
                heads.push(p);
            }
        }
        for p in heads {
            self.ask_head_where_due(ctx, conn, p);
        }
        let Some(c) = self.conns.get_mut(&conn) else { return };
        for p in &judged {
            c.retest.remove(p);
        }
        for (p, bs) in tested {
            if let Some(ix) = c.tested_ix.as_mut() {
                ix.set(p, bs);
            }
        }
        c.tested_pos = end;
        c.test_due = false;
        c.hits = items;
        if c.hits.is_empty() {
            self.rise(conn);
        } else {
            self.offer_hits(ctx, conn);
        }
        for p in judged {
            self.moved_followed(conn, p);
        }
    }

    /// Sends the next Offer of `conn`'s Hits to send (`Conn::hits`), as many as one carries.
    fn offer_hits(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let n = c.hits.len().min(MAX_OFFER_ITEMS);
        let (items, sent): (Vec<OfferItem>, Vec<Sent>) = c.hits.drain(..n).unzip();
        let id = ctx.wire.request(conn, Msg::Offer { id: 0, items });
        c.reqs.insert(id, Req::Offer);
        c.offer = Some(sent);
    }

    /// Asks the peer on `conn` Head of P where its tests of P are answered and its open of P
    /// toward it stands whole at no level, it tests a claim key of P or holds no head of P, or
    /// the record holds the peer's head move of P (spec/sync-opens.md §5 Testing); not for P
    /// kept in a blind store.
    fn ask_head_where_due(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid) {
        if !self.admissible(&p).is_some_and(|a| a.own != SourceClass::Store) {
            return;
        }
        // holding no head, it judges by the heads Head answers give (spec/sync-opens.md §4 One
        // open rule), and claim keys are computed at the peer's head: those it asks whatever its
        // open. An open standing outdated asks. Else (the peer proved nothing of P, and for all
        // this side knows its head would open nothing more) it asks only a peer that told it its
        // head moved: asking any other would name P to it.
        let headless = self.admissible(&p).is_some_and(|a| a.head.is_none() || a.tests.iter().any(|t| matches!(t, Tested::ClaimKey { .. })));
        if !headless && !self.record_on(conn).is_some_and(|r| r.moved.contains(&p) || r.opens.get(&p).is_some_and(|o| o.whole.is_none())) {
            return;
        }
        self.ask_head(ctx, conn, p);
    }

    /// The peer's answers to this side's Offer (spec/sync-opens.md §5 Opening): a valid tag or
    /// signature adds the credential to `proven` while this side still holds it; a refusal takes
    /// it out.
    fn answered(&mut self, ctx: &mut Ctx, conn: ConnId, items: Vec<SharedItem>, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Some(sent) = c.offer.take() else { return };
        let Some(rid) = c.rec else { return };
        let bind = c.bind;
        let mut points = BTreeSet::new();
        for (i, x) in sent.into_iter().enumerate() {
            let a = items.get(i).cloned().unwrap_or(SharedItem::code(Code::DECLINED));
            let Sent::Hit { p, cred, beacon } = x;
            points.insert(p);
            let by = cred.credential();
            let (bound, holder) = match cred.as_ref() {
                Tested::ClaimKey { sync, holder, .. } => (Some(*sync), *holder),
                Tested::Proof(..) | Tested::Read(_) => (None, None),
            };
            let proof = Proof { by, bound, shown: false, holder };
            if let Some(c) = self.conns.get_mut(&conn) {
                c.again.remove(&(p, by));
            }
            // The tag: computable only with the credential and P, by the replier's side.
            let ok = a.code == Code::OK && a.tag == Some(bind.peer_tag(&cred.matched(), &p, &beacon)) && a.level == cred.level() && replier_proved(&bind, &p, &cred, &a);
            if !ok {
                self.unprove(rid, p, |x| x.by == by);
                continue;
            }
            // still held: judged at once (a credential gone meanwhile leaves at the judgement)
            self.prove(rid, p, proof);
        }
        for p in &points {
            self.judge_open(ctx, rid, *p, moved);
        }
        // answered: Head is asked where the answers left no open whole (a headless side whose
        // Hits opened P whole has the claims it needs; one they opened nothing by asks), or the
        // peer told its head moved
        let owed: BTreeSet<Tid> = self.conns.get(&conn).into_iter().flat_map(|c| c.hits.iter().map(|(_, Sent::Hit { p, .. })| *p)).collect();
        for p in points {
            if !owed.contains(&p) && !self.record_on(conn).is_some_and(|r| !r.moved.contains(&p) && r.opens.get(&p).is_some_and(|o| o.whole.is_some())) {
                self.ask_head_where_due(ctx, conn, p);
            }
            self.moved_followed(conn, p);
        }
        self.rise(conn);
        if let Some(c) = self.conns.get_mut(&conn) {
            c.test_due = true;
        }
    }

    /// The peer's Offer (spec/sync-opens.md §5 Opening): a Hit that is one of this side's shown
    /// credentials its filter to this peer shows, carrying its proof, adds it to `proven`; the
    /// session learns of the open before the answer goes.
    fn offered(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, items: Vec<OfferItem>, moved: &mut Vec<Moved>) {
        if items.iter().any(|i| matches!(i, OfferItem::Hit { .. })) {
            self.index_all(conn);
        }
        let mut answers = Vec::with_capacity(items.len());
        let mut points = BTreeSet::new();
        let mut added = false;
        for item in items {
            let a = match item {
                OfferItem::Hit { hit: h, sig, level } => {
                    let (a, acc) = self.accept_hit(ctx, conn, &h, sig.as_ref(), level);
                    if let Some((p, new)) = acc {
                        points.insert(p);
                        added |= new;
                    }
                    a
                }
                // taken only for S shared here (spec/sync-opens.md §4 What a request is
                // answered); else 14, as for a unit not synced here
                OfferItem::Deposit(d) if ctx.store.unit_named(&d.unit).is_none_or(|s| self.member(conn, &s).is_none()) => SharedItem::code(Code::DECLINED),
                OfferItem::Deposit(d) => SharedItem::code(ctx.holds.deposit(&d)),
            };
            answers.push(a);
        }
        let mut at = None;
        if let Some(rid) = self.conns.get(&conn).and_then(|c| c.rec) {
            for p in points {
                self.judge_open(ctx, rid, p, moved);
            }
            // spec/sync-opens.md §3 Record position: a proof a Hit added is a write the peer's
            // copy of the proof rests on, so the position counts it and the answer carries it: a
            // record restored from before it is then found lost (the tester would hold a proof
            // this side lacks, and nothing shows it anew)
            if added {
                at = self.record_write(ctx, rid);
            }
        }
        ctx.wire.answer(conn, id, Msg::Shared { id, items: answers, at });
    }

    /// A Hit (spec/sync-opens.md §5 Opening); `level`: the level the peer declared in it.
    /// Accepted, the sharing point whose `proven` holds its credential, and whether it was added.
    fn accept_hit(&mut self, ctx: &mut Ctx, conn: ConnId, hit: &[u8; 32], sig: Option<&osis_crypto::Signature>, level: Level) -> (SharedItem, Option<(Tid, bool)>) {
        let _ = ctx;
        let refuse = (SharedItem::code(Code::DECLINED), None);
        let Some(c) = self.conns.get(&conn) else { return refuse };
        let Some(rid) = c.rec else { return refuse };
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
        // A proof's Hit is keyed by the proof; a claim's carries an open signature by it, and its
        // answer one by this side's head's sync key (spec/sync-opens.md §5 Proof).
        let answer_sig = match &shown {
            Shown::Proof(..) | Shown::Read(_) => None,
            Shown::ClaimKey(k) => {
                let Some(step) = adm.step.as_ref().filter(|_| sig.is_some_and(|g| bind.peer_signed(k, &p, g))) else { return refuse };
                Some(bind.sign(step, &p))
            }
        };
        let bound = answer_sig.is_some().then_some(adm.head).flatten();
        let new = self.prove(rid, p, Proof { by: shown.credential(), bound, shown: true, holder: None });
        (SharedItem { code: Code::OK, tag: Some(bind.tag(shown.matched(), &p, &beacon)), sig: answer_sig, level }, Some((p, new)))
    }

    // ---- opens as a verdict (§4, §6) ----

    /// `x` enters P's `proven` in record `rid` (idempotent: crossed Hits of one credential add it
    /// once); the caller judges the open. Whether it was added.
    fn prove(&mut self, rid: RecordId, p: Tid, mut x: Proof) -> bool {
        if !matches!(x.by, Credential::ClaimKey(_)) {
            x.shown = false;
        }
        let Some(r) = self.records.get_mut(&rid) else { return false };
        let new = r.proven.entry(p).or_default().insert(x);
        if new {
            self.proven_moved(rid, p);
        }
        new
    }

    /// The proofs of P in record `rid` that `gone` picks leave `proven`; the caller judges the
    /// open.
    fn unprove(&mut self, rid: RecordId, p: Tid, gone: impl Fn(&Proof) -> bool) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        let Some(set) = r.proven.get_mut(&p) else { return };
        let n = set.len();
        set.retain(|x| !gone(x));
        if set.len() != n {
            self.proven_moved(rid, p);
        }
    }

    /// Record `rid`'s `proven` of P moved: written at `flush`, and the record judged at each
    /// change of P while it holds any (`held_points`). With none, `served` goes too.
    fn proven_moved(&mut self, rid: RecordId, p: Tid) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        let any = r.proven.get(&p).is_some_and(|x| !x.is_empty());
        if !any {
            r.proven.remove(&p);
            r.served.remove(&p);
        }
        if r.kept {
            self.dirty(rid).proven.insert(p);
        }
        self.hold_point(p, rid, any);
    }

    /// The service of an open whose proven credentials held here are `held` (spec/sync-opens.md
    /// §6 Service): the union of each one's superseding entries, the entries carrying its claim
    /// keys, and the service mark over both.
    fn service(ctx: &mut Ctx, p: &Tid, held: &BTreeSet<Proof>) -> Service {
        let mut at = BTreeSet::new();
        let mut marks = BTreeSet::new();
        let mut claims = BTreeSet::new();
        for x in held {
            let o = ctx.holds.outdated(p, &x.by, x.bound);
            if let Some(e) = o.at {
                at.insert(e);
                marks.insert(o.mark);
            }
            if let Credential::ClaimKey(k) = x.by {
                claims.insert(k);
            }
        }
        let mut h = osis_base::hash::Hasher::new();
        for (r, e) in &at {
            h.update(&[u8::from(*r == Role::Read)]).update(&e.n().to_le_bytes()).update(e.nonce());
        }
        for m in &marks {
            h.update(b"m").update(m);
        }
        for k in &claims {
            h.update(b"c").update(k);
        }
        Service { at: at.into_iter().collect(), claims: claims.into_iter().collect(), mark: h.finalize() }
    }

    /// Judges the open of P in record `rid` (spec/sync-opens.md §4 One open rule, §6), whether or
    /// not a connection holds the record, and makes the record agree: proofs no longer held leave
    /// `proven`; the open is at read while a held read proof is proven, at sync while any held
    /// credential is, closed otherwise or while served out; each level whole while a held proven
    /// credential of it or above is of the head here, else served the union of what supersedes
    /// the proven epochs. Opened, closed, risen or fallen (its units listed again) or served
    /// otherwise, it is stated and its members computed again; a HeadMoved owed goes.
    fn judge_open(&mut self, ctx: &mut Ctx, rid: RecordId, p: Tid, moved: &mut Vec<Moved>) {
        let Some(r) = self.records.get(&rid) else { return };
        let proven = r.proven.get(&p).cloned().unwrap_or_default();
        let was = r.opens.get(&p).cloned();
        if proven.is_empty() && was.is_none() {
            return;
        }
        self.work.rejudged += 1;
        osis_base::costs::count("opens: opens judged", 1);
        let adm = self.admissible(&p);
        let held: BTreeSet<Proof> = match &adm {
            Some(a) => proven.iter().filter(|x| a.holds(x) || (matches!(x.by, Credential::ClaimKey(_)) && !x.shown && ctx.holds.holds_claimant(&p, x.holder))).copied().collect(),
            None => BTreeSet::new(),
        };
        if held != proven {
            self.unprove(rid, p, |x| !held.contains(x));
        }
        let now = adm.filter(|_| !held.is_empty()).map(|adm| {
            let level = if held.iter().any(|x| matches!(x.by, Credential::ReadProof(_))) { Level::Read } else { Level::Sync };
            let mut heads: Vec<&Proof> = held.iter().filter(|x| proof_of_head(&adm, x)).collect();
            heads.sort_by_key(|x| match x.by {
                Credential::ReadProof(_) => 0,
                Credential::SyncProof(_) => 1,
                Credential::ClaimKey(_) => 2,
            });
            let whole = heads.first().map(|x| x.by);
            let read_whole = heads.iter().any(|x| matches!(x.by, Credential::ReadProof(_)));
            let all_whole = whole.is_some() && (level == Level::Sync || read_whole);
            let service = if all_whole { Service::default() } else { Self::service(ctx, &p, &held) };
            Open { level, whole, read_whole, service, found: None, relist: false }
        });
        // served out (§6): no proven credential of the head, served at the mark now, and no thing
        // the peer proved holding a role on P
        let now = now.filter(|o| {
            if o.whole.is_some() || self.records.get(&rid).and_then(|r| r.served.get(&p)) != Some(&o.service.mark) {
                return true;
            }
            let proven = match self.conn_on(rid).and_then(|c| self.conns.get(&c)) {
                Some(c) => c.proven.clone(),
                None => Proven { named: self.records.get(&rid).map(|r| r.named.clone()).unwrap_or_default(), copies: Default::default() },
            };
            let role = ctx.holds.holds_role(&p, &proven);
            if !role {
                osis_base::trace::note(|| format!("opens: {p:?} in {rid:?} served out"));
            }
            role
        });
        match (was, now) {
            (None, None) => {}
            (Some(_), None) => self.close_open(ctx, rid, p, moved),
            (None, Some(o)) => self.set_open(ctx, rid, p, o, moved),
            (Some(w), Some(mut o)) => {
                if w.same_verdict(&o) {
                    self.tell_moved_owed(ctx, rid, p);
                    return;
                }
                // a level moved: its units are listed again (spec/sync-opens.md §4 Listing)
                if w.level == o.level {
                    o.found = w.found;
                    o.relist = w.relist;
                }
                self.set_open(ctx, rid, p, o, moved);
            }
        }
        self.tell_moved_owed(ctx, rid, p);
        // what it serves may already have gone out (an open with no outdated member)
        if let Some(c) = self.conn_on(rid) {
            self.served_out(ctx, c, p, moved);
        }
    }

    /// A HeadMoved of P owed on the connection holding record `rid` goes (`tell_moved_on`).
    fn tell_moved_owed(&mut self, ctx: &mut Ctx, rid: RecordId, p: Tid) {
        if let Some(c) = self.conn_on(rid) {
            self.tell_moved_on(ctx, c, p, false);
        }
    }

    /// The open of P in record `rid` becomes `o`: stated where its level moved, listed where it
    /// is new or its level moved (once the peer states P open), its members computed again.
    fn set_open(&mut self, ctx: &mut Ctx, rid: RecordId, p: Tid, o: Open, moved: &mut Vec<Moved>) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        let level = r.opens.get(&p).map(|x| x.level);
        let list = o.found.is_none() && level != Some(o.level);
        r.opens.insert(p, o.clone());
        if level.is_none() {
            self.opened.wrote(&(rid, p), true);
        }
        r.restate(p);
        if r.kept {
            self.dirty(rid).opens.insert(p);
        }
        if o.found.is_none() {
            self.answered_within(rid, &p);
        }
        self.peers.wrote(&("f", p), true);
        let conn = self.conn_on(rid).filter(|c| self.agreed(*c));
        if level != Some(o.level)
            && let Some(c) = conn
        {
            self.state_open(ctx, c, p);
        }
        if list {
            if let Some(c) = conn {
                self.start_find(ctx, c, p);
            } else if let Some(r) = self.records.get_mut(&rid)
                && let Some(x) = r.opens.get_mut(&p)
            {
                x.relist = true;
            }
        }
        self.compute_in(ctx, rid, p, moved);
        if level.is_none()
            && let Some(c) = conn
        {
            self.answer_asks(ctx, c, None);
        }
    }

    /// Closes the open of P in record `rid` (nothing proven held, P followed no more, or served
    /// out): stated closed, the peer's statements there go, and the units it named there are
    /// computed again. What is proven stays: a mark moving reopens it.
    fn close_open(&mut self, ctx: &mut Ctx, rid: RecordId, p: Tid, moved: &mut Vec<Moved>) {
        let Some(r) = self.records.get_mut(&rid) else { return };
        if r.opens.remove(&p).is_none() {
            return;
        }
        self.opened.wrote(&(rid, p), true);
        r.restate(p);
        let kept = r.kept;
        if kept {
            self.dirty(rid).opens.insert(p);
        }
        self.peers.wrote(&("f", p), true);
        let conn = self.conn_on(rid).filter(|c| self.agreed(*c));
        if let Some(c) = conn {
            if let Some(k) = self.conns.get_mut(&c) {
                k.listing.entry(p).or_default().abandon();
            }
            self.state_open(ctx, c, p);
        }
        // the peer drops this side's unit statements there as it reads the close
        self.answered_within(rid, &p);
        let members: Vec<Unit> = self.records.get(&rid).map(|r| r.members.iter().filter(|(_, m)| m.via.contains(&p)).map(|(s, _)| *s).collect()).unwrap_or_default();
        let names = self.records.get_mut(&rid).map(|r| r.clear_said(&p, &self.said)).unwrap_or_default();
        for name in &names {
            if kept {
                self.dirty(rid).said.insert((p, *name));
            }
            if self.records.get(&rid).is_some_and(|r| !r.said_in.contains_key(name)) {
                self.said_index(*name, rid, false);
            }
        }
        for s in members {
            self.compute(ctx, rid, s, moved);
        }
    }

    /// Streams says member S on `conn` was served everything its service of `mark` serves: each
    /// outdated open it is shared within may be served out.
    fn served(&mut self, ctx: &mut Ctx, conn: ConnId, s: Unit, mark: [u8; 32], moved: &mut Vec<Moved>) {
        let Some(via) = self.member(conn, &s).map(|m| m.via.clone()) else { return };
        let Some(c) = self.conns.get_mut(&conn) else { return };
        c.served.insert(s, mark);
        for p in via {
            self.served_out(ctx, conn, p, moved);
        }
    }

    /// `served` of P on `conn`'s record takes the open's service mark once each outdated member
    /// shared within it was served out at the service it has now, with no listing of it under way
    /// (spec/sync-opens.md §6 `served`); the open is then judged (served out where no thing the
    /// peer proved holds a role on P). A function of the open, its members and what streams
    /// reported of each: judged as any of them moves (`judge_open`, `served`, `settle_pending`).
    fn served_out(&mut self, ctx: &mut Ctx, conn: ConnId, p: Tid, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get(&conn) else { return };
        let Some(rid) = c.rec else { return };
        let Some(r) = self.records.get(&rid) else { return };
        let Some(o) = r.opens.get(&p).filter(|o| o.found.is_some() && o.whole.is_none()) else { return };
        if r.served.get(&p) == Some(&o.service.mark) || !r.members.iter().filter(|(_, m)| m.via.contains(&p)).all(|(s, m)| m.outdated.as_ref().is_none_or(|o| c.served.get(s) == Some(&o.mark))) {
            return;
        }
        let mark = o.service.mark;
        if let Some(r) = self.records.get_mut(&rid) {
            r.served.insert(p, mark);
            if r.kept {
                self.dirty(rid).proven.insert(p);
            }
        }
        self.judge_open(ctx, rid, p, moved);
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
        if c.offer.is_some() || !c.hits.is_empty() {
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
fn replier_proved(bind: &Bind, s: &Tid, cred: &Tested, a: &SharedItem) -> bool {
    match cred {
        Tested::Proof(..) | Tested::Read(_) => true,
        Tested::ClaimKey { sync, .. } => a.sig.as_ref().is_some_and(|sig| bind.peer_signed(sync, s, sig)),
    }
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

/// The held-set log row of a wanted thing: its address under a kind byte no unit name has.
fn wanted_key(addr: &[u8; 32]) -> [u8; 33] {
    let mut k = [2; 33];
    k[1..].copy_from_slice(addr);
    k
}

/// The address of a held-set log row that is a wanted thing's (`wanted_key`).
fn wanted_address(key: &[u8]) -> Option<[u8; 32]> {
    match key.split_first() {
        Some((2, addr)) => addr.try_into().ok(),
        _ => None,
    }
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

/// Whether a peer whose proofs name `claims` may hold `s` (`Engine::may_hold`), judged on its
/// proofs: a refusal says it may; a store failure says so too and goes to `failed`, which fails
/// the caller (no `Result` crosses `Opens::wait_for`'s judge).
fn may_hold(engine: &mut osis_engine::Engine, claims: &[osis_store::Claim], copies: &osis_blob::Certificates, s: &Unit, failed: &mut Option<crate::types::Error>) -> bool {
    use crate::types::FromEngine;
    match engine.proven(claims, copies).and_then(|p| engine.may_hold(s, &p)).isolate() {
        Ok(v) => v.unwrap_or(true),
        Err(e) => {
            failed.get_or_insert(e);
            true
        }
    }
}

/// A record as a trace line names it: its id's first bytes.
fn rid_name(r: &RecordId) -> String {
    r[..3].iter().map(|b| format!("{b:02x}")).collect()
}
