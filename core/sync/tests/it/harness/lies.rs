//! Hostile peers as honest nodes whose frames pass through a lie (notes/sync-test-harness.md,
//! hostile peers are scripted nodes): the node runs the product's sync with its own keys; the
//! world splits its outgoing bytes into frames (`osis_proto::FrameDecoder`), passes each message
//! after the Hello through the lie and encodes what comes out with the real encoder. A lie can
//! also answer what the node hears (a refusal, a `full` event), and send what the node never
//! would: names it knows (`Knows`), and whatever anyone sent it. What it signs is `bent`'s. Several
//! lies go one after the other. The network itself never alters content.

use osis_base::{ActorId, BlobId, CommitId, Tid};
use osis_blob::{Certificates, DeleteItem, Stamp, Unit, UnitName, Wrap};
use osis_proto::limits::{MAX_FETCH_IDS, TOP_BIT};
use osis_proto::msg::{Named, WantId, flow};
use osis_proto::{Code, Event, Flow, FrameDecoder, Hello, Msg, Proof, Pull, SourceClass, Stream, UnitsKind, encode_frame};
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
    /// Proves itself as another peer too, by its own signature.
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
    /// Gives each entry it knows the key of with that key in the clear, unstamped, as a role entry goes.
    Bares,
    /// Says nothing more on a connection after so many messages.
    Stops(u8),
    /// Shows each peer all role commits it knows, as what gives its role on each thing and as what ended theirs.
    Shows,
    /// Gives the content it made to everybody, under each unit of its thing, stamped by the keys it has: in what its node
    /// sends of its log, as an entry that comes by itself is not taken.
    Pushes,
    /// Signs a delete of every blob the store had, by the keys it has on each thing.
    Deletes,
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
    /// What goes by a key unit.
    Keys,
    /// What tells of roles: Ended and Show.
    Ends,
    /// The names of what it holds.
    Names,
}

/// What a liar knows the names of.
#[derive(Clone, Debug, Default)]
pub struct Knows {
    pub things: Vec<Tid>,
    pub actors: Vec<ActorId>,
    pub blobs: Vec<BlobId>,
    pub commits: Vec<CommitId>,
    /// Role commits and records it has, in messages.
    pub roles: Vec<Certificates>,
    /// What it signed, and the thing each is on: every peer is shown it.
    pub signed: Vec<(Tid, Certificates)>,
    /// What signs as whoever may write each thing, by the keys it has; the content it made; the blobs to have deleted.
    pub acting_keys: Vec<(Tid, osis_crypto::ActingSecrets)>,
    pub entries: Vec<(UnitName, Event)>,
    pub deletes: Vec<BlobId>,
    /// The keys of the blobs it opened.
    pub keys: BTreeMap<BlobId, osis_crypto::Secret32>,
}

impl Knows {
    /// The wrap of `b` with its key in the clear.
    fn bare(&self, b: &BlobId) -> Option<Wrap> {
        Some(Wrap::Open(osis_crypto::open_wrap(self.keys.get(b)?, 0)))
    }

    fn units(&self) -> Vec<Unit> {
        self.things.iter().flat_map(|t| [Unit::Thing(*t), Unit::Kept(*t)]).chain(self.actors.iter().map(|a| Unit::Keys(*a))).collect()
    }

    /// Who signs on the thing of `s`.
    fn keys_on(&self, s: &UnitName) -> Option<&osis_crypto::ActingSecrets> {
        self.acting_keys.iter().find(|(t, _)| address(t)[..] == s.0[1..]).map(|x| &x.1)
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
    Unit::Thing(*t).name().0[1..].try_into().unwrap()
}

/// Two to each peer.
const TELLS: u32 = 10;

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
    /// What signs as its node root, and its transport key.
    pub key: Option<(osis_crypto::ActingSecrets, [u8; 32])>,
    /// Requests of the lie's own so far.
    asked: u32,
    /// The first proof of each other peer.
    proved: BTreeMap<usize, Proof>,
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
    /// What it has yet to give on each connection (`Lie::Pushes`).
    pushes: BTreeMap<ConnId, Vec<(UnitName, Event)>>,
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
            asked: 0,
            proved: BTreeMap::new(),
            last: None,
            repeated: BTreeSet::new(),
            tells: TELLS,
            conns: BTreeMap::new(),
            told: BTreeSet::new(),
            owed: BTreeMap::new(),
            pushes: BTreeMap::new(),
            replayed: 0,
        }
    }

    /// The same liar with no connection.
    pub fn restarted(&self) -> Liar {
        Liar { knows: self.knows.clone(), only: self.only.clone(), fellows: self.fellows.clone(), key: self.key.clone(), ..Liar::new(self.lies.clone()) }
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
        self.lies.iter().any(|l| matches!(l, Lie::Asks | Lie::Repeats | Lie::Elsewhere | Lie::Unhearing))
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
            if let Msg::Prove { proof: p, .. } | Msg::Found { found: Some((_, p)), .. } = &m
                && let Some(f) = self.conns.get(&conn)
                && !self.fellows.contains(&f.peer)
            {
                self.proved.insert(f.peer, p.clone());
            }
            if m.flow() == Flow::Reply && self.owns(m.id()) {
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

    /// Sends `m`, heard on `from`, to every other peer, once to each, as what may come unasked.
    fn repeats(&mut self, from: ConnId, m: &Msg) {
        let m = match m {
            Msg::Found { found: Some((_, proof)), .. } => Msg::Prove { id: 0, name: [0; 32], proof: proof.clone() },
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
        // (one that took a record states nothing)
        if out.iter().any(|m| matches!(m, Msg::Units { .. } | Msg::Pull(_) | Msg::Stream(_) | Msg::Applied { .. })) && !std::mem::replace(&mut self.conns.entry(c).or_default().said, true) {
            out.extend(self.all_once(c));
        }
        out
    }

    /// What each lie says once on connection `c`, and what it signed.
    fn all_once(&mut self, c: ConnId) -> Vec<Msg> {
        let Some(left) = self.tells.checked_sub(1) else { return Vec::new() };
        self.tells = left;
        let at = self.conns.get(&c).and_then(|f| f.at);
        let mut out: Vec<Msg> = self.lies.clone().into_iter().flat_map(|l| self.once(c, l, at)).collect();
        out.extend(self.knows.signed.iter().map(|(t, c)| Msg::Show { address: address(t), shown: c.clone() }));
        out
    }

    /// What `l` says once on a connection.
    fn once(&mut self, c: ConnId, l: Lie, at: Option<osis_proto::msg::RecordAt>) -> Vec<Msg> {
        let k = self.knows.clone();
        let units = k.units();
        match l {
            Lie::Names(class) => {
                let fits = |u: &&Unit| match class {
                    SourceClass::Reader => u.actor().is_none(),
                    SourceClass::Store => u.is_kept(),
                    SourceClass::Wanted => !u.is_kept(),
                    SourceClass::Open => u.actor().is_some(),
                };
                let units: Vec<Named> = units.iter().filter(fits).map(|u| Named::new(u.name(), Some(class))).collect();
                units.chunks(64).map(|p| Msg::Units { kind: UnitsKind::Name, n: 0, round: 0, units: p.to_vec(), more: false, at }).collect()
            }
            Lie::Asks => {
                let joins = units.iter().map(|u| (u.name(), None)).collect();
                let mut out = vec![Msg::Pull(Box::new(Pull { id: 0, cursor: None, joins, inline_limit: 65_536, max_reply: 1 << 20, follow: true, ephemeral: true }))];
                for u in &units {
                    out.extend(k.blobs.chunks(MAX_FETCH_IDS).map(|b| Msg::Fetch { id: 0, max_reply: 1 << 20, ids: vec![(u.name(), b.to_vec())] }));
                    out.extend(k.commits.chunks(MAX_FETCH_IDS).map(|b| Msg::Want { id: 0, max_reply: 1 << 20, ids: vec![(u.name(), b.iter().map(|c| WantId { commit: *c, ends: None }).collect())] }));
                }
                out.into_iter().map(|m| self.own(m)).collect()
            }
            Lie::Pushes => {
                let stamped = |(s, e): &(UnitName, Event)| {
                    let mut e = e.clone();
                    if let Event::Added { blob_id, wrap, stamp, .. } = &mut e && let Some(by) = k.keys_on(s) {
                        *stamp = Some(Stamp::sign(by, s, blob_id, wrap, &mut osis_crypto::SeededRng::from_u64(0)).unwrap());
                    }
                    (*s, e)
                };
                self.pushes.insert(c, k.entries.iter().map(stamped).collect());
                Vec::new()
            }
            Lie::Deletes => {
                let Some((f, own)) = self.conns.get(&c).zip(self.key.as_ref()) else { return Vec::new() };
                // it dialed where the other listens
                let (dialer_challenge, listener_challenge) = if f.listener.is_some() { (f.greets, f.greeted) } else { (f.greeted, f.greets) };
                let b = osis_sync::session::Binding { dialer_challenge, listener_challenge, listener_key: f.listener.unwrap_or(own.1) };
                let by_listener = f.listener.is_none();
                let items = |by: &osis_crypto::ActingSecrets, s: &UnitName| k.deletes.iter().take(16).map(|d| DeleteItem::sign(by, s, &b.said(by_listener, by.by()), *d, None, &mut osis_crypto::SeededRng::from_u64(0)).unwrap()).collect();
                let out: Vec<Msg> = k.acting_keys.iter().flat_map(|(t, by)| [Unit::Thing(*t), Unit::Kept(*t)].map(|s| Msg::Delete { id: 0, unit: s.name(), items: items(by, &s.name()) })).collect();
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
            (Lie::Omits(Of::Keys), Msg::Units { kind, n, round, mut units, more, at }) => {
                units.retain(|u| u.unit.0[0] != 2);
                vec![Msg::Units { kind, n, round, units, more, at }]
            }
            (Lie::Claims, Msg::Prove { id, name, proof }) => vec![Msg::Prove { id, name, proof: self.claims(c, proof) }],
            (Lie::Claims, Msg::Found { id, found: Some((tag, proof)) }) => vec![Msg::Found { id, found: Some((tag, self.claims(c, proof))) }],
            (Lie::Forget | Lie::RefuseRoles | Lie::Crosses(_) | Lie::Omits(_) | Lie::Vouches | Lie::Bares, Msg::Stream(mut s)) => {
                s.events = self.log(l, s.events);
                vec![Msg::Stream(s)]
            }
            (Lie::Forget | Lie::RefuseRoles | Lie::Crosses(_) | Lie::Omits(_) | Lie::Vouches | Lie::Bares, Msg::PullReply(mut r)) => {
                r.events = self.log(l, r.events);
                vec![Msg::PullReply(r)]
            }
            (Lie::Pushes, Msg::Stream(mut s)) if s.cursor.is_some() => {
                s.events.extend(self.pushes.remove(&c).unwrap_or_default());
                vec![Msg::Stream(s)]
            }
            (Lie::Pushes, Msg::PullReply(mut r)) => {
                r.events.extend(self.pushes.remove(&c).unwrap_or_default());
                vec![Msg::PullReply(r)]
            }
            (Lie::Bares, Msg::FetchReply { id, mut items }) => {
                for x in &mut items {
                    if let (Some((_, wrap, stamp)), Some(w)) = (&mut x.entry, self.knows.bare(&x.blob_id)) {
                        (*wrap, *stamp) = (w, None);
                    }
                }
                vec![Msg::FetchReply { id, items }]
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

    /// What another peer proved, over signatures by this one's keys; `proof` before it met one.
    fn claims(&self, c: ConnId, proof: Proof) -> Proof {
        let theirs = self.conns.get(&c).and_then(|f| self.proved.iter().find(|(p, _)| **p != f.peer));
        theirs.map(|(_, x)| Proof { by: x.by.clone(), sigs: proof.sigs.clone() }).unwrap_or(proof)
    }

    fn log(&mut self, l: Lie, events: Vec<(UnitName, Event)>) -> Vec<(UnitName, Event)> {
        events
            .into_iter()
            .filter_map(|(s, e)| match (l, e) {
                (Lie::RefuseRoles | Lie::Omits(Of::Roles), Event::Added { wrap, .. }) if wrap.is_open() => None,
                (Lie::Omits(Of::Content), Event::Added { wrap, .. }) if !wrap.is_open() => None,
                (Lie::Omits(Of::Keys), _) if s.0[0] == 2 => None,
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
                    let by = self.knows.keys_on(&s).or(self.key.as_ref().map(|k| &k.0))?;
                    let stamp = Stamp::sign(by, &s, &blob_id, &wrap, &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
                    Some((s, Event::Added { blob_id, blob, wrap, stamp: Some(stamp) }))
                }
                (Lie::Bares, Event::Added { blob_id, blob, .. }) if self.knows.bare(&blob_id).is_some() => {
                    let wrap = self.knows.bare(&blob_id)?;
                    Some((s, Event::Added { blob_id, blob, wrap, stamp: None }))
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
        self.pushes.remove(&c);
        self.told.retain(|(x, _)| *x != c);
    }
}
