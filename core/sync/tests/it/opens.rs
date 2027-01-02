//! `osis_sync::opens` alone (spec/sync-opens.md §2-§6): nodes whose grants are plain facts (`Facts`), joined by
//! links that carry messages in order. A test states what each node holds and reads what the two share.

use osis_base::{ActorId, CommitId, Role, Tid, Value};
use osis_blob::{Certificates, Unit};
use osis_crypto::{ActingSecret, NodeRng, Secret32, SeededRng, ActingSecrets};
use osis_base::memo::{Memo, unrecorded};
use osis_engine::sync::{By, Roles};
use osis_proto::msg::Flow;
use osis_proto::{Id, Msg, Proof, SourceClass, UnitsKind};
use osis_store::{MemoryBackend, MemoryRoot};
use osis_sync::Store;
use osis_sync::opens::holds::{OwnEnd, Seen, Shown};
use osis_sync::opens::{Bind, Ctx, Due, Holds, Moved, Name, Naming, Opens, Party, Sides, Wire};
use osis_sync::session::{Binding, Incoming, To};
use osis_sync::store::Source;
use osis_sync::types::ConnId;
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

/// What a thing's write says: whose role, and what it is from then on.
type Write = (ActorId, Option<Role>);

/// The writes held of each thing, by number.
type Held = BTreeMap<Tid, BTreeMap<u8, Write>>;

fn t(n: u8) -> Tid {
    Tid::from_bytes([n; 24])
}

/// Node `n`'s own actor.
fn a(n: usize) -> ActorId {
    ActorId::from_bytes([200 + n as u8; 32])
}

/// Node `n`'s name for `actor`, and its key.
fn name(n: usize, actor: ActorId) -> Name {
    osis_crypto::kdf::node_name(&name_key(n, actor), &actor)
}

fn name_key(n: usize, actor: ActorId) -> [u8; 32] {
    osis_base::hash::hash(&[&[n as u8][..], actor.as_bytes()].concat())
}

/// A proof of `actor` by its keys `after` so many successions; nothing here checks what it is over.
fn proof(actor: ActorId, after: u8) -> Proof {
    static MADE: std::sync::Mutex<BTreeMap<(ActorId, u8), Proof>> = std::sync::Mutex::new(BTreeMap::new());
    MADE.lock().unwrap().entry((actor, after)).or_insert_with(|| {
        let seed = osis_base::hash::hash(&[actor.as_bytes(), &[after][..]].concat());
        let s = ActingSecrets::new(actor, [ActingSecret::from_seed(&Secret32::from_bytes(seed))]).unwrap();
        Proof::sign(&s, false, &[0; 32], &[0; 32], &mut SeededRng::from_u64(0)).unwrap()
    }).clone()
}

/// What a node holds, as the engine would say it. Its grants are the writes held: the latest of each actor
/// counts, a write's number being its time.
struct Facts {
    me: usize,
    rng: SeededRng,
    /// The things its strongs reach, and the writes it holds of any.
    strongs: BTreeSet<Tid>,
    writes: Held,
    /// A peer's word founded the kept unit of a thing it reads.
    kept: BTreeSet<Tid>,
    /// Where its own end is a self-revoke that is not out.
    owed: BTreeSet<Tid>,
    /// The own actor of each thing that has one, and how often the keys of each were replaced, as held here.
    own: BTreeMap<Tid, ActorId>,
    succeeded: BTreeMap<ActorId, u8>,
    /// Whom it shows whoever it dials, where not its own actor; `true`: a link's actor.
    asks: Option<(ActorId, bool)>,
    seeks: BTreeMap<ConnId, Name>,
    shown: BTreeMap<(Option<ConnId>, Option<osis_sync::types::RecordId>), Shown>,
    was: Was,
}

/// What `due` compares with.
#[derive(Clone, Default)]
struct Was {
    units: BTreeMap<Unit, Naming>,
    seen: BTreeMap<(Option<ConnId>, Option<osis_sync::types::RecordId>), Seen>,
    lost: BTreeMap<Tid, u8>,
}

impl Facts {
    fn new(me: usize) -> Facts {
        Facts { me, rng: SeededRng::from_u64(me as u64), strongs: BTreeSet::new(), writes: BTreeMap::new(), kept: BTreeSet::new(), owed: BTreeSet::new(), own: BTreeMap::new(), succeeded: BTreeMap::new(), asks: None, seeks: BTreeMap::new(), shown: BTreeMap::new(), was: Was::default() }
    }

    fn grants(&self, x: &Tid) -> BTreeMap<ActorId, (u8, Option<Role>)> {
        self.writes.get(x).into_iter().flatten().map(|(n, (a, r))| (*a, (*n, *r))).collect()
    }

    /// `x`'s best role of `side`'s.
    fn role(&self, x: &Tid, side: &BTreeMap<ActorId, Role>) -> Option<Role> {
        self.grants(x).iter().filter_map(|(a, r)| Some(r.1?.min(*side.get(a)?))).max()
    }

    /// Whom this node is, the public too.
    fn acts(&self) -> BTreeMap<ActorId, Role> {
        let mut out: BTreeMap<ActorId, Role> = [a(self.me), osis_base::ActorId::PUBLIC].into_iter().chain(self.asks.map(|x| x.0)).map(|x| (x, Role::Admin)).collect();
        for _ in 0..self.own.len() {
            for (x, f) in &self.own {
                out.extend(self.role(x, &out).filter(|r| *r >= Read).map(|r| (*f, r)));
            }
        }
        out
    }

    /// The two sides where `own` and `peer` were shown.
    fn sides(&self, own: ActorId, peer: ActorId) -> Sides {
        let mut out = [own, peer].map(|a| BTreeMap::from([(a, Role::Admin)]));
        for _ in 0..self.own.len() {
            for (x, f) in &self.own {
                if let [Some(l), Some(r)] = out.each_ref().map(|s| self.role(x, s).filter(|r| *r >= Read)) {
                    out[0].insert(*f, l);
                    out[1].insert(*f, r);
                }
            }
        }
        out[1].insert(osis_base::ActorId::PUBLIC, Role::Admin);
        let [own, peer] = out.map(|s| s.into_iter().map(|(a, r)| (By::Now(a), r)).collect());
        Sides { own, peer }
    }

    fn see(&self, x: &Shown) -> Seen {
        let after = |a: &ActorId| self.succeeded.get(a).copied().unwrap_or(0);
        let stands = x.record || x.claims.iter().any(|c| c.proof.by == proof(c.proof.by.actor, after(&c.proof.by.actor)).by);
        let sides = match (x.own, x.peer.filter(|_| stands)) {
            (Some(own), Some(peer)) => self.sides(own, peer),
            (Some(own), None) => Sides { own: [(By::Now(own), Role::Admin)].into(), peer: [(By::Now(osis_base::ActorId::PUBLIC), Role::Admin)].into() },
            _ => Sides::default(),
        };
        Seen { sides: sides.into(), stands, latest: x.claims.first().is_some_and(|c| c.proof.by == proof(c.proof.by.actor, after(&c.proof.by.actor)).by), forged: false, signs: x.own.filter(|_| !x.record).map(|a| proof(a, after(&a)).by) }
    }

    fn units_now(&self, acts: &BTreeMap<ActorId, Role>) -> BTreeMap<Unit, Naming> {
        let mut out = BTreeMap::new();
        let me: BTreeSet<ActorId> = [a(self.me)].into_iter().chain(self.asks.map(|x| x.0)).collect();
        let keys = Naming { class: SourceClass::Open, to: Roles::new(), names: BTreeSet::new(), behind: BTreeSet::new(), wanted_as: BTreeSet::new() };
        for x in &self.strongs {
            let to: Roles = self.grants(x).into_iter().filter_map(|(a, (_, r))| Some((By::Now(a), r?))).collect();
            let names: BTreeSet<ActorId> = self.grants(x).into_keys().collect();
            let of = |class| {
                let public = class == SourceClass::Wanted || to.contains_key(&By::Now(osis_base::ActorId::PUBLIC));
                let behind = self.own.get(x).filter(|_| class == SourceClass::Reader).into_iter().copied().collect();
                Naming { class, to: to.clone(), names: names.clone(), behind, wanted_as: if public { [me.clone()].into() } else { BTreeSet::new() } }
            };
            match self.role(x, acts) {
                Some(Role::Sync) => drop(out.insert(Unit::Kept(*x), of(SourceClass::Store))),
                None if !self.grants(x).keys().any(|a| acts.contains_key(a)) => drop(out.insert(Unit::Thing(*x), of(SourceClass::Wanted))),
                // one whose role ended: held as it was until let go
                role => {
                    if role.is_some() && self.kept.contains(x) {
                        out.insert(Unit::Kept(*x), of(SourceClass::Reader));
                    }
                    out.insert(Unit::Thing(*x), of(SourceClass::Reader));
                }
            }
        }
        let beside: BTreeSet<ActorId> = out.values().flat_map(|n: &Naming| n.names.union(&n.behind)).copied().chain(me).collect();
        out.extend(beside.into_iter().map(|m| (Unit::Keys(m), keys.clone())));
        out
    }
}

impl Holds for Facts {
    fn rng(&mut self) -> &mut dyn NodeRng {
        &mut self.rng
    }

    fn due(&mut self) -> Due {
        let acts = self.acts();
        let gone = |x: &Tid| if self.role(x, &acts).is_some() { None } else { self.grants(x).iter().filter(|(a, r)| acts.contains_key(a) && r.1.is_none()).map(|(_, r)| r.0).max() };
        let now = Was {
            units: self.units_now(&acts),
            seen: self.shown.iter().map(|(c, x)| (*c, self.see(x))).collect(),
            lost: self.strongs.iter().filter_map(|x| Some((*x, gone(x)?))).collect(),
        };
        let was = std::mem::replace(&mut self.was, now.clone());
        fn moved<K: Ord + Copy, V: PartialEq>(a: &BTreeMap<K, V>, b: &BTreeMap<K, V>) -> BTreeSet<K> {
            a.keys().chain(b.keys()).filter(|k| a.get(k) != b.get(k)).copied().collect()
        }
        Due {
            units: moved(&was.units, &now.units),
            conns: moved(&was.seen, &now.seen).into_iter().filter_map(|x| x.0).collect(),
            records: moved(&was.seen, &now.seen).into_iter().filter_map(|x| x.1).collect(),
            lost: moved(&was.lost, &now.lost).into_iter().map(|x| (x, OwnEnd { writes: now.lost.get(&x).map(|n| commit(*n)).into_iter().collect(), owed: self.owed.contains(&x) })).collect(),
        }
    }

    fn naming(&mut self, s: &Unit) -> Option<Naming> {
        self.was.units.get(s).cloned()
    }

    fn seeks(&mut self, conn: ConnId) -> Option<Name> {
        self.seeks.get(&conn).copied()
    }

    fn names(&mut self) -> Vec<(ActorId, Name)> {
        self.acts().into_keys().chain(self.asks.map(|x| x.0)).filter(|a| !a.is_public()).map(|x| (x, name(self.me, x))).collect()
    }

    fn name_key(&mut self, own: &ActorId, _: &Name) -> [u8; 32] {
        name_key(self.me, *own)
    }

    fn asks_as(&mut self, _: &Name) -> BTreeSet<(ActorId, bool)> {
        [self.asks.unwrap_or((a(self.me), false))].into()
    }

    fn meets_as(&mut self, _: &ActorId) -> BTreeSet<ActorId> {
        BTreeSet::new()
    }

    fn prove(&mut self, own: &ActorId, _: &Binding, _: bool) -> Option<Proof> {
        Some(proof(*own, self.succeeded.get(own).copied().unwrap_or(0)))
    }

    fn seen(&mut self, at: Party, x: Option<Shown>) -> Seen {
        let at = match at {
            Party::Conn(c) => (Some(c), None),
            Party::Record(r) => (None, Some(r)),
        };
        let Some(x) = x else {
            self.shown.remove(&at);
            self.was.seen.remove(&at);
            return Seen::default();
        };
        let seen = self.see(&x);
        self.shown.insert(at, x);
        self.was.seen.insert(at, seen.clone());
        seen
    }

    fn ended(&mut self, x: &Tid, side: &Roles) -> BTreeSet<CommitId> {
        let mut grants = self.grants(x);
        grants.retain(|a, _| side.contains_key(&By::Now(*a)));
        let role = grants.values().filter_map(|r| r.1).max();
        // where a role is left, what fell to it from read; else what went
        let fell = |a: &ActorId, n: u8| self.writes[x].range(..n).any(|(_, w)| w.0 == *a && w.1 > Some(Sync));
        let ended = |a: &ActorId, r: &(u8, Option<Role>)| match role {
            None => r.1.is_none(),
            Some(Sync) => r.1 == Some(Sync) && fell(a, r.0),
            Some(_) => false,
        };
        grants.iter().filter(|(a, r)| ended(a, r)).map(|(_, r)| commit(r.0)).collect()
    }

    fn given(&mut self, x: &Tid, side: &Roles) -> BTreeSet<CommitId> {
        self.grants(x).into_iter().filter(|(a, r)| side.contains_key(&By::Now(*a)) && r.1.is_some()).map(|(_, r)| commit(r.0)).collect()
    }

    fn replaced_by(&mut self, by: &osis_base::SignedBy) -> BTreeSet<CommitId> {
        let now = self.succeeded.get(&by.actor).copied().unwrap_or(0);
        if *by == proof(by.actor, now).by { BTreeSet::new() } else { [commit(200 + now)].into() }
    }

    fn shown(&mut self, seeds: &BTreeSet<CommitId>) -> Certificates {
        let all = self.writes.iter().flat_map(|(x, w)| w.iter().map(move |(n, w)| (*x, *n, *w)));
        let value = |(x, n, (a, r)): (Tid, u8, Write)| Value::List(vec![Value::bytes(x.as_bytes()), Value::uint(n.into()), Value::bytes(a.as_bytes()), Value::uint(r.map_or(0, |r| r as u64 + 1))]);
        Certificates { commits: all.filter(|w| seeds.contains(&commit(w.1))).map(value).collect(), ..Certificates::default() }
    }

    fn take(&mut self, shown: &Certificates) -> osis_sync::Result<BTreeSet<CommitId>> {
        let mut out = BTreeSet::new();
        for v in &shown.commits {
            let Value::List(v) = v else { panic!("no write") };
            let bytes = |i: usize| v[i].as_bytes().unwrap().to_vec();
            let actor = ActorId::from_bytes(bytes(2).try_into().unwrap());
            let role = [None, Some(Role::Sync), Some(Role::Read), Some(Role::Write), Some(Role::Admin)][v[3].as_uint().unwrap() as usize];
            self.writes.entry(Tid::from_bytes(bytes(0).try_into().unwrap())).or_default().insert(v[1].as_uint().unwrap() as u8, (actor, role));
            out.insert(commit(v[1].as_uint().unwrap() as u8));
        }
        Ok(out)
    }
}

fn commit(n: u8) -> CommitId {
    CommitId([n; 32])
}

/// One end of a connection.
#[derive(Clone)]
struct End {
    bind: Bind,
    out: VecDeque<Msg>,
    /// Requests this end made and the peer did not answer.
    asked: BTreeSet<Id>,
    closed: bool,
}

#[derive(Default)]
struct Ends {
    conns: BTreeMap<ConnId, End>,
    next: Id,
}

impl Wire for Ends {
    fn bind(&self, c: ConnId) -> Option<Bind> {
        self.conns.get(&c).map(|e| e.bind)
    }
    fn request(&mut self, c: ConnId, mut m: Msg) -> Id {
        self.next += 1;
        let id = if matches!(m, Msg::NoRecord { .. }) { osis_proto::limits::NO_RECORD_ID } else { osis_proto::limits::TOP_BIT + self.next };
        m.set_id(id);
        let e = self.conns.get_mut(&c).unwrap();
        e.asked.insert(id);
        e.out.push_back(m);
        id
    }
    fn answer(&mut self, c: ConnId, to: Id, mut m: Msg) {
        m.set_id(to);
        self.conns.get_mut(&c).unwrap().out.push_back(m);
    }
    fn push(&mut self, c: ConnId, m: Msg) {
        self.conns.get_mut(&c).unwrap().out.push_back(m);
    }
    fn close(&mut self, c: ConnId, _why: &'static str) {
        self.conns.get_mut(&c).unwrap().closed = true;
    }
}

struct Node {
    facts: Facts,
    opens: Opens,
    store: Store,
    ends: Ends,
    moved: Vec<Moved>,
    kept: Kept,
}

/// What other modules' judgements read of opens (`Opens`, What other modules read).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Asks {
    Waited(Unit),
    Naming(Unit),
    Leavers(Unit),
    Holding(Unit),
    Sources(Unit),
    Sourced(Unit),
    Member(Unit, Source),
    On(Source),
    Side(ConnId),
    Lacks(Name),
    PassedOn(Tid, CommitId),
    EndOut(Tid, CommitId),
}

/// Each answer kept as a judgement keeps it: after each step it is as read afresh (notes/engine.md, Derived values).
struct Kept {
    memo: Memo<Asks, String>,
    asked: HashSet<Asks>,
}

impl Kept {
    fn read(o: &Opens, x: &Asks) -> String {
        match x {
            Asks::Waited(s) => format!("{:?}", o.waited(s)),
            Asks::Naming(s) => format!("{:?}", o.naming(s)),
            Asks::Leavers(s) => format!("{:?}", o.leavers(s)),
            Asks::Holding(s) => format!("{:?}", o.records_holding(s)),
            Asks::Sources(s) => format!("{:?}", o.sources_of(s)),
            Asks::Sourced(s) => format!("{:?}", o.has_sources(s)),
            Asks::Member(s, at) => format!("{:?}", o.member_at(*at, s)),
            Asks::On(at) => format!("{:?} {:?}", o.conn_of(*at), o.agreed_on(*at)),
            Asks::Side(c) => format!("{:?}", o.own_side(*c)),
            Asks::Lacks(n) => format!("{:?}", o.lacks(n, &BTreeSet::new(), |p| [*p].into())),
            Asks::PassedOn(x, w) => format!("{:?}", o.passed_on(x, &[*w].into())),
            Asks::EndOut(x, w) => format!("{:?}", o.end_out(x, &[*w].into())),
        }
    }

    fn check(&mut self, o: &Opens, facts: &Facts, conns: impl Iterator<Item = ConnId>) {
        let units: BTreeSet<Unit> = facts.was.units.keys().copied().chain(o.shared()).chain(facts.strongs.iter().flat_map(|x| [Unit::Thing(*x), Unit::Kept(*x)])).collect();
        // (of thousands, some, of every kind)
        let every = units.len() / 300 + 1;
        for s in units.into_iter().step_by(every) {
            self.asked.extend([Asks::Waited(s), Asks::Naming(s), Asks::Leavers(s), Asks::Holding(s), Asks::Sources(s), Asks::Sourced(s)]);
            for at in unrecorded(|| o.sources_of(&s)) {
                self.asked.extend([Asks::Member(s, at), Asks::On(at)]);
            }
        }
        self.asked.extend(conns.flat_map(|c| [Asks::Side(c), Asks::On(Source::Conn(c))]));
        self.asked.extend(facts.seeks.values().map(|n| Asks::Lacks(*n)));
        self.asked.extend(facts.was.lost.iter().flat_map(|(x, n)| [Asks::PassedOn(*x, commit(*n)), Asks::EndOut(*x, commit(*n))]));
        for x in &self.asked {
            assert_eq!(self.memo.get(x, || Kept::read(o, x)), Kept::read(o, x), "node {}: {x:?} kept, and as it is", facts.me);
        }
    }
}

impl Node {
    fn with<T>(&mut self, f: impl FnOnce(&mut Opens, &mut Ctx, &mut Vec<Moved>) -> T) -> T {
        f(&mut self.opens, &mut Ctx { holds: &mut self.facts, wire: &mut self.ends, store: &mut self.store }, &mut self.moved)
    }

    fn settle(&mut self) {
        while self.with(|o, cx, m| {
            let n = m.len();
            let acted = o.settle(cx, m).unwrap();
            acted && m.len() != n
        }) {}
        for (x, on) in self.opens.founding() {
            if on { self.facts.kept.insert(x) } else { self.facts.kept.remove(&x) };
            self.with(|o, cx, m| o.settle(cx, m)).unwrap();
        }
        self.opens.flush(&mut self.store).unwrap();
        self.kept.check(&self.opens, &self.facts, self.ends.conns.keys().copied());
    }

    fn took(&mut self, c: ConnId, m: Incoming) {
        if self.opens.holds_back(c, &m) {
            self.opens.hold(&mut self.ends, c, m);
        } else {
            self.with(|o, cx, moved| o.message(cx, c, m, moved));
        }
        self.settle();
        while let Some(c) = self.opens.releasing().first().copied() {
            while let Some(m) = self.opens.released(c) {
                self.with(|o, cx, moved| o.message(cx, c, m, moved));
                self.settle();
            }
        }
    }
}

/// Nodes and the links between them; `sent` counts what went by kind.
struct Nodes {
    nodes: Vec<Node>,
    links: Vec<(usize, usize, ConnId, ConnId)>,
    conns: u64,
    sent: Vec<(usize, Msg)>,
    got: Vec<(usize, Msg)>,
    /// The rank of the next links' routes.
    rank: u8,
    /// As whom each node is dialed, where not its node root.
    found: BTreeMap<usize, ActorId>,
}

impl Nodes {
    fn new(n: usize) -> Nodes {
        let node = |i| {
            let store = Store::open(crate::harness::alone(&MemoryBackend::new(), &MemoryRoot::default()), Box::new(SeededRng::from_u64(50 + i as u64))).unwrap();
            Node { facts: Facts::new(i), opens: Opens::default(), store, ends: Ends::default(), moved: Vec::new(), kept: Kept { memo: Memo::new("test opens"), asked: HashSet::new() } }
        };
        Nodes { nodes: (0..n).map(node).collect(), links: Vec::new(), conns: 0, sent: Vec::new(), got: Vec::new(), rank: 0, found: BTreeMap::new() }
    }

    /// Each of `on` holds write `n` of `x`.
    fn writes(&mut self, on: &[usize], x: Tid, n: u8, w: Write) {
        for i in on {
            self.nodes[*i].facts.writes.entry(x).or_default().insert(n, w);
            self.nodes[*i].facts.strongs.insert(x);
        }
    }

    /// `i` dials `j`: both ends up, each shown to the other, the records not agreed.
    fn link(&mut self, i: usize, j: usize) -> (ConnId, ConnId) {
        let c = self.open(i, j);
        // Seek, Found, Prove, its Ok
        for _ in 0..2 {
            self.deliver(i, j, c.0, c.1);
            self.deliver(j, i, c.1, c.0);
        }
        c
    }

    /// `i` dials `j`: both ends up, nothing said.
    fn open(&mut self, i: usize, j: usize) -> (ConnId, ConnId) {
        self.conns += 1;
        let (ci, cj) = (ConnId(self.conns), ConnId(self.conns | ConnId::ACCEPTED));
        let challenge = |n: u64| *blake(&[n as u8, self.conns as u8]);
        let binding = Binding { dialer_challenge: challenge(1), listener_challenge: challenge(2), listener_key: [9; 32] };
        for (n, c, dialer) in [(i, ci, true), (j, cj, false)] {
            self.nodes[n].ends.conns.insert(c, End { bind: Bind { dialer, binding, rank: self.rank }, out: VecDeque::new(), asked: BTreeSet::new(), closed: false });
        }
        self.links.push((i, j, ci, cj));
        self.nodes[i].facts.seeks.insert(ci, name(j, self.found.get(&j).copied().unwrap_or(a(j))));
        self.nodes[j].settle();
        self.nodes[i].settle();
        self.nodes[i].took(ci, Incoming::Greeted);
        (ci, cj)
    }

    fn connect(&mut self, i: usize, j: usize) -> (ConnId, ConnId) {
        let c = self.link(i, j);
        self.run();
        c
    }

    /// Delivers one message from node `i` over `c`, if one waits.
    fn deliver(&mut self, i: usize, j: usize, ci: ConnId, cj: ConnId) -> bool {
        let Some(m) = self.nodes[i].ends.conns.get_mut(&ci).and_then(|e| e.out.pop_front()) else { return false };
        assert_eq!(Msg::decode(&m.encode()).as_ref().ok(), Some(&m), "what goes is what the wire carries");
        self.sent.push((i, m.clone()));
        self.got.push((j, m.clone()));
        let Some(e) = self.nodes[j].ends.conns.get_mut(&cj) else { return true };
        let id = m.id();
        let m = match m.flow() {
            Flow::Request => Incoming::Request(id, m),
            Flow::Reply if e.asked.remove(&id) => Incoming::Reply(To::Opens, id, m),
            Flow::Reply => return true,
            Flow::Push => Incoming::Push(m),
        };
        self.nodes[j].took(cj, m);
        true
    }

    /// Every message delivered, every node settled.
    fn run(&mut self) {
        for _ in 0..10_000 {
            self.nodes.iter_mut().for_each(Node::settle);
            let mut any = false;
            for (i, j, ci, cj) in self.links.clone() {
                any |= self.deliver(i, j, ci, cj);
                any |= self.deliver(j, i, cj, ci);
                for (n, c) in [(i, ci), (j, cj)] {
                    if self.nodes[n].ends.conns.get(&c).is_some_and(|e| e.closed) {
                        self.cut(i, j);
                        any = true;
                    }
                }
            }
            if !any {
                return;
            }
        }
        panic!("no rest");
    }

    /// The links between `i` and `j` end, what was on its way lost.
    fn cut(&mut self, i: usize, j: usize) {
        for (a, b, ca, cb) in std::mem::take(&mut self.links) {
            if (a, b) != (i, j) && (a, b) != (j, i) {
                self.links.push((a, b, ca, cb));
                continue;
            }
            for (n, c) in [(a, ca), (b, cb)] {
                let node = &mut self.nodes[n];
                node.ends.conns.remove(&c);
                node.opens.closed(c, &mut node.moved);
                node.settle();
            }
        }
    }

    /// Node `i`'s memory is lost and its store stays.
    fn restart(&mut self, i: usize) {
        let peers: BTreeSet<usize> = self.links.iter().filter(|(a, b, ..)| *a == i || *b == i).map(|(a, b, ..)| a + b - i).collect();
        peers.into_iter().for_each(|j| self.cut(i, j));
        let n = &mut self.nodes[i];
        (n.opens, n.ends, n.facts.was, n.facts.shown) = (Opens::default(), Ends::default(), Was::default(), BTreeMap::new());
        n.settle();
    }

    /// What node `i` shares with `j` of things, as `i` sees it: each unit with the peer's class and its own.
    fn shares(&self, i: usize, j: usize) -> BTreeMap<Unit, (SourceClass, SourceClass)> {
        self.shares_all(i, j).into_iter().filter(|(u, _)| u.actor().is_none()).collect()
    }

    /// `shares`, key units too.
    fn shares_all(&self, i: usize, j: usize) -> BTreeMap<Unit, (SourceClass, SourceClass)> {
        let on = self.links.iter().rev().find_map(|(a, b, ca, cb)| if (*a, *b) == (i, j) { Some(*ca) } else if (*b, *a) == (i, j) { Some(*cb) } else { None }).expect("linked");
        self.nodes[i].opens.members(on).iter().map(|(s, m)| (*s, (m.class, m.own))).collect()
    }

    /// The key units both see shared.
    fn keys(&self, i: usize, j: usize) -> Vec<ActorId> {
        self.shares_all(i, j).into_keys().filter_map(|u| u.actor()).collect()
    }

    /// What both see shared of things, each the other's mirror, key units too.
    fn both(&self, i: usize, j: usize) -> Vec<Unit> {
        let (x, y) = (self.shares_all(i, j), self.shares_all(j, i));
        assert_eq!(x.iter().map(|(s, (a, b))| (*s, (*b, *a))).collect::<BTreeMap<_, _>>(), y, "both sides share one set, each naming the other's class");
        x.into_keys().filter(|u| u.actor().is_none()).collect()
    }

    fn named(&self, i: usize) -> usize {
        self.sent.iter().filter(|(n, m)| *n == i && matches!(m, Msg::Units { kind: UnitsKind::Name | UnitsKind::List, .. })).map(|(_, m)| if let Msg::Units { units, .. } = m { units.iter().filter(|u| u.unit.0[0] != 2).count() } else { 0 }).sum()
    }
}

fn blake(b: &[u8]) -> Box<[u8; 32]> {
    Box::new(osis_base::hash::hash(b))
}

use Role::{Read, Sync, Write as Writes};
use SourceClass::{Reader, Store as Blind, Wanted};

// ---- §3-§4: whom a peer is served as, what two nodes share ----

// §3, §4 Fitting: two readers share the thing unit, a reader and a store the kept unit, held by the reader for
// that store alone; a party with no role shares nothing
#[test]
fn what_two_share_is_what_the_grants_each_holds_give_the_other() {
    let mut w = Nodes::new(4);
    for (n, i, r) in [(1, 0, Writes), (2, 1, Read), (3, 2, Sync)] {
        w.writes(&[0, 1, 2], t(1), n, (a(i), Some(r)));
    }
    w.nodes[3].facts.strongs.insert(t(1));
    w.connect(0, 1);
    w.connect(2, 0);
    w.connect(3, 0);
    assert_eq!(w.both(0, 1), [Unit::Thing(t(1))], "node 1 serves no store, so holds no kept unit");
    assert_eq!(w.shares(0, 2), BTreeMap::from([(Unit::Kept(t(1)), (Blind, Reader))]));
    assert_eq!(w.both(0, 2), [Unit::Kept(t(1))]);
    assert_eq!(w.both(0, 3), [], "wanted, and refused: no word that the thing is held");
    assert!(!w.sent.iter().any(|(i, m)| *i == 0 && matches!(m, Msg::Ended { .. })), "a stranger is told of no end");
    // the store gone for good, its record with it: nothing founds the unit
    w.cut(0, 2);
    w.run();
    assert!(w.nodes[0].facts.kept.contains(&t(1)), "its record founds it while it is away");
}

// §4 Of a side: what the public reads goes to who shows the public, where the other end is on it
#[test]
fn the_public_is_shown() {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (osis_base::ActorId::PUBLIC, Some(Read)));
    w.writes(&[0, 1], t(1), 2, (a(1), Some(Writes)));
    w.nodes[0].facts.asks = Some((osis_base::ActorId::PUBLIC, false));
    w.connect(0, 1);
    assert_eq!(w.both(0, 1), [Unit::Thing(t(1))]);
    // one that takes no such thing up is shown nothing for it, as a server of many would show every stranger
    w.writes(&[0], t(2), 1, (osis_base::ActorId::PUBLIC, Some(Read)));
    w.run();
    assert!(!w.sent.iter().any(|(_, m)| matches!(m, Msg::Show { .. })));
}

// §3: nor of one whose keys are not known here, so whose proof does not stand: it gets what the public reads, and nothing
// its actor alone does
#[test]
fn a_stranger_gets_what_the_public_reads() {
    let mut w = Nodes::new(2);
    w.writes(&[0], t(1), 1, (osis_base::ActorId::PUBLIC, Some(Read)));
    w.writes(&[0], t(1), 2, (a(0), Some(Writes)));
    w.writes(&[0], t(2), 1, (a(1), Some(Read)));
    w.nodes[1].facts.succeeded.insert(a(1), 1);
    w.nodes[1].facts.strongs.extend([t(1), t(2)]);
    w.connect(1, 0);
    assert_eq!(w.shares(0, 1), [(Unit::Thing(t(1)), (Wanted, Reader))].into());
}

const A: u8 = 8;
const F: ActorId = ActorId::from_bytes([9; 32]);

/// Thing 1, which node 0 writes and actor F reads; node 1 is behind F, by a role on A, and shows it.
fn through_an_actor() -> Nodes {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
    w.writes(&[0, 1], t(1), 2, (F, Some(Read)));
    w.writes(&[1], t(A), 1, (a(1), Some(Role::Admin)));
    w.nodes[1].facts.own.insert(t(A), F);
    w.nodes[1].facts.asks = Some((F, false));
    w
}

// promise: own-proof-opens
// §3: whoever shows an actor is served what it reads by the keys the server goes by: nothing but the key unit once they
// were replaced, at whatever moment, and all of it again once it shows the new ones
#[test]
fn an_actor_is_served_by_its_keys_now() {
    let mut w = through_an_actor();
    let (_, c0) = w.connect(1, 0);
    assert_eq!(w.both(0, 1), [Unit::Thing(t(1))]);
    w.nodes[0].facts.succeeded.insert(F, 1);
    w.nodes[0].settle();
    assert!(!w.nodes[0].opens.agreed(c0), "nothing is served from here");
    // told of it, it proves no new keys: what the two shared is taken back
    w.run();
    assert!(w.nodes[0].opens.agreed(c0));
    assert_eq!((w.both(0, 1), w.keys(0, 1)), (vec![], vec![F, a(0)]), "the key units of the two shown");
    // it came by that unit
    w.nodes[1].facts.succeeded.insert(F, 1);
    w.run();
    assert_eq!(w.both(0, 1), [Unit::Thing(t(1))]);
    // its peer proves the next ones ahead of the succession: nothing is lost meanwhile
    w.nodes[1].facts.succeeded.insert(F, 2);
    w.nodes[0].moved.clear();
    w.run();
    w.nodes[0].facts.succeeded.insert(F, 2);
    w.run();
    assert!(w.nodes[0].moved.is_empty(), "{:?}", w.nodes[0].moved);
    assert_eq!(w.both(0, 1), [Unit::Thing(t(1))]);
    // no word tells the outsider of the account
    assert!(!w.sent.iter().any(|(i, m)| *i == 1 && matches!(m, Msg::Units { units, .. } if units.iter().any(|u| [Unit::Thing(t(A)), Unit::Keys(a(1))].map(|x| x.name()).contains(&u.unit)))));
}

// §5: a dialer whose keys the listener lacks begins without a record, and asks for one on that connection once the two share a
// thing by a role of each: once by the same keys, though it is refused; the connection goes on either way
#[test]
fn a_connection_that_began_without_a_record_comes_to_one() {
    let mut w = through_an_actor();
    w.nodes[1].facts.succeeded.insert(F, 1);
    let (c1, c0) = w.connect(1, 0);
    let resumes = |w: &Nodes| w.sent.iter().filter(|(i, m)| *i == 1 && matches!(m, Msg::Resume { .. })).count();
    let records = |w: &Nodes| (w.nodes[0].opens.record(c0), w.nodes[1].opens.record(c1));
    assert_eq!((records(&w), w.both(0, 1), resumes(&w)), ((None, None), vec![], 1), "refused: the listener goes by the first keys");
    w.nodes[0].facts.succeeded.insert(F, 1);
    w.run();
    let (at0, at1) = records(&w);
    assert!(at0.is_some() && at1.is_some() && !w.nodes[0].ends.conns[&c0].closed);
    assert_eq!((w.both(0, 1), resumes(&w)), (vec![Unit::Thing(t(1))], 2));
    // what comes next is stated under it, and a reconnect finds it
    w.writes(&[0, 1], t(2), 1, (a(0), Some(Writes)));
    w.writes(&[0, 1], t(2), 2, (F, Some(Read)));
    w.run();
    w.cut(0, 1);
    let (_, c0) = w.connect(1, 0);
    assert_eq!(w.both(0, 1), [1, 2].map(|n| Unit::Thing(t(n))));
    assert_eq!(w.nodes[0].opens.record(c0), at0);
}

// §5, §6: a role that ends as the dialer's Resume is on its way: it is told once, before the Resumed, and hears it
#[test]
fn an_end_told_as_a_record_is_asked_for_is_heard() {
    let mut w = through_an_actor();
    w.nodes[1].facts.succeeded.insert(F, 1);
    let (c1, c0) = w.connect(1, 0);
    w.nodes[0].facts.succeeded.insert(F, 1);
    let asks = |w: &Nodes| w.nodes[1].ends.conns[&c1].out.iter().any(|m| matches!(m, Msg::Resume { .. }));
    for _ in 0..100 {
        w.nodes.iter_mut().for_each(Node::settle);
        if asks(&w) {
            break;
        }
        w.deliver(0, 1, c0, c1);
        w.deliver(1, 0, c1, c0);
    }
    assert!(asks(&w));
    w.writes(&[0], t(1), 3, (F, None));
    w.run();
    assert_eq!(w.nodes[1].facts.grants(&t(1))[&F], (3, None), "told");
    assert_eq!(w.both(0, 1), []);
}

// §2 Proof: one that proves its actor's new keys once it is told of them keeps all the two share, and what it said meanwhile
// is taken then
#[test]
fn a_peer_that_proves_its_new_keys_loses_nothing() {
    let mut w = through_an_actor();
    let (_, c0) = w.connect(1, 0);
    for n in [0, 1] {
        w.nodes[n].moved.clear();
    }
    w.sent.clear();
    w.nodes[0].facts.succeeded.insert(F, 1);
    // on its way as the keys change
    w.writes(&[1], t(2), 1, (F, Some(Writes)));
    w.writes(&[0, 1], t(2), 2, (a(0), Some(Read)));
    w.nodes[1].settle();
    w.nodes[0].settle();
    assert!(!w.nodes[0].opens.agreed(c0));
    w.nodes[1].facts.succeeded.insert(F, 1);
    w.run();
    assert_eq!(w.both(0, 1), [1, 2].map(|n| Unit::Thing(t(n))));
    let left = |n: usize| w.nodes[n].moved.iter().any(|m| matches!(m, Moved::Left(_, s, _) if s.tid() == Some(t(1))));
    assert!(!left(0) && !left(1), "{:?} {:?}", w.nodes[0].moved, w.nodes[1].moved);
    assert!(!w.sent.iter().any(|(_, m)| matches!(m, Msg::Units { units, .. } if units.iter().any(|u| u.unit == Unit::Thing(t(1)).name()))), "named no more nor again");
}

// §2 Proof, One actor: two nodes behind one actor each prove its new keys, though to each the other's proof ended by the same
// succession: neither waits for the other
#[test]
fn two_behind_one_actor_go_on_by_its_new_keys() {
    let mut w = through_an_actor();
    w.writes(&[0, 1], t(A), 2, (a(0), Some(Role::Admin)));
    w.writes(&[0], t(A), 1, (a(1), Some(Role::Admin)));
    w.nodes[0].facts.own.insert(t(A), F);
    w.found.insert(0, F);
    w.connect(1, 0);
    assert_eq!(w.both(0, 1), [Unit::Thing(t(1))]);
    for n in [0, 1] {
        w.nodes[n].moved.clear();
        w.nodes[n].facts.succeeded.insert(F, 1);
        w.nodes[n].settle();
    }
    w.run();
    for (n, c) in [(1, w.links[0].2), (0, w.links[0].3)] {
        assert!(w.nodes[n].opens.agreed(c) && w.nodes[n].moved.is_empty(), "{n}: {:?}", w.nodes[n].moved);
    }
}

// §2 Proof: a peer that proves newer keys still, before the ones it proved last are known here, loses nothing either
#[test]
fn a_peer_ahead_by_two_successions_loses_nothing() {
    let mut w = through_an_actor();
    let (_, c0) = w.connect(1, 0);
    w.nodes[0].moved.clear();
    for n in [1, 2] {
        w.nodes[1].facts.succeeded.insert(F, n);
        w.run();
    }
    assert!(w.nodes[0].opens.agreed(c0));
    assert!(w.nodes[0].moved.is_empty(), "{:?}", w.nodes[0].moved);
    w.nodes[0].facts.succeeded.insert(F, 2);
    w.run();
    assert!(w.nodes[0].moved.is_empty(), "{:?}", w.nodes[0].moved);
}

// §2 Replaced meanwhile, §1 One connection per pair: while a peer whose keys were replaced has proved no new ones, its
// connection takes no record, and no place of the one that proves them
#[test]
fn one_waiting_for_new_keys_takes_no_record_and_no_place() {
    let mut w = through_an_actor();
    w.nodes[1].facts.succeeded.insert(F, 1);
    let (c1, c0) = w.connect(1, 0);
    w.nodes[0].facts.succeeded.insert(F, 1);
    for _ in 0..100 {
        w.nodes.iter_mut().for_each(Node::settle);
        if w.nodes[1].ends.conns[&c1].out.iter().any(|m| matches!(m, Msg::Resume { .. })) {
            break;
        }
        w.deliver(0, 1, c0, c1);
        w.deliver(1, 0, c1, c0);
    }
    // replaced as its Resume is on its way
    w.nodes[0].facts.succeeded.insert(F, 2);
    w.nodes[0].settle();
    w.sent.clear();
    while w.deliver(1, 0, c1, c0) {}
    assert_eq!(w.nodes[0].opens.record(c0), None);
    w.nodes[0].settle();
    while w.deliver(0, 1, c0, c1) {}
    assert!(!w.sent.iter().any(|(i, m)| *i == 0 && matches!(m, Msg::Resumed { .. } | Msg::Units { kind: UnitsKind::Size, .. })), "{:?}", w.sent);
}

// §2 Exchange: nobody is found as the public, whose proof anybody can make: whoever says so is shown nobody
#[test]
fn nobody_is_found_as_the_public() {
    let mut w = Nodes::new(2);
    let (c0, c1) = w.open(0, 1);
    w.deliver(0, 1, c0, c1);
    for m in &mut w.nodes[1].ends.conns.get_mut(&c1).unwrap().out {
        if let Msg::Found { found: Some((_, p)), .. } = m {
            *p = proof(ActorId::PUBLIC, 0);
        }
    }
    w.deliver(1, 0, c1, c0);
    assert!(w.nodes[0].ends.conns[&c0].closed);
    assert!(!w.nodes[0].ends.conns[&c0].out.iter().any(|m| matches!(m, Msg::Prove { .. })));
}

// §2 Exchange: whoever is dialed is shown nobody but as the actor of the name sought, whatever it knows: the name, or its key too
#[test]
fn nobody_is_found_by_anothers_name() {
    for (key, by) in [(name(1, a(1)), a(1)), (name_key(1, a(1)), a(2)), (name(1, a(1)), a(2))] {
        let mut w = Nodes::new(2);
        let (c0, c1) = w.open(0, 1);
        w.deliver(0, 1, c0, c1);
        let Some(Msg::Found { found: Some(found), .. }) = w.nodes[1].ends.conns.get_mut(&c1).unwrap().out.front_mut() else { panic!("found") };
        *found = (key, proof(by, 0));
        w.deliver(1, 0, c1, c0);
        assert!(w.nodes[0].ends.conns[&c0].closed);
        assert!(!w.nodes[0].ends.conns[&c0].out.iter().any(|m| matches!(m, Msg::Prove { .. })));
    }
}

// spec/sync-set.md §3 To be waited for, spec/sync-streams.md §1 Stall: a peer is waited for on what it has no role on only while it
// owes something, at whatever message it falls silent, so that its stall ends that
#[test]
fn a_peer_is_waited_for_only_while_it_owes() {
    let mut w = Nodes::new(2);
    w.writes(&[0], t(1), 1, (a(0), Some(Writes)));
    let (c1, c0) = w.open(1, 0);
    let (mut waited, mut more) = (0, true);
    while more {
        more = w.deliver(1, 0, c1, c0);
        let o = &w.nodes[0].opens;
        if more {
            let waits = o.waited(&Unit::Thing(t(1)));
            waited += usize::from(waits);
            assert_eq!(waits, o.owed(c0).is_some(), "after {:?}", w.got.last());
        }
        more |= w.deliver(0, 1, c0, c1);
    }
    assert!(waited > 0 && !w.nodes[0].opens.waited(&Unit::Thing(t(1))));
}

// §4 Key units: whoever names the key unit of an actor is named it by a node that holds it only where a thing of theirs names both
#[test]
fn a_key_unit_goes_to_nobody_for_naming_it() {
    let other = a(5);
    let mut w = Nodes::new(2);
    w.reads(0, 1, 1);
    w.writes(&[0], t(2), 1, (a(0), Some(Writes)));
    w.writes(&[0], t(2), 2, (other, Some(Read)));
    let (c0, _) = w.connect(0, 1);
    let units = vec![osis_proto::Named::new(Unit::Keys(other).name(), Some(SourceClass::Open))];
    w.nodes[0].took(c0, Incoming::Push(Msg::Units { kind: UnitsKind::Name, n: 0, units, more: false, at: None }));
    w.run();
    assert!(w.shares_all(0, 1).contains_key(&Unit::Keys(a(1))), "control");
    assert!(!w.shares_all(0, 1).contains_key(&Unit::Keys(other)) && !w.nodes[0].opens.gives(c0, &Unit::Keys(other)));
}

// promise: own-proof-opens
// §5: a record's shared set is served to nobody before this connection's proofs give it: what a peer no longer
// has a role on is shared at no moment of the next connection, and what it has is taken back at none
#[test]
fn a_reconnect_serves_by_its_own_proofs() {
    let mut w = through_an_actor();
    w.connect(1, 0);
    w.cut(0, 1);
    w.nodes[0].moved.clear();
    w.connect(1, 0);
    assert!(w.shares(0, 1).contains_key(&Unit::Thing(t(1))));
    assert!(matches!(w.nodes[0].moved[..], [Moved::Taken(..)]), "taken as it stood: {:?}", w.nodes[0].moved);
    // F was revoked while it was away
    w.cut(0, 1);
    w.writes(&[0], t(1), 3, (F, None));
    w.nodes[0].moved.clear();
    w.connect(1, 0);
    let moved = &w.nodes[0].moved;
    let gone = moved.iter().position(|m| matches!(m, Moved::Gone(_, s) if *s == Unit::Thing(t(1))));
    let taken = moved.iter().position(|m| matches!(m, Moved::Taken(..)));
    assert!(gone.is_some() && gone < taken, "gone before the connection has it: {moved:?}");
}

// Properties (What a peer learns): node 0 is behind F and behind G. On a connection where it showed F it names nothing
// that is G's alone, asked for or not, and shows no role it has as G
#[test]
fn nothing_said_rests_on_another_of_a_nodes_actors() {
    let (o, g) = (t(18), ActorId::from_bytes([19; 32]));
    let mut w = Nodes::new(2);
    for (x, f) in [(t(A), F), (o, g)] {
        w.writes(&[0], x, 1, (a(0), Some(Role::Admin)));
        w.nodes[0].facts.own.insert(x, f);
    }
    for (x, f) in [(1, F), (2, g)] {
        w.writes(&[0, 1], t(x), 1, (f, Some(Writes)));
        w.writes(&[0, 1], t(x), 2, (a(1), Some(Read)));
    }
    for (f, x, not) in [(F, 1, g), (g, 2, F)] {
        w.sent.clear();
        w.found.insert(0, f);
        w.connect(1, 0);
        assert_eq!(w.both(0, 1), [Unit::Thing(t(x))]);
        let secret = [Unit::Thing(t(3 - x)), Unit::Keys(not), Unit::Thing(t(A)), Unit::Thing(o), Unit::Keys(a(0))].map(|u| u.name());
        for (i, m) in w.sent.iter().filter(|(i, _)| *i == 0) {
            assert!(!matches!(m, Msg::Units { units, .. } if units.iter().any(|u| secret.contains(&u.unit) && u.class.is_some())), "{i} {m:?}");
            assert!(!matches!(m, Msg::Show { .. } | Msg::Ended { .. }), "{m:?}");
        }
        w.cut(0, 1);
    }
}

// §4 Naming: a key unit goes beside a thing whose grants name its actor; that of the thing's own actor to its readers alone,
// so that a store learns nobody's
#[test]
fn a_things_own_actor_is_named_to_its_readers_alone() {
    let mut w = Nodes::new(3);
    for (n, i, r) in [(1, 0, Writes), (2, 1, Read), (3, 2, Sync)] {
        w.writes(&[0, 1, 2], t(A), n, (a(i), Some(r)));
    }
    w.nodes[0].facts.own.insert(t(A), F);
    w.nodes[1].facts.own.insert(t(A), F);
    w.connect(0, 1);
    w.connect(0, 2);
    assert_eq!(w.keys(0, 1), [F, a(0), a(1), a(2)]);
    assert_eq!(w.keys(0, 2), [a(0), a(1), a(2)]);
    assert!(!w.sent.iter().any(|(_, m)| matches!(m, Msg::Units { units, .. } if units.iter().any(|u| u.unit == Unit::Keys(F).name())) && w.got.iter().any(|(j, x)| *j == 2 && x == m)));
}

// promise: peer-word-bounded
// §4 Answering: who is on nothing of this side shares the key unit of the actor found and counts for nothing: no pass waits
// for it, and no connection is kept for it once it was read
#[test]
fn a_stranger_shares_a_key_unit_and_holds_nobody_up() {
    let mut w = Nodes::new(2);
    w.writes(&[0], t(1), 1, (a(0), Some(Writes)));
    w.writes(&[1], t(2), 1, (a(1), Some(Writes)));
    w.writes(&[1], t(2), 2, (a(0), Some(Read)));
    let (_, c0) = w.connect(1, 0);
    assert_eq!((w.both(0, 1), w.keys(0, 1)), (vec![], vec![a(0)]), "of itself it learns nothing here");
    let (o, s) = (&w.nodes[0].opens, Unit::Keys(a(0)));
    assert!(!o.waited(&s) && !o.shares_any(c0) && o.records_holding(&s).is_empty());
    assert!(!o.idle(c0, |_| false) && o.idle(c0, |_| true), "kept until its entries are read");
}

// §1 One connection per pair: who claims an actor by keys it no longer has closes no connection of that actor's, and
// takes no record's place
#[test]
fn who_shows_replaced_keys_takes_nobodys_place() {
    let mut w = Nodes::new(3);
    w.reads(0, 1, 1);
    w.nodes[0].facts.succeeded.insert(a(1), 1);
    w.nodes[1].facts.succeeded.insert(a(1), 1);
    w.connect(1, 0);
    assert_eq!(w.both(0, 1), [Unit::Thing(t(1))]);
    // node 2 has its keys of before, and knows its name
    w.nodes[2].facts.asks = Some((a(1), false));
    w.connect(2, 0);
    assert_eq!(w.both(0, 1), [Unit::Thing(t(1))]);
    assert_eq!(w.both(0, 2), []);
    assert_eq!(w.nodes[0].opens.records_holding(&Unit::Thing(t(1))).len(), 1);
}

// §5: where a link's actor is shown neither side keeps anything of it
#[test]
fn one_shown_for_a_link_leaves_no_record() {
    let mut w = Nodes::new(2);
    let l = ActorId::from_bytes([30; 32]);
    w.writes(&[0], t(1), 1, (a(0), Some(Writes)));
    w.writes(&[0], t(1), 2, (l, Some(Read)));
    w.nodes[1].facts.strongs.insert(t(1));
    w.nodes[1].facts.asks = Some((l, true));
    for _ in 0..2 {
        w.connect(1, 0);
        assert_eq!(w.both(0, 1), [Unit::Thing(t(1))]);
        w.cut(0, 1);
        for n in &w.nodes {
            assert_eq!((n.opens.records_in_memory(), n.opens.records_indexed_gone()), (0, 0));
        }
    }
}

// everything a peer sends waits until its proofs are in and the record is agreed: a statement before that is answered
// by them
#[test]
fn what_comes_before_the_record_waits() {
    let mut w = through_an_actor();
    let (_, c0) = w.link(1, 0);
    let size = Msg::Units { kind: UnitsKind::Size, n: 0, units: Vec::new(), more: false, at: None };
    assert!(w.nodes[0].opens.holds_back(c0, &Incoming::Push(size)));
    w.run();
    assert!(w.both(0, 1).contains(&Unit::Thing(t(1))));
}

// ---- §4 Statements, finding, records ----

// §4 Finding: the side of fewer units lists, and the cost is the smaller side's; §5: a reconnect states what
// changed alone
#[test]
fn finding_costs_the_smaller_side_and_a_reconnect_what_changed() {
    let mut w = Nodes::new(2);
    for n in 1..=60 {
        w.writes(&[0], t(n), 1, (a(1), Some(Read)));
        w.writes(&[0], t(n), 2, (a(0), Some(Writes)));
    }
    for n in 1..=3 {
        w.writes(&[1], t(n), 1, (a(1), Some(Read)));
        w.writes(&[1], t(n), 2, (a(0), Some(Writes)));
    }
    w.connect(0, 1);
    assert_eq!(w.both(0, 1), [1, 2, 3].map(|n| Unit::Thing(t(n))));
    assert_eq!((w.named(0), w.named(1)), (0, 3), "node 1 lists");
    for restart in [false, true] {
        w.cut(0, 1);
        if restart {
            w.restart(0);
            w.restart(1);
        }
        w.sent.clear();
        w.connect(1, 0);
        assert_eq!(w.both(0, 1).len(), 3);
        assert_eq!((w.named(0), w.named(1)), (0, 0), "nothing changed, restart {restart}");
    }
    w.cut(0, 1);
    w.writes(&[0], t(2), 3, (a(1), None));
    w.writes(&[1], t(4), 1, (a(1), Some(Read)));
    w.writes(&[1], t(4), 2, (a(0), Some(Writes)));
    w.sent.clear();
    w.connect(0, 1);
    assert_eq!(w.both(0, 1), [1, 3, 4].map(|n| Unit::Thing(t(n))));
    assert!(w.named(0) + w.named(1) <= 4, "{} + {}", w.named(0), w.named(1));
}

/// Two nodes share `n` things, both restart, and connect again with nothing changed: the bytes of every message
/// of it.
pub(crate) fn restart_reconnect_bytes(n: u8) -> usize {
    let mut w = Nodes::new(2);
    for i in 1..=n {
        w.writes(&[0, 1], t(i), 1, (a(0), Some(Writes)));
        w.writes(&[0, 1], t(i), 2, (a(1), Some(Read)));
    }
    w.connect(0, 1);
    w.restart(0);
    w.restart(1);
    w.sent.clear();
    w.nodes[0].moved.clear();
    w.connect(1, 0);
    assert!(matches!(w.nodes[0].moved[..], [Moved::Taken(..)]), "no member moves");
    assert_eq!(w.both(0, 1).len(), usize::from(n));
    w.sent.iter().map(|(_, m)| m.encode().len()).sum()
}

// §4 Statements: whatever message the connection ends after, the next one finds what stands now: an answer not
// read is a statement made again, also a thing let go while away
#[test]
fn a_statement_lost_with_its_connection_is_made_again() {
    for lost in 0..14 {
        let mut w = Nodes::new(2);
        for n in 1..=2 {
            w.writes(&[0, 1], t(n), 1, (a(0), Some(Writes)));
            w.writes(&[0, 1], t(n), 2, (a(1), Some(Read)));
        }
        let c = w.link(0, 1);
        for i in 0..lost {
            w.nodes.iter_mut().for_each(Node::settle);
            match i % 2 == 0 {
                true => w.deliver(0, 1, c.0, c.1),
                false => w.deliver(1, 0, c.1, c.0),
            };
        }
        w.cut(0, 1);
        // while apart each lets one go, and both take up another
        w.nodes[0].facts.strongs.remove(&t(1));
        w.writes(&[0, 1], t(3), 1, (a(0), Some(Writes)));
        w.writes(&[0, 1], t(3), 2, (a(1), Some(Read)));
        w.restart(1);
        w.connect(1, 0);
        assert_eq!(w.both(0, 1), [2, 3].map(|n| Unit::Thing(t(n))), "cut after {lost}");
        w.nodes[1].facts.strongs.remove(&t(2));
        w.run();
        assert_eq!(w.both(0, 1), [Unit::Thing(t(3))], "a change is stated, cut after {lost}");
    }
}

// §4 Statements: a name whose answer was lost, its thing let go since, is taken back: the peer may have it shared
#[test]
fn a_name_the_peer_may_hold_is_taken_back() {
    let readers = |w: &mut Nodes, on: &[usize], n: u8| {
        w.writes(on, t(n), 1, (a(0), Some(Writes)));
        w.writes(on, t(n), 2, (a(1), Some(Read)));
    };
    for lost in 0..4 {
        let mut w = Nodes::new(2);
        readers(&mut w, &[0, 1], 1);
        // the peer held it before, and was answered then
        readers(&mut w, &[1], 2);
        let c = w.connect(0, 1);
        readers(&mut w, &[0], 2);
        w.nodes[0].settle();
        for i in 0..lost {
            if i % 2 == 0 { w.deliver(0, 1, c.0, c.1) } else { w.deliver(1, 0, c.1, c.0) };
        }
        w.cut(0, 1);
        w.nodes[0].facts.strongs.remove(&t(2));
        w.nodes[0].settle();
        w.restart(0);
        w.connect(0, 1);
        assert_eq!(w.both(0, 1), [Unit::Thing(t(1))], "cut after {lost}");
    }
}

// §5 Record position: a store restored from a copy holds a record older than its peer was told: the pair finds
// again, and shares what stands
#[test]
fn a_restored_store_is_found_again() {
    for (restored, dialer) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        let (other, mut w) = (1 - restored, Nodes::new(2));
        let readers = |w: &mut Nodes, on: &[usize], n: u8| {
            w.writes(on, t(n), 1, (a(0), Some(Writes)));
            w.writes(on, t(n), 2, (a(1), Some(Writes)));
        };
        readers(&mut w, &[0, 1], 1);
        readers(&mut w, &[restored], 2);
        w.connect(0, 1);
        let copy = w.nodes[restored].store.test_copy(std::sync::Arc::new(osis_base::ManualClock::new(osis_base::Time(0)))).unwrap();
        // the other takes it up, and is answered: it states it no more
        readers(&mut w, &[other], 2);
        w.run();
        assert_eq!(w.both(0, 1).len(), 2);
        w.cut(0, 1);
        w.nodes[restored].store = copy;
        w.restart(restored);
        w.connect(dialer, 1 - dialer);
        if w.links.is_empty() {
            w.connect(dialer, 1 - dialer);
        }
        assert_eq!(w.both(0, 1).len(), 2, "node {restored} restored, {dialer} dials");
    }
}

// §1 One connection per pair: two that cross leave one, the same at both ends
#[test]
fn two_connections_of_a_pair_leave_one() {
    for (x, y) in [((0, 1), (1, 0)), ((0, 1), (0, 1))] {
        let mut w = Nodes::new(2);
        w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
        w.writes(&[0, 1], t(1), 2, (a(1), Some(Read)));
        let one = w.link(x.0, x.1);
        let two = w.link(y.0, y.1);
        for _ in 0..200 {
            w.nodes.iter_mut().for_each(Node::settle);
            w.deliver(x.0, x.1, one.0, one.1);
            w.deliver(x.1, x.0, one.1, one.0);
            w.deliver(y.0, y.1, two.0, two.1);
            w.deliver(y.1, y.0, two.1, two.0);
        }
        let closed = |n: usize| w.nodes[n].ends.conns.iter().filter(|(_, e)| e.closed).map(|(c, _)| c.0 & !ConnId::ACCEPTED).collect::<BTreeSet<_>>();
        assert_eq!(closed(0).union(&closed(1)).count(), 1, "one closes, whoever says it");
    }
}

// ---- §4 Wanted, logs ----

// §4 Wanted: a thing whose grants a node lacks is found at whoever its proofs give a role: its reader's unit for
// a reader, the kept unit, held for it, for a store; and named as what it is once the grants are here
#[test]
fn a_wanted_thing_is_found_by_the_role_the_peer_gives() {
    for (role, unit, class) in [(Read, Unit::Thing(t(1)), Reader), (Sync, Unit::Kept(t(1)), Blind)] {
        let mut w = Nodes::new(2);
        w.writes(&[0], t(1), 1, (a(0), Some(Writes)));
        w.writes(&[0], t(1), 2, (a(1), Some(role)));
        w.nodes[1].facts.strongs.insert(t(1));
        w.connect(1, 0);
        assert_eq!(w.shares(1, 0), BTreeMap::from([(unit, (Reader, Wanted))]), "wanted at {role:?}");
        assert_eq!(w.both(0, 1), [unit]);
        // its grants came by that unit
        let grants = w.nodes[0].facts.writes[&t(1)].clone();
        w.nodes[1].facts.writes.insert(t(1), grants);
        w.run();
        assert_eq!(w.shares(1, 0), BTreeMap::from([(unit, (Reader, class))]), "held at {role:?}");
        assert_eq!(w.both(0, 1), [unit]);
    }
}

// spec/sync-set.md §2 Wanted: a thing a record still shares, held no more when this node stopped, is wanted
// again with no connection up: what it syncs follows the pair again (`Opens::sources_feed`), else nothing of the
// thing is taken from that peer
#[test]
fn a_thing_wanted_again_while_its_peer_is_away_is_followed() {
    let mut w = Nodes::new(2);
    w.reads(0, 1, 1);
    w.connect(1, 0);
    assert_eq!(w.both(0, 1), [Unit::Thing(t(1))]);
    w.cut(0, 1);
    let f = &mut w.nodes[1].facts;
    f.strongs.remove(&t(1));
    f.writes.remove(&t(1));
    w.restart(1);
    let mut fed = w.nodes[1].opens.sources_feed();
    w.nodes[1].facts.strongs.insert(t(1));
    w.nodes[1].settle();
    assert_eq!(fed.added().into_iter().map(|x| x.0).collect::<Vec<_>>(), [Unit::Thing(t(1))]);
}

// §5 Positions: a unit this side comes to hold as another class while its peer is away keeps nothing of where it stood
// there, so the next connection reads it from the start
#[test]
fn a_unit_whose_class_moves_while_its_peer_is_away_is_shared_anew() {
    let mut w = Nodes::new(3);
    let kept = Unit::Kept(t(1));
    for (n, i, role) in [(1, 0, Writes), (2, 1, Sync), (3, 2, Sync)] {
        w.writes(&[1, 2], t(1), n, (a(i), Some(role)));
    }
    w.connect(1, 2);
    assert_eq!(w.both(1, 2), [kept]);
    w.cut(1, 2);
    w.nodes[1].moved.clear();
    w.writes(&[1], t(1), 4, (a(1), Some(Read)));
    w.nodes[1].settle();
    assert!(w.nodes[1].moved.iter().any(|m| matches!(m, Moved::Gone(_, s) if *s == kept)), "{:?}", w.nodes[1].moved);
}

// §4 Statements, §5 Positions: a thing this side let go and took up again while the word of it was lost is shared
// anew at both ends, or the other would read on from where it stood in a log that passed it meanwhile
#[test]
fn a_thing_named_again_after_a_lost_end_is_shared_anew_at_both() {
    let mut w = Nodes::new(2);
    w.reads(0, 1, 1);
    w.connect(1, 0);
    w.writes(&[0], t(1), 3, (a(1), None));
    w.nodes[0].settle();
    assert!(!w.shares(0, 1).contains_key(&Unit::Thing(t(1))), "ended here, its word on the way");
    w.cut(0, 1);
    w.writes(&[0], t(1), 4, (a(1), Some(Read)));
    w.nodes.iter_mut().for_each(|n| n.moved.clear());
    w.connect(1, 0);
    assert_eq!(w.both(0, 1), [Unit::Thing(t(1))]);
    for n in &w.nodes {
        assert!(n.moved.iter().any(|m| matches!(m, Moved::Joined(_, s) if *s == Unit::Thing(t(1)))));
    }
}

// §4 Statements: wherever two that find what they share are cut off, the next connection shares each unit anew at both ends
// or at neither. Else one reads the unit from its start and the other, which has it shared still, never asks for it again
#[test]
fn whenever_finding_is_cut_a_unit_is_shared_anew_at_both_or_neither() {
    for lost in 0..14 {
        for (more, role) in [(None, Read), (Some(0), Read), (Some(1), Read), (None, Sync)] {
            let mut w = Nodes::new(2);
            w.writes(&[0], t(1), 1, (a(0), Some(Writes)));
            w.writes(&[0], t(1), 2, (a(1), Some(role)));
            // who is to store it wants it first, of a reader that keeps the unit for another store already
            w.nodes[1].facts.strongs.insert(t(1));
            if role == Sync {
                w.nodes[0].facts.kept.insert(t(1));
            }
            if role == Read {
                w.reads(0, 1, 1);
            }
            // the one naming more answers the other's list
            if let Some(i) = more {
                w.writes(&[i], t(2), 1, (a(0), Some(Writes)));
                w.writes(&[i], t(2), 2, (a(1), Some(Read)));
            }
            let c = w.link(0, 1);
            for i in 0..lost {
                w.nodes.iter_mut().for_each(Node::settle);
                if i % 2 == 0 { w.deliver(0, 1, c.0, c.1) } else { w.deliver(1, 0, c.1, c.0) };
            }
            w.cut(0, 1);
            w.nodes.iter_mut().for_each(|n| n.moved.clear());
            w.connect(0, 1);
            assert_eq!(w.both(0, 1), [if role == Read { Unit::Thing(t(1)) } else { Unit::Kept(t(1)) }]);
            let joined = |i: usize| w.nodes[i].moved.iter().filter_map(|m| if let Moved::Joined(_, s) = m { Some(*s) } else { None }).collect::<BTreeSet<Unit>>();
            assert_eq!(joined(0), joined(1), "cut after {lost}, {more:?} names more, {role:?}");
        }
    }
}

// §4 Wanted, Statements: whatever message the connection ends after, with either side's memory lost or not, the
// next finds the thing still wanted, and of one wanted no more nothing is left at the peer, which would hold its
// kept unit for nobody
#[test]
fn a_want_lost_with_its_connection_is_stated_as_it_stands() {
    for lost in 0..10 {
        for restarts in [None, Some(0), Some(1)] {
            for still in [true, false] {
                let mut w = Nodes::new(2);
                w.writes(&[0], t(1), 1, (a(0), Some(Writes)));
                w.writes(&[0], t(1), 2, (a(1), Some(Sync)));
                w.reads(0, 1, 2);
                w.nodes[1].facts.strongs.insert(t(1));
                let c = w.link(1, 0);
                for i in 0..lost {
                    w.nodes.iter_mut().for_each(Node::settle);
                    if i % 2 == 0 { w.deliver(1, 0, c.0, c.1) } else { w.deliver(0, 1, c.1, c.0) };
                }
                w.cut(0, 1);
                if !still {
                    w.nodes[1].facts.strongs.remove(&t(1));
                }
                w.nodes.iter_mut().for_each(Node::settle);
                restarts.into_iter().for_each(|i| w.restart(i));
                w.connect(0, 1);
                let why = format!("cut after {lost}, restarts {restarts:?}, still wanted {still}");
                let of_1: Vec<Unit> = w.both(0, 1).into_iter().filter(|u| u.tid() == Some(t(1))).collect();
                assert_eq!(of_1, if still { vec![Unit::Kept(t(1))] } else { Vec::new() }, "{why}");
                assert_eq!(w.nodes[0].facts.kept.contains(&t(1)), still, "{why}: the kept unit at the reader");
            }
        }
    }
}

// §4 Wanted, §6 Show: a party asks a store for a thing, and by what it is served comes to read it without what
// gives the store its role there. Cut off at whatever message then, the two share the kept unit once connected
// again: the store asked for it as it answered the want, and shows its role to one that ends a want and names it
// nothing.
#[test]
fn a_store_shares_what_a_newcomer_took_up_from_it_whenever_cut() {
    for came in 0..10 {
        for cut in came..12 {
            for restarts in [None, Some(0), Some(1)] {
                let mut w = Nodes::new(2);
                w.writes(&[0], t(1), 1, (a(2), Some(Writes)));
                w.writes(&[0], t(1), 2, (a(1), Some(Read)));
                w.writes(&[0], t(1), 3, (a(0), Some(Sync)));
                w.nodes[1].facts.strongs.insert(t(1));
                let c = w.link(1, 0);
                for i in 0..=cut {
                    if i == came {
                        w.writes(&[1], t(1), 1, (a(2), Some(Writes)));
                        w.writes(&[1], t(1), 2, (a(1), Some(Read)));
                    }
                    w.nodes.iter_mut().for_each(Node::settle);
                    if i % 2 == 0 { w.deliver(1, 0, c.0, c.1) } else { w.deliver(0, 1, c.1, c.0) };
                }
                w.cut(0, 1);
                restarts.into_iter().for_each(|i| w.restart(i));
                w.connect(1, 0);
                w.run();
                assert_eq!(w.both(0, 1), [Unit::Kept(t(1))], "held after {came}, cut after {cut}, restarts {restarts:?}");
            }
        }
    }
}

// §4 Wanted: what this node wants is pulled from whoever repeats the name it was told and says it holds it, and served to
// none but whom the grants give a role
#[test]
fn a_wanted_thing_is_served_by_the_grants_alone() {
    let x = t(1);
    let mut w = Nodes::new(2);
    w.nodes[0].facts.strongs.insert(x);
    let (c0, _) = w.connect(0, 1);
    let says = |unit: Unit, class| Incoming::Push(Msg::Units { kind: UnitsKind::Name, n: 0, units: vec![osis_proto::Named::new(unit.name(), Some(class))], more: false, at: None });
    let given = |w: &Nodes| w.shares(0, 1).contains_key(&Unit::Thing(x)).then(|| w.nodes[0].opens.gives(c0, &Unit::Thing(x)));
    w.nodes[0].took(c0, says(Unit::Thing(x), Reader));
    assert_eq!(given(&w), Some(false));
    w.writes(&[0], x, 1, (a(0), Some(Read)));
    w.writes(&[0], x, 2, (a(1), Some(Read)));
    w.nodes[0].settle();
    w.nodes[0].took(c0, says(Unit::Thing(x), Reader));
    assert_eq!(given(&w), Some(true));
}

// §4 Wanted: what this node passed over of a thing it wants, for a peer that had no role there, goes to it from the start once the
// grants give it one, whether the peer is connected as they come or comes back after a restart
#[test]
fn a_wanted_thing_is_shared_anew_as_the_peer_comes_to_have_a_role() {
    for away in [false, true] {
        let x = Unit::Thing(t(1));
        let mut w = Nodes::new(2);
        w.reads(0, 1, 2);
        w.writes(&[1], t(1), 1, (a(1), Some(Writes)));
        w.writes(&[1], t(1), 2, (a(0), Some(Read)));
        w.nodes[0].facts.strongs.insert(t(1));
        w.connect(0, 1);
        assert_eq!(w.shares(0, 1)[&x], (Reader, Wanted));
        if away {
            w.cut(0, 1);
            w.restart(0);
        }
        w.nodes.iter_mut().for_each(|n| n.moved.clear());
        w.writes(&[0], t(1), 1, (a(1), Some(Writes)));
        w.nodes[0].settle();
        if away {
            w.connect(0, 1);
        }
        w.run();
        assert_eq!(w.shares(0, 1)[&x], (Reader, Wanted));
        assert!(w.both(0, 1).contains(&x));
        for (i, n) in w.nodes.iter().enumerate() {
            let ends = n.moved.iter().filter(|m| matches!(m, Moved::Left(_, s, _) | Moved::Gone(_, s) if *s == x)).count();
            assert_eq!(ends, 1, "node {i}, away {away}: {:?}", n.moved);
        }
    }
}

// ---- §6 ----

/// Nodes 0 and 1 read thing 1 and share it; node 0 then holds the end of node 1's role.
fn ended() -> Nodes {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
    w.writes(&[0, 1], t(1), 2, (a(1), Some(Read)));
    w.connect(0, 1);
    assert_eq!(w.both(0, 1), [Unit::Thing(t(1))]);
    w.writes(&[0], t(1), 3, (a(1), None));
    w
}

// §6 Telling: a party whose role ended is told the write, before it is named nothing, and again when it asks as
// it comes back not having heard; it is served nothing
#[test]
fn a_party_whose_role_ended_is_told_the_write() {
    let mut w = ended();
    w.run();
    assert_eq!(w.nodes[1].facts.grants(&t(1))[&a(1)], (3, None), "told");
    assert_eq!(w.both(0, 1), []);
    let mut w = ended();
    w.cut(0, 1);
    w.connect(1, 0);
    assert_eq!(w.nodes[1].facts.grants(&t(1))[&a(1)], (3, None), "told as it comes back");
    assert_eq!(w.both(0, 1), []);
}

// §6 Telling: two that end each other's roles while apart name the thing to each other no more, and each is told
#[test]
fn two_that_end_each_others_roles_are_both_told() {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
    w.writes(&[0, 1], t(1), 2, (a(1), Some(Writes)));
    w.connect(0, 1);
    w.cut(0, 1);
    w.writes(&[0], t(1), 3, (a(1), None));
    w.writes(&[1], t(1), 4, (a(0), None));
    w.nodes.iter_mut().for_each(|n| n.settle());
    w.connect(1, 0);
    for i in [0, 1] {
        assert_eq!(w.nodes[i].facts.writes[&t(1)].keys().copied().collect::<Vec<_>>(), [1, 2, 3, 4], "node {i}");
    }
}

// §6 Telling: a party that never met this node, so shared nothing with it, names a thing it read by a role that has
// ended or fallen to sync since: it is told the write all the same
#[test]
fn a_party_is_told_how_its_role_ended_at_a_first_meeting() {
    for (left, shared) in [(None, vec![]), (Some(Sync), vec![Unit::Kept(t(1))])] {
        let mut w = Nodes::new(2);
        w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
        w.writes(&[0, 1], t(1), 2, (a(1), Some(Read)));
        w.writes(&[0], t(1), 3, (a(1), left));
        // node 0 names more, so node 1 lists what it names
        for n in 10..12 {
            w.writes(&[0], t(n), 1, (a(0), Some(Writes)));
            w.writes(&[0], t(n), 2, (a(1), Some(Read)));
        }
        w.connect(1, 0);
        assert_eq!(w.nodes[1].facts.grants(&t(1))[&a(1)], (3, left), "told");
        assert_eq!(w.both(0, 1), shared);
    }
}

// §6 Telling: a store whose role ended, the word of it lost with its connection, is told as it comes back, though the
// reader has let the kept unit go by then, as nobody else keeps one
#[test]
fn a_store_whose_role_ended_is_told_once_the_kept_unit_went() {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
    w.writes(&[0, 1], t(1), 2, (a(1), Some(Sync)));
    w.connect(0, 1);
    assert_eq!(w.both(0, 1), [Unit::Kept(t(1))]);
    w.writes(&[0], t(1), 3, (a(1), None));
    w.nodes[0].facts.kept.remove(&t(1));
    w.nodes[0].settle();
    w.cut(0, 1);
    w.connect(1, 0);
    assert_eq!(w.nodes[1].facts.grants(&t(1))[&a(1)], (3, None));
}

// §6 Show: a party refused by a peer behind its newer grant shows it, whoever holds what: they meet again. One
// truly revoked has nothing to show.
#[test]
fn a_newer_grant_is_shown_to_who_refuses() {
    for lister in [0, 1] {
        let mut w = Nodes::new(2);
        w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
        w.writes(&[0, 1], t(1), 2, (a(1), Some(Read)));
        w.writes(&[0], t(1), 3, (a(1), None));
        w.writes(&[1], t(1), 3, (a(1), None));
        w.writes(&[1], t(1), 4, (a(1), Some(Read)));
        // which side lists turns on who names more
        for n in 10..12 {
            w.writes(&[1 - lister], t(n), 1, (a(lister), Some(Read)));
            w.writes(&[1 - lister], t(n), 2, (a(1 - lister), Some(Writes)));
        }
        w.connect(0, 1);
        assert_eq!(w.both(0, 1), [Unit::Thing(t(1))], "node {lister} lists");
        assert_eq!(w.nodes[0].facts.grants(&t(1))[&a(1)], (4, Some(Read)));
    }
    let mut w = ended();
    w.sent.clear();
    w.run();
    assert!(!w.sent.iter().any(|(i, m)| *i == 1 && matches!(m, Msg::Show { .. })), "nothing to show");
}

// §6 Show: only a side the grants give a role is shown what gives this one its own: one without that knows the thing's ID, and says
// that this node's role there ended, learns nothing, not even that the thing is held
#[test]
fn who_has_no_role_is_shown_nothing_for_refusing() {
    for role in [None, Some(Read)] {
        let mut w = Nodes::new(2);
        w.writes(&[0], t(1), 1, (a(0), Some(Writes)));
        if role.is_some() {
            w.writes(&[0], t(1), 2, (a(1), role));
        }
        let (c0, _) = w.connect(0, 1);
        let address = Unit::Thing(t(1)).name().0[1..].try_into().unwrap();
        w.nodes[0].took(c0, Incoming::Push(Msg::Ended { address, shown: Default::default() }));
        w.run();
        let shows = w.sent.iter().filter(|(i, m)| *i == 0 && matches!(m, Msg::Show { .. })).count();
        assert_eq!(shows > 0, role.is_some(), "{role:?}: {:?}", w.sent);
    }
}

// §6 Passing it on: a node whose role ended while a peer owes a proof holds the thing until that one can be told
#[test]
fn an_own_end_waits_for_who_owes_a_proof() {
    let mut w = through_an_actor();
    let (_, c0) = w.connect(1, 0);
    w.nodes[0].facts.succeeded.insert(F, 1);
    w.nodes[0].settle();
    assert!(!w.nodes[0].opens.agreed(c0));
    w.writes(&[0], t(1), 3, (a(0), None));
    w.nodes[0].settle();
    let passed = |w: &Nodes| w.nodes[0].opens.passed_on(&t(1), &[commit(3)].into());
    assert!(!passed(&w));
    w.nodes[1].facts.succeeded.insert(F, 1);
    w.run();
    assert!(passed(&w));
    assert_eq!(w.nodes[1].facts.grants(&t(1))[&a(0)], (3, None), "told");
}

// §6 Passing it on: a node that finds its own role ended sends the write to every peer it shares the thing with,
// and only then may let it go
#[test]
fn an_end_of_its_own_role_is_passed_on_before_it_forgets() {
    let mut w = Nodes::new(3);
    for (n, i) in [(1, 0), (2, 1), (3, 2)] {
        w.writes(&[0, 1, 2], t(1), n, (a(i), Some(Read)));
    }
    let (c1, _) = w.connect(1, 2);
    w.connect(1, 0);
    // node 1 learns it was revoked, the others have not
    w.writes(&[1], t(1), 4, (a(1), None));
    assert!(!w.nodes[1].opens.passed_on(&t(1), &[commit(4)].into()), "not before opens saw it");
    w.nodes[1].settle();
    assert!(w.nodes[1].opens.passed_on(&t(1), &[commit(4)].into()));
    assert!(w.nodes[1].ends.conns[&c1].out.iter().any(|m| matches!(m, Msg::Show { .. })));
    w.nodes[1].facts.strongs.remove(&t(1));
    w.run();
    for i in [0, 2] {
        assert_eq!(w.nodes[i].facts.grants(&t(1))[&a(1)], (4, None), "node {i} heard");
    }
    assert_eq!(w.both(1, 0), []);
}

// Properties (What a stranger learns), §6 Passing it on: how a node's own role ended is told to none that names the thing but
// whom its grants name
#[test]
fn an_end_of_its_own_role_is_told_to_no_stranger() {
    let mut w = Nodes::new(3);
    w.writes(&[0, 1], t(1), 1, (a(0), Some(Read)));
    w.writes(&[0, 1], t(1), 2, (a(1), Some(Read)));
    w.writes(&[0], t(1), 3, (a(0), None));
    // it knows the thing's ID
    w.writes(&[2], t(1), 9, (a(2), Some(Read)));
    w.nodes[0].settle();
    for i in [1, 2] {
        w.sent.clear();
        w.connect(i, 0);
        assert_eq!(w.sent.iter().any(|(n, m)| *n == 0 && matches!(m, Msg::Show { .. })), i == 1, "node {i}: {:?}", w.sent);
        w.cut(i, 0);
    }
}

// §6 Passing it on: the answer to an end told before says nothing of one that came since
#[test]
fn an_own_end_is_out_once_the_last_of_it_was_heard() {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (a(0), Some(Read)));
    w.writes(&[0, 1], t(1), 2, (a(1), Some(Read)));
    w.nodes[0].facts.owed.insert(t(1));
    let (c0, c1) = w.connect(0, 1);
    w.writes(&[0], t(1), 3, (a(0), None));
    w.nodes[0].settle();
    while w.deliver(0, 1, c0, c1) {}
    w.writes(&[0], t(1), 4, (a(0), None));
    w.nodes[0].settle();
    while w.deliver(1, 0, c1, c0) {}
    let out = |w: &Nodes| w.nodes[0].opens.end_out(&t(1), &[commit(4)].into());
    assert_eq!(out(&w), Some(false));
    w.run();
    assert_eq!(out(&w), Some(true));
}

// §6, spec/sync-set.md §3 To be waited for: a peer sharing a thing is, away or not; one the grants give no role
// is not
#[test]
fn a_peer_is_waited_for_while_the_grants_give_it_a_role() {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
    w.writes(&[0, 1], t(1), 2, (a(1), Some(Read)));
    w.connect(0, 1);
    let waited = |w: &Nodes| w.nodes[0].opens.waited(&Unit::Thing(t(1)));
    assert!(waited(&w));
    w.cut(0, 1);
    assert!(waited(&w), "away");
    w.restart(0);
    assert!(waited(&w), "away, over a restart");
    w.writes(&[0], t(1), 3, (a(1), None));
    w.nodes[0].settle();
    assert!(!waited(&w), "revoked");
}

// ---- §1 One connection per pair, §5 Records ----

impl Nodes {
    /// `n` is read by both 0 and 1, who both hold it.
    fn reads(&mut self, i: usize, j: usize, n: u8) {
        self.writes(&[i, j], t(n), 1, (a(i), Some(Writes)));
        self.writes(&[i, j], t(n), 2, (a(j), Some(Read)));
    }

    /// Every message between the two ends of each of `links`, whichever closed.
    fn exchange(&mut self, links: &[(usize, usize, (ConnId, ConnId))]) {
        for _ in 0..200 {
            self.nodes.iter_mut().for_each(Node::settle);
            for (i, j, c) in links {
                for (n, m, x, y) in [(*i, *j, c.0, c.1), (*j, *i, c.1, c.0)] {
                    if [(n, x), (m, y)].iter().all(|(n, c)| !self.nodes[*n].ends.conns[c].closed) {
                        self.deliver(n, m, x, y);
                    }
                }
            }
        }
    }

    /// The connections either end closed.
    fn closed(&self) -> BTreeSet<u64> {
        self.nodes.iter().flat_map(|n| n.ends.conns.iter().filter(|(_, e)| e.closed).map(|(c, _)| c.0 & !ConnId::ACCEPTED)).collect()
    }
}

// §2 Whom to show: of two one side dialed, the later closes, as the actor was shown there already; §1: of two that cross,
// the one of better rank stays, in whatever order they came up
#[test]
fn one_connection_a_pair_stays_the_better_of_two_that_cross() {
    for (second, ranks, stays) in [((0, 1), [0, 1], 1), ((0, 1), [1, 0], 1), ((1, 0), [0, 1], 1), ((1, 0), [1, 0], 2)] {
        for run_first in [false, true] {
            // the first up long since, nobody is left to show on the second
            let stays = if run_first { 1 } else { stays };
            let mut w = Nodes::new(2);
            w.reads(0, 1, 1);
            w.rank = ranks[0];
            let one = w.open(0, 1);
            if run_first {
                w.exchange(&[(0, 1, one)]);
            }
            w.rank = ranks[1];
            let two = w.open(second.0, second.1);
            w.exchange(&[(0, 1, one), (second.0, second.1, two)]);
            assert_eq!(w.closed(), BTreeSet::from([3 - stays]), "{second:?} {ranks:?} first run {run_first}");
            let on = if stays == 1 { one.0 } else if second.0 == 0 { two.0 } else { two.1 };
            assert!(w.nodes[0].opens.members(on).contains_key(&Unit::Thing(t(1))), "the one that stays has the shared set");
            // one record of the pair at each, and the two know the same one after they lost their memory
            assert_eq!([0, 1].map(|i| w.nodes[i].opens.records_in_memory()), [1, 1]);
            w.cut(0, 1);
            for i in [0, 1] {
                w.restart(i);
                assert_eq!(w.nodes[i].opens.records_in_memory(), 1, "node {i}, over a restart");
            }
            w.sent.clear();
            w.connect(0, 1);
            assert_eq!((w.both(0, 1).len(), w.named(0) + w.named(1)), (1, 0), "resumed, nothing named again");
        }
    }
}

// §1 Whom to dial, §5: whoever dials in with the key of another node's name keeps nobody from dialing that one
#[test]
fn one_that_takes_a_name_does_not_stand_for_it() {
    let mut w = Nodes::new(3);
    w.reads(0, 1, 1);
    let of_1 = name(1, a(1));
    let to_show = |w: &Nodes| !w.nodes[0].opens.lacks(&of_1, &BTreeSet::new(), |_| [a(0)].into()).is_empty();
    assert!(to_show(&w));
    let (c2, c0) = w.open(2, 0);
    w.deliver(2, 0, c2, c0);
    w.deliver(0, 2, c0, c2);
    for m in &mut w.nodes[2].ends.conns.get_mut(&c2).unwrap().out {
        if let Msg::Prove { name_key: key, .. } = m {
            *key = name_key(1, a(1));
        }
    }
    w.run();
    assert!(w.nodes[0].opens.agreed(c0));
    assert!(to_show(&w));
    assert_eq!(w.nodes[0].opens.found_by(&of_1), None, "nor by its record");
    w.connect(0, 1);
    assert!(!to_show(&w), "met, and shown there");
}

// §5 Record position: one of two connections that cross told a position its record never had is closed; the other, which took the
// record meanwhile, goes on
#[test]
fn a_record_refused_on_one_connection_stays_with_the_other() {
    let mut w = Nodes::new(2);
    w.reads(0, 1, 1);
    w.connect(0, 1);
    w.cut(0, 1);
    let (c, d) = (w.open(0, 1), w.open(1, 0));
    // Seek, Found, Prove, its Ok
    for _ in 0..2 {
        for (i, j, l) in [(0, 1, c), (1, 0, d)] {
            w.deliver(i, j, l.0, l.1);
        }
        for (i, j, l) in [(0, 1, c), (1, 0, d)] {
            w.deliver(j, i, l.1, l.0);
        }
    }
    // the Resume of each
    w.deliver(1, 0, d.0, d.1);
    w.deliver(0, 1, c.0, c.1);
    let out = &mut w.nodes[1].ends.conns.get_mut(&c.1).unwrap().out;
    let Some(Msg::Resumed { tag: Some(_), at, .. }) = out.front_mut() else { panic!("{out:?}") };
    *at = Some(osis_proto::RecordAt { inc: [7; 16], count: 1 });
    w.deliver(1, 0, c.1, c.0);
    let n = &w.nodes[0];
    assert!(n.ends.conns[&c.0].closed && !n.ends.conns[&d.1].closed);
    assert!(n.opens.members(d.1).contains_key(&Unit::Thing(t(1))));
}

// §5: two that each proved a node keep a record though they share nothing; with nothing shared it waits in the store,
// not in memory
#[test]
fn two_that_share_nothing_keep_a_record_out_of_memory() {
    let mut w = Nodes::new(2);
    w.connect(0, 1);
    assert_eq!(w.both(0, 1), []);
    w.cut(0, 1);
    assert_eq!([0, 1].map(|i| w.nodes[i].opens.records_in_memory()), [0, 0]);
    w.sent.clear();
    w.connect(1, 0);
    assert!(w.sent.iter().any(|(_, m)| matches!(m, Msg::Resumed { tag: Some(_), .. })), "resumed by its record");
}

// §5 `RECORD_BUDGET`: the record longest unused goes, never one in use; it is waited for no more, and its peer is
// met as one never seen
#[test]
fn past_the_budget_the_record_longest_unused_goes() {
    let mut w = Nodes::new(4);
    for i in 1..4 {
        w.reads(0, i, i as u8);
        w.connect(0, i);
    }
    w.cut(0, 1);
    w.cut(0, 2);
    let waited = |w: &Nodes| (1..4).map(|n| w.nodes[0].opens.waited(&Unit::Thing(t(n)))).collect::<Vec<_>>();
    assert_eq!(waited(&w), [true; 3]);
    // room for nothing: what is in use stays
    w.nodes[0].opens.set_record_budget(0);
    w.nodes[0].facts.strongs.insert(t(50));
    w.run();
    assert_eq!(waited(&w), [false, false, true]);
    assert_eq!((w.nodes[0].opens.records_in_memory(), w.nodes[0].opens.records_indexed_gone()), (1, 0));
    assert_eq!(w.both(0, 3), [Unit::Thing(t(3))]);
    w.sent.clear();
    w.connect(0, 1);
    assert_eq!(w.both(0, 1), [Unit::Thing(t(1))]);
    assert!(w.named(0) + w.named(1) > 0, "found again");
}

// §5 Records: with room for all but one, the one unused the longest goes, not the one made first
#[test]
fn a_record_used_again_outlasts_one_made_after_it() {
    for budget in (0..4_000).rev().step_by(20) {
        let mut w = Nodes::new(4);
        for i in 1..4 {
            w.reads(0, i, i as u8);
            w.connect(0, i);
            w.cut(0, i);
        }
        w.connect(0, 1);
        w.cut(0, 1);
        w.nodes[0].opens.set_record_budget(budget);
        w.nodes[0].facts.strongs.insert(t(50));
        w.run();
        let waited: Vec<bool> = (1..4).map(|n| w.nodes[0].opens.waited(&Unit::Thing(t(n)))).collect();
        if waited != [true; 3] {
            return assert_eq!(waited, [true, false, true], "room {budget}");
        }
    }
    panic!("none went");
}

// spec/sync-set.md §2 Kept units at readers: a reader holds the unit while a store names it, on a connection or by
// its record, the store before it or after; not once the store lets the thing go, or its record went
#[test]
fn a_reader_holds_the_kept_unit_as_long_as_a_store_names_it() {
    for (reads_first, goes) in [(true, "let go"), (false, "let go"), (true, "evicted")] {
        let mut w = Nodes::new(2);
        w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
        w.writes(&[0, 1], t(1), 2, (a(1), Some(Sync)));
        if !reads_first {
            w.nodes[0].facts.strongs.remove(&t(1));
        }
        w.connect(0, 1);
        if !reads_first {
            assert_eq!(w.both(0, 1), []);
            w.nodes[0].facts.strongs.insert(t(1));
            w.run();
        }
        assert_eq!(w.both(0, 1), [Unit::Kept(t(1))], "reads first {reads_first}");
        let held = |w: &Nodes| w.nodes[0].facts.kept.contains(&t(1));
        w.cut(0, 1);
        assert!(held(&w), "by its record");
        match goes {
            "let go" => {
                w.nodes[1].facts.strongs.remove(&t(1));
                w.connect(0, 1);
            }
            _ => {
                w.nodes[0].opens.set_record_budget(0);
                w.nodes[0].facts.strongs.insert(t(50));
                w.run();
            }
        }
        // what went at a step's end is seen at the next
        w.run();
        assert!(!held(&w), "{goes}");
    }
}

// spec/sync-set.md §2 Kept units at readers: naming a key unit by a thing's address asks for nothing of the thing
#[test]
fn a_key_unit_named_by_a_things_address_founds_nothing() {
    let mut w = Nodes::new(2);
    w.writes(&[0], t(1), 1, (a(0), Some(Writes)));
    w.writes(&[0], t(1), 2, (a(1), Some(Sync)));
    let (c0, _) = w.connect(0, 1);
    for (kind, class, founds) in [(2, SourceClass::Open, false), (1, SourceClass::Store, true)] {
        let mut unit = Unit::Thing(t(1)).name();
        unit.0[0] = kind;
        let units = vec![osis_proto::Named::new(unit, Some(class))];
        w.nodes[0].took(c0, Incoming::Push(Msg::Units { kind: UnitsKind::Name, n: 0, units, more: false, at: None }));
        assert_eq!(w.nodes[0].facts.kept.contains(&t(1)), founds, "kind {kind}");
    }
}

// spec/sync-set.md §3 To be waited for: a connected peer named a unit and not heard on it yet may share it
#[test]
fn a_peer_named_a_unit_is_waited_for_until_it_answers() {
    let mut w = Nodes::new(2);
    w.reads(0, 1, 1);
    let (c0, c1) = w.connect(0, 1);
    for n in [2, 3] {
        w.writes(&[0], t(n), 1, (a(0), Some(Writes)));
    }
    // node 1 may hold thing 2, and may not thing 3
    w.writes(&[0], t(2), 2, (a(1), Some(Read)));
    w.nodes[0].settle();
    let waited = |w: &Nodes, n: u8| w.nodes[0].opens.waited(&Unit::Thing(t(n)));
    assert!(waited(&w, 2), "named, no answer read");
    assert!(!waited(&w, 3), "one the grants do not name is waited for by nobody");
    while w.deliver(0, 1, c0, c1) | w.deliver(1, 0, c1, c0) {}
    assert!(!waited(&w, 2), "it holds none");
}

// spec/sync-set.md §3 To be waited for: a store that named the thing's kept unit is waited for on the thing unit too, until the two share the
// kept one; not once it is gone, at whatever message
#[test]
fn a_store_that_named_a_unit_is_waited_for_only_while_connected() {
    let mut named = 0;
    for cut in 0.. {
        let mut w = Nodes::new(2);
        w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
        w.writes(&[0, 1], t(1), 2, (a(1), Some(Sync)));
        let (c1, c0) = w.open(1, 0);
        let mut n = 0;
        while n < cut && (w.deliver(1, 0, c1, c0) | w.deliver(0, 1, c0, c1)) {
            n += 1;
        }
        named += usize::from(w.nodes[0].opens.waited(&Unit::Thing(t(1))));
        w.cut(0, 1);
        assert!(!w.nodes[0].opens.waited(&Unit::Thing(t(1))), "cut after {n}");
        if n < cut {
            break;
        }
    }
    assert!(named > 0);
}

// §2 Proof: one connection shows one actor: the same again by its new keys, never another
#[test]
fn a_second_actor_shown_closes_the_connection() {
    let mut w = Nodes::new(2);
    w.reads(0, 1, 1);
    let (_, c1) = w.connect(0, 1);
    for (actor, after, closed) in [(a(0), 1, false), (a(5), 0, true)] {
        w.nodes[1].took(c1, Incoming::Request(9, Msg::Prove { id: 9, name_key: name_key(0, actor), proof: proof(actor, after) }));
        assert_eq!(w.nodes[1].ends.conns[&c1].closed, closed, "{actor:?}");
    }
}

// §4 Finding: two find what they share once a connection. Whatever size or list comes after takes nothing back, and has nothing
// said but the answer to a list
#[test]
fn what_was_found_is_not_found_again() {
    let mut w = Nodes::new(2);
    for n in 1..4 {
        w.reads(0, 1, n);
    }
    let (c0, _) = w.connect(0, 1);
    let all = w.both(0, 1);
    assert_eq!(all.len(), 3);
    for kind in [UnitsKind::Size, UnitsKind::List] {
        w.nodes[0].took(c0, Incoming::Push(Msg::Units { kind, n: 0, units: Vec::new(), more: false, at: None }));
        assert_eq!(w.shares(0, 1).len(), 3, "{kind:?}");
        let out = &w.nodes[0].ends.conns[&c0].out;
        assert!(out.iter().all(|m| matches!(m, Msg::Units { kind: UnitsKind::Answer, .. })), "{kind:?}: {out:?}");
        w.run();
        assert_eq!(w.both(0, 1), all, "{kind:?}");
    }
}

// §4 Finding, spec/sync-streams.md §1 Stall: a list longer than a message goes in pages, each an answer to the
// peer that waits for it, and what the two share is found with the last
#[test]
fn a_list_in_pages_is_found_whole_and_each_page_is_an_answer() {
    let many = 2 * osis_proto::limits::MAX_UNITS as u16 + 10;
    let thing = |n: u16| Tid::from_bytes(std::array::from_fn(|i| if i < 2 { n.to_be_bytes()[i] } else { 7 }));
    let mut w = Nodes::new(2);
    for n in 0..many + 1 {
        // node 1 names one more, so node 0 lists
        let on: &[usize] = if n < many { &[0, 1] } else { &[1] };
        w.writes(on, thing(n), 1, (a(0), Some(Writes)));
        w.writes(on, thing(n), 2, (a(1), Some(Read)));
    }
    let (c0, c1) = w.link(0, 1);
    let (mut pages, mut answers) = (0, BTreeSet::new());
    let mut more = true;
    while more {
        let before = w.sent.len();
        more = w.deliver(0, 1, c0, c1);
        if w.sent[before..].iter().any(|(_, m)| matches!(m, Msg::Units { kind: UnitsKind::List, .. })) {
            pages += 1;
            if pages < 3 {
                answers.extend(w.nodes[1].opens.owed(c1));
            }
        }
        more |= w.deliver(1, 0, c1, c0);
    }
    assert_eq!(pages, 3);
    assert_eq!(answers.len(), 2, "each page before the last moves what node 1 counts as answered");
    assert_eq!(w.both(0, 1).len(), usize::from(many));
}

// spec/sync-streams.md §1 Stall: only what the peer owes moves what is waited for: not names it states unasked, nor
// pages of nothing or past the size it gave
#[test]
fn a_peer_owing_its_list_gains_no_time_by_other_pages() {
    let mut w = Nodes::new(2);
    w.reads(0, 1, 1);
    w.reads(0, 1, 2);
    w.writes(&[0], t(3), 1, (a(0), Some(Writes)));
    w.writes(&[0], t(3), 2, (a(1), Some(Read)));
    // node 0 names one more, so node 1 lists
    let (c0, c1) = w.link(0, 1);
    let lists = |w: &Nodes| w.nodes[1].ends.conns[&c1].out.iter().position(|m| matches!(m, Msg::Units { kind: UnitsKind::List, .. }));
    while lists(&w).is_none() {
        assert!(w.deliver(0, 1, c0, c1) | w.deliver(1, 0, c1, c0), "it lists");
    }
    while lists(&w) != Some(0) {
        w.deliver(1, 0, c1, c0);
    }
    let owed = w.nodes[0].opens.owed(c0);
    assert!(owed.is_some());
    let named = osis_proto::Named::new(Unit::Thing(t(77)).name(), Some(Reader));
    for (kind, units) in [(UnitsKind::Name, vec![named.clone()]), (UnitsKind::List, Vec::new()), (UnitsKind::List, vec![named; 9])] {
        w.nodes[0].took(c0, Incoming::Push(Msg::Units { kind, n: 0, units, more: true, at: None }));
        assert_eq!(w.nodes[0].opens.owed(c0), owed, "{kind:?}");
    }
}

// §4 Cost: one change is one statement to each peer it concerns, whatever the two share
#[test]
fn a_change_costs_its_own_statement_alone() {
    let cost = |n: u8| {
        let mut w = Nodes::new(3);
        for x in 1..=n {
            w.reads(0, 1, x);
        }
        w.reads(0, 2, 100);
        w.connect(0, 1);
        w.connect(0, 2);
        w.sent.clear();
        w.writes(&[0, 1], t(90), 1, (a(0), Some(Writes)));
        w.writes(&[0, 1], t(90), 2, (a(1), Some(Read)));
        w.run();
        assert_eq!(w.both(0, 1).len(), usize::from(n) + 1);
        assert_eq!(w.both(0, 2).len(), 1);
        w.sent.iter().map(|(_, m)| m.encode().len()).sum::<usize>()
    };
    let (few, many) = (cost(3), cost(60));
    assert!(many <= few + 16, "{few} bytes beside 3 things, {many} beside 60");
}

// §3-§5, whatever is lost: two nodes take things up and let them go, are given roles and lose them, lose messages,
// connections and their memory, come back from a copy of their store, drop records past the budget; at rest, or met once
// more, they share what their grants and holdings then say, each naming the other's class
#[test]
fn whatever_was_lost_two_share_what_stands() {
    for seed in osis_base::testenv::large(0..4000) {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut draw = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 32) % n
        };
        let mut w = Nodes::new(2);
        let mut said = [0u8; 3];
        for n in 1..3u8 {
            w.writes(&[0, 1], t(n), 1, (a(0), Some(Writes)));
            w.writes(&[0, 1], t(n), 2, (a(1), Some(Read)));
            w.nodes[draw(2) as usize].facts.strongs.remove(&t(n));
        }
        let mut at = Some((0, w.connect(0, 1)));
        let mut copy: [Option<Store>; 2] = [None, None];
        let mut did = Vec::new();
        for _ in 0..2 + draw(16) {
            let (op, i, n) = (draw(15), draw(2) as usize, 1 + draw(2) as u8);
            did.push((op, i, n));
            match op {
                0 | 1 => drop(w.nodes[i].facts.strongs.insert(t(n))),
                2 | 3 => drop(w.nodes[i].facts.strongs.remove(&t(n))),
                4 | 5 => {
                    // both hear of it, as by the things' own units
                    let role = [None, Some(Sync), Some(Read), Some(Writes)][draw(4) as usize];
                    said[usize::from(n)] += 1;
                    for x in &mut w.nodes {
                        x.facts.writes.entry(t(n)).or_default().insert(2 + said[usize::from(n)], (a(1), role));
                    }
                }
                6 | 14 if at.is_none() => at = Some((i, w.link(i, 1 - i))),
                8 => {
                    w.run();
                    at = at.filter(|_| !w.links.is_empty());
                }
                7 => {
                    if let Some((d, c)) = at {
                        for _ in 0..draw(12) {
                            w.nodes.iter_mut().for_each(Node::settle);
                            if draw(2) == 0 { w.deliver(d, 1 - d, c.0, c.1) } else { w.deliver(1 - d, d, c.1, c.0) };
                        }
                    }
                }
                9 => {
                    w.cut(0, 1);
                    at = None;
                    if draw(2) == 0 {
                        w.restart(i);
                    }
                }
                10 | 12 | 13 => match copy[i].take() {
                    Some(c) => {
                        w.cut(0, 1);
                        at = None;
                        w.nodes[i].store = c;
                        w.restart(i);
                    }
                    None => {
                        w.nodes[i].settle();
                        copy[i] = Some(w.nodes[i].store.test_copy(std::sync::Arc::new(osis_base::ManualClock::new(osis_base::Time(0)))).unwrap());
                    }
                },
                11 if draw(4) == 0 => {
                    w.cut(0, 1);
                    at = None;
                    w.nodes[i].opens.set_record_budget(0);
                    w.nodes[i].facts.strongs.insert(t(60));
                    w.nodes[i].settle();
                    w.nodes[i].facts.strongs.remove(&t(60));
                    w.nodes[i].opens.set_record_budget(u64::MAX);
                }
                _ => {}
            }
            w.nodes.iter_mut().for_each(Node::settle);
        }
        // on the connection they have, or the next
        if draw(2) == 0 { w.cut(0, 1) } else { w.run() }
        // a store restored is found so, and met again
        for d in [0, 1] {
            if w.links.is_empty() {
                w.connect(d, 1 - d);
            }
        }
        let role = |n: u8| w.nodes[0].facts.grants(&t(n)).get(&a(1)).and_then(|r| r.1);
        let want: Vec<Unit> = (1..3).filter(|n| w.nodes.iter().all(|x| x.facts.strongs.contains(&t(*n)))).filter_map(|n| Some(if role(n)? == Sync { Unit::Kept(t(n)) } else { Unit::Thing(t(n)) })).collect();
        let mut got = w.both(0, 1);
        got.sort_by_key(|u| u.tid());
        assert_eq!(got, want, "seed {seed}: {did:?}");
    }
}

// promise: peer-word-bounded
// §4: a stranger that says it keeps a thing in a blind store is waited for on nothing of it: not by a pass, nor by who
// leaves the thing. One the grants give a role is, until it is answered.
#[test]
fn a_stranger_naming_a_thing_is_not_waited_for() {
    let mut w = Nodes::new(2);
    w.writes(&[0], t(1), 1, (a(0), Some(Read)));
    let (_, c0) = w.connect(1, 0);
    let units = vec![osis_proto::Named::new(Unit::Kept(t(1)).name(), Some(Blind))];
    w.nodes[0].took(c0, Incoming::Push(Msg::Units { kind: UnitsKind::Name, n: 0, units, more: false, at: None }));
    w.run();
    let waited = |w: &Nodes| w.nodes[0].opens.waited(&Unit::Thing(t(1)));
    assert!(!waited(&w));
    w.nodes[0].facts.writes.entry(t(1)).or_default().insert(2, (a(1), Some(Sync)));
    w.nodes[0].settle();
    assert!(waited(&w));
}
