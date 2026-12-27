//! Whom a peer is served as, and what the two sides share (spec/sync-opens.md §2-§6).
//!
//! **Principle:** a peer is served a thing as the roster held here gives the actors it proved on this
//! connection. Two facts decide it, kept apart so each change costs what it moves: the actors a peer is
//! served as (`Conn::actors`, from the key actors it proved), and the actors each unit is named to (`Naming::to`,
//! from its thing's roster). Nothing here walks a grant: the engine answers (`Holds`).
//!
//! - `share`: what this side names, statements, finding, and the shared set computed from the two sides'.
//! - `show`: the write that ended a role, the grants that give one, and passing on an end of this node's own.
//!
//! A connection **runs** its shared set once the peer's proofs are in and its record is agreed. Until then nothing is
//! served on it and no statement is made: what the peer sends waits (`hold`), so a reconnect takes back nothing.
//!
//! Durable, per peer (`records`): how far the peer was told (`told`, a position of the held-set log), the
//! actors it was then, the shared set, and the statements not answered.

pub mod holds;
mod positions;
mod records;
mod share;
pub(crate) mod show;

pub use holds::{Due, Holds, Naming, NodeHolds};
pub use positions::{Positions, Reported};

use crate::session::{Incoming, Proven, Sessions};
use crate::store::{Source, Store};
use crate::types::{ConnId, Cursor, Cx, Position, RecordId, Result, SourceClass, Unit, UnitName};
use osis_base::memo::Stamps;
use osis_base::Tid;
use osis_blob::UnitKind;
use osis_engine::sync::Roles;
use osis_crypto::NodeRng;
use osis_crypto::kdf::{connection_order, pair_key, resume_tag, resumed_tag};
use osis_proto::limits::{MAX_MESSAGE, MAX_RESUME_TAGS, NO_RECORD_ID, WINDOW};
use osis_proto::{Code, Id, Msg, RecordAt};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// A unit shared with a peer: each side's class (spec/sync-opens.md §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    /// The peer's.
    pub class: SourceClass,
    pub own: SourceClass,
}

/// A change of what a connection shares: the driver hands each to every module that follows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moved {
    /// S came to be shared on `conn`.
    Joined(ConnId, Unit),
    /// S is shared no more on `conn`.
    Left(ConnId, Unit, LeftAt),
    /// S, shared with the source on that connection, on none now, comes to count there, or to count no more
    /// (`Opens::counts`).
    Counts(Option<ConnId>, Source, Unit),
    /// S of kept record R, which no connection holds, is shared no more: what is kept of S for that source
    /// goes.
    Gone(RecordId, Unit),
    /// Kept record R is `conn`'s: what it shares is, each standing where the record holds it. `true`: the
    /// modules have not followed it since this start.
    Taken(ConnId, RecordId, bool),
    /// `conn` let kept record R go.
    Released(ConnId, RecordId),
}

/// Where a peer stood on a unit as it left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeftAt {
    /// Where its rows live.
    pub src: Source,
    pub reported: Option<Position>,
    /// This node holds it no more: nothing of where it stood is kept, else it is while the connection lasts.
    pub forgot: bool,
}

impl Moved {
    pub fn conn(&self) -> Option<ConnId> {
        match self {
            Moved::Joined(c, _) | Moved::Left(c, ..) | Moved::Taken(c, ..) | Moved::Released(c, _) => Some(*c),
            Moved::Counts(c, ..) => *c,
            Moved::Gone(..) => None,
        }
    }
}

/// One connection as opens binds to it (spec/wire.md §11.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bind {
    /// This side dialed.
    pub dialer: bool,
    pub own_challenge: [u8; 32],
    pub peer_challenge: [u8; 32],
    pub listener_key: [u8; 32],
    /// The route rank, the same at both ends.
    pub rank: u8,
}

impl Bind {
    /// The dialer's challenge, then the listener's.
    fn challenges(&self) -> (&[u8; 32], &[u8; 32]) {
        if self.dialer { (&self.own_challenge, &self.peer_challenge) } else { (&self.peer_challenge, &self.own_challenge) }
    }

    /// This connection's place among those of one pair (spec/sync-opens.md §1): the smaller stays.
    fn pair_order(&self, r: &[u8; 32]) -> (u8, [u8; 32]) {
        let (d, l) = self.challenges();
        (self.rank, connection_order(r, d, l))
    }
}

/// How opens reaches a connection.
pub trait Wire {
    /// The connection's binding and the peer's signed proofs, once they are in.
    fn bind(&self, c: ConnId) -> Option<(Bind, Proven)>;
    fn request(&mut self, c: ConnId, m: Msg) -> Id;
    fn answer(&mut self, c: ConnId, to: Id, m: Msg);
    /// Pushes, never held back.
    fn push(&mut self, c: ConnId, m: Msg);
    fn close(&mut self, c: ConnId, why: &'static str);
}

/// What a step gives opens besides its own state.
pub struct Ctx<'a> {
    pub holds: &'a mut dyn Holds,
    pub wire: &'a mut dyn Wire,
    pub store: &'a mut Store,
}

/// Earlier incarnations of a record's position kept (spec/wire.md §2 `RECORD_INCARNATIONS_KEPT`).
const RECORD_INCARNATIONS_KEPT: usize = 8;

/// A record's position (spec/sync-opens.md §5): this side's, the incarnations before it with the count each
/// ended at, oldest first, and the latest the peer gave.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct RecPos {
    own: Option<RecordAt>,
    ends: Vec<RecordAt>,
    peer: Option<RecordAt>,
}

impl RecPos {
    /// Whether `at` is a position this record had: one given at a write a restore lost is past its count, or
    /// of an incarnation it never drew.
    fn names(&self, at: &RecordAt) -> bool {
        self.own.iter().chain(&self.ends).any(|x| x.inc == at.inc && at.count <= x.count)
    }
}

/// What is kept of a peer (spec/sync-opens.md §5). One not `kept` serves a connection on which either side
/// proved no node thing, and goes with it.
#[derive(Clone, Debug, Default)]
struct Record {
    r: [u8; 32],
    node: Option<Tid>,
    kept: bool,
    /// What the two share was found, so each change alone is stated.
    found: bool,
    /// The held-set log position up to which the peer was told, and the actors it was served as then.
    told: u64,
    actors: Roles,
    members: BTreeMap<Unit, Member>,
    /// Those that count for nothing (spec/sync-opens.md §4 Answering): the permissions units this side names only
    /// because the peer did, or beside a wanted thing. They go with the connection.
    asides: BTreeSet<Unit>,
    /// Names stated, or owed as gone, whose answer was not read: what the peer holds of each is unknown.
    owing: BTreeSet<UnitName>,
    /// Per permissions unit, as what this side last stated it.
    open: BTreeMap<Unit, SourceClass>,
    /// The units the peer last stated it keeps in a blind store, or wants, or names open, whatever this node
    /// makes of it: what a reader holds a kept unit for may come before it reads the thing, and a permissions unit
    /// is named to whoever names it.
    asks: BTreeSet<UnitName>,
    /// Per thing the peer refused, a digest of the grants it was last shown.
    shown: BTreeMap<Tid, [u8; 32]>,
    pos: RecPos,
    /// The modules follow what it shares.
    followed: bool,
}

/// Where a connection stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    /// The dialer's Resume is out: its nonce, and the records it listed.
    Resuming { nonce: [u8; 32], listed: Vec<(RecordId, [u8; 32])> },
    /// No record agreed yet.
    Waiting,
    /// The record agreed, taken once the peer's proofs are in.
    Agreed(RecordId),
    Running,
}

#[derive(Clone, Debug)]
struct Conn {
    bind: Bind,
    proven: osis_engine::sync::Proved,
    node: Option<Tid>,
    phase: Phase,
    rec: Option<RecordId>,
    /// The actors the peer is served as, each with the most it gets by one.
    actors: Roles,
    /// What waits until the connection runs, and its size.
    held: VecDeque<Incoming>,
    held_bytes: usize,
    share: share::Sharing,
    show: show::Shows,
    reported: Positions,
    /// The connection of the same pair that stays in place of this one.
    lost_to: Option<ConnId>,
    /// The peer answered a request of streams: what it states as it runs came before.
    stated: bool,
}

impl Conn {
    fn runs(&self) -> bool {
        self.phase == Phase::Running && self.lost_to.is_none()
    }
}

#[derive(Clone, Debug)]
pub struct Opens {
    /// The records in memory: each a connection holds, and each sharing something.
    records: BTreeMap<RecordId, Record>,
    dirty: BTreeMap<RecordId, records::Dirty>,
    /// A local fault this step met: it fails the step.
    fault: Option<crate::types::Error>,
    budget: u64,
    conns: BTreeMap<ConnId, Conn>,
    /// The connection holding each record.
    on: BTreeMap<RecordId, ConnId>,
    set: share::Set,
    pass: show::Passing,
    /// Other records of a pair one connection took: they go at `flush`.
    dropped: BTreeSet<RecordId>,
    /// Records whose position drew its incarnation since this start.
    drawn: BTreeSet<RecordId>,
    unloaded: Vec<RecordId>,
    started: bool,
    /// The things whose kept unit this node holds as their reader, and those to look at (`founding`).
    founded: BTreeSet<Tid>,
    founds_due: BTreeSet<Tid>,
    /// The records in memory whose peer asks for a unit of each address (`Record::asks`).
    askers: BTreeMap<[u8; 32], BTreeSet<RecordId>>,
    stamps: Read,
}

/// What other modules' judgements read, stamped as it moves.
#[derive(Clone, Debug)]
struct Read {
    /// Per connection as its reported positions move.
    reports: Stamps,
    /// Per unit as whom is waited for on it may move; `"conns"` as a connection comes to run or stops.
    peers: Stamps,
    /// Per (connection, unit), and per (source, unit), as the member comes, changes or goes.
    members: Stamps,
    record_members: Stamps,
    /// Per source as a connection takes or lets go its record, or its proofs come in or lapse.
    connected: Stamps,
    /// Per unit as the records sharing it move; fed with each (unit, source) that comes or changes class.
    sources: Stamps,
    /// The records in memory sharing each unit.
    held: BTreeMap<Unit, BTreeSet<RecordId>>,
}

impl Default for Opens {
    fn default() -> Opens {
        Opens {
            records: BTreeMap::new(),
            dirty: BTreeMap::new(),
            fault: None,
            budget: osis_store::RECORD_BUDGET,
            conns: BTreeMap::new(),
            on: BTreeMap::new(),
            set: share::Set::default(),
            pass: show::Passing::default(),
            dropped: BTreeSet::new(),
            drawn: BTreeSet::new(),
            unloaded: Vec::new(),
            started: false,
            founded: BTreeSet::new(),
            founds_due: BTreeSet::new(),
            askers: BTreeMap::new(),
            stamps: Read {
                reports: Stamps::named("opens: reports"),
                peers: Stamps::named("opens: peers"),
                members: Stamps::named("opens: members"),
                record_members: Stamps::named("opens: record members"),
                connected: Stamps::named("opens: connected"),
                sources: Stamps::named("opens: sources"),
                held: BTreeMap::new(),
            },
        }
    }
}

impl crate::store::Members for BTreeMap<Unit, Member> {
    fn has(&self, s: &Unit) -> bool {
        self.contains_key(s)
    }
    fn is_empty(&self) -> bool {
        BTreeMap::is_empty(self)
    }
}

static NO_MEMBERS: BTreeMap<Unit, Member> = BTreeMap::new();

fn random<const N: usize>(rng: &mut dyn NodeRng) -> [u8; N] {
    let mut b = [0u8; N];
    rng.fill_bytes(&mut b);
    b
}

impl Opens {
    // ---- the driver's ----

    /// `f` over this node's engine, sessions and store.
    pub fn live<T>(&mut self, cx: &mut Cx, sessions: &mut Sessions, fx: &mut holds::Fx, f: impl FnOnce(&mut Opens, &mut Ctx) -> T) -> T {
        let mut store = cx.store.clone();
        f(self, &mut Ctx { holds: &mut NodeHolds { cx, fx }, wire: sessions, store: &mut store })
    }

    /// Whether `m` waits until `conn` runs: everything the shared set or a proof decides the answer of.
    /// What the proofs themselves are made of never does.
    pub fn holds_back(&self, conn: ConnId, m: &Incoming) -> bool {
        let proves = match m {
            Incoming::Proved => true,
            Incoming::Request(_, m) => matches!(m, Msg::Resume { .. } | Msg::NoRecord { .. }),
            Incoming::Reply(_, _, m) => matches!(m, Msg::Resumed { .. } | Msg::Error { .. } | Msg::Ok { .. }),
            Incoming::Push(_) => false,
        };
        !proves && self.conns.get(&conn).is_some_and(|c| c.lost_to.is_none() && (c.phase != Phase::Running || !c.held.is_empty()))
    }

    /// Keeps `m` until `conn` runs (`released`), within what a peer may have in flight unanswered.
    pub fn hold(&mut self, wire: &mut dyn Wire, conn: ConnId, m: Incoming) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let size = match &m {
            Incoming::Request(_, m) | Incoming::Reply(_, _, m) | Incoming::Push(m) => m.encode().len(),
            Incoming::Proved => 0,
        };
        c.held_bytes += size;
        c.held.push_back(m);
        if c.held_bytes > WINDOW + 2 * MAX_MESSAGE {
            wire.close(conn, "too much sent before its proofs");
        }
    }

    /// The next message held for `conn`, once it runs.
    pub fn released(&mut self, conn: ConnId) -> Option<Incoming> {
        let c = self.conns.get_mut(&conn).filter(|c| c.runs())?;
        let m = c.held.pop_front();
        if c.held.is_empty() {
            c.held_bytes = 0;
        }
        m
    }

    /// The connections a held message waits on that run now.
    pub fn releasing(&self) -> Vec<ConnId> {
        self.conns.iter().filter(|(_, c)| !c.held.is_empty() && c.runs()).map(|(c, _)| *c).collect()
    }

    /// Takes one message for opens.
    pub fn message(&mut self, ctx: &mut Ctx, conn: ConnId, m: Incoming, moved: &mut Vec<Moved>) {
        if self.conns.get(&conn).is_some_and(|c| c.lost_to.is_some()) {
            return;
        }
        match m {
            Incoming::Proved => self.proved(ctx, conn, moved),
            Incoming::Request(id, Msg::Resume { nonce, tags, .. }) => self.resume(ctx, conn, id, nonce, &tags),
            Incoming::Request(id, Msg::NoRecord { .. }) => match self.conns.get(&conn).is_some_and(|c| c.phase == Phase::Waiting && !c.bind.dialer) {
                true => {
                    ctx.wire.answer(conn, id, Msg::Ok { id });
                    self.unkept(ctx, conn);
                }
                false => ctx.wire.answer(conn, id, Msg::Error { id, code: Code::MALFORMED }),
            },
            Incoming::Request(id, _) => ctx.wire.answer(conn, id, Msg::Error { id, code: Code::UNSUPPORTED }),
            Incoming::Reply(_, _, Msg::Resumed { nonce, tag, at, .. }) => self.resumed(ctx, conn, nonce, tag, at),
            Incoming::Reply(..) => {
                // an Error to the Resume: no record
                if matches!(self.conns.get(&conn).map(|c| &c.phase), Some(Phase::Resuming { .. })) {
                    self.no_record(ctx, conn);
                }
            }
            Incoming::Push(Msg::Units { kind, n, round, units, more, at }) => self.units(ctx, conn, share::Page { kind, n, round, units, more, at }, moved),
            Incoming::Push(Msg::Ended { address, shown }) => self.told_ended(ctx, conn, &address, &shown),
            Incoming::Push(Msg::Show { address, shown }) => self.told_shown(ctx, &address, &shown),
            Incoming::Push(_) => {}
        }
        self.run(ctx, moved);
    }

    /// Brings everything here up to date with the node: whether something moved.
    pub fn settle(&mut self, ctx: &mut Ctx, moved: &mut Vec<Moved>) -> Result<bool> {
        self.start(ctx, moved)?;
        let any = self.follow(ctx, moved);
        self.run(ctx, moved);
        match self.fault.take() {
            Some(e) => Err(e),
            None => Ok(any || !moved.is_empty()),
        }
    }

    /// Takes what moved of what the node holds. Whether anything did.
    fn follow(&mut self, ctx: &mut Ctx, moved: &mut Vec<Moved>) -> bool {
        let due = ctx.holds.due();
        for conn in &due.peers {
            self.served_as(ctx, *conn, moved);
        }
        self.set_due(ctx, &due, moved);
        self.pass_due(&due);
        !due.is_empty()
    }

    /// Every connection's due work: its record taken, what to state.
    fn run(&mut self, ctx: &mut Ctx, moved: &mut Vec<Moved>) {
        let conns: Vec<ConnId> = self.conns.iter().filter(|(_, c)| c.lost_to.is_none()).map(|(c, _)| *c).collect();
        for conn in conns {
            let Some(c) = self.conns.get(&conn) else { continue };
            if let Phase::Agreed(id) = c.phase {
                self.take(ctx, conn, id, moved);
            }
            self.state_due(ctx, conn, moved);
            self.show_due(ctx, conn);
        }
    }

    /// A connection ended: its record keeps what it shared.
    pub fn closed(&mut self, conn: ConnId, moved: &mut Vec<Moved>) {
        self.release(conn, moved);
        self.conns.remove(&conn);
        self.pass.closed(conn);
        self.stamps.peers.wrote("conns", true);
        self.found_again();
    }

    // ---- what other modules read ----

    /// What `conn` shares.
    pub fn members(&self, conn: ConnId) -> &BTreeMap<Unit, Member> {
        self.stamps.members.read_all();
        self.record_on(conn).map_or(&NO_MEMBERS, |r| &r.members)
    }

    pub fn member(&self, conn: ConnId, s: &Unit) -> Option<&Member> {
        self.stamps.members.read(&(conn, *s));
        self.record_on(conn)?.members.get(s)
    }

    /// Unit S as the record at `src` shares it, whatever connection holds it.
    pub fn member_at(&self, src: Source, s: &Unit) -> Option<&Member> {
        self.stamps.record_members.read(&(src, *s));
        let id = match src {
            Source::Record(id) => id,
            Source::Conn(c) => self.conns.get(&c)?.rec?,
        };
        self.records.get(&id)?.members.get(s)
    }

    /// The sources of S, connected now or not.
    pub fn sources_of(&self, s: &Unit) -> Vec<Source> {
        self.stamps.sources.read(s);
        let of = |id: &RecordId| match self.records.get(id)?.kept {
            true => Some(Source::Record(*id)),
            false => self.on.get(id).map(|c| Source::Conn(*c)),
        };
        self.stamps.held.get(s).into_iter().flatten().filter_map(of).collect()
    }

    /// Every unit a record in memory shares.
    pub fn shared(&self) -> Vec<Unit> {
        self.stamps.held.keys().copied().collect()
    }

    /// Whether S has a source: moves only as that turns.
    pub fn has_sources(&self, s: &Unit) -> bool {
        self.stamps.sources.read(&("any", *s));
        self.stamps.held.contains_key(s)
    }

    /// A cursor over the (unit, source) pairs that come to be, or whose classes move, from now on.
    pub fn sources_feed(&self) -> osis_base::memo::Feed<(Unit, Source)> {
        self.stamps.sources.feed()
    }

    /// The connection holding the record at `src`.
    pub fn conn_of(&self, src: Source) -> Option<ConnId> {
        self.stamps.connected.read(&src);
        match src {
            Source::Record(id) => self.on.get(&id).copied(),
            Source::Conn(c) => self.conns.get(&c).and_then(|k| k.rec).map(|_| c),
        }
    }

    /// `conn_of`, while that connection serves and is asked (`agreed`).
    pub fn agreed_on(&self, src: Source) -> Option<ConnId> {
        self.conn_of(src).filter(|c| self.agreed(*c))
    }

    /// Whether `conn` runs its shared set: the peer's proofs are in and stand. Nothing is served on one that
    /// does not.
    pub fn agreed(&self, conn: ConnId) -> bool {
        self.conns.get(&conn).is_some_and(|c| c.runs())
    }

    /// The peer's record: where its rows live; none for a connection that keeps none.
    pub fn record(&self, conn: ConnId) -> Option<RecordId> {
        let id = self.conns.get(&conn)?.rec?;
        self.records.get(&id).filter(|r| r.kept).map(|_| id)
    }

    /// The node thing `conn`'s peer proved, and the actors it is served as.
    pub fn peer(&self, conn: ConnId) -> Option<(Option<Tid>, &Roles)> {
        self.conns.get(&conn).map(|c| (c.node, &c.actors))
    }

    /// Whether the source at `src`, sharing S, counts there (spec/sync-opens.md §4 Answering): nothing waits for one that
    /// does not, no record is kept of it and no place.
    pub fn counts(&self, src: Source, s: &Unit) -> bool {
        self.stamps.record_members.read(&(src, *s));
        let id = match src {
            Source::Record(id) => Some(id),
            Source::Conn(c) => self.conns.get(&c).and_then(|k| k.rec),
        };
        id.and_then(|id| self.records.get(&id)).is_none_or(|r| !r.asides.contains(s))
    }

    /// Whether `conn` shares a unit that counts.
    pub fn shares_any(&self, conn: ConnId) -> bool {
        self.record_on(conn).is_some_and(|r| r.members.len() > r.asides.len())
    }

    /// S's reported position on `conn` (spec/sync-status.md §2).
    pub fn reported_at(&self, conn: ConnId, s: &Unit) -> Option<&(Position, Cursor)> {
        self.stamps.reports.read(&conn);
        self.member(conn, s)?;
        self.conns.get(&conn)?.reported.get(s)
    }

    /// Streams' word of where peers stand.
    pub fn on_reported(&mut self, reported: &mut Vec<Reported>) {
        for r in reported.drain(..) {
            let conn = r.conn();
            if let Some(c) = self.conns.get_mut(&conn) {
                c.reported.take(r);
                self.stamps.reports.wrote(&conn, true);
            }
        }
    }

    /// `conn`'s peer answered a request of streams, made once it ran: what it had to state as it did is in.
    pub fn answered_a_pull(&mut self, conn: ConnId) {
        if let Some(c) = self.conns.get_mut(&conn)
            && !std::mem::replace(&mut c.stated, true)
        {
            self.stamps.peers.wrote("conns", true);
        }
    }

    /// The kept records sharing S: whom a complete pass of S waits for (spec/sync-status.md §1).
    pub fn records_holding(&self, s: &Unit) -> BTreeSet<RecordId> {
        self.stamps.peers.read(s);
        self.stamps.held.get(s).into_iter().flatten().filter(|id| self.records.get(*id).is_some_and(|r| r.kept && !r.asides.contains(s))).copied().collect()
    }

    /// Whether a peer is to be waited for on S (spec/sync-set.md §3): one sharing it, connected or by its
    /// record, that the roster held here still gives a role; or one connected that named it, or was
    /// named it and did not answer yet, or did not state yet what it shares, which its stall bounds. `but`: peers the caller does not count, by node thing and connection.
    pub fn waited(&self, s: &Unit, but: impl Fn(Option<Tid>, Option<ConnId>) -> bool) -> bool {
        self.stamps.peers.read(s);
        self.stamps.peers.read("conns");
        self.set.read(s);
        let shares = |id: &RecordId| self.records.get(id).is_some_and(|r| !but(r.node, self.on.get(id).copied()) && self.serves(*id, s));
        let unfound = |(id, c): (&ConnId, &Conn)| c.lost_to.is_none() && !but(c.node, Some(*id)) && !(c.stated && c.rec.and_then(|r| self.records.get(&r)).is_some_and(|r| r.found));
        // a store that named the thing's kept unit and shares it once this node answered: what it holds stands as
        // the log, and may bring what the thing unit lacks. One without a role there is given none, whatever it names
        let kept = Unit::kept(s.tid);
        let named = |id: &RecordId| self.on.contains_key(id) && self.records.get(id).is_some_and(|r| r.asks.contains(&kept.name()) && !r.members.contains_key(&kept) && !but(r.node, self.on.get(id).copied())) && self.actors_of(*id).is_some_and(|a| [kept, Unit::thing(s.tid)].iter().filter_map(|u| self.set.naming(u)).any(|n| share::role_of(n, a).is_some()));
        let asked = || s.kind != UnitKind::Permissions && self.askers.get(&share::split(&kept.name()).1).into_iter().flatten().any(named);
        self.stamps.held.get(s).into_iter().flatten().any(shares) || asked() || self.conns.iter().any(unfound) || self.naming(s, but)
    }

    /// Whether this side names S to a connected peer whose answer was not read: it may share it.
    pub fn naming(&self, s: &Unit, but: impl Fn(Option<Tid>, Option<ConnId>) -> bool) -> bool {
        self.stamps.peers.read(s);
        self.stamps.peers.read("conns");
        self.set.read(s);
        let names = |(id, c): (&ConnId, &Conn)| c.lost_to.is_none() && !but(c.node, Some(*id)) && c.rec.is_some_and(|r| (c.share.states(s) || self.records.get(&r).is_some_and(|x| x.owing.contains(&s.name()))) && self.own(r, s).is_some() && (s.kind != UnitKind::Permissions || self.reaches(r, s)));
        self.conns.iter().any(names)
    }

    /// Whether a connected peer shares S without a role there by the roster held here, so only by what is about
    /// to end: one leaving by a self-removal is waited for until it holds it (spec/keys.md §12).
    pub fn leavers(&self, s: &Unit) -> Vec<ConnId> {
        if s.kind == UnitKind::Permissions {
            return Vec::new();
        }
        self.stamps.peers.read(s);
        self.stamps.peers.read("conns");
        self.set.read(s);
        self.stamps.held.get(s).into_iter().flatten().filter(|id| !self.serves(**id, s)).filter_map(|id| self.on.get(id).copied()).collect()
    }

    /// The connection that stays in place of `conn` (spec/sync-opens.md §1 One connection per pair).
    pub fn lost_to(&self, conn: ConnId) -> Option<ConnId> {
        self.conns.get(&conn)?.lost_to
    }

    /// Moves at every change that could make a peer share something (§1 Redial).
    pub fn changed_end(&self) -> u64 {
        self.set.end()
    }

    /// Keep or close (§1), opens' part: nothing shared but what counts for nothing, of which this side `read` the peer's
    /// entries to their end, and nothing under way.
    pub fn idle(&self, conn: ConnId, read: impl Fn(&Unit) -> bool) -> bool {
        let Some(c) = self.conns.get(&conn) else { return false };
        let found = self.record_on(conn).is_some_and(|r| r.found && r.members.keys().all(|s| r.asides.contains(s) && read(s)));
        c.runs() && c.held.is_empty() && found && c.share.idle()
    }

    /// What the peer owes of opens beside replies (spec/sync-streams.md §1 Stall): an answer to each page, its size and its list. A count of what it answered while some is owed.
    pub fn owed(&self, conn: ConnId) -> Option<u64> {
        let c = self.conns.get(&conn)?;
        c.share.owed().then_some(c.share.answers())
    }

    /// Tests only: the records in memory.
    #[doc(hidden)]
    pub fn records_in_memory(&self) -> usize {
        self.records.len()
    }

    /// Tests only: the records an index names that are not in memory. Invariant: none.
    #[doc(hidden)]
    pub fn records_indexed_gone(&self) -> usize {
        self.stamps.held.values().flatten().collect::<BTreeSet<_>>().into_iter().filter(|id| !self.records.contains_key(*id)).count()
    }

    /// Tests only: `RECORD_BUDGET` as this node keeps it.
    #[doc(hidden)]
    pub fn set_record_budget(&mut self, budget: u64) {
        self.budget = budget;
    }

    // ---- connections and records (§5) ----

    fn record_on(&self, conn: ConnId) -> Option<&Record> {
        self.records.get(&self.conns.get(&conn)?.rec?)
    }

    fn source_of(&self, conn: ConnId) -> Option<Source> {
        let id = self.conns.get(&conn)?.rec?;
        self.source(id)
    }

    /// Where record `id`'s rows live.
    fn source(&self, id: RecordId) -> Option<Source> {
        match self.records.get(&id)?.kept {
            true => Some(Source::Record(id)),
            false => self.on.get(&id).map(|c| Source::Conn(*c)),
        }
    }

    /// `r`'s value; a local fault fails the step at its end.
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

    /// What `conn`'s peer is served as is read again.
    fn served_as(&mut self, ctx: &mut Ctx, conn: ConnId, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        c.actors = ctx.holds.actors(&c.proven);
        c.share.again();
        let rec = c.rec;
        self.stamps.peers.wrote("conns", true);
        if let Some(rid) = rec {
            self.asked_again(rid);
            self.weigh_all(rid, moved);
        }
    }

    fn proved(&mut self, ctx: &mut Ctx, conn: ConnId, moved: &mut Vec<Moved>) {
        let Some((bind, Proven { node, keys })) = ctx.wire.bind(conn) else { return };
        if let Some(c) = self.conns.get_mut(&conn) {
            // these take the place of those it made before
            if std::mem::replace(&mut c.proven, keys.clone()) != keys {
                ctx.holds.follow(conn, Some(keys));
                self.served_as(ctx, conn, moved);
            }
            return;
        }
        let mut c = Conn {
            bind,
            proven: keys,
            node,
            phase: Phase::Waiting,
            rec: None,
            actors: BTreeMap::new(),
            held: VecDeque::new(),
            held_bytes: 0,
            share: share::Sharing::default(),
            show: show::Shows::default(),
            reported: Positions::default(),
            lost_to: None,
            stated: false,
        };
        c.actors = ctx.holds.actors(&c.proven);
        self.conns.insert(conn, c);
        self.stamps.peers.wrote("conns", true);
        ctx.holds.follow(conn, self.conns.get(&conn).map(|c| c.proven.clone()));
        if !bind.dialer {
            return;
        }
        // both sides must have proved a node thing: the listener refuses where this side proved none
        let Some(node) = node else { return self.no_record(ctx, conn) };
        let held = ctx.store.with_read(|t| t.records_of(&node));
        let mut listed: Vec<(RecordId, [u8; 32])> = self.ok(held).unwrap_or_default().into_iter().map(|r| (r.id, r.r)).collect();
        listed.truncate(MAX_RESUME_TAGS);
        let (d, l) = bind.challenges();
        let tags = listed.iter().map(|(id, r)| (resume_tag(r, &bind.listener_key, d, l), self.rec_pos(ctx, *id).peer)).collect();
        let nonce = random(ctx.holds.rng());
        if let Some(c) = self.conns.get_mut(&conn) {
            c.phase = Phase::Resuming { nonce, listed };
        }
        ctx.wire.request(conn, Msg::Resume { id: 0, nonce, tags });
    }

    /// The dialer keeps no record here: the set runs under the connection's own pair key.
    fn no_record(&mut self, ctx: &mut Ctx, conn: ConnId) {
        ctx.wire.request(conn, Msg::NoRecord { id: NO_RECORD_ID });
        self.unkept(ctx, conn);
    }

    fn unkept(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(c) = self.conns.get(&conn) else { return };
        let (d, l) = c.bind.challenges();
        let r = *pair_key(d, l).expose();
        let id = self.new_record(ctx, r, None);
        self.agree(conn, id);
    }

    /// A new record: one of a node thing is written now, before an answer names it.
    fn new_record(&mut self, ctx: &mut Ctx, r: [u8; 32], node: Option<Tid>) -> RecordId {
        let made = node.map(|n| ctx.store.with_tx(|t| t.record_create(r, &n))).transpose();
        let id = self.ok(made).flatten().unwrap_or_else(|| random(ctx.holds.rng()));
        self.records.insert(id, Record { r, node, kept: node.is_some(), followed: true, ..Record::default() });
        id
    }

    fn agree(&mut self, conn: ConnId, id: RecordId) {
        if let Some(c) = self.conns.get_mut(&conn) {
            c.phase = Phase::Agreed(id);
        }
    }

    /// Listener: a Resume.
    fn resume(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, theirs: [u8; 32], tags: &[([u8; 32], Option<RecordAt>)]) {
        let Some(c) = self.conns.get(&conn).filter(|c| c.phase == Phase::Waiting && !c.bind.dialer) else {
            return ctx.wire.answer(conn, id, Msg::Error { id, code: Code::MALFORMED });
        };
        let (bind, node) = (c.bind, c.node);
        let Some(node) = node else {
            return ctx.wire.answer(conn, id, Msg::Error { id, code: Code::REFUSED });
        };
        let (d, l) = bind.challenges();
        let held = ctx.store.with_read(|t| t.records_of(&node));
        let held = self.ok(held).unwrap_or_default();
        let mine: BTreeMap<[u8; 32], (RecordId, [u8; 32])> = held.into_iter().map(|r| (resume_tag(&r.r, &bind.listener_key, d, l), (r.id, r.r))).collect();
        // one the dialer was given a position of that it never had is older than what the dialer was told:
        // as lost. A dishonest dialer costs its own pair alone
        let found = tags.iter().find_map(|(t, at)| mine.get(t).map(|x| (*x, *at))).filter(|((rid, _), at)| at.is_none_or(|at| self.rec_pos(ctx, *rid).names(&at))).map(|x| x.0);
        let ours = random(ctx.holds.rng());
        let (rid, tag, at) = match found {
            Some((rid, r)) => (rid, Some(resumed_tag(&r, &bind.listener_key, d, l)), self.rec_pos(ctx, rid).peer),
            None => (self.new_record(ctx, *pair_key(&theirs, &ours).expose(), Some(node)), None, None),
        };
        ctx.wire.answer(conn, id, Msg::Resumed { id, nonce: ours, tag, at });
        self.agree(conn, rid);
    }

    /// Dialer: the answer to its Resume.
    fn resumed(&mut self, ctx: &mut Ctx, conn: ConnId, theirs: [u8; 32], tag: Option<[u8; 32]>, at: Option<RecordAt>) {
        let Some(c) = self.conns.get(&conn) else { return };
        let Phase::Resuming { nonce, listed } = &c.phase else { return };
        let (bind, nonce, node) = (c.bind, *nonce, c.node);
        let (d, l) = bind.challenges();
        let found = tag.and_then(|t| listed.iter().find(|(_, r)| resumed_tag(r, &bind.listener_key, d, l) == t).map(|(id, _)| *id));
        match found {
            Some(rid) if at.is_some_and(|at| !self.rec_pos(ctx, rid).names(&at)) => {
                self.drop_record(ctx, rid);
                ctx.wire.close(conn, "record older than its peer was told");
            }
            Some(rid) => self.agree(conn, rid),
            None => {
                let rid = self.new_record(ctx, *pair_key(&nonce, &theirs).expose(), node);
                self.agree(conn, rid);
            }
        }
    }

    /// Record `id` in memory: whether it was read from its rows for this. None: no such record.
    fn load(&mut self, ctx: &mut Ctx, id: RecordId) -> Option<bool> {
        if self.records.contains_key(&id) {
            return Some(false);
        }
        let read = ctx.store.with_read(|t| records::load(t, &id));
        let r = self.ok(read)??;
        self.insert_record(id, r);
        Some(true)
    }

    fn insert_record(&mut self, id: RecordId, r: Record) {
        let units: Vec<Unit> = r.members.keys().copied().collect();
        for n in &r.asks {
            self.askers.entry(share::split(n).1).or_default().insert(id);
        }
        self.records.insert(id, r);
        self.asked_again(id);
        for s in units {
            self.share_index(s, id, true);
        }
    }

    /// At the start, before anything follows the sync set: every kept record sharing something, and what this node
    /// names as it held it before, which the kept units it holds as a reader are judged by (`founding`).
    pub fn start(&mut self, ctx: &mut Ctx, moved: &mut Vec<Moved>) -> Result<()> {
        if std::mem::replace(&mut self.started, true) {
            return Ok(());
        }
        let read = ctx.store.with_read(|t| {
            let mut out = Vec::new();
            for rec in t.records_all()? {
                if !t.record_tag_rows(&rec.id, crate::store::rows::tag::MEMBER)?.is_empty() {
                    out.extend(records::load(t, &rec.id)?.map(|r| (rec.id, r)));
                }
            }
            Ok(out)
        })?;
        for (id, r) in read {
            if !self.records.contains_key(&id) {
                self.insert_record(id, r);
            }
        }
        self.follow(ctx, moved);
        for id in self.records.keys().copied().collect::<Vec<_>>() {
            self.weigh_all(id, moved);
        }
        self.found_again();
        Ok(())
    }

    /// The connection takes record `id`, every proof the peer owed in: what it shared is this connection's,
    /// but for what these proofs no longer give.
    fn take(&mut self, ctx: &mut Ctx, conn: ConnId, id: RecordId, moved: &mut Vec<Moved>) {
        let Some(read) = self.load(ctx, id) else { return };
        if !self.one_per_pair(ctx, conn, id, moved) {
            let winner = self.conns.get(&conn).and_then(|c| c.lost_to).and_then(|w| self.conns.get(&w)).and_then(|k| k.rec);
            if winner != Some(id) && self.records.get(&id).is_some_and(|r| r.kept) {
                self.drop_record(ctx, id);
            } else if winner != Some(id) {
                self.forget_record(id);
            }
            return;
        }
        // what these proofs give no more goes before the connection has it: it is shared here at no moment
        let Some(actors) = self.conns.get(&conn).map(|c| c.actors.clone()) else { return };
        let units: Vec<Unit> = self.records.get(&id).map(|r| r.members.keys().copied().collect()).unwrap_or_default();
        for s in &units {
            if !self.serves_as(id, &actors, s) {
                self.owe(id, s.name());
                self.set_member(id, *s, None, false, moved);
            }
        }
        let Some(c) = self.conns.get_mut(&conn) else { return };
        c.rec = Some(id);
        c.phase = Phase::Running;
        let node = c.node;
        self.on.insert(id, conn);
        self.weigh_all(id, moved);
        let Some(r) = self.records.get_mut(&id) else { return };
        let fresh = read || !std::mem::replace(&mut r.followed, true);
        let kept = r.kept;
        if kept {
            self.dirty(id).used = true;
        }
        if let Some(src) = self.source(id) {
            self.stamps.connected.wrote(&src, true);
        }
        if kept {
            moved.push(Moved::Taken(conn, id, fresh));
        }
        for s in &units {
            self.stamps.members.wrote(&(conn, *s), true);
            self.stamps.peers.wrote(s, true);
        }
        self.stamps.peers.wrote("conns", true);
        if let (true, Some(node)) = (kept, node) {
            let read = ctx.store.with_read(|t| t.records_of(&node));
            let others: Vec<RecordId> = self.ok(read).unwrap_or_default().into_iter().map(|r| r.id).filter(|o| *o != id && !self.on.contains_key(o)).collect();
            for o in others {
                self.drop_record(ctx, o);
            }
        }
        self.begin(ctx, conn);
    }

    /// `conn` lets its record go.
    fn release(&mut self, conn: ConnId, moved: &mut Vec<Moved>) {
        let Some(src) = self.source_of(conn) else {
            // agreed and not taken: a record kept nowhere goes with it
            if let Some(Phase::Agreed(id)) = self.conns.get(&conn).map(|c| c.phase.clone())
                && self.records.get(&id).is_some_and(|r| !r.kept)
            {
                self.records.remove(&id);
            }
            return;
        };
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Some(rid) = c.rec.take() else { return };
        c.share = share::Sharing::default();
        let Some(r) = self.records.get(&rid) else { return };
        for s in r.members.keys() {
            self.stamps.members.wrote(&(conn, *s), false);
            self.stamps.peers.wrote(s, true);
            if let Source::Conn(_) = src {
                moved.push(Moved::Left(conn, *s, LeftAt { src, reported: c.reported.get(s).map(|(p, _)| *p), forgot: false }));
            }
        }
        self.on.remove(&rid);
        self.stamps.connected.wrote(&src, false);
        match src {
            Source::Record(rid) => {
                moved.push(Moved::Released(conn, rid));
                // what counts for nothing is kept in no record: stated anew on the next connection
                for s in self.records.get(&rid).map(|r| r.asides.clone()).unwrap_or_default() {
                    self.owe(rid, s.name());
                    self.set_member(rid, s, None, false, moved);
                }
            }
            Source::Conn(_) => self.forget_record(rid),
        }
    }

    /// One connection per pair (§1): whether `conn`, come to take record `id`, stays; the other lets its
    /// record go and closes.
    fn one_per_pair(&mut self, ctx: &mut Ctx, conn: ConnId, id: RecordId, moved: &mut Vec<Moved>) -> bool {
        let (Some(c), Some(rec)) = (self.conns.get(&conn), self.records.get(&id)) else { return false };
        let same = |k: &Conn| k.rec.is_some_and(|o| o == id || c.node.is_some() && k.node == c.node);
        let Some((other, k)) = self.conns.iter().find(|(o, k)| **o != conn && k.lost_to.is_none() && same(k)).map(|(o, k)| (*o, k)) else { return true };
        let Some(theirs) = k.rec.and_then(|o| self.records.get(&o)).map(|r| k.bind.pair_order(&r.r)) else { return true };
        // of two one side dialed, the later: the earlier is one it gave up
        let stays = if conn.accepted() == other.accepted() { conn > other } else { c.bind.pair_order(&rec.r) < theirs };
        let (loser, winner) = if stays { (other, conn) } else { (conn, other) };
        self.release(loser, moved);
        if let Some(k) = self.conns.get_mut(&loser) {
            k.lost_to = Some(winner);
        }
        ctx.wire.close(loser, "one connection per pair");
        stays
    }

    /// Kept record `id`, which no connection holds, goes: its peer is a first contact.
    fn drop_record(&mut self, ctx: &mut Ctx, id: RecordId) {
        if self.load(ctx, id).is_some() {
            self.forget_record(id);
            self.dirty.remove(&id);
            self.dropped.insert(id);
        }
    }

    /// Record `id` leaves memory.
    fn forget_record(&mut self, id: RecordId) {
        let src = self.source(id);
        let Some(r) = self.records.remove(&id) else { return };
        self.unloaded.push(id);
        for n in &r.asks {
            share::drop_from(&mut self.askers, &share::split(n).1, &id);
        }
        for s in r.members.keys() {
            self.share_index(*s, id, false);
            if let Some(src) = src {
                self.stamps.record_members.wrote(&(src, *s), false);
            }
        }
        self.found_again();
    }

    /// Record `id` in memory shares S, or no more.
    fn share_index(&mut self, s: Unit, id: RecordId, on: bool) {
        let st = &mut self.stamps;
        let was = st.held.get(&s).map_or(0, BTreeSet::len);
        match on {
            true => drop(st.held.entry(s).or_default().insert(id)),
            false => {
                if let Some(x) = st.held.get_mut(&s) {
                    x.remove(&id);
                    if x.is_empty() {
                        st.held.remove(&s);
                    }
                }
            }
        }
        let now = self.stamps.held.get(&s).map_or(0, BTreeSet::len);
        if (was == 0) != (now == 0) {
            self.stamps.sources.wrote(&("any", s), true);
        }
        if was != now {
            self.stamps.sources.wrote(&s, true);
            self.stamps.peers.wrote(&s, true);
        }
        if let Some(src) = self.source(id).filter(|_| on) {
            self.stamps.record_members.wrote(&(src, s), true);
            self.stamps.sources.wrote_added(&(s, src), true, true);
        }
    }

    /// The end of the node's step: what changed of each record is written, and records past the budget go, the
    /// least recently used first, none in use. A kept record no connection holds stays in memory only while it
    /// shares something. Returns the records that went.
    pub fn flush(&mut self, store: &mut Store) -> Result<Vec<RecordId>> {
        if let Some(e) = self.fault.take() {
            return Err(e);
        }
        let listed = self.conns.values().flat_map(|c| match &c.phase {
            Phase::Resuming { listed, .. } => listed.iter().map(|x| x.0).collect(),
            Phase::Agreed(id) => vec![*id],
            _ => Vec::new(),
        });
        let in_use: BTreeSet<RecordId> = self.conns.values().filter_map(|c| c.rec).filter(|r| self.records.get(r).is_some_and(|r| r.kept)).chain(listed).collect();
        let dirty = std::mem::take(&mut self.dirty);
        let records = &self.records;
        let gone: BTreeSet<RecordId> = self.dropped.iter().filter(|id| !in_use.contains(*id)).copied().collect();
        let evicted = store.write_records(self.budget, &in_use, &gone, |t| {
            for (id, d) in dirty {
                if let Some(r) = records.get(&id).filter(|r| r.kept) {
                    records::write(t, &id, r, d)?;
                }
            }
            Ok(())
        })?;
        self.dropped.retain(|id| !gone.contains(id));
        let idle: Vec<RecordId> = self.records.iter().filter(|(id, r)| r.kept && !in_use.contains(*id) && r.members.is_empty()).map(|x| *x.0).collect();
        for id in evicted.iter().chain(&idle) {
            self.forget_record(*id);
        }
        Ok(evicted)
    }

    /// The records that left memory since this was last read.
    pub fn unloaded(&mut self) -> Vec<RecordId> {
        let records = &self.records;
        std::mem::take(&mut self.unloaded).into_iter().filter(|id| !records.contains_key(id)).collect()
    }

    /// The record position of the write that tells the peer something; none for a record kept nowhere.
    ///
    /// Invariant: the peer holds a position of this record only at a write the record has, so one a restore
    /// lost is found at Resume.
    fn record_write(&mut self, ctx: &mut Ctx, rid: RecordId) -> Option<RecordAt> {
        let fresh = !self.drawn.contains(&rid);
        let r = self.records.get_mut(&rid).filter(|r| r.kept)?;
        if fresh {
            let was = r.pos.own.take();
            r.pos.own = Some(RecordAt { inc: random(ctx.holds.rng()), count: was.map_or(0, |o| o.count) });
            r.pos.ends.extend(was);
            let extra = r.pos.ends.len().saturating_sub(RECORD_INCARNATIONS_KEPT);
            r.pos.ends.drain(..extra);
            self.drawn.insert(rid);
        }
        let own = self.records.get_mut(&rid)?.pos.own.as_mut()?;
        own.count += 1;
        let at = *own;
        self.dirty(rid).pos = true;
        Some(at)
    }

    fn peer_gave(&mut self, rid: RecordId, at: RecordAt) {
        if let Some(r) = self.records.get_mut(&rid).filter(|r| r.kept && r.pos.peer != Some(at)) {
            r.pos.peer = Some(at);
            self.dirty(rid).pos = true;
        }
    }

    fn rec_pos(&mut self, ctx: &mut Ctx, rid: RecordId) -> RecPos {
        if let Some(r) = self.records.get(&rid) {
            return r.pos.clone();
        }
        let read = ctx.store.with_read(|t| records::pos(t, &rid));
        self.ok(read).unwrap_or_default()
    }
}

/// The product's `Wire`.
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
