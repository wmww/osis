//! Hostile peers as honest nodes whose frames pass through a lie (notes/sync-test-harness.md,
//! hostile peers are scripted nodes): the node runs the product's sync with its own keys; the
//! world splits its outgoing bytes into frames (`osis_proto::FrameDecoder`), passes each message
//! after the Hello through the lie and encodes what comes out with the real encoder. A lie can
//! also answer what the node hears (a refusal, a `full` event), and send what the node never
//! would: names it knows (`Knows`), and whatever anyone sent it. What it signs is `bent`'s. Several
//! lies go one after the other. The network itself never alters content (`Loss` is content-blind).

use osis_base::{BlobId, CommitId, Tid};
use osis_blob::{Certificates, Stamp, Unit, UnitName, Wrap};
use osis_proto::limits::{MAX_FETCH_IDS, MAX_PROOFS, TOP_BIT};
use osis_proto::msg::{Named, WantId, flow};
use osis_proto::{Code, Event, Flow, FrameDecoder, Hello, Msg, Proof, Prover, Pull, SourceClass, Stream, UnitsKind, encode_frame};
use osis_sync::{ConnId, Out};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A lie (the library of hostile peers the simulations use).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lie {
    /// Holds every request open: sends no reply (a request it gets is never answered).
    Hold,
    /// Answers every request and states its own naming, but sends no answer page (spec/wire.md
    /// §11.2 Units): it never answers a naming.
    Unanswering,
    /// Sends no Applied: it never reports what it is served, though it pulls on.
    Unreporting,
    /// Lies in its own log by omission: its stream and pull replies show no added entry.
    Withhold,
    /// Lies in its own log: shows each entry it adds as deleted.
    Forget,
    /// Says it is full for every unit it is shown an entry of (spec/sync-streams.md §4 Full),
    /// once per connection, while it takes them all.
    Full,
    /// Refuses every role entry it is shown (spec/sync-streams.md §4 Refused, code 1) and shows none of
    /// them, while it takes them.
    RefuseRoles,
    /// Sends each Delete it takes on to every other peer.
    Replay,
    /// Names every unit of every thing it knows that may be so named, as held so.
    Names(SourceClass),
    /// Asks for all it knows the name of: pulls every unit, fetches every blob and every body under each.
    Asks,
    /// Says it reads every thing it knows, and answers each challenge by what its other peers answer to it, else
    /// by nothing it could know.
    ReadsAll,
    /// Claims by its signature a path to every thing it knows.
    Claims,
    /// Greets each peer with the challenge another greeted it with.
    Echoes,
    /// Sends whatever one peer sends it to the others, as its own.
    Repeats,
    /// Gives, deletes, asks and shows whatever it does again for the next thing it knows.
    Elsewhere,
    /// Gives each entry with this of the entry before.
    Crosses(Of),
    /// Says nothing of these.
    Omits(Of),
    /// Vouches itself for each entry that is no role entry.
    Vouches,
    /// Says nothing more on a connection after so many messages.
    Stops(u8),
    /// Shows each peer all role commits it knows, as what gives its role on each thing and as what ended theirs.
    Shows,
    /// Does not hear how roles ended, nor any role commit by a unit: one that is out goes on as it was.
    Unhearing,
}

/// What of an entry, or of which kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Wrap,
    Stamp,
    Bytes,
    /// Role entries.
    Roles,
    /// Every other.
    Content,
    /// What goes by a log unit.
    Logs,
    /// What tells of roles: Ended and Show.
    Ends,
    /// The names of what it holds.
    Names,
}

/// What a liar knows the names of.
#[derive(Clone, Debug, Default)]
pub struct Knows {
    pub things: Vec<Tid>,
    pub blobs: Vec<BlobId>,
    pub commits: Vec<CommitId>,
    /// Role commits and records it has, in messages.
    pub roles: Vec<Certificates>,
    /// What it signed, and the thing each is on: every peer is shown it.
    pub signed: Vec<(Tid, Certificates)>,
}

impl Knows {
    fn units(&self) -> Vec<Unit> {
        self.things.iter().flat_map(|t| [Unit::thing(*t), Unit::kept(*t), Unit::log(*t)]).collect()
    }

    /// The unit of the same kind of the thing after that of `s`.
    fn next(&self, s: &UnitName) -> Option<UnitName> {
        let all = self.units();
        let i = all.iter().position(|u| u.name() == *s)?;
        all.get((i + 3) % all.len()).map(Unit::name)
    }
}

/// `m` as one hears it who hears of no role.
fn unheard(m: Msg) -> Option<Msg> {
    let silent = |e: &(UnitName, Event)| !matches!(&e.1, Event::Added { wrap, .. } if wrap.is_open());
    match m {
        Msg::Ended { .. } | Msg::Show { .. } => None,
        Msg::Stream(mut s) => {
            s.events.retain(silent);
            Some(Msg::Stream(s))
        }
        Msg::PullReply(mut r) => {
            r.events.retain(silent);
            Some(Msg::PullReply(r))
        }
        m => Some(m),
    }
}

fn address(t: &Tid) -> [u8; 32] {
    Unit::thing(*t).name().0[1..].try_into().unwrap()
}

/// Two to each peer.
const TELLS: u32 = 10;

/// The challenge a node relays: whose it is and how it was asked.
type Asked = (ConnId, u32);

type Given = (Option<Vec<u8>>, Wrap, Option<Stamp>);

/// One connection's frames each way.
#[derive(Clone, Default)]
struct Frames {
    /// The listener's key, where that is the other.
    listener: Option<[u8; 32]>,
    /// The other node, and the challenges each greeted the other with.
    peer: usize,
    greeted: [u8; 32],
    greets: [u8; 32],
    /// The names its node gave the actors it reads, and those the lie did.
    names: BTreeSet<[u8; 32]>,
    more: BTreeMap<[u8; 32], Tid>,
    /// Messages sent; whether the lie said here what it says once.
    sent: u32,
    said: bool,
    /// The record position its node stated last.
    at: Option<osis_proto::msg::RecordAt>,
    out: FrameDecoder,
    out_hello: bool,
    heard: FrameDecoder,
    heard_hello: bool,
}

/// A node's lie and its state: frames per connection, what it owes each connection.
#[derive(Clone)]
pub struct Liar {
    pub lies: Vec<Lie>,
    pub knows: Arc<Knows>,
    /// The peers it lies to; none: all.
    pub only: Option<BTreeSet<usize>>,
    /// The nodes that lie with it.
    pub fellows: BTreeSet<usize>,
    /// Its key actor and its transport key.
    pub key: Option<(osis_crypto::KeyActor, [u8; 32])>,
    /// Along what it stamps.
    pub along: Option<Arc<osis_blob::Along>>,
    /// Requests of the lie's own so far, and whose challenge each passes on.
    asked: u32,
    relayed: BTreeMap<Asked, Asked>,
    last: Option<Given>,
    /// What it repeated, to which peer.
    repeated: BTreeSet<(usize, [u8; 32])>,
    /// How many connections it may yet say all of it on, what it says once: a pair that closes is dialed again
    /// twice a minute, and says no more.
    tells: u32,
    conns: BTreeMap<ConnId, Frames>,
    /// `full` told, per (connection, S).
    told: BTreeSet<(ConnId, UnitName)>,
    /// Messages the lie sends next on each connection.
    owed: BTreeMap<ConnId, Vec<Msg>>,
    /// Deletes sent on so far (`Lie::Replay`).
    pub replayed: u32,
}

/// Each (S, entry added) of a message.
fn added(m: &Msg) -> Vec<(UnitName, BlobId)> {
    let events = match m {
        Msg::Stream(s) => &s.events,
        Msg::PullReply(r) => &r.events,
        _ => return Vec::new(),
    };
    events.iter().filter_map(|(s, e)| added_id(e).map(|b| (*s, b))).collect()
}

fn added_id(e: &Event) -> Option<BlobId> {
    match e {
        Event::Added { blob_id, .. } => Some(*blob_id),
        _ => None,
    }
}

/// A Stream with no cursor carrying `events`.
fn bare_stream(events: Vec<(UnitName, Event)>) -> Msg {
    Msg::Stream(Box::new(Stream { events, cursor: None, report: false, seq: 0 }))
}

impl Liar {
    pub fn new(lies: Vec<Lie>) -> Liar {
        Liar {
            lies,
            knows: Arc::default(),
            only: None,
            fellows: BTreeSet::new(),
            key: None,
            along: None,
            asked: 0,
            relayed: BTreeMap::new(),
            last: None,
            repeated: BTreeSet::new(),
            tells: TELLS,
            conns: BTreeMap::new(),
            told: BTreeSet::new(),
            owed: BTreeMap::new(),
            replayed: 0,
        }
    }

    /// The same liar with no connection.
    pub fn restarted(&self) -> Liar {
        Liar { knows: self.knows.clone(), only: self.only.clone(), fellows: self.fellows.clone(), key: self.key.clone(), along: self.along.clone(), ..Liar::new(self.lies.clone()) }
    }

    fn does(&self, l: Lie) -> bool {
        self.lies.contains(&l)
    }

    /// Whether it lies on `c`.
    fn on(&self, c: &ConnId) -> bool {
        self.conns.get(c).is_some_and(|f| self.only.as_ref().is_none_or(|o| o.contains(&f.peer)))
    }

    /// Whether it says what its node does not, so hears what its node should not.
    fn asks(&self) -> bool {
        self.lies.iter().any(|l| matches!(l, Lie::Asks | Lie::ReadsAll | Lie::Repeats | Lie::Elsewhere | Lie::Unhearing))
    }

    /// `c` goes to `peer`.
    pub fn met(&mut self, c: ConnId, peer: usize, listener: Option<[u8; 32]>) {
        let f = self.conns.entry(c).or_default();
        (f.peer, f.listener) = (peer, listener);
    }

    /// It knows more: it says again what it says once.
    pub fn learns(&mut self, k: Knows) {
        self.knows = Arc::new(k);
        self.tells = TELLS;
        let on: Vec<ConnId> = self.conns.iter().filter(|(c, f)| f.said && self.on(c)).map(|x| *x.0).collect();
        for c in on {
            let more = self.all_once(c);
            self.owed.entry(c).or_default().extend(more);
        }
    }

    /// `m` as a request of the lie's own: an ID its node gives none.
    fn own(&mut self, mut m: Msg) -> Msg {
        self.asked += 1;
        m.set_id(TOP_BIT | (TOP_BIT - 1 - self.asked));
        m
    }

    fn owns(&self, id: u32) -> bool {
        id >= TOP_BIT | (TOP_BIT - 1 - self.asked) && self.asked > 0
    }

    /// The node hears `bytes` on `conn`; `role(S, blob)` says whether an entry is a role entry. What its node is
    /// to hear instead, where that differs.
    pub fn heard(&mut self, conn: ConnId, bytes: &[u8], role: &dyn Fn(&UnitName, &BlobId) -> bool) -> Option<Vec<u8>> {
        if !self.asks() && !self.lies.iter().any(|l| matches!(l, Lie::Full | Lie::RefuseRoles | Lie::Replay | Lie::Echoes | Lie::Claims)) {
            return None;
        }
        let f = self.conns.entry(conn).or_default();
        f.heard.push(bytes);
        let (mut msgs, mut on) = (Vec::new(), Vec::new());
        while let Ok(Some(body)) = f.heard.next_frame() {
            // none on a connection up before the lie
            if !std::mem::replace(&mut f.heard_hello, true) && let Ok(h) = Hello::decode(&body) {
                f.greeted = h.challenge;
                on.extend(encode_frame(&body));
                continue;
            }
            let m = Msg::decode(&body).ok();
            msgs.push((m, body));
        }
        let mut heard = Vec::new();
        for (m, body) in msgs {
            let Some(m) = m else { continue };
            heard.push(m.clone());
            if self.takes(conn, &m) {
                continue;
            }
            let Some(m) = (if self.does(Lie::Unhearing) { unheard(m) } else { on.extend(encode_frame(&body)); continue }) else { continue };
            on.extend(encode_frame(&m.encode()));
        }
        let replays = self.does(Lie::Replay);
        for m in heard.iter().filter(|m| replays && matches!(m, Msg::Delete { .. })) {
            for c in self.conns.keys().filter(|c| **c != conn) {
                let mut m = m.clone();
                // an ID its node gives no request
                self.replayed += 1;
                m.set_id(TOP_BIT - self.replayed);
                self.owed.entry(*c).or_default().push(m);
            }
        }
        if self.does(Lie::Repeats) {
            heard.iter().for_each(|m| self.repeats(conn, m));
        }
        for (s, b) in heard.iter().flat_map(added) {
            let event = if self.does(Lie::Full) && self.told.insert((conn, s)) {
                Event::Full(true)
            } else if self.does(Lie::RefuseRoles) && role(&s, &b) {
                Event::Refused(b, Code::REFUSED)
            } else {
                continue;
            };
            self.owed.entry(conn).or_default().push(bare_stream(vec![(s, event)]));
        }
        self.asks().then_some(on)
    }

    /// Whether `m`, heard on `c`, is for the lie alone: an answer to what it asked, or a challenge for an actor its
    /// node did not name.
    fn takes(&mut self, c: ConnId, m: &Msg) -> bool {
        match m {
            Msg::Challenge { id, name, sets } => {
                let Some(t) = self.conns.get(&c).filter(|f| !f.names.contains(name)).and_then(|f| f.more.get(name)).copied() else { return false };
                let others: Vec<(ConnId, [u8; 32])> = self.conns.iter().filter(|(d, f)| **d != c && f.said && !self.fellows.contains(&f.peer)).map(|(d, f)| (*d, osis_crypto::actor_name(&t, &f.greets))).collect();
                for (d, name) in others {
                    let m = self.own(Msg::Challenge { id: 0, name, sets: sets.clone() });
                    self.relayed.insert((d, m.id()), (c, *id));
                    self.owed.entry(d).or_default().push(m);
                }
                if !self.relayed.values().any(|x| *x == (c, *id)) {
                    self.owed.entry(c).or_default().push(Msg::Answer { id: *id, shown: Some((0, [7; 32])) });
                }
                true
            }
            m if m.flow() == Flow::Reply && self.owns(m.id()) => {
                if let Some(to) = self.relayed.remove(&(c, m.id())) {
                    let shown = if let Msg::Answer { shown, .. } = m { *shown } else { None };
                    let last = !self.relayed.values().any(|x| *x == to);
                    if shown.is_some() || last {
                        self.relayed.retain(|_, x| *x != to);
                        self.owed.entry(to.0).or_default().push(Msg::Answer { id: to.1, shown: shown.or(Some((0, [7; 32]))) });
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// Sends `m`, heard on `from`, to every other peer, once to each, as what may come unasked.
    fn repeats(&mut self, from: ConnId, m: &Msg) {
        let m = match m {
            Msg::Proved { proofs, .. } => Msg::Prove { id: 0, proofs: proofs.clone() },
            Msg::PullReply(r) => bare_stream(r.events.iter().filter(|e| !matches!(e.1, Event::Began)).cloned().collect()),
            Msg::Stream(s) => bare_stream(s.events.iter().filter(|e| !matches!(e.1, Event::Began)).cloned().collect()),
            Msg::Prove { .. } | Msg::Delete { .. } | Msg::Show { .. } | Msg::Ended { .. } | Msg::Units { .. } | Msg::Applied { .. } | Msg::Resume { .. } => m.clone(),
            _ => return,
        };
        let is = osis_base::hash::hash(&m.encode());
        let to: Vec<ConnId> = self.conns.iter().filter(|(c, f)| **c != from && f.out_hello && !self.fellows.contains(&f.peer) && self.on(c)).map(|x| *x.0).collect();
        for c in to {
            if self.conns.get(&c).is_some_and(|f| self.repeated.insert((f.peer, is))) {
                let m = if m.flow() == Flow::Request { self.own(m.clone()) } else { m.clone() };
                self.owed.entry(c).or_default().push(m);
            }
        }
    }

    /// The lies applied to one message the node sends on `c`.
    fn told(&mut self, c: ConnId, m: Msg) -> Vec<Msg> {
        if !self.on(&c) {
            return vec![m];
        }
        if let Msg::Units { at: Some(at), .. } = &m {
            self.conns.entry(c).or_default().at = Some(*at);
        }
        let mut out = vec![m];
        for l in self.lies.clone() {
            out = out.into_iter().flat_map(|m| self.told_by(l, c, m)).collect();
        }
        if out.iter().any(|m| matches!(m, Msg::Units { .. })) && !std::mem::replace(&mut self.conns.entry(c).or_default().said, true) {
            out.extend(self.all_once(c));
        }
        out
    }

    /// What each lie says once on connection `c`, and what it signed.
    fn all_once(&mut self, c: ConnId) -> Vec<Msg> {
        let Some(left) = self.tells.checked_sub(1) else { return Vec::new() };
        self.tells = left;
        let at = self.conns.get(&c).and_then(|f| f.at);
        let mut out: Vec<Msg> = self.lies.clone().into_iter().flat_map(|l| self.once(l, at)).collect();
        out.extend(self.knows.signed.iter().map(|(t, c)| Msg::Show { address: address(t), shown: c.clone() }));
        out
    }

    /// What `l` says once on a connection.
    fn once(&mut self, l: Lie, at: Option<osis_proto::msg::RecordAt>) -> Vec<Msg> {
        let k = self.knows.clone();
        let units = k.units();
        match l {
            Lie::Names(class) => {
                let fits = |u: &&Unit| match class {
                    SourceClass::Reader => u.kind != osis_blob::UnitKind::Log,
                    SourceClass::Store => u.kind == osis_blob::UnitKind::Kept,
                    SourceClass::Wanted => u.kind != osis_blob::UnitKind::Kept,
                    SourceClass::Follower => u.kind == osis_blob::UnitKind::Log,
                };
                let units: Vec<Named> = units.iter().filter(fits).map(|u| Named::new(u.name(), Some(class))).collect();
                units.chunks(64).map(|p| Msg::Units { kind: UnitsKind::Name, n: 0, round: 0, units: p.to_vec(), more: false, at }).collect()
            }
            Lie::Asks => {
                let joins = units.iter().map(|u| (u.name(), None)).collect();
                let mut out = vec![Msg::Pull(Box::new(Pull { id: 0, cursor: None, joins, inline_limit: 65_536, max_reply: 1 << 20, follow: true, ephemeral: true, anchor: None }))];
                for u in &units {
                    out.extend(k.blobs.chunks(MAX_FETCH_IDS).map(|b| Msg::Fetch { id: 0, max_reply: 1 << 20, ids: vec![(u.name(), b.to_vec())] }));
                    out.extend(k.commits.chunks(MAX_FETCH_IDS).map(|b| Msg::Want { id: 0, max_reply: 1 << 20, ids: vec![(u.name(), b.iter().map(|c| WantId { commit: *c, ends: None }).collect())] }));
                }
                out.into_iter().map(|m| self.own(m)).collect()
            }
            Lie::Shows => k.things.iter().flat_map(|t| k.roles.iter().flat_map(|r| [Msg::Show { address: address(t), shown: r.clone() }, Msg::Ended { address: address(t), shown: r.clone() }])).collect(),
            _ => Vec::new(),
        }
    }

    fn told_by(&mut self, l: Lie, c: ConnId, m: Msg) -> Vec<Msg> {
        match (l, m) {
            (Lie::Stops(n), m) => {
                let f = self.conns.entry(c).or_default();
                f.sent += 1;
                if f.sent > u32::from(n) { Vec::new() } else { vec![m] }
            }
            (Lie::Hold, m) if flow(m.kind()) == Some(Flow::Reply) => Vec::new(),
            (Lie::Unanswering, Msg::Units { kind: UnitsKind::Answer, .. }) | (Lie::Unreporting, Msg::Applied { .. }) => Vec::new(),
            (Lie::Omits(Of::Ends), Msg::Ended { .. } | Msg::Show { .. }) => Vec::new(),
            (Lie::Omits(Of::Names), Msg::Units { kind, n, round, more, at, .. }) => vec![Msg::Units { kind, n, round, units: Vec::new(), more, at }],
            (Lie::Omits(Of::Logs), Msg::Units { kind, n, round, mut units, more, at }) => {
                units.retain(|u| u.unit.0[0] != 2);
                vec![Msg::Units { kind, n, round, units, more, at }]
            }
            (Lie::Claims, Msg::Prove { id, proofs }) => vec![Msg::Prove { id, proofs: self.claims(c, proofs) }],
            (Lie::Claims, Msg::Proved { id, proofs }) => vec![Msg::Proved { id, proofs: self.claims(c, proofs) }],
            (Lie::ReadsAll, Msg::Actors { mut names }) => {
                let k = self.knows.clone();
                let f = self.conns.entry(c).or_default();
                f.names.extend(&names);
                if f.more.is_empty() {
                    f.more = k.things.iter().map(|t| (osis_crypto::actor_name(t, &f.greeted), *t)).filter(|(n, _)| !f.names.contains(n)).collect();
                    names.extend(f.more.keys());
                }
                vec![Msg::Actors { names }]
            }
            (Lie::Withhold | Lie::Forget | Lie::RefuseRoles | Lie::Crosses(_) | Lie::Omits(_) | Lie::Vouches, Msg::Stream(mut s)) => {
                s.events = self.log(l, s.events);
                vec![Msg::Stream(s)]
            }
            (Lie::Withhold | Lie::Forget | Lie::RefuseRoles | Lie::Crosses(_) | Lie::Omits(_) | Lie::Vouches, Msg::PullReply(mut r)) => {
                r.events = self.log(l, r.events);
                vec![Msg::PullReply(r)]
            }
            (Lie::Elsewhere, m) => {
                let k = self.knows.clone();
                let events = |e: &[(UnitName, Event)]| -> Option<Msg> {
                    let e: Vec<_> = e.iter().filter(|(_, e)| !matches!(e, Event::Began)).filter_map(|(s, e)| Some((k.next(s)?, e.clone()))).collect();
                    (!e.is_empty()).then(|| bare_stream(e))
                };
                let next = |a: &[u8; 32]| {
                    let i = k.things.iter().position(|t| address(t) == *a)?;
                    Some(address(&k.things[(i + 1) % k.things.len()]))
                };
                let again = match &m {
                    Msg::Stream(s) => events(&s.events),
                    Msg::PullReply(r) => events(&r.events),
                    Msg::Delete { unit, items, .. } => k.next(unit).map(|unit| Msg::Delete { id: 0, unit, items: items.clone() }),
                    Msg::Fetch { max_reply, ids, .. } => Some(Msg::Fetch { id: 0, max_reply: *max_reply, ids: ids.iter().filter_map(|(u, b)| Some((k.next(u)?, b.clone()))).collect() }),
                    Msg::Show { address, shown } => next(address).map(|address| Msg::Show { address, shown: shown.clone() }),
                    Msg::Ended { address, shown } => next(address).map(|address| Msg::Ended { address, shown: shown.clone() }),
                    _ => None,
                };
                let again = again.map(|m| if m.flow() == Flow::Request { self.own(m) } else { m });
                std::iter::once(m).chain(again).collect()
            }
            (_, m) => vec![m],
        }
    }

    /// `proofs`, and more of its node's by each way through what its first claims to each thing it knows.
    fn claims(&self, c: ConnId, mut proofs: Vec<Proof>) -> Vec<Proof> {
        let (Some((key, own)), Some(f), Some(first)) = (&self.key, self.conns.get(&c), proofs.first().cloned()) else { return proofs };
        let room = MAX_PROOFS - proofs.len();
        let more = self.knows.things.iter().flat_map(|t| [vec![*t], first.path.iter().copied().take(1).chain([*t]).collect()]);
        let me = first.node();
        let more: BTreeSet<Vec<Tid>> = more.filter(|p| p.iter().collect::<BTreeSet<_>>().len() == p.len() && !p.iter().any(|t| Some(*t) == me)).collect();
        proofs.extend(more.into_iter().take(room).map(|path| Prover { key: key.clone(), record: first.record.clone(), path }.sign(f.listener.is_none(), &f.greeted, &f.listener.unwrap_or(*own))));
        proofs
    }

    fn log(&mut self, l: Lie, events: Vec<(UnitName, Event)>) -> Vec<(UnitName, Event)> {
        events
            .into_iter()
            .filter_map(|(s, e)| match (l, e) {
                (Lie::Withhold, Event::Added { .. }) => None,
                (Lie::RefuseRoles | Lie::Omits(Of::Roles), Event::Added { wrap, .. }) if wrap.is_open() => None,
                (Lie::Omits(Of::Content), Event::Added { wrap, .. }) if !wrap.is_open() => None,
                (Lie::Omits(Of::Logs), _) if s.0[0] == 2 => None,
                (Lie::Forget, Event::Added { blob_id, .. }) => Some((s, Event::Deleted(blob_id))),
                (Lie::Crosses(of), Event::Added { blob_id, mut blob, mut wrap, mut stamp }) => {
                    let was = self.last.replace((blob.clone(), wrap, stamp.clone()));
                    if let Some((b, w, t)) = was {
                        match of {
                            Of::Wrap => wrap = w,
                            Of::Stamp => stamp = t,
                            _ => blob = blob.and(b),
                        }
                    }
                    Some((s, Event::Added { blob_id, blob, wrap, stamp }))
                }
                (Lie::Vouches, Event::Added { blob_id, blob, wrap, .. }) if !wrap.is_open() => {
                    let (key, along) = (&self.key.as_ref()?.0, self.along.clone()?);
                    let stamp = Stamp::sign(key.sign(), along, &s, &blob_id, &wrap);
                    Some((s, Event::Added { blob_id, blob, wrap, stamp: Some(stamp) }))
                }
                (_, e) => Some((s, e)),
            })
            .collect()
    }

    /// The node's outputs as the lie sends them: each Send's frames after the Hello through the
    /// lie (a partial frame waits for its rest), then what the lie owes each connection.
    pub fn rewrite(&mut self, out: Vec<Out>) -> Vec<Out> {
        let mut res = Vec::with_capacity(out.len());
        for o in out {
            let Out::Send(conn, bytes) = o else {
                if let Out::Close(c) = &o {
                    self.closed(*c);
                }
                res.push(o);
                continue;
            };
            // the challenge of a peer met before, which it greets this one with
            let echo = self.conns.iter().find(|(c, f)| **c != conn && f.heard_hello).map(|x| x.1.greeted).filter(|_| self.does(Lie::Echoes));
            let f = self.conns.entry(conn).or_default();
            f.out.push(&bytes);
            let mut bodies = Vec::new();
            while let Ok(Some(body)) = f.out.next_frame() {
                let hello = !std::mem::replace(&mut f.out_hello, true);
                bodies.push((hello, body));
            }
            // what the lie owes goes first, as a node tells a refusal before it reports the message applied
            let mut sent = Vec::new();
            if bodies.first().is_some_and(|b| !b.0) {
                for m in self.owed.remove(&conn).unwrap_or_default() {
                    sent.extend(encode_frame(&m.encode()));
                }
            }
            for (hello, body) in bodies {
                match (hello, Msg::decode(&body)) {
                    (_, Ok(m)) => {
                        for m in self.told(conn, m) {
                            sent.extend(encode_frame(&m.encode()));
                        }
                    }
                    (true, Err(_)) => {
                        let mut h = Hello::decode(&body).expect("its Hello");
                        h.challenge = echo.unwrap_or(h.challenge);
                        self.conns.entry(conn).or_default().greets = h.challenge;
                        sent.extend(encode_frame(&h.encode()));
                    }
                    _ => sent.extend(encode_frame(&body)),
                }
            }
            if !sent.is_empty() {
                res.push(Out::Send(conn, sent));
            }
        }
        // owed on a connection the node sent nothing on this step
        let owed: Vec<ConnId> = self.owed.keys().copied().filter(|c| self.conns.get(c).is_some_and(|f| f.out_hello)).collect();
        for c in owed {
            let bytes: Vec<u8> = self.owed.remove(&c).unwrap_or_default().iter().flat_map(|m| encode_frame(&m.encode())).collect();
            if !bytes.is_empty() {
                res.insert(0, Out::Send(c, bytes));
            }
        }
        res
    }

    /// The connection `c` closed: what the lie kept of it goes.
    pub fn closed(&mut self, c: ConnId) {
        self.conns.remove(&c);
        self.owed.remove(&c);
        self.told.retain(|(x, _)| *x != c);
        // a challenge passed on there is answered no more
        let lost: Vec<Asked> = self.relayed.iter().filter(|(k, _)| k.0 == c).map(|x| *x.1).collect();
        self.relayed.retain(|k, x| k.0 != c && x.0 != c);
        for to in lost.into_iter().filter(|x| x.0 != c) {
            if !self.relayed.values().any(|x| *x == to) {
                self.owed.entry(to.0).or_default().push(Msg::Answer { id: to.1, shown: None });
            }
        }
    }
}
