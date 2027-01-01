//! Whom a peer is served as, and what the two sides share (spec/sync-opens.md §2-§6).
//!
//! **Principle:** a peer is served a thing as the grants held here give the actor it showed on this connection. Two
//! facts decide it, kept apart so each change costs what it moves: the two sides (`Conn::sides`, from the actors shown),
//! and the actors each unit is named to (`Naming::to`, from its thing's grants). Nothing here walks a grant: the engine
//! answers (`Holds`).
//!
//! Invariant: nothing said on a connection rests on an actor of this node's that is not of its side there, so that no
//! two connections tell that one node is behind them.
//!
//! - `share`: what this side names, statements, finding, and the shared set computed from the two sides'.
//! - `show`: the write that ended a role, the grants that give one, and passing on an end of this node's own.
//!
//! A connection **runs** its shared set once its record is agreed. Until then nothing is
//! served on it and no statement is made: what the peer sends waits (`hold`), so a reconnect takes back nothing.
//!
//! Durable, per pair of actors and peer's name (`records`): how far the peer was told (`told`, a position of the held-set
//! log), the sides then, the shared set, and the statements not answered.

pub mod holds;
mod records;
mod share;
pub(crate) mod show;

pub use holds::{Due, Holds, Name, Naming, NodeHolds, Party, Sides};

use crate::session::{Binding, Incoming, Sessions};
use crate::store::{Source, Store};
use crate::types::{ConnId, Cx, RecordId, Result, SourceClass, Unit, UnitName};
use holds::{Claim, Seen, Shown};
use osis_base::memo::{Stamped, Stamps};
use osis_base::{ActorId, SignedBy, Tid};
use osis_crypto::NodeRng;
use osis_crypto::kdf::{connection_order, found_tag, pair_key, resume_tag, resumed_tag, seek_tag};
use osis_proto::limits::{MAX_MESSAGE, MAX_RESUME_TAGS, NO_RECORD_ID, WINDOW};
use osis_proto::{Code, Id, Msg, Proof, RecordAt};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

/// A unit shared with a peer: each side's class (spec/sync-opens.md §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    /// The peer's.
    pub class: SourceClass,
    pub own: SourceClass,
    /// It counts for something (spec/sync-opens.md §4 Answering): a key unit only where this side may name the peer a thing beside
    /// it. One that does not goes with the connection.
    pub counts: bool,
    /// This side serves it, as all but a wanted thing of which the grants held here give the peer no role.
    pub given: bool,
}

/// A change of what a connection shares: the driver hands each to every module that follows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moved {
    /// S came to be shared on `conn`.
    Joined(ConnId, Unit),
    /// S is shared no more on `conn` with the source there.
    Left(ConnId, Unit, Source),
    /// S, shared on that connection, or by a record on none now, comes to count there, or to count no more
    /// (`Opens::counts`).
    Counts(Option<ConnId>, Unit),
    /// S of kept record R, which no connection holds, is shared no more, or as another class: what is kept of S
    /// for that source goes.
    Gone(RecordId, Unit),
    /// Kept record R is `conn`'s: what it shares is, each standing where the record holds it.
    Taken(ConnId, RecordId),
    /// `conn` let its record go.
    Released(ConnId),
    /// Whoever goes by this name was found on `conn`, which this side dialed.
    Found(ConnId, Name),
    /// This side, the dialer, showed an actor on `conn`, whose peer goes by this name.
    Showed(ConnId, Name, ActorId),
    /// `conn` closes as nobody is to be met there until something changes.
    Useless(ConnId),
}

impl Moved {
    pub fn conn(&self) -> Option<ConnId> {
        match self {
            Moved::Joined(c, _) | Moved::Left(c, ..) | Moved::Taken(c, ..) | Moved::Released(c) | Moved::Found(c, _) | Moved::Showed(c, ..) | Moved::Useless(c) => Some(*c),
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
    pub binding: Binding,
    /// The route rank, the same at both ends.
    pub rank: u8,
}

impl Bind {
    /// The dialer's challenge, then the listener's.
    fn challenges(&self) -> (&[u8; 32], &[u8; 32]) {
        (&self.binding.dialer_challenge, &self.binding.listener_challenge)
    }

    /// Whether this side's challenge is the higher.
    fn higher(&self) -> bool {
        let (d, l) = self.challenges();
        if self.dialer { d > l } else { l > d }
    }

    /// This connection's place among those of one pair (spec/sync-opens.md §1): the smaller stays.
    fn pair_order(&self, r: &[u8; 32]) -> (u8, [u8; 32]) {
        let (d, l) = self.challenges();
        (self.rank, connection_order(r, d, l))
    }
}

/// How opens reaches a connection.
pub trait Wire {
    /// The connection's binding, once the peer's Hello is in.
    fn bind(&self, c: ConnId) -> Option<Bind>;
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

/// Whom a record is of: this node's actor and the peer's as shown, and the peer's name.
type Of = (ActorId, ActorId, Name);

fn digest(of: &Of) -> [u8; 32] {
    osis_base::hash::hash(&[&of.0.as_bytes()[..], of.1.as_bytes(), &of.2].concat())
}

/// Up to which position of the held-set log a peer was told, and the two sides then.
type Told = (u64, Arc<Sides>);

/// What is kept of a peer (spec/sync-opens.md §5). One of nobody serves a connection on which either side's proof did
/// not stand as it began, or a link's actor was shown, and goes with it.
#[derive(Clone, Debug, Default)]
struct Record {
    r: [u8; 32],
    of: Option<Of>,
    /// This side dialed the peer at that name and found that actor there: the name is no mere word of its.
    met: bool,
    /// The two sides by the grants held now, the peer's proof standing.
    sides: Arc<Sides>,
    /// What the peer was told: none until the two found what they share, and each change alone is stated from then on.
    told: Option<Told>,
    members: BTreeMap<Unit, Member>,
    /// Names stated, or owed as gone, whose answer was not read: what the peer holds of each is unknown.
    owing: BTreeSet<UnitName>,
    /// The key units this side names the peer, as last stated.
    open: BTreeSet<UnitName>,
    /// The units the peer last stated it keeps in a blind store, or wants, or names open, whatever this node
    /// makes of it: what a reader holds a kept unit for may come before it reads the thing, and a key unit beside a
    /// thing it wants is named in answer alone.
    asks: BTreeSet<UnitName>,
    /// Per thing the peer refused, a digest of the grants it was last shown.
    shown: BTreeMap<Tid, [u8; 32]>,
    pos: RecPos,
}

/// Where a connection stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    /// No record agreed yet.
    Waiting,
    /// The dialer's Resume is out: its nonce, and the records it listed; `ran`: what the connection ran by until then.
    Resuming { nonce: [u8; 32], listed: Vec<(RecordId, [u8; 32])>, ran: Option<RecordId> },
    /// The record agreed, not taken yet.
    Agreed(RecordId),
    /// It holds this record, and runs by it unless the peer is to prove new keys.
    Running(RecordId),
    /// Another connection of the same pair stays in its place: nothing more is said on it.
    Over,
}

/// Whether the peer is who it showed itself to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    /// No proof of its stands.
    No,
    Yes,
    /// One stood until its keys were replaced: how many answers the peer owed once it was told that. Until it proves the new
    /// ones, or gave those answers and did not, the connection does not run (`Opens::lapses`).
    Replaced(usize),
}

#[derive(Clone, Debug)]
struct Conn {
    bind: Bind,
    /// The actor this side showed, and the keys its last proof was by.
    shown: Option<SignedBy>,
    /// It is the actor of a link redeemed at this peer.
    link: bool,
    /// The name the peer goes by, and its proofs (`Shown::claims`): one at least.
    peer: Option<(Name, Vec<Claim>)>,
    standing: Standing,
    phase: Phase,
    /// The two sides, by the grants held now.
    sides: Arc<Sides>,
    /// What waits until the connection runs, and its size.
    held: VecDeque<Incoming>,
    held_bytes: usize,
    share: share::Sharing,
    show: show::Shows,
    /// The keys by which this side, the dialer, last asked for a record on a connection that ran without one.
    asked: Option<SignedBy>,
}

impl Record {
    fn kept(&self) -> bool {
        self.of.is_some()
    }
}

impl Conn {
    fn own(&self) -> Option<ActorId> {
        self.shown.as_ref().map(|by| by.actor)
    }

    fn peer(&self) -> Option<(ActorId, Name)> {
        let (name, claims) = self.peer.as_ref()?;
        Some((claims.first()?.proof.by.actor, *name))
    }

    /// The two actors shown.
    fn actors(&self) -> impl Iterator<Item = ActorId> {
        self.own().into_iter().chain(self.peer().map(|p| p.0))
    }

    /// The record it holds.
    fn rec(&self) -> Option<RecordId> {
        match self.phase {
            Phase::Running(id) => Some(id),
            Phase::Resuming { ran, .. } => ran,
            _ => None,
        }
    }

    fn runs(&self) -> bool {
        self.took() && !matches!(self.standing, Standing::Replaced(_))
    }

    /// Whether it took its record: it runs, or waits for the peer's new keys.
    fn took(&self) -> bool {
        matches!(self.phase, Phase::Running(_))
    }

    /// Whether the peer, told that its keys were replaced, answered all it was sent and proved no new ones.
    fn gave_none(&self) -> bool {
        let answers = || self.held.iter().filter(|m| matches!(m, Incoming::Push(Msg::Units { kind: osis_proto::UnitsKind::Answer, .. }))).count();
        matches!(self.standing, Standing::Replaced(n) if answers() >= n)
    }

    /// Whom a record of it is of: nobody until both sides showed an actor and the peer's proof stands.
    ///
    /// Invariant: who claims another's actor, or shows keys replaced, takes no place of the one it is.
    fn of(&self) -> Option<Of> {
        let (peer, name) = self.peer().filter(|_| self.standing == Standing::Yes)?;
        Some((self.own()?, peer, name))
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
    /// The actor found at each name this node dialed, as a proof of it stood there.
    met: Stamped<Name, ActorId>,
    /// The connection holding each record.
    on: BTreeMap<RecordId, ConnId>,
    set: share::Set,
    pass: show::Passing,
    /// Other records of a pair one connection took: they go at `flush`.
    dropped: BTreeSet<RecordId>,
    /// Records whose position drew its incarnation since this start.
    drawn: BTreeSet<RecordId>,
    unloaded: Vec<RecordId>,
    /// Connections that ended since the last settle.
    ended: Vec<ConnId>,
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
    /// Per unit as whom is waited for on it may move; `"conns"` as a connection comes to run or stops.
    peers: Stamps,
    /// Per (connection, unit), and per (source, unit), as the member comes, changes or goes.
    members: Stamps,
    record_members: Stamps,
    /// Per source as a connection takes or lets go its record; per name as whom this node shows there may move; per connection as
    /// the sides there turn.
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
            met: Stamped::new("opens: met"),
            on: BTreeMap::new(),
            set: share::Set::default(),
            pass: show::Passing::default(),
            dropped: BTreeSet::new(),
            drawn: BTreeSet::new(),
            unloaded: Vec::new(),
            ended: Vec::new(),
            started: false,
            founded: BTreeSet::new(),
            founds_due: BTreeSet::new(),
            askers: BTreeMap::new(),
            stamps: Read {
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

static NO_MEMBERS: BTreeMap<Unit, Member> = BTreeMap::new();

fn random<const N: usize>(rng: &mut dyn NodeRng) -> [u8; N] {
    let mut b = [0u8; N];
    rng.fill_bytes(&mut b);
    b
}

impl Opens {
    // ---- the driver's ----

    /// `f` over this node's engine, sessions and store.
    pub fn live<T>(&mut self, cx: &mut Cx, sessions: &mut Sessions, fx: &mut holds::Fx, (dials, redeem): (&crate::driver::dials::Dials, &crate::redeem::Redemptions), f: impl FnOnce(&mut Opens, &mut Ctx) -> T) -> T {
        let mut store = cx.store.clone();
        f(self, &mut Ctx { holds: &mut NodeHolds { cx, fx, dials, redeem }, wire: sessions, store: &mut store })
    }

    /// Whether `m` waits until `conn` runs: everything the shared set decides the answer of.
    /// What the exchange itself is made of never does.
    pub fn holds_back(&self, conn: ConnId, m: &Incoming) -> bool {
        let proves = match m {
            Incoming::Greeted => true,
            Incoming::Request(_, m) => matches!(m, Msg::Seek { .. } | Msg::Prove { .. } | Msg::Resume { .. } | Msg::NoRecord { .. }),
            Incoming::Reply(_, _, m) => matches!(m, Msg::Found { .. } | Msg::Resumed { .. } | Msg::Error { .. } | Msg::Ok { .. }),
            Incoming::Push(_) => false,
        };
        !proves && self.conns.get(&conn).is_some_and(|c| c.phase != Phase::Over && (!c.runs() || !c.held.is_empty()))
    }

    /// Keeps `m` until `conn` runs (`released`), within what a peer may have in flight unanswered.
    pub fn hold(&mut self, wire: &mut dyn Wire, conn: ConnId, m: Incoming) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let size = match &m {
            Incoming::Request(_, m) | Incoming::Reply(_, _, m) | Incoming::Push(m) => m.encode().len(),
            Incoming::Greeted => 0,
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
        if self.conns.get(&conn).is_some_and(|c| c.phase == Phase::Over) {
            return;
        }
        match m {
            Incoming::Greeted => self.seek(ctx, conn),
            Incoming::Request(id, Msg::Seek { tag, .. }) => self.sought(ctx, conn, id, tag, moved),
            Incoming::Reply(_, _, Msg::Found { found, .. }) => self.found(ctx, conn, found, moved),
            Incoming::Request(id, Msg::Prove { name, proof, .. }) => self.proved(ctx, conn, id, name, proof, moved),
            Incoming::Request(id, Msg::Resume { nonce, tags, .. }) => self.resume(ctx, conn, id, nonce, &tags, moved),
            Incoming::Request(id, Msg::NoRecord { .. }) => match self.conns.get(&conn).is_some_and(|c| c.phase == Phase::Waiting && !c.bind.dialer) {
                true => {
                    ctx.wire.answer(conn, id, Msg::Ok { id });
                    self.unkept(ctx, conn);
                }
                false => ctx.wire.answer(conn, id, Msg::Error { id, code: Code::MALFORMED }),
            },
            Incoming::Request(id, _) => ctx.wire.answer(conn, id, Msg::Error { id, code: Code::UNSUPPORTED }),
            Incoming::Reply(_, _, Msg::Resumed { nonce, tag, at, .. }) => self.resumed(ctx, conn, nonce, tag, at, moved),
            Incoming::Reply(_, _, Msg::Error { .. }) => match self.conns.get_mut(&conn) {
                None => ctx.wire.close(conn, "the exchange refused"),
                Some(c) => match c.phase {
                    // to the Resume: no record
                    Phase::Resuming { ran: None, .. } => self.no_record(ctx, conn),
                    // and it goes on as it ran
                    Phase::Resuming { ran: Some(id), .. } => c.phase = Phase::Running(id),
                    _ => {}
                },
            },
            Incoming::Reply(..) => {}
            Incoming::Push(Msg::Units { kind, n, units, more, at }) => self.units(ctx, conn, share::Page { kind, n, units, more, at }, moved),
            Incoming::Push(Msg::Ended { address, shown }) => self.told_ended(ctx, conn, &address, &shown),
            Incoming::Push(Msg::Show { address, shown }) => self.told_shown(ctx, conn, &address, &shown),
            Incoming::Push(_) => {}
        }
        self.run(ctx, moved);
    }

    /// Brings everything here up to date with the node: whether something moved.
    pub fn settle(&mut self, ctx: &mut Ctx, moved: &mut Vec<Moved>) -> Result<bool> {
        self.start(ctx, moved)?;
        for conn in std::mem::take(&mut self.ended) {
            ctx.holds.seen(Party::Conn(conn), None);
        }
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
        // first what this side names, which the sides are read against
        self.set_due(ctx, &due, moved);
        for conn in &due.conns {
            self.look(ctx, *conn, moved);
        }
        for id in &due.records {
            self.look_at_record(ctx, *id, moved);
        }
        self.pass_due(ctx, &due);
        !due.is_empty()
    }

    /// Every connection's due work: its record taken, what to state.
    fn run(&mut self, ctx: &mut Ctx, moved: &mut Vec<Moved>) {
        let conns: Vec<ConnId> = self.conns.iter().filter(|(_, c)| c.phase != Phase::Over).map(|(c, _)| *c).collect();
        for conn in conns {
            let Some(c) = self.conns.get(&conn) else { continue };
            if c.gave_none() {
                self.look(ctx, conn, moved);
            }
            let Some(c) = self.conns.get(&conn) else { continue };
            if let Phase::Agreed(id) = c.phase {
                self.take(ctx, conn, id, moved);
            }
            self.asks_record(ctx, conn);
            self.state_due(ctx, conn, moved);
            self.show_due(ctx, conn);
        }
    }

    /// A connection ended: its record keeps what it shared.
    pub fn closed(&mut self, conn: ConnId, moved: &mut Vec<Moved>) {
        self.release(conn, moved);
        if let Some(c) = self.conns.remove(&conn) {
            if let Some((name, _)) = &c.peer {
                self.stamps.connected.wrote(&("at", *name), true);
            }
            self.pass.closed(&c);
        }
        self.ended.push(conn);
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

    /// Unit S as the record at `src` shares it, whatever connection holds it. A connection holding a kept record is no
    /// source of its own.
    pub fn member_at(&self, src: Source, s: &Unit) -> Option<&Member> {
        self.stamps.record_members.read(&(src, *s));
        let id = match src {
            Source::Record(id) => id,
            Source::Conn(c) => self.conns.get(&c)?.rec().filter(|id| self.records.get(id).is_some_and(|r| !r.kept()))?,
        };
        self.records.get(&id)?.members.get(s)
    }

    /// The sources of S, connected now or not.
    pub fn sources_of(&self, s: &Unit) -> Vec<Source> {
        self.stamps.sources.read(s);
        let of = |id: &RecordId| match self.records.get(id)?.kept() {
            true => Some(Source::Record(*id)),
            false => self.on.get(id).map(|c| Source::Conn(*c)),
        };
        self.stamps.held.get(s).into_iter().flatten().filter_map(of).collect()
    }

    /// The sources of S connected now, where S counts, by connection.
    pub fn up(&self, s: &Unit) -> BTreeMap<ConnId, Source> {
        self.sources_of(s).into_iter().filter(|at| self.counts(*at, s)).filter_map(|at| Some((self.conn_of(at)?, at))).collect()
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
            Source::Conn(c) => self.conns.get(&c).and_then(Conn::rec).map(|_| c),
        }
    }

    /// `conn_of`, while that connection serves and is asked (`agreed`).
    pub fn agreed_on(&self, src: Source) -> Option<ConnId> {
        self.conn_of(src).filter(|c| self.agreed(*c))
    }

    /// Whether `conn` runs its shared set: nothing is served on one that does not.
    pub fn agreed(&self, conn: ConnId) -> bool {
        self.conns.get(&conn).is_some_and(|c| c.runs())
    }

    /// The peer's record: where its rows live; none for a connection that keeps none.
    pub fn record(&self, conn: ConnId) -> Option<RecordId> {
        let id = self.conns.get(&conn)?.rec()?;
        self.records.get(&id).filter(|r| r.kept()).map(|_| id)
    }

    /// The pair key `conn` runs by: a record's, or its own.
    pub fn pair(&self, conn: ConnId) -> [u8; 32] {
        self.record_on(conn).map_or([0; 32], |r| r.r)
    }

    /// This node's side on `conn`: whom it may sign as there.
    pub fn own_side(&self, conn: ConnId) -> Option<&osis_engine::sync::Roles> {
        self.stamps.connected.read(&("side", conn));
        self.conns.get(&conn).map(|c| &c.sides.own)
    }

    /// Whom this node showed on the connections up to whoever goes by `name`, where it is the one found there before.
    ///
    /// Invariant (security): who dialed in and calls itself so is that one only where its proof is of the actor found there: else
    /// anybody who knows a name would keep this node from dialing it.
    fn shown_at(&self, name: &Name) -> BTreeSet<ActorId> {
        self.stamps.connected.read(&("at", *name));
        let met = self.found_by(name);
        let is = |c: &Conn, p: ActorId| if c.bind.dialer { met.is_none_or(|m| m == p) } else { c.standing != Standing::No && met == Some(p) };
        self.conns.values().filter(|c| c.phase != Phase::Over && c.peer().is_some_and(|(p, n)| n == *name && is(c, p))).filter_map(Conn::own).collect()
    }

    /// Which actors of this node's are to be shown at `name` and are not (spec/sync-opens.md §1 Whom to dial): those of
    /// `asks`, and those that meet the actor found there; anyone, where that is not known.
    pub fn lacks(&self, name: &Name, asks: &BTreeSet<(ActorId, bool)>, meets: impl FnOnce(&ActorId) -> BTreeSet<ActorId>) -> crate::driver::dials::Lacking {
        let on = self.shown_at(name);
        let mut out: BTreeSet<ActorId> = asks.iter().map(|a| a.0).collect();
        match self.met.get(name) {
            None if on.is_empty() => return out.into_iter().map(Some).chain([None]).collect(),
            None => {}
            Some(p) => out.extend(meets(p)),
        }
        out.into_iter().filter(|a| !on.contains(a)).map(Some).collect()
    }

    /// The actor that goes by `name`: found there, or, before this start, by the record kept of it.
    pub fn found_by(&self, name: &Name) -> Option<ActorId> {
        self.met.get(name).copied().or_else(|| self.records.values().filter(|r| r.met).filter_map(|r| r.of).find(|of| of.2 == *name).map(|of| of.1))
    }

    /// Whom this node showed on `conn`, and the name its peer goes by.
    pub fn shown_on(&self, conn: ConnId) -> Option<(ActorId, Name)> {
        let c = self.conns.get(&conn)?;
        Some((c.own()?, c.peer()?.1))
    }

    /// The link's actor this node showed on `conn`, if that is whom it showed.
    pub fn link_shown(&self, conn: ConnId) -> Option<ActorId> {
        self.conns.get(&conn).filter(|c| c.link)?.own()
    }

    /// Whether the source at `src`, sharing S, counts there (spec/sync-opens.md §4 Answering): nothing waits for one that
    /// does not, no record is kept of it and no place.
    pub fn counts(&self, src: Source, s: &Unit) -> bool {
        self.member_at(src, s).is_none_or(|m| m.counts)
    }

    /// Whether `conn` shares a unit that counts.
    pub fn shares_any(&self, conn: ConnId) -> bool {
        self.record_on(conn).is_some_and(|r| r.members.values().any(|m| m.counts))
    }

    /// The kept records sharing S: whom a complete pass of S waits for (spec/sync-status.md §1).
    pub fn records_holding(&self, s: &Unit) -> BTreeSet<RecordId> {
        self.stamps.peers.read(s);
        self.stamps.held.get(s).into_iter().flatten().filter(|id| self.records.get(*id).is_some_and(|r| r.kept() && r.members.get(s).is_some_and(|m| m.counts))).copied().collect()
    }

    /// Whether a peer is to be waited for on S (spec/sync-set.md §3): one sharing it, connected or by its
    /// record, that the grants held here still give a role; or one connected that named it, or was
    /// named it and did not answer yet, or did not state yet what it shares, which its stall bounds.
    pub fn waited(&self, s: &Unit) -> bool {
        self.stamps.peers.read(s);
        self.stamps.peers.read("conns");
        self.set.read(s);
        let unfound = |c: &Conn| c.phase != Phase::Over && !c.share.heard();
        // a store that named the thing's kept unit and shares it once this node answered: what it holds stands as
        // the log, and may bring what the thing unit lacks. One without a role there is given none, whatever it names
        let named = |t: &Tid, kept: &Unit, id: &RecordId| self.on.contains_key(id) && self.records.get(id).is_some_and(|r| r.asks.contains(&kept.name()) && !r.members.contains_key(kept)) && self.sides_of(*id).is_some_and(|x| self.set.on(t).any(|n| n.of_side(x) && n.role(&x.peer).is_some()));
        let asked = || s.tid().is_some_and(|t| {
            let kept = Unit::Kept(t);
            self.askers.get(&share::split(&kept.name()).1).into_iter().flatten().any(|id| named(&t, &kept, id))
        });
        self.stamps.held.get(s).into_iter().flatten().any(|id| self.serves(*id, s)) || asked() || self.conns.values().any(unfound) || self.naming(s)
    }

    /// Whether this side names S to a connected peer whose answer was not read: it may share it.
    pub fn naming(&self, s: &Unit) -> bool {
        self.stamps.peers.read(s);
        self.stamps.peers.read("conns");
        self.set.read(s);
        let name = s.name();
        let names = |c: &Conn| c.rec().is_some_and(|r| (c.share.due.contains(&name) || self.records.get(&r).is_some_and(|x| x.owing.contains(&name))) && self.own(r, s).is_some() && s.actor().is_none_or(|a| self.reaches(r, &a)));
        self.conns.values().any(names)
    }

    /// Whether a connected peer shares S without a role there by the grants held here, so only by what is about
    /// to end: one leaving by a self-revoke is waited for until it holds it (spec/keys.md §12).
    pub fn leavers(&self, s: &Unit) -> Vec<ConnId> {
        if s.actor().is_some() {
            return Vec::new();
        }
        self.stamps.peers.read(s);
        self.stamps.peers.read("conns");
        self.set.read(s);
        self.stamps.held.get(s).into_iter().flatten().filter(|id| !self.serves(**id, s)).filter_map(|id| self.on.get(id).copied()).collect()
    }

    /// Moves at every change that could make a peer share something (§1 Redial).
    pub fn changed_end(&self) -> u64 {
        self.set.end()
    }

    /// Keep or close (§1), opens' part: nothing shared but what counts for nothing, of which this side `read` the peer's
    /// entries to their end, and nothing under way.
    pub fn idle(&self, conn: ConnId, read: impl Fn(&Unit) -> bool) -> bool {
        let Some(c) = self.conns.get(&conn) else { return false };
        let found = self.record_on(conn).is_some_and(|r| r.told.is_some() && r.members.iter().all(|(s, m)| !m.counts && read(s)));
        c.runs() && c.held.is_empty() && found && c.share.idle()
    }

    /// What the peer owes of opens beside replies (spec/sync-streams.md §1 Stall): whom it shows and the record, an answer to
    /// each page, its size and its list. What moves as it answers, while some is owed.
    pub fn owed(&self, conn: ConnId) -> Option<u64> {
        let c = self.conns.get(&conn)?;
        if c.took() { c.share.owed().then_some(c.share.answers) } else { Some(u64::MAX) }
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
        self.records.get(&self.conns.get(&conn)?.rec()?)
    }

    fn source_of(&self, conn: ConnId) -> Option<Source> {
        let id = self.conns.get(&conn)?.rec()?;
        self.source(id)
    }

    /// Where record `id`'s rows live.
    fn source(&self, id: RecordId) -> Option<Source> {
        match self.records.get(&id)?.kept() {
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

    // ---- who the two sides are (§2) ----

    /// Dialer: looks for whom it dialed.
    fn seek(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some(b) = ctx.wire.bind(conn).filter(|b| b.dialer) else { return };
        // (its name went while it was being dialed)
        let Some(name) = ctx.holds.seeks(conn) else { return ctx.wire.close(conn, "nobody to look for there") };
        let (d, l) = b.challenges();
        ctx.wire.request(conn, Msg::Seek { id: 0, tag: seek_tag(&name, &b.binding.listener_key, d, l) });
    }

    /// Listener: shows the actor of its name sought.
    fn sought(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, tag: [u8; 32], moved: &mut Vec<Moved>) {
        let Some(b) = ctx.wire.bind(conn).filter(|b| !b.dialer && !self.conns.contains_key(&conn)) else {
            return ctx.wire.answer(conn, id, Msg::Error { id, code: Code::MALFORMED });
        };
        let (d, l) = b.challenges();
        let own = ctx.holds.names().into_iter().find(|(_, n)| seek_tag(n, &b.binding.listener_key, d, l) == tag);
        let found = own.and_then(|(a, n)| Some((n, ctx.holds.prove(&a, &b.binding, true)?)));
        let Some((name, proof)) = found else { return ctx.wire.answer(conn, id, Msg::Found { id, found: None }) };
        self.join(conn, b, Some(proof.by.clone()), None);
        ctx.wire.answer(conn, id, Msg::Found { id, found: Some((found_tag(&name, &b.binding.listener_key, d, l), proof)) });
        self.look(ctx, conn, moved);
    }

    /// Dialer: whom it found.
    ///
    /// Invariant (security): only who knows a name is found by it. What was sought sent back proves nothing, else any stranger
    /// dialed, as one on the LAN, would be shown whom that name's node is to be.
    fn found(&mut self, ctx: &mut Ctx, conn: ConnId, found: Option<([u8; 32], Proof)>, moved: &mut Vec<Moved>) {
        let Some(b) = ctx.wire.bind(conn).filter(|_| !self.conns.contains_key(&conn)) else { return };
        // (anybody can prove the public)
        let Some((tag, proof)) = found.filter(|(_, p)| !p.by.actor.is_public()) else {
            moved.push(Moved::Useless(conn));
            return ctx.wire.close(conn, "nobody sought is there");
        };
        let (d, l) = b.challenges();
        let Some(name) = ctx.holds.seeks(conn).filter(|n| found_tag(n, &b.binding.listener_key, d, l) == tag) else {
            return ctx.wire.close(conn, "found what was not sought");
        };
        self.join(conn, b, None, Some((name, vec![Claim::new(proof, b.binding, true)])));
        moved.push(Moved::Found(conn, name));
        self.look(ctx, conn, moved);
    }

    fn join(&mut self, conn: ConnId, bind: Bind, shown: Option<SignedBy>, peer: Option<(Name, Vec<Claim>)>) {
        let (held, share, show) = Default::default();
        self.conns.insert(conn, Conn { bind, shown, link: false, peer, standing: Standing::No, phase: Phase::Waiting, sides: Arc::default(), held, held_bytes: 0, share, show, asked: None });
        self.stamps.peers.wrote("conns", true);
    }

    /// The peer's proof: the dialer's first, or either's again as its actor's keys changed.
    fn proved(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, name: Name, proof: Proof, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get_mut(&conn) else { return ctx.wire.answer(conn, id, Msg::Error { id, code: Code::MALFORMED }) };
        if c.peer().is_some_and(|p| p != (proof.by.actor, name)) {
            return ctx.wire.close(conn, "a second actor shown");
        }
        let stood = c.peer.take().and_then(|(_, mut claims)| claims.pop()).filter(|_| c.standing == Standing::Yes);
        c.peer = Some((name, [Claim::new(proof, c.bind.binding, c.bind.dialer)].into_iter().chain(stood).collect()));
        ctx.wire.answer(conn, id, Msg::Ok { id });
        self.look(ctx, conn, moved);
    }

    /// Reads again what the actors shown on `conn` come to, and does what follows.
    fn look(&mut self, ctx: &mut Ctx, conn: ConnId, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get(&conn).filter(|c| c.phase != Phase::Over) else { return };
        let shown = Shown { own: c.own(), peer: c.peer().map(|p| p.0), claims: c.peer.iter().flat_map(|p| p.1.iter().cloned()).collect(), record: false };
        let Seen { sides, stands, latest, forged, signs } = ctx.holds.seen(Party::Conn(conn), Some(shown));
        if forged {
            return ctx.wire.close(conn, "a proof that does not verify");
        }
        // whether or not the peer's stands: each may be by the keys that the other's succession replaced
        if let Some(own) = c.own().filter(|_| signs.is_some() && c.shown != signs) {
            self.show_as(ctx, conn, own);
        }
        if !stands && self.lapses(ctx, conn) {
            return;
        }
        let Some(c) = self.conns.get_mut(&conn) else { return };
        if let Some((_, claims)) = c.peer.as_mut().filter(|_| latest) {
            claims.truncate(1);
        }
        let was = std::mem::replace(&mut c.standing, if stands { Standing::Yes } else { Standing::No });
        // (one that stays is the same still: `Sharing::stated_as`)
        let turned = c.sides != sides;
        if turned {
            c.sides = sides;
        }
        let (own, peer, dialer, rec) = (c.own(), c.peer(), c.bind.dialer, c.rec());
        if let Some(src) = rec.filter(|_| matches!(was, Standing::Replaced(_))).and_then(|r| self.source(r)) {
            self.stamps.connected.wrote(&src, true);
        }
        if let Some((actor, name)) = peer {
            if dialer && stands && self.met.get(&name) != Some(&actor) {
                self.met.insert(name, actor);
            }
            self.stamps.connected.wrote(&("at", name), true);
        }
        if turned {
            self.stamps.connected.wrote(&("side", conn), true);
            self.stamps.peers.wrote("conns", true);
            if let Some(rid) = rec {
                self.asked_again(rid);
                self.weigh_all(rid, moved);
            }
        }
        if dialer && own.is_none() {
            self.show_whom(ctx, conn, moved);
        } else if stands && was != Standing::Yes && let Some(rid) = rec {
            self.one_per_pair(ctx, conn, rid, moved);
        }
    }

    /// The peer's proof on `conn` stands no more. Whether the connection waits for one by its new keys: it is told what
    /// replaced the old, and what the two share is neither served nor taken back until it proves these, or answered and did
    /// not.
    ///
    /// Invariant (security): it runs no more from here, so nothing is served on the proof that ended; and one that cannot
    /// prove the new keys is taken for nobody as soon as it answers, or stalls.
    fn lapses(&mut self, ctx: &mut Ctx, conn: ConnId) -> bool {
        let Some(c) = self.conns.get(&conn).filter(|c| c.took()) else { return false };
        match c.standing {
            Standing::No => return false,
            Standing::Replaced(_) => return !c.gave_none(),
            Standing::Yes => {}
        }
        let Some(by) = c.peer.as_ref().and_then(|p| p.1.last()).map(|c| c.proof.by.clone()) else { return false };
        let replaced = ctx.holds.replaced_by(&by);
        if replaced.is_empty() {
            return false;
        }
        for shown in show::pages(ctx.holds.shown(&replaced)) {
            ctx.wire.push(conn, Msg::Ended { address: show::address(Unit::Keys(by.actor)), shown });
        }
        self.send_receipt(ctx, conn, Vec::new(), Vec::new());
        let src = self.source_of(conn);
        if let Some(c) = self.conns.get_mut(&conn) {
            c.standing = Standing::Replaced(c.share.pages.len());
        }
        if let Some(src) = src {
            self.stamps.connected.wrote(&src, true);
        }
        true
    }

    /// Proves `own` on `conn`. Whether it could.
    fn show_as(&mut self, ctx: &mut Ctx, conn: ConnId, own: ActorId) -> bool {
        let Some((b, to)) = self.conns.get(&conn).map(|c| (c.bind, c.peer())) else { return false };
        let Some(proof) = ctx.holds.prove(&own, &b.binding, !b.dialer) else { return false };
        // (a listener proves its new keys while the dialer has shown nobody yet; only a dialer shows the public)
        let name = ctx.holds.name_to(&own, &to.map(|p| p.1).unwrap_or_default());
        if let Some(c) = self.conns.get_mut(&conn) {
            c.shown = Some(proof.by.clone());
        }
        ctx.wire.request(conn, Msg::Prove { id: 0, name, proof });
        true
    }

    /// Dialer: shows one of this node's actors, if it is to (§2 Whom to show). With the listener's proof not standing, and
    /// none to show for a link or locator, it waits for the listener's key unit.
    fn show_whom(&mut self, ctx: &mut Ctx, conn: ConnId, moved: &mut Vec<Moved>) {
        let Some(((peer, name), stands, waits)) = self.conns.get(&conn).and_then(|c| Some((c.peer()?, c.standing == Standing::Yes, c.phase == Phase::Waiting))) else { return };
        let on = self.shown_at(&name);
        let asked = ctx.holds.asks_as(&name).into_iter().find(|a| !on.contains(&a.0));
        let pick = asked.or_else(|| if stands { ctx.holds.meets_as(&peer).into_iter().find(|a| !on.contains(a)).map(|a| (a, false)) } else { None });
        match pick {
            Some((own, link)) if self.show_as(ctx, conn, own) => {
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.link = link;
                }
                moved.push(Moved::Showed(conn, name, own));
                self.look(ctx, conn, moved);
                if waits && !link && stands {
                    self.offer_records(ctx, conn);
                } else if waits {
                    self.no_record(ctx, conn);
                }
            }
            None if !stands => if waits { self.no_record(ctx, conn) },
            _ => {
                moved.push(Moved::Useless(conn));
                ctx.wire.close(conn, "nobody to show there");
            }
        }
    }

    /// The sides of record `id`, which no connection holds, may have moved.
    fn look_at_record(&mut self, ctx: &mut Ctx, id: RecordId, moved: &mut Vec<Moved>) {
        let Some((own, peer, _)) = self.records.get(&id).and_then(|r| r.of) else { return };
        let sides = ctx.holds.seen(Party::Record(id), Some(Shown { own: Some(own), peer: Some(peer), claims: Vec::new(), record: true })).sides;
        if let Some(r) = self.records.get_mut(&id) {
            r.sides = sides;
        }
        if !self.on.contains_key(&id) {
            self.stamps.peers.wrote("conns", true);
            self.asked_again(id);
            self.weigh_all(id, moved);
        }
    }

    // ---- records (§5) ----

    /// Dialer: the records held of the two actors shown and the listener's name.
    fn offer_records(&mut self, ctx: &mut Ctx, conn: ConnId) {
        let Some((bind, of)) = self.conns.get(&conn).and_then(|c| Some((c.bind, c.of()?))) else { return };
        let held = ctx.store.with_read(|t| t.records_of(&digest(&of)));
        let mut listed: Vec<(RecordId, [u8; 32])> = self.ok(held).unwrap_or_default().into_iter().map(|r| (r.id, r.r)).collect();
        listed.truncate(MAX_RESUME_TAGS);
        let (d, l) = bind.challenges();
        let tags = listed.iter().map(|(id, r)| (resume_tag(r, &bind.binding.listener_key, d, l), self.rec_pos(ctx, *id).peer)).collect();
        let nonce = random(ctx.holds.rng());
        if let Some(c) = self.conns.get_mut(&conn) {
            let ran = c.rec();
            c.phase = Phase::Resuming { nonce, listed, ran };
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

    /// A new record: one of somebody is written now, before an answer names it.
    fn new_record(&mut self, ctx: &mut Ctx, r: [u8; 32], of: Option<Of>) -> RecordId {
        let made = of.map(|of| ctx.store.with_tx(|t| t.record_create(r, &digest(&of)))).transpose();
        let id = self.ok(made).flatten().unwrap_or_else(|| random(ctx.holds.rng()));
        self.records.insert(id, Record { r, of, ..Record::default() });
        if of.is_some() {
            self.dirty(id).core = true;
        }
        id
    }

    fn agree(&mut self, conn: ConnId, id: RecordId) {
        if let Some(c) = self.conns.get_mut(&conn) {
            c.phase = Phase::Agreed(id);
        }
    }

    /// Listener: a Resume.
    fn resume(&mut self, ctx: &mut Ctx, conn: ConnId, id: Id, theirs: [u8; 32], tags: &[([u8; 32], Option<RecordAt>)], moved: &mut Vec<Moved>) {
        let bare = |r| self.records.get(&r).is_some_and(|r| !r.kept());
        let Some(c) = self.conns.get(&conn).filter(|c| !c.bind.dialer && (c.phase == Phase::Waiting || c.rec().is_some_and(bare))) else {
            return ctx.wire.answer(conn, id, Msg::Error { id, code: Code::MALFORMED });
        };
        let (bind, of) = (c.bind, c.of());
        let Some(of) = of else {
            return ctx.wire.answer(conn, id, Msg::Error { id, code: Code::REFUSED });
        };
        let (d, l) = bind.challenges();
        let held = ctx.store.with_read(|t| t.records_of(&digest(&of)));
        let held = self.ok(held).unwrap_or_default();
        let mine: BTreeMap<[u8; 32], (RecordId, [u8; 32])> = held.into_iter().map(|r| (resume_tag(&r.r, &bind.binding.listener_key, d, l), (r.id, r.r))).collect();
        // one the dialer was given a position of that it never had is older than what the dialer was told:
        // as lost. A dishonest dialer costs its own pair alone
        let found = tags.iter().find_map(|(t, at)| mine.get(t).map(|x| (*x, *at))).filter(|((rid, _), at)| at.is_none_or(|at| self.rec_pos(ctx, *rid).names(&at))).map(|x| x.0);
        let ours = random(ctx.holds.rng());
        let (rid, tag, at) = match found {
            Some((rid, r)) => (rid, Some(resumed_tag(&r, &bind.binding.listener_key, d, l)), self.rec_pos(ctx, rid).peer),
            None => (self.new_record(ctx, *pair_key(&theirs, &ours).expose(), Some(of)), None, None),
        };
        self.release(conn, moved);
        ctx.wire.answer(conn, id, Msg::Resumed { id, nonce: ours, tag, at });
        self.agree(conn, rid);
    }

    /// Dialer: the answer to its Resume.
    fn resumed(&mut self, ctx: &mut Ctx, conn: ConnId, theirs: [u8; 32], tag: Option<[u8; 32]>, at: Option<RecordAt>, moved: &mut Vec<Moved>) {
        let Some(c) = self.conns.get(&conn) else { return };
        let Phase::Resuming { nonce, listed, .. } = &c.phase else { return };
        let (bind, nonce, of, listed) = (c.bind, *nonce, c.of(), listed.clone());
        // what the peer sent before it answered is of what the two shared until then, but for what it says of roles, which it
        // says once
        self.release(conn, moved);
        for m in self.conns.get_mut(&conn).map(|c| { c.held_bytes = 0; std::mem::take(&mut c.held) }).unwrap_or_default() {
            match m {
                Incoming::Request(id, _) => ctx.wire.answer(conn, id, Msg::Error { id, code: Code::DECLINED }),
                Incoming::Push(Msg::Ended { address, shown }) => self.told_ended(ctx, conn, &address, &shown),
                Incoming::Push(Msg::Show { address, shown }) => self.told_shown(ctx, conn, &address, &shown),
                _ => {}
            }
        }
        let (d, l) = bind.challenges();
        let found = tag.and_then(|t| listed.iter().find(|(_, r)| resumed_tag(r, &bind.binding.listener_key, d, l) == t).map(|(id, _)| *id));
        match found {
            Some(rid) if at.is_some_and(|at| !self.rec_pos(ctx, rid).names(&at)) => {
                // (a connection that crossed this one may run by it)
                if !self.on.contains_key(&rid) {
                    self.drop_record(ctx, rid);
                }
                ctx.wire.close(conn, "record older than its peer was told");
            }
            Some(rid) => self.agree(conn, rid),
            None => {
                let rid = self.new_record(ctx, *pair_key(&nonce, &theirs).expose(), of);
                self.agree(conn, rid);
            }
        }
    }

    /// Brings record `id` into memory. Whether there is one.
    fn load(&mut self, ctx: &mut Ctx, id: RecordId) -> bool {
        if self.records.contains_key(&id) {
            return true;
        }
        let read = ctx.store.with_read(|t| records::load(t, &id));
        let Some(r) = self.ok(read).flatten() else { return false };
        self.insert_record(ctx, id, r);
        true
    }

    fn insert_record(&mut self, ctx: &mut Ctx, id: RecordId, r: Record) {
        let units: Vec<Unit> = r.members.keys().copied().collect();
        for n in &r.asks {
            self.askers.entry(share::split(n).1).or_default().insert(id);
        }
        self.records.insert(id, r);
        for s in units {
            self.share_index(s, id, true);
        }
        self.look_at_record(ctx, id, &mut Vec::new());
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
                self.insert_record(ctx, id, r);
            }
        }
        self.follow(ctx, moved);
        for id in self.records.keys().copied().collect::<Vec<_>>() {
            self.weigh_all(id, moved);
        }
        self.found_again();
        Ok(())
    }

    /// Every kept record is in memory.
    fn load_all(&mut self, ctx: &mut Ctx) {
        let all = ctx.store.with_read(|t| t.records_all());
        for r in self.ok(all).unwrap_or_default() {
            self.load(ctx, r.id);
        }
    }

    /// The connection takes record `id`: what it shared is this connection's, but for what the sides no longer give.
    fn take(&mut self, ctx: &mut Ctx, conn: ConnId, id: RecordId, moved: &mut Vec<Moved>) {
        if !self.load(ctx, id) {
            return;
        }
        if let Some(stays) = self.one_per_pair(ctx, conn, id, moved) {
            if stays != id && self.records.get(&id).is_some_and(|r| r.kept()) {
                self.drop_record(ctx, id);
            } else if stays != id {
                self.forget_record(id);
            }
            return;
        }
        // what the sides give no more goes before the connection has it: it is shared here at no moment
        let Some(sides) = self.conns.get(&conn).map(|c| c.sides.clone()) else { return };
        let units: Vec<Unit> = self.records.get(&id).map(|r| r.members.keys().copied().collect()).unwrap_or_default();
        for s in &units {
            if !self.serves_as(id, &sides, s) {
                self.owe(id, s.name());
                self.set_member(id, *s, None, moved);
            }
        }
        let Some(c) = self.conns.get_mut(&conn) else { return };
        c.phase = Phase::Running(id);
        let dialer = c.bind.dialer;
        self.on.insert(id, conn);
        self.weigh_all(id, moved);
        let Some(r) = self.records.get_mut(&id) else { return };
        let kept = r.of;
        let newly_met = dialer && !r.met;
        r.met |= dialer;
        if kept.is_some() {
            let d = self.dirty(id);
            d.used = true;
            d.core |= newly_met;
        }
        if let Some(src) = self.source(id) {
            self.stamps.connected.wrote(&src, true);
        }
        if kept.is_some() {
            moved.push(Moved::Taken(conn, id));
        }
        for s in &units {
            self.stamps.members.wrote(&(conn, *s), true);
            self.stamps.peers.wrote(s, true);
        }
        self.stamps.peers.wrote("conns", true);
        if let Some(of) = kept {
            let read = ctx.store.with_read(|t| t.records_of(&digest(&of)));
            let others: Vec<RecordId> = self.ok(read).unwrap_or_default().into_iter().map(|r| r.id).filter(|o| *o != id && !self.on.contains_key(o)).collect();
            for o in others {
                self.drop_record(ctx, o);
            }
        }
        if kept.is_some() {
            // followed from here on, for when the connection lets it go
            self.look_at_record(ctx, id, moved);
        }
        self.begin(ctx, conn);
    }

    /// `conn` lets its record go.
    fn release(&mut self, conn: ConnId, moved: &mut Vec<Moved>) {
        let Some(src) = self.source_of(conn) else {
            // agreed and not taken: a record kept nowhere goes with it
            if let Some(Phase::Agreed(id)) = self.conns.get(&conn).map(|c| c.phase.clone())
                && self.records.get(&id).is_some_and(|r| !r.kept())
            {
                self.records.remove(&id);
            }
            return;
        };
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let Some(rid) = c.rec() else { return };
        c.phase = Phase::Waiting;
        c.share = share::Sharing::default();
        let Some(r) = self.records.get(&rid) else { return };
        for s in r.members.keys() {
            self.stamps.members.wrote(&(conn, *s), false);
            self.stamps.peers.wrote(s, true);
            if let Source::Conn(_) = src {
                self.stamps.record_members.wrote(&(src, *s), false);
                moved.push(Moved::Left(conn, *s, src));
            }
        }
        self.on.remove(&rid);
        self.stamps.connected.wrote(&src, false);
        moved.push(Moved::Released(conn));
        match src {
            Source::Record(rid) => {
                // what counts for nothing is kept in no record: stated anew on the next connection
                let asides: Vec<Unit> = self.records.get(&rid).into_iter().flat_map(|r| &r.members).filter(|x| !x.1.counts).map(|x| *x.0).collect();
                for s in asides {
                    self.owe(rid, s.name());
                    self.set_member(rid, s, None, moved);
                }
            }
            Source::Conn(_) => self.forget_record(rid),
        }
    }

    /// One connection per pair (§1), as `conn` comes to take record `id` or has: of two one lets its record go and closes. Where that is
    /// `conn`, the record the other holds.
    fn one_per_pair(&mut self, ctx: &mut Ctx, conn: ConnId, id: RecordId, moved: &mut Vec<Moved>) -> Option<RecordId> {
        let (c, rec) = (self.conns.get(&conn)?, self.records.get(&id)?);
        let same = |k: &Conn| k.rec().filter(|o| *o == id || c.of().is_some() && k.of() == c.of());
        let (other, k, held) = self.conns.iter().filter(|(o, _)| **o != conn).find_map(|(o, k)| Some((*o, k, same(k)?)))?;
        let theirs = k.bind.pair_order(&self.records.get(&held)?.r);
        // of two one side dialed, the later: the earlier is one it gave up
        let stays = if conn.accepted() == other.accepted() { conn > other } else { c.bind.pair_order(&rec.r) < theirs };
        let loser = if stays { other } else { conn };
        self.release(loser, moved);
        if let Some(k) = self.conns.get_mut(&loser) {
            k.phase = Phase::Over;
            if let Some((name, _)) = &k.peer {
                self.stamps.connected.wrote(&("at", *name), true);
            }
        }
        ctx.wire.close(loser, "one connection per pair");
        (!stays).then_some(held)
    }

    /// Kept record `id`, which no connection holds, goes: its peer is a first contact.
    fn drop_record(&mut self, ctx: &mut Ctx, id: RecordId) {
        if self.load(ctx, id) {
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
    /// shares something.
    pub fn flush(&mut self, store: &mut Store) -> Result<()> {
        if let Some(e) = self.fault.take() {
            return Err(e);
        }
        let listed = self.conns.values().flat_map(|c| match &c.phase {
            Phase::Resuming { listed, .. } => listed.iter().map(|x| x.0).collect(),
            Phase::Agreed(id) => vec![*id],
            _ => Vec::new(),
        });
        let in_use: BTreeSet<RecordId> = self.conns.values().filter_map(Conn::rec).filter(|r| self.records.get(r).is_some_and(|r| r.kept())).chain(listed).collect();
        let dirty = std::mem::take(&mut self.dirty);
        let records = &self.records;
        let gone: BTreeSet<RecordId> = self.dropped.iter().filter(|id| !in_use.contains(*id)).copied().collect();
        let evicted = store.write_records(self.budget, &in_use, &gone, |t| {
            for (id, d) in dirty {
                if let Some(r) = records.get(&id).filter(|r| r.kept()) {
                    records::write(t, &id, r, d)?;
                }
            }
            Ok(())
        })?;
        self.dropped.retain(|id| !gone.contains(id));
        let idle: Vec<RecordId> = self.records.iter().filter(|(id, r)| r.kept() && !in_use.contains(*id) && r.members.is_empty() && !self.owes_end(**id)).map(|x| *x.0).collect();
        for id in evicted.iter().chain(&idle) {
            self.forget_record(*id);
        }
        Ok(())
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
        let r = self.records.get_mut(&rid).filter(|r| r.kept())?;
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
        if let Some(r) = self.records.get_mut(&rid).filter(|r| r.kept() && r.pos.peer != Some(at)) {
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
    fn bind(&self, c: ConnId) -> Option<Bind> {
        let s = self.get(c)?;
        Some(Bind { dialer: s.dialer, binding: *s.binding()?, rank: s.rank })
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
