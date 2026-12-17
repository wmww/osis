//! `osis_sync::opens` alone (spec/sync-opens.md §2-§6): nodes whose rosters and keys are plain facts
//! (`Facts`), joined by links that carry messages in order. A test states what each node holds and reads what
//! the two share; every challenge and its answer is the real one.

use osis_base::{Actor, CommitId, KeyActorId, KeyId, Role, Tid, Value};
use osis_blob::{Certificates, Unit};
use osis_crypto::{KemSecret, KeyProof, NodeRng, Secret32, SeededRng};
use osis_engine::sync::{By, Presented, Roles};
use osis_proto::msg::Flow;
use osis_proto::{ChallengeSet, Id, Msg, SourceClass, UnitsKind};
use osis_store::{MemoryBackend, MemoryRoot};
use osis_sync::Store;
use osis_sync::opens::{Asked, Bind, Ctx, Due, Holds, Moved, Naming, Opens, Wire};
use osis_sync::session::{Incoming, To};
use osis_sync::types::ConnId;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// What a thing's write says: whose role, and what it is from then on.
type Write = (Actor, Option<Role>);

fn t(n: u8) -> Tid {
    Tid::from_bytes([n; 15])
}

/// Node `n`'s node thing, and its key actor.
fn node(n: usize) -> Tid {
    t(200 + n as u8)
}

fn key(n: usize) -> KeyActorId {
    KeyActorId([100 + n as u8; 32])
}

fn a(n: usize) -> Actor {
    Actor::Key(key(n))
}

fn kem_of(m: &Tid, k: u8) -> KemSecret {
    let mut s = [k; 32];
    s[..15].copy_from_slice(m.as_bytes());
    KemSecret::derive(&Secret32::from_bytes(s))
}

fn kid(k: u8) -> KeyId {
    KeyId([k; 32])
}

/// What a node holds, as the engine would say it. A roster is the writes held: the latest of each actor
/// counts, a write's number being its time.
fn seen(reaches: bool) -> osis_engine::sync::SeenBy {
    osis_engine::sync::SeenBy { reader: reaches, store: reaches, log: reaches }
}

struct Facts {
    me: usize,
    rng: SeededRng,
    /// The things its strongs reach, and the writes it holds of any.
    strongs: BTreeSet<Tid>,
    writes: BTreeMap<Tid, BTreeMap<u8, Write>>,
    /// A peer's word founded the kept unit of a thing it reads.
    kept: BTreeSet<Tid>,
    /// Per actor followed or held, its current keys, one set per side; and the keys of it opened here.
    keys: BTreeMap<Tid, Vec<Vec<u8>>>,
    opened: BTreeSet<(Tid, u8)>,
    /// Per log, whether it holds the actor, and the things naming it, with whether each shows it used.
    logs: BTreeMap<Tid, BTreeMap<Tid, bool>>,
    /// Per actor, the writes that ended its use.
    proven: BTreeMap<ConnId, Presented>,
    was: Was,
    /// Actors it acts as besides, each with the most it gets by one.
    also: BTreeMap<Actor, Role>,
}

/// What `due` compares with.
#[derive(Clone, Default)]
struct Was {
    units: BTreeMap<Unit, Naming>,
    reads: BTreeMap<Tid, [u8; 32]>,
    keys: BTreeMap<Tid, Vec<[u8; 32]>>,
    peers: BTreeMap<ConnId, Roles>,
    lost: BTreeMap<Tid, u8>,
}

impl Facts {
    fn new(me: usize) -> Facts {
        Facts { me, rng: SeededRng::from_u64(me as u64), strongs: BTreeSet::new(), writes: BTreeMap::new(), kept: BTreeSet::new(), keys: BTreeMap::new(), opened: BTreeSet::new(), logs: BTreeMap::new(), proven: BTreeMap::new(), was: Was::default(), also: BTreeMap::new() }
    }

    fn roster(&self, x: &Tid) -> BTreeMap<Actor, (u8, Option<Role>)> {
        self.writes.get(x).into_iter().flatten().map(|(n, (a, r))| (*a, (*n, *r))).collect()
    }

    /// The actors it acts as: its own, and each it opens a current key of.
    fn acts(&self) -> BTreeSet<Actor> {
        self.read_marks().keys().map(|m| Actor::Thing(*m)).chain([a(self.me), Actor::Thing(node(self.me)), Actor::PUBLIC]).collect()
    }

    fn role(&self, x: &Tid) -> Option<Role> {
        let r = self.roster(x);
        let also = self.also.iter().filter_map(|(a, most)| Some(r.get(a)?.1?.min(*most)));
        self.acts().iter().filter_map(|a| r.get(a)?.1).chain(also).max()
    }

    fn read_marks(&self) -> BTreeMap<Tid, [u8; 32]> {
        let opens = |m: &Tid, sides: &Vec<Vec<u8>>| sides.iter().flatten().filter(|k| self.opened.contains(&(*m, **k))).copied().collect::<Vec<u8>>();
        self.keys.iter().map(|(m, s)| (*m, opens(m, s))).filter(|x| !x.1.is_empty()).map(|(m, k)| (m, osis_base::hash::hash(&k))).collect()
    }

    fn units_now(&self) -> BTreeMap<Unit, Naming> {
        let mut out = BTreeMap::new();
        let of = |class, to, on| Naming { class, to, on };
        for x in &self.strongs {
            let to: Roles = self.roster(x).into_iter().filter_map(|(a, (_, r))| Some((By::Actor(a), r?))).collect();
            match self.role(x) {
                Some(Role::Sync) => drop(out.insert(Unit::kept(*x), of(SourceClass::Store, to, BTreeMap::new()))),
                Some(_) => {
                    if self.kept.contains(x) {
                        out.insert(Unit::kept(*x), of(SourceClass::Reader, to.clone(), BTreeMap::new()));
                    }
                    out.insert(Unit::thing(*x), of(SourceClass::Reader, to, BTreeMap::new()));
                }
                None if self.writes.get(x).is_none_or(|w| w.is_empty()) => drop(out.insert(Unit::thing(*x), of(SourceClass::Wanted, Roles::new(), BTreeMap::new()))),
                // its role ended: held as it was until let go
                None => drop(out.insert(Unit::thing(*x), of(SourceClass::Reader, to, BTreeMap::new()))),
            }
        }
        out.extend(self.logs.iter().map(|(m, on)| (Unit::log(*m), of(SourceClass::Follower, Roles::new(), on.iter().map(|(x, reaches)| (*x, seen(*reaches))).collect()))));
        out
    }
}

impl Holds for Facts {
    fn rng(&mut self) -> &mut dyn NodeRng {
        &mut self.rng
    }

    fn due(&mut self) -> Due {
        let acts = self.acts();
        let gone = |x: &Tid| if self.role(x).is_some() { None } else { self.roster(x).iter().filter(|(a, r)| acts.contains(a) && r.1.is_none()).map(|(_, r)| r.0).max() };
        let now = Was {
            units: self.units_now(),
            reads: self.read_marks(),
            keys: self.keys.keys().map(|m| (*m, self.marks_of(m))).collect(),
            peers: self.proven.iter().map(|(c, p)| (*c, self.served_as(p))).collect(),
            lost: self.strongs.iter().filter_map(|x| Some((*x, gone(x)?))).collect(),
        };
        let was = std::mem::replace(&mut self.was, now.clone());
        fn moved<K: Ord + Copy, V: PartialEq>(a: &BTreeMap<K, V>, b: &BTreeMap<K, V>) -> BTreeSet<K> {
            a.keys().chain(b.keys()).filter(|k| a.get(k) != b.get(k)).copied().collect()
        }
        Due {
            units: moved(&was.units, &now.units),
            reads: moved(&was.reads, &now.reads).into_iter().map(|m| (m, now.reads.get(&m).copied())).collect(),
            known: moved(&was.keys, &now.keys).into_iter().filter(|m| was.keys.contains_key(m) != now.keys.contains_key(m)).map(|m| (m, now.keys.contains_key(&m))).collect(),
            keys: moved(&was.keys, &now.keys),
            peers: moved(&was.peers, &now.peers),
            lost: moved(&was.lost, &now.lost).into_iter().map(|x| (x, now.lost.get(&x).map(|n| commit(*n)))).collect(),
        }
    }

    fn naming(&mut self, s: &Unit) -> Option<Naming> {
        self.was.units.get(s).cloned()
    }

    fn actors(&mut self, p: &Presented) -> Roles {
        self.served_as(p)
    }

    fn follow(&mut self, conn: ConnId, p: Option<Presented>) {
        match p {
            Some(p) => {
                self.was.peers.insert(conn, self.served_as(&p));
                self.proven.insert(conn, p);
            }
            None => {
                self.proven.remove(&conn);
                self.was.peers.remove(&conn);
            }
        }
    }

    fn marks(&mut self, m: &Tid) -> Vec<[u8; 32]> {
        self.marks_of(m)
    }

    fn challenge(&mut self, m: &Tid, by: &KeyProof<'_>) -> Option<Asked> {
        let mut out = Asked { sets: Vec::new(), want: Vec::new() };
        for set in self.keys.get(m)? {
            let pks: Vec<_> = set.iter().map(|k| (kid(*k), kem_of(m, *k).public().clone())).collect();
            let (sent, mac) = by.challenge(&pks.iter().map(|(k, p)| (*k, p)).collect::<Vec<_>>(), &mut self.rng).unwrap();
            out.sets.push(sent);
            out.want.push((osis_base::hash::hash(set), mac));
        }
        Some(out)
    }

    /// By this thing's keys alone, as the engine looks them up.
    fn answer(&mut self, m: &Tid, by: &KeyProof<'_>, sets: &[ChallengeSet]) -> Option<(u64, [u8; 32])> {
        (0u64..).zip(sets).find_map(|(i, set)| {
            let keys: Vec<KemSecret> = set.iter().map(|(k, _)| self.opened.contains(&(*m, k.0[0])).then(|| kem_of(m, k.0[0]))).collect::<Option<_>>()?;
            let all: Vec<_> = set.iter().zip(&keys).map(|((k, v), s)| (*k, v.clone(), s)).collect();
            Some((i, by.answer(&all).ok()?))
        })
    }

    fn ended(&mut self, x: &Tid, p: &Presented) -> BTreeSet<(Tid, CommitId)> {
        let (roster, as_) = (self.roster(x), self.served_as(p));
        if roster.iter().any(|(a, r)| as_.contains_key(&By::Actor(*a)) && r.1.is_some()) {
            return BTreeSet::new();
        }
        roster.iter().filter(|(a, r)| as_.contains_key(&By::Actor(**a)) && r.1.is_none()).map(|(_, r)| (*x, commit(r.0))).collect()
    }

    fn given(&mut self, x: &Tid) -> (BTreeSet<CommitId>, BTreeSet<(Actor, Tid)>) {
        let acts = self.acts();
        (self.roster(x).into_iter().filter(|(a, r)| acts.contains(a) && r.1.is_some()).map(|(_, r)| commit(r.0)).collect(), BTreeSet::new())
    }

    fn shown(&mut self, _t: &Tid, seeds: &BTreeSet<CommitId>, _: &BTreeSet<(Actor, Tid)>) -> Certificates {
        let all = self.writes.iter().flat_map(|(x, w)| w.iter().map(move |(n, w)| (*x, *n, *w)));
        let value = |(x, n, (a, r)): (Tid, u8, Write)| {
            let actor = match a {
                Actor::Thing(t) => Value::bytes(t.as_bytes()),
                Actor::Key(k) => Value::bytes(&k.0),
            };
            Value::List(vec![Value::bytes(x.as_bytes()), Value::uint(n.into()), actor, Value::uint(r.map_or(0, |r| r as u64 + 1))])
        };
        Certificates { commits: all.filter(|w| seeds.contains(&commit(w.1))).map(value).collect(), records: Vec::new() }
    }

    fn take(&mut self, shown: &Certificates, _: Option<(ConnId, &Presented)>) -> osis_sync::Result<()> {
        for v in &shown.commits {
            let Value::List(v) = v else { panic!("no write") };
            let bytes = |i: usize| v[i].as_bytes().unwrap().to_vec();
            let actor = match bytes(2) {
                b if b.len() == 15 => Actor::Thing(Tid::from_bytes(b.try_into().unwrap())),
                b => Actor::Key(KeyActorId(b.try_into().unwrap())),
            };
            let role = [None, Some(Role::Sync), Some(Role::Read), Some(Role::Write), Some(Role::Admin)][v[3].as_uint().unwrap() as usize];
            self.writes.entry(Tid::from_bytes(bytes(0).try_into().unwrap())).or_default().insert(v[1].as_uint().unwrap() as u8, (actor, role));
        }
        Ok(())
    }
}

fn commit(n: u8) -> CommitId {
    CommitId([n; 32])
}

impl Facts {
    fn marks_of(&self, m: &Tid) -> Vec<[u8; 32]> {
        self.keys.get(m).into_iter().flatten().map(|s| osis_base::hash::hash(s)).collect()
    }

    /// What proofs give: keys and actors shown by key whatever their grant gives; a thing on a signed path, by
    /// a grant of sync, at most sync.
    fn served_as(&self, p: &Presented) -> Roles {
        let mut out = Roles::from([(By::Actor(Actor::PUBLIC), Role::Admin)]);
        let (signed, keyed) = p.claims();
        out.extend(keyed.keys().map(|m| (By::Actor(Actor::Thing(*m)), Role::Admin)));
        for (k, paths) in signed {
            out.insert(By::Actor(Actor::Key(*k)), Role::Admin);
            for x in paths.iter().flatten() {
                if self.roster(x).get(&Actor::Key(*k)).is_some_and(|r| r.1 == Some(Role::Sync)) {
                    out.entry(By::Actor(Actor::Thing(*x))).or_insert(Role::Sync);
                }
            }
        }
        out
    }
}

/// One end of a connection.
#[derive(Clone)]
struct End {
    bind: Bind,
    peer: osis_sync::session::Proven,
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
    fn bind(&self, c: ConnId) -> Option<(Bind, osis_sync::session::Proven)> {
        self.conns.get(&c).map(|e| (e.bind, e.peer.clone()))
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
    /// The rank of the next links' routes, and the nodes that prove nothing on them.
    rank: u8,
    silent: BTreeSet<usize>,
}

impl Nodes {
    fn new(n: usize) -> Nodes {
        let node = |i| {
            let store = Store::open(Box::new(MemoryBackend::new()), Box::new(MemoryRoot::default()), Box::new(SeededRng::from_u64(50 + i as u64))).unwrap();
            Node { facts: Facts::new(i), opens: Opens::default(), store, ends: Ends::default(), moved: Vec::new() }
        };
        Nodes { nodes: (0..n).map(node).collect(), links: Vec::new(), conns: 0, sent: Vec::new(), got: Vec::new(), rank: 0, silent: BTreeSet::new() }
    }

    /// Each of `on` holds write `n` of `x`.
    fn writes(&mut self, on: &[usize], x: Tid, n: u8, w: Write) {
        for i in on {
            self.nodes[*i].facts.writes.entry(x).or_default().insert(n, w);
            self.nodes[*i].facts.strongs.insert(x);
        }
    }

    /// Each of `on` knows `m`'s current keys to be `sides`.
    fn keys(&mut self, on: &[usize], m: Tid, sides: &[&[u8]]) {
        for i in on {
            self.nodes[*i].facts.keys.insert(m, sides.iter().map(|s| s.to_vec()).collect());
        }
    }

    fn opens(&mut self, on: &[usize], m: Tid, ks: &[u8]) {
        for i in on {
            self.nodes[*i].facts.opened.extend(ks.iter().map(|k| (m, *k)));
        }
    }

    /// `i` dials `j`: both ends up and proven by signature, each claiming `claims`.
    fn link(&mut self, i: usize, j: usize, claims: [&[Tid]; 2]) -> (ConnId, ConnId) {
        self.conns += 1;
        let (ci, cj) = (ConnId(self.conns), ConnId(self.conns | ConnId::ACCEPTED));
        let challenge = |n: u64| *blake(&[n as u8, self.conns as u8]);
        let (d, l) = (challenge(1), challenge(2));
        for (n, c, dialer, own, peer, of, claims) in [(i, ci, true, d, l, j, claims[1]), (j, cj, false, l, d, i, claims[0])] {
            let bind = Bind { dialer, own_challenge: own, peer_challenge: peer, listener_key: [9; 32], rank: self.rank };
            let mut signed = Presented::default();
            signed.sign(key(of), [&[node(of)], claims].concat());
            let peer = match self.silent.contains(&of) {
                true => osis_sync::session::Proven::default(),
                false => osis_sync::session::Proven { node: Some(node(of)), signed },
            };
            self.nodes[n].ends.conns.insert(c, End { bind, peer, out: VecDeque::new(), asked: BTreeSet::new(), closed: false });
        }
        self.links.push((i, j, ci, cj));
        for (n, c) in [(i, ci), (j, cj)] {
            self.nodes[n].settle();
            self.nodes[n].took(c, Incoming::Proved);
        }
        (ci, cj)
    }

    fn connect(&mut self, i: usize, j: usize) -> (ConnId, ConnId) {
        let c = self.link(i, j, [&[], &[]]);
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
                node.facts.follow(c, None);
                node.settle();
            }
        }
    }

    /// Node `i`'s memory is lost and its store stays.
    fn restart(&mut self, i: usize) {
        let peers: BTreeSet<usize> = self.links.iter().filter(|(a, b, ..)| *a == i || *b == i).map(|(a, b, ..)| a + b - i).collect();
        peers.into_iter().for_each(|j| self.cut(i, j));
        let n = &mut self.nodes[i];
        (n.opens, n.ends, n.facts.was) = (Opens::default(), Ends::default(), Was::default());
        n.settle();
    }

    /// What node `i` shares with `j`, as `i` sees it: each unit with the peer's class and its own.
    fn shares(&self, i: usize, j: usize) -> BTreeMap<Unit, (SourceClass, SourceClass)> {
        let on = self.links.iter().rev().find_map(|(a, b, ca, cb)| if (*a, *b) == (i, j) { Some(*ca) } else if (*b, *a) == (i, j) { Some(*cb) } else { None }).expect("linked");
        self.nodes[i].opens.members(on).iter().map(|(s, m)| (*s, (m.class, m.own))).collect()
    }

    /// What both see shared, each the other's mirror.
    fn both(&self, i: usize, j: usize) -> Vec<Unit> {
        let (x, y) = (self.shares(i, j), self.shares(j, i));
        assert_eq!(x.iter().map(|(s, (a, b))| (*s, (*b, *a))).collect::<BTreeMap<_, _>>(), y, "both sides share one set, each naming the other's class");
        x.into_keys().collect()
    }

    fn named(&self, i: usize) -> usize {
        self.sent.iter().filter(|(n, m)| *n == i && matches!(m, Msg::Units { kind: UnitsKind::Name | UnitsKind::List, .. })).map(|(_, m)| if let Msg::Units { units, .. } = m { units.len() } else { 0 }).sum()
    }
}

fn blake(b: &[u8]) -> Box<[u8; 32]> {
    Box::new(osis_base::hash::hash(b))
}

use Role::{Read, Sync, Write as Writes};
use SourceClass::{Follower, Reader, Store as Blind, Wanted};

// ---- §3-§4: whom a peer is served as, what two nodes share ----

// §3, §4 Fitting: two readers share the thing unit, a reader and a store the kept unit, held by the reader for
// that store alone; a party with no role shares nothing
#[test]
fn what_two_share_is_what_each_roster_gives_the_other() {
    let mut w = Nodes::new(4);
    for (n, i, r) in [(1, 0, Writes), (2, 1, Read), (3, 2, Sync)] {
        w.writes(&[0, 1, 2], t(1), n, (a(i), Some(r)));
    }
    w.nodes[3].facts.strongs.insert(t(1));
    w.connect(0, 1);
    w.connect(2, 0);
    w.connect(3, 0);
    assert_eq!(w.both(0, 1), [Unit::thing(t(1))], "node 1 serves no store, so holds no kept unit");
    assert_eq!(w.shares(0, 2), BTreeMap::from([(Unit::kept(t(1)), (Blind, Reader))]));
    assert_eq!(w.both(0, 2), [Unit::kept(t(1))]);
    assert_eq!(w.both(0, 3), [], "wanted, and refused: no word that the thing is held");
    assert!(!w.sent.iter().any(|(i, m)| *i == 0 && matches!(m, Msg::Ended { .. })), "a stranger is told of no end");
    // the store gone for good, its record with it: nothing founds the unit
    w.cut(0, 2);
    w.run();
    assert!(w.nodes[0].facts.kept.contains(&t(1)), "its record founds it while it is away");
}

// §3: the public's role serves everyone, and no proof is asked for it
#[test]
fn the_public_needs_no_proof() {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (Actor::PUBLIC, Some(Read)));
    w.connect(0, 1);
    assert_eq!(w.both(0, 1), [Unit::thing(t(1))]);
    assert!(!w.sent.iter().any(|(_, m)| matches!(m, Msg::Challenge { .. })));
    // one that takes no such thing up is shown nothing for it, as a server of many would show every stranger
    w.writes(&[0], t(2), 1, (Actor::PUBLIC, Some(Read)));
    w.run();
    assert!(!w.sent.iter().any(|(_, m)| matches!(m, Msg::Show { .. })));
}

// §2 Signed proof: a signature passes a grant of sync and no more, and gives sync at most: the party of a
// greater one goes on by its key alone
#[test]
fn a_signature_passes_no_grant_above_sync() {
    for (grant, shared) in [(Sync, vec![Unit::kept(t(1))]), (Read, vec![])] {
        let mut w = Nodes::new(2);
        w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
        w.writes(&[0, 1], t(1), 2, (Actor::Thing(t(9)), Some(Read)));
        w.writes(&[0, 1], t(9), 3, (a(1), Some(grant)));
        w.nodes.iter_mut().for_each(|n| { n.facts.strongs.remove(&t(9)); });
        w.nodes[0].facts.kept.insert(t(1));
        // what node 1 holds it as is its own word
        w.nodes[1].facts.also.insert(Actor::Thing(t(9)), Sync);
        w.link(1, 0, [&[t(9)], &[]]);
        w.run();
        assert_eq!(w.both(0, 1), shared, "through an actor it has {grant:?} on");
    }
}

// ---- §2 Key proof ----

/// Two readers of actor 9, which reads thing 1; `sides` are its current keys at node 0, which challenges,
/// `held` at node 1.
fn through_an_actor(sides: &[&[u8]], held: &[u8]) -> Nodes {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (Actor::Thing(t(9)), Some(Read)));
    w.keys(&[0], t(9), sides);
    w.keys(&[1], t(9), &[held]);
    w.opens(&[0], t(9), sides.concat().as_slice());
    w.opens(&[1], t(9), held);
    w.connect(1, 0);
    w
}

// promise: own-proof-opens
// §2 Key proof, over every key current on one side: whoever opens them all is served what the actor reads; one
// key of two, or a key no longer current, is out of date
#[test]
fn a_challenge_is_met_by_every_current_key_of_one_side() {
    for (sides, held, served, why) in [
        (&[&[1u8][..]][..], &[1u8][..], true, "the one key"),
        (&[&[1, 2]], &[1, 2], true, "both keys"),
        (&[&[1, 2]], &[1], false, "one of two"),
        (&[&[1, 2]], &[2], false, "the other of two"),
        (&[&[2]], &[1], false, "an earlier key"),
        (&[&[1, 2], &[3]], &[3], true, "a whole side of a fork"),
        (&[&[1, 2], &[3]], &[1], false, "no whole side"),
    ] {
        let w = through_an_actor(sides, held);
        let shown = w.sent.iter().filter(|(i, _)| *i == 1).find_map(|(_, m)| if let Msg::Answer { shown, .. } = m { Some(shown.is_some()) } else { None });
        assert_eq!(shown, Some(served), "{why}: answered");
        assert_eq!(w.shares(0, 1).contains_key(&Unit::thing(t(1))), served, "{why}: served");
    }
}

// promise: own-proof-opens
// §2: an answer made of fewer secrets than the set has, or for another set, shows nothing, whatever index it
// names: the verifier's own check, whoever answers
#[test]
fn an_answer_short_of_a_set_is_refused() {
    for (set, opens) in [(0, &[1u8][..]), (0, &[2]), (1, &[1]), (1, &[1, 2]), (7, &[1, 2, 3]), (0, &[1, 2])] {
        let mut w = Nodes::new(2);
        w.writes(&[0, 1], t(1), 1, (Actor::Thing(t(9)), Some(Read)));
        w.keys(&[0], t(9), &[&[1, 2], &[3]]);
        w.keys(&[1], t(9), &[&[1]]);
        w.opens(&[1], t(9), &[1]);
        let (c1, c0) = w.link(1, 0, [&[], &[]]);
        let bind = w.nodes[1].ends.conns[&c1].bind;
        let (m, sks) = (t(9), opens.iter().map(|k| kem_of(&t(9), *k)).collect::<Vec<_>>());
        let by = KeyProof { by_listener: true, actor: &m, dialer_challenge: &bind.own_challenge, listener_challenge: &bind.peer_challenge, listener_key: &bind.listener_key };
        let challenge = |w: &Nodes| w.nodes[0].ends.conns[&c0].out.iter().find_map(|m| if let Msg::Challenge { id, sets, .. } = m { Some((*id, sets.concat())) } else { None });
        // the challenge goes out once the names are in
        let (id, sealed) = loop {
            if let Some(c) = challenge(&w) {
                break c;
            }
            assert!(w.deliver(1, 0, c1, c0) | w.deliver(0, 1, c0, c1), "challenged");
        };
        let shown: Vec<_> = opens.iter().zip(&sks).map(|(k, sk)| (kid(*k), sealed.iter().find(|x| x.0 == kid(*k)).unwrap().1.clone(), sk)).collect();
        let mac = by.answer(&shown).unwrap();
        w.nodes[0].took(c0, Incoming::Reply(To::Opens, id, Msg::Answer { id, shown: Some((set, mac)) }));
        let served = w.nodes[0].opens.peer(c0).unwrap().1.contains_key(&By::Actor(Actor::Thing(t(9))));
        assert_eq!(served, set == 0 && opens == [1, 2], "set {set} answered with {opens:?}");
    }
}

// §2: a name is answered by the keys of the actor this side named, whatever keys the peer sends: one asking
// another actor's key under it gets nothing
#[test]
fn a_challenge_is_looked_up_under_the_actor_named() {
    let mut w = Nodes::new(2);
    for m in [8, 9] {
        w.keys(&[1], t(m), &[&[1]]);
        w.opens(&[1], t(m), &[1]);
    }
    let (c1, _) = w.link(1, 0, [&[], &[]]);
    w.run();
    let bind = w.nodes[1].ends.conns[&c1].bind;
    let name = |m: u8| osis_crypto::actor_name(&t(m), &bind.peer_challenge);
    let mut ask = |named: [u8; 32], bound: Tid, sealed: Tid| {
        let by = KeyProof { by_listener: true, actor: &bound, dialer_challenge: &bind.own_challenge, listener_challenge: &bind.peer_challenge, listener_key: &bind.listener_key };
        let (set, want) = by.challenge(&[(kid(1), kem_of(&sealed, 1).public())], &mut SeededRng::from_u64(3)).unwrap();
        w.nodes[1].took(c1, Incoming::Request(77, Msg::Challenge { id: 77, name: named, sets: vec![set] }));
        match w.nodes[1].ends.conns.get_mut(&c1).unwrap().out.pop_back() {
            Some(Msg::Answer { shown, .. }) => shown.is_some_and(|(_, mac)| mac == want),
            m => panic!("{m:?}"),
        }
    };
    assert!(ask(name(9), t(9), t(9)), "its own");
    assert!(!ask(name(8), t(9), t(9)), "another actor's key under this name");
    assert!(!ask(name(8), t(8), t(9)), "sealed to another actor's key");
    assert!(!ask([5; 32], t(9), t(9)), "a name never sent");
}

// §2: as the verifier's keys move, the proof ends: nothing is served until the peer shows the new ones, and one
// who cannot is served no more. One who catches up says so and is served again.
#[test]
fn a_proof_ends_with_the_keys_it_was_made_over() {
    let mut w = through_an_actor(&[&[1]], &[1]);
    assert_eq!(w.both(0, 1), [Unit::thing(t(1))]);
    let c0 = w.links[0].3;
    w.keys(&[0], t(9), &[&[2]]);
    w.opens(&[0], t(9), &[2]);
    w.nodes[0].settle();
    assert!(!w.nodes[0].opens.agreed(c0), "nothing served meanwhile");
    assert!(w.shares(0, 1).contains_key(&Unit::thing(t(1))), "nor taken back");
    w.run();
    assert!(w.nodes[0].opens.agreed(c0));
    assert_eq!(w.both(0, 1), [], "out of date");
    w.keys(&[1], t(9), &[&[2]]);
    w.opens(&[1], t(9), &[2]);
    w.run();
    assert_eq!(w.both(0, 1), [Unit::thing(t(1))], "caught up");
}

// §2: keys that move while a challenge is out are asked for again: an answer by the earlier ones alone serves
// nobody
#[test]
fn keys_that_move_under_a_challenge_are_asked_again() {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (Actor::Thing(t(9)), Some(Read)));
    w.keys(&[0, 1], t(9), &[&[1]]);
    w.opens(&[0, 1], t(9), &[1]);
    let (c1, c0) = w.link(1, 0, [&[], &[]]);
    while !w.sent.iter().any(|(i, m)| *i == 0 && matches!(m, Msg::Challenge { .. })) {
        assert!(w.deliver(1, 0, c1, c0) | w.deliver(0, 1, c0, c1), "challenged");
    }
    w.keys(&[0], t(9), &[&[2]]);
    w.opens(&[0], t(9), &[2]);
    w.run();
    assert_eq!(w.both(0, 1), []);
}

// promise: own-proof-opens
// §5: a record's shared set is served to nobody before this connection's proofs give it: what a peer no longer
// proves is shared at no moment of the next connection, and what it proves is taken back at none
#[test]
fn a_reconnect_serves_by_its_own_proofs() {
    let mut w = through_an_actor(&[&[1]], &[1]);
    w.cut(0, 1);
    w.nodes[0].moved.clear();
    w.connect(1, 0);
    assert_eq!(w.both(0, 1), [Unit::thing(t(1))]);
    assert!(matches!(w.nodes[0].moved[..], [Moved::Taken(..)]), "taken as it stood: {:?}", w.nodes[0].moved);
    // the actor's keys moved while it was away, from a removal of the peer
    w.cut(0, 1);
    w.keys(&[0], t(9), &[&[2]]);
    w.opens(&[0], t(9), &[2]);
    w.nodes[0].moved.clear();
    w.connect(1, 0);
    assert_eq!(w.both(0, 1), []);
    let moved = &w.nodes[0].moved;
    assert!(matches!(moved[..], [Moved::Gone(..), Moved::Taken(..)]), "gone before the connection has it: {moved:?}");
}

// §6: everything a peer sends waits until its proofs are in: a statement before them is answered by them
#[test]
fn what_comes_before_the_proofs_waits() {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (Actor::Thing(t(9)), Some(Read)));
    w.keys(&[0, 1], t(9), &[&[1]]);
    w.opens(&[0, 1], t(9), &[1]);
    let (_, c0) = w.link(1, 0, [&[], &[]]);
    let pull = Msg::Units { kind: UnitsKind::Size, n: 0, round: 1, units: Vec::new(), more: false, at: None };
    assert!(w.nodes[0].opens.holds_back(c0, &Incoming::Push(pull)));
    assert!(!w.nodes[0].opens.holds_back(c0, &Incoming::Push(Msg::Actors { names: Vec::new() })));
    w.run();
    assert_eq!(w.both(0, 1), [Unit::thing(t(1))]);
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
    assert_eq!(w.both(0, 1), [1, 2, 3].map(|n| Unit::thing(t(n))));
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
    assert_eq!(w.both(0, 1), [1, 3, 4].map(|n| Unit::thing(t(n))));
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
        let c = w.link(0, 1, [&[], &[]]);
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
        assert_eq!(w.both(0, 1), [2, 3].map(|n| Unit::thing(t(n))), "cut after {lost}");
        w.nodes[1].facts.strongs.remove(&t(2));
        w.run();
        assert_eq!(w.both(0, 1), [Unit::thing(t(3))], "a change is stated, cut after {lost}");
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
        assert_eq!(w.both(0, 1), [Unit::thing(t(1))], "cut after {lost}");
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
        let one = w.link(x.0, x.1, [&[], &[]]);
        let two = w.link(y.0, y.1, [&[], &[]]);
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

// §4 Wanted: a thing whose roster a node lacks is found at whoever its proofs give a role: its reader's unit for
// a reader, the kept unit, held for it, for a store; and named as what it is once the roster is here
#[test]
fn a_wanted_thing_is_found_by_the_role_the_peer_gives() {
    for (role, unit, class) in [(Read, Unit::thing(t(1)), Reader), (Sync, Unit::kept(t(1)), Blind)] {
        let mut w = Nodes::new(2);
        w.writes(&[0], t(1), 1, (a(0), Some(Writes)));
        w.writes(&[0], t(1), 2, (a(1), Some(role)));
        w.nodes[1].facts.strongs.insert(t(1));
        w.connect(1, 0);
        assert_eq!(w.shares(1, 0), BTreeMap::from([(unit, (Reader, Wanted))]), "wanted at {role:?}");
        assert_eq!(w.both(0, 1), [unit]);
        // its roster came by that unit
        let roster = w.nodes[0].facts.writes[&t(1)].clone();
        w.nodes[1].facts.writes.insert(t(1), roster);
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
    assert_eq!(w.both(0, 1), [Unit::thing(t(1))]);
    w.cut(0, 1);
    let f = &mut w.nodes[1].facts;
    f.strongs.remove(&t(1));
    f.writes.remove(&t(1));
    w.restart(1);
    let mut fed = w.nodes[1].opens.sources_feed();
    w.nodes[1].facts.strongs.insert(t(1));
    w.nodes[1].settle();
    assert_eq!(fed.added().into_iter().map(|x| x.0).collect::<Vec<_>>(), [Unit::thing(t(1))]);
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
    assert!(!w.shares(0, 1).contains_key(&Unit::thing(t(1))), "ended here, its word on the way");
    w.cut(0, 1);
    w.writes(&[0], t(1), 4, (a(1), Some(Read)));
    w.nodes.iter_mut().for_each(|n| n.moved.clear());
    w.connect(1, 0);
    assert_eq!(w.both(0, 1), [Unit::thing(t(1))]);
    for n in &w.nodes {
        assert!(n.moved.iter().any(|m| matches!(m, Moved::Joined(_, s) if *s == Unit::thing(t(1)))));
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
                let c = w.link(1, 0, [&[], &[]]);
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
                let of_1: Vec<Unit> = w.both(0, 1).into_iter().filter(|u| u.tid == t(1)).collect();
                assert_eq!(of_1, if still { vec![Unit::kept(t(1))] } else { Vec::new() }, "{why}");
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
                let c = w.link(1, 0, [&[], &[]]);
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
                assert_eq!(w.both(0, 1), [Unit::kept(t(1))], "held after {came}, cut after {cut}, restarts {restarts:?}");
            }
        }
    }
}

// spec/sync-judgement.md §2 Logs: a log is served where a thing the two share reaches its actor, as each reads it: so
// it goes on at any number of hops, and by a thing that reaches it on one side alone to nobody, whatever is said
#[test]
fn a_log_goes_where_a_thing_shared_reaches_it() {
    let (x, y, m) = (t(1), t(2), t(9));
    let mut w = Nodes::new(4);
    for (n, i) in [(1, 0), (2, 1), (3, 2)] {
        w.writes(&[0, 1, 2], x, n, (a(i), Some(Read)));
    }
    for (n, i) in [(4, 1), (5, 3)] {
        w.writes(&[1, 3], y, n, (a(i), Some(Read)));
    }
    // each reads x as reaching the actor; node 3 says y does, which node 1 does not read so
    let on = |of: &[(Tid, bool)]| of.iter().copied().collect::<BTreeMap<_, _>>();
    w.nodes[0].facts.logs.insert(m, on(&[(x, true)]));
    w.nodes[1].facts.logs.insert(m, on(&[(x, true), (y, false)]));
    w.nodes[2].facts.logs.insert(m, on(&[(x, true)]));
    w.nodes[3].facts.logs.insert(m, on(&[(y, true)]));
    w.connect(0, 1);
    assert_eq!(w.shares(1, 0).get(&Unit::log(m)), Some(&(Follower, Follower)));
    w.connect(1, 2);
    assert_eq!(w.shares(2, 1).get(&Unit::log(m)), Some(&(Follower, Follower)), "two hops away");
    w.connect(3, 1);
    assert_eq!(w.shares(1, 3).get(&Unit::log(m)), None, "by what the peer says");
    // the thing goes, and the log with it
    w.nodes[0].facts.strongs.remove(&x);
    w.run();
    assert_eq!(w.both(0, 1), []);
}

// §4 Wanted: what this node wants, and a log for it, is pulled from whoever repeats the name it was told and says it
// holds it, and served to none but whom the roster gives a role
#[test]
fn a_wanted_thing_and_its_logs_are_served_by_the_roster_alone() {
    let (x, m) = (t(1), t(9));
    let mut w = Nodes::new(2);
    w.nodes[0].facts.strongs.insert(x);
    w.nodes[0].facts.logs.insert(m, BTreeMap::from([(x, true)]));
    let (c0, _) = w.connect(0, 1);
    let says = |unit: Unit, class| Incoming::Push(Msg::Units { kind: UnitsKind::Name, n: 0, round: 0, units: vec![osis_proto::Named::new(unit.name(), Some(class))], more: false, at: None });
    w.nodes[0].took(c0, says(Unit::thing(x), Reader));
    w.nodes[0].took(c0, says(Unit::log(m), Follower));
    let given = |w: &Nodes| [Unit::thing(x), Unit::log(m)].map(|s| w.shares(0, 1).contains_key(&s).then(|| w.nodes[0].opens.gives(c0, &s)));
    assert_eq!(given(&w), [Some(false); 2]);
    // its roster came and gives it a role: the log is one it follows
    w.writes(&[0], x, 1, (a(0), Some(Read)));
    w.writes(&[0], x, 2, (a(1), Some(Read)));
    w.nodes[0].settle();
    w.nodes[0].took(c0, says(Unit::thing(x), Reader));
    w.nodes[0].took(c0, says(Unit::log(m), Follower));
    assert_eq!(given(&w), [Some(true); 2]);
}

// §4 Naming: a node wanting a thing names a peer a log only once the peer named it, whatever the roster held here
// reaches: so it tells the peer of no actor the peer did not show it first. Node 1 keeps x in a blind store, the
// only source, by an old roster that reaches m alone; node 0 learned elsewhere that x reaches n too
#[test]
fn a_wanted_thing_names_a_peer_only_the_logs_it_named() {
    let (x, m, n) = (t(1), t(8), t(9));
    let mut w = Nodes::new(2);
    w.nodes[0].facts.strongs.insert(x);
    w.writes(&[1], x, 1, (a(1), Some(Sync)));
    w.writes(&[1], x, 2, (a(0), Some(Read)));
    w.nodes[1].facts.logs.insert(m, BTreeMap::from([(x, true)]));
    for l in [m, n] {
        w.nodes[0].facts.logs.insert(l, BTreeMap::from([(x, true)]));
    }
    w.connect(0, 1);
    assert_eq!(w.shares(0, 1).get(&Unit::kept(x)), Some(&(Blind, Wanted)));
    assert_eq!(w.shares(0, 1).get(&Unit::log(m)), Some(&(Follower, Follower)), "a first pull finds what the peer names");
    let named = |w: &Nodes, s: Unit| w.sent.iter().any(|(i, msg)| *i == 0 && matches!(msg, Msg::Units { units, .. } if units.iter().any(|u| u.unit == s.name() && u.class.is_some())));
    assert!(!named(&w, Unit::log(n)), "n is named to nobody that did not name it");
    // the peer comes to follow n too
    w.nodes[1].facts.logs.insert(n, BTreeMap::from([(x, true)]));
    w.run();
    assert_eq!(w.shares(0, 1).get(&Unit::log(n)), Some(&(Follower, Follower)));
}

// ---- §6 ----

/// Nodes 0 and 1 read thing 1 and share it; node 0 then holds the end of node 1's role.
fn ended() -> Nodes {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
    w.writes(&[0, 1], t(1), 2, (a(1), Some(Read)));
    w.connect(0, 1);
    assert_eq!(w.both(0, 1), [Unit::thing(t(1))]);
    w.writes(&[0], t(1), 3, (a(1), None));
    w
}

// §6 Telling: a party whose role ended is told the write, before it is named nothing, and again when it asks as
// it comes back not having heard; it is served nothing
#[test]
fn a_party_whose_role_ended_is_told_the_write() {
    let mut w = ended();
    w.run();
    assert_eq!(w.nodes[1].facts.roster(&t(1))[&a(1)], (3, None), "told");
    assert_eq!(w.both(0, 1), []);
    let mut w = ended();
    w.cut(0, 1);
    w.connect(1, 0);
    assert_eq!(w.nodes[1].facts.roster(&t(1))[&a(1)], (3, None), "told as it comes back");
    assert_eq!(w.both(0, 1), []);
}

// §6 Telling: a store whose role ended, the word of it lost with its connection, is told as it comes back, though the
// reader has let the kept unit go by then, as nobody else keeps one
#[test]
fn a_store_whose_role_ended_is_told_once_the_kept_unit_went() {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
    w.writes(&[0, 1], t(1), 2, (a(1), Some(Sync)));
    w.connect(0, 1);
    assert_eq!(w.both(0, 1), [Unit::kept(t(1))]);
    w.writes(&[0], t(1), 3, (a(1), None));
    w.nodes[0].facts.kept.remove(&t(1));
    w.nodes[0].settle();
    w.cut(0, 1);
    w.connect(1, 0);
    assert_eq!(w.nodes[1].facts.roster(&t(1))[&a(1)], (3, None));
}

// §6 Show: a party refused by a peer behind its newer grant shows it, whoever holds what: they meet again. One
// truly removed has nothing to show.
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
        assert_eq!(w.both(0, 1), [Unit::thing(t(1))], "node {lister} lists");
        assert_eq!(w.nodes[0].facts.roster(&t(1))[&a(1)], (4, Some(Read)));
    }
    let mut w = ended();
    w.sent.clear();
    w.run();
    assert!(!w.sent.iter().any(|(i, m)| *i == 1 && matches!(m, Msg::Show { .. })), "nothing to show");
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
    // node 1 learns it was removed, the others have not
    w.writes(&[1], t(1), 4, (a(1), None));
    assert!(!w.nodes[1].opens.passed_on(&t(1), commit(4)), "not before opens saw it");
    w.nodes[1].settle();
    assert!(w.nodes[1].opens.passed_on(&t(1), commit(4)));
    assert!(w.nodes[1].ends.conns[&c1].out.iter().any(|m| matches!(m, Msg::Show { .. })));
    w.nodes[1].facts.strongs.remove(&t(1));
    w.run();
    for i in [0, 2] {
        assert_eq!(w.nodes[i].facts.roster(&t(1))[&a(1)], (4, None), "node {i} heard");
    }
    assert_eq!(w.both(1, 0), []);
}

// §6, spec/sync-set.md §3 To be waited for: a peer sharing a thing is, away or not; one the roster gives no role
// is not
#[test]
fn a_peer_is_waited_for_while_the_roster_gives_it_a_role() {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
    w.writes(&[0, 1], t(1), 2, (a(1), Some(Read)));
    w.connect(0, 1);
    let waited = |w: &Nodes| w.nodes[0].opens.waited(&Unit::thing(t(1)), |_, _| false);
    assert!(waited(&w));
    w.cut(0, 1);
    assert!(waited(&w), "away");
    w.restart(0);
    assert!(waited(&w), "away, over a restart");
    w.writes(&[0], t(1), 3, (a(1), None));
    w.nodes[0].settle();
    assert!(!waited(&w), "removed");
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

// §1: of two one side dialed, the later stays, as it gave the first up, whatever their rank; of two that cross,
// the one of better rank, in whatever order they came up
#[test]
fn the_later_of_one_dialer_stays_and_else_the_better_rank() {
    for (second, ranks, stays) in [((0, 1), [0, 1], 2), ((0, 1), [1, 0], 2), ((1, 0), [0, 1], 1), ((1, 0), [1, 0], 2)] {
        for run_first in [false, true] {
            let mut w = Nodes::new(2);
            w.reads(0, 1, 1);
            w.rank = ranks[0];
            let one = w.link(0, 1, [&[], &[]]);
            if run_first {
                w.exchange(&[(0, 1, one)]);
            }
            w.rank = ranks[1];
            let two = w.link(second.0, second.1, [&[], &[]]);
            w.exchange(&[(0, 1, one), (second.0, second.1, two)]);
            assert_eq!(w.closed(), BTreeSet::from([3 - stays]), "{second:?} {ranks:?} first run {run_first}");
            let on = if stays == 1 { one.0 } else if second.0 == 0 { two.0 } else { two.1 };
            assert_eq!(w.nodes[0].opens.members(on).len(), 1, "the one that stays has the shared set");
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

// §5: where either side proved no node thing the two share by what is proven, and neither keeps anything of it
#[test]
fn one_that_proves_no_node_leaves_no_record() {
    for silent in [0, 1] {
        for dialer in [0, 1] {
            let mut w = Nodes::new(2);
            w.silent.insert(silent);
            w.writes(&[0, 1], t(1), 1, (Actor::PUBLIC, Some(Read)));
            w.connect(dialer, 1 - dialer);
            assert_eq!(w.both(0, 1), [Unit::thing(t(1))]);
            w.cut(0, 1);
            for n in &w.nodes {
                assert_eq!((n.opens.records_in_memory(), n.opens.records_indexed_gone()), (0, 0));
                assert!(!n.opens.waited(&Unit::thing(t(1)), |_, _| false), "nobody to wait for");
            }
            w.connect(dialer, 1 - dialer);
            assert_eq!(w.both(0, 1), [Unit::thing(t(1))], "again from the start");
        }
    }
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
        let (c, _) = w.connect(0, i);
        w.nodes[0].opens.answered_a_pull(c);
    }
    w.cut(0, 1);
    w.cut(0, 2);
    let waited = |w: &Nodes| (1..4).map(|n| w.nodes[0].opens.waited(&Unit::thing(t(n)), |_, _| false)).collect::<Vec<_>>();
    assert_eq!(waited(&w), [true; 3]);
    // room for nothing: what is in use stays
    w.nodes[0].opens.set_record_budget(0);
    w.nodes[0].facts.strongs.insert(t(50));
    w.run();
    assert_eq!(waited(&w), [false, false, true]);
    assert_eq!((w.nodes[0].opens.records_in_memory(), w.nodes[0].opens.records_indexed_gone()), (1, 0));
    assert_eq!(w.both(0, 3), [Unit::thing(t(3))]);
    w.sent.clear();
    w.connect(0, 1);
    assert_eq!(w.both(0, 1), [Unit::thing(t(1))]);
    assert!(w.named(0) + w.named(1) > 0, "found again");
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
        assert_eq!(w.both(0, 1), [Unit::kept(t(1))], "reads first {reads_first}");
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

// spec/sync-set.md §3 To be waited for: a connected peer named a unit and not heard on it yet may share it
#[test]
fn a_peer_named_a_unit_is_waited_for_until_it_answers() {
    let mut w = Nodes::new(2);
    w.reads(0, 1, 1);
    let (c0, c1) = w.connect(0, 1);
    w.nodes[0].opens.answered_a_pull(c0);
    for n in [2, 3] {
        w.writes(&[0], t(n), 1, (a(0), Some(Writes)));
    }
    // node 1 may hold thing 2, and may not thing 3
    w.writes(&[0], t(2), 2, (a(1), Some(Read)));
    w.nodes[0].settle();
    let waited = |w: &Nodes, n: u8| w.nodes[0].opens.waited(&Unit::thing(t(n)), |_, _| false);
    assert!(waited(&w, 2), "named, no answer read");
    assert!(!waited(&w, 3), "one the roster does not name is waited for by nobody");
    while w.deliver(0, 1, c0, c1) | w.deliver(1, 0, c1, c0) {}
    assert!(!waited(&w, 2), "it holds none");
}

// §4 Finding, Rounds: a list or size of a round gone by counts for nothing, so a peer's late word takes nothing
// back; a size of a later one is answered, and what is found again is the same
#[test]
fn a_round_gone_by_counts_for_nothing() {
    for (kind, round) in [(UnitsKind::Size, 1), (UnitsKind::List, 1), (UnitsKind::Size, 0), (UnitsKind::List, 0), (UnitsKind::Size, 2)] {
        let mut w = Nodes::new(2);
        for n in 1..4 {
            w.reads(0, 1, n);
        }
        let (c0, _) = w.connect(0, 1);
        let all = w.both(0, 1);
        assert_eq!(all.len(), 3);
        let m = match kind {
            UnitsKind::List => {
                w.nodes[0].ends.conns.get_mut(&c0).unwrap().asked.clear();
                Incoming::Push(Msg::Units { kind, n: 0, round, units: Vec::new(), more: false, at: None })
            }
            _ => Incoming::Push(Msg::Units { kind, n: 3, round, units: Vec::new(), more: false, at: None }),
        };
        w.nodes[0].took(c0, m);
        assert_eq!(w.shares(0, 1).len(), 3, "{kind:?} of round {round}");
        w.run();
        assert_eq!(w.both(0, 1), all, "{kind:?} of round {round}");
    }
}

// §4 Finding, spec/sync-streams.md §1 Stall: a list longer than a message goes in pages, each an answer to the
// peer that waits for it, and the round is found with the last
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
    let (c0, c1) = w.link(0, 1, [&[], &[]]);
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
    let (c0, c1) = w.link(0, 1, [&[], &[]]);
    let lists = |w: &Nodes| w.nodes[1].ends.conns[&c1].out.iter().position(|m| matches!(m, Msg::Units { kind: UnitsKind::List, .. }));
    while lists(&w).is_none() {
        assert!(w.deliver(0, 1, c0, c1) | w.deliver(1, 0, c1, c0), "it lists");
    }
    while lists(&w) != Some(0) {
        w.deliver(1, 0, c1, c0);
    }
    let owed = w.nodes[0].opens.owed(c0);
    assert!(owed.is_some());
    let named = osis_proto::Named::new(Unit::thing(t(77)).name(), Some(Reader));
    for (kind, round, units) in [(UnitsKind::Name, 0, vec![named.clone()]), (UnitsKind::List, 1, Vec::new()), (UnitsKind::List, 1, vec![named; 9])] {
        w.nodes[0].took(c0, Incoming::Push(Msg::Units { kind, n: 0, round, units, more: true, at: None }));
        assert_eq!(w.nodes[0].opens.owed(c0), owed, "{kind:?}");
    }
}

// §2 Key proof: a challenge refused while the dialer's Resume is out is a challenge not answered, and leaves the
// connection neither waiting for it nor without its record
#[test]
fn a_challenge_refused_before_the_record_is_agreed_ends() {
    let mut w = Nodes::new(2);
    w.reads(0, 1, 2);
    w.writes(&[0, 1], t(1), 1, (Actor::Thing(t(9)), Some(Read)));
    w.keys(&[0, 1], t(9), &[&[1]]);
    w.opens(&[0, 1], t(9), &[1]);
    let (c0, c1) = w.link(0, 1, [&[], &[]]);
    // node 1's names, and nothing else yet
    let challenge = |w: &Nodes| w.nodes[0].ends.conns[&c0].out.iter().find_map(|m| if let Msg::Challenge { id, .. } = m { Some(*id) } else { None });
    while challenge(&w).is_none() {
        assert!(w.deliver(1, 0, c1, c0), "challenged");
    }
    let id = challenge(&w).unwrap();
    w.nodes[0].ends.conns.get_mut(&c0).unwrap().asked.remove(&id);
    w.nodes[0].took(c0, Incoming::Reply(To::Opens, id, Msg::Error { id, code: osis_proto::Code::REFUSED }));
    w.run();
    assert!(w.nodes[0].opens.agreed(c0), "nothing waits");
    assert_eq!(w.both(0, 1), [Unit::thing(t(2))]);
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
// connections and their memory, come back from a copy of their store, drop records past the budget; met once more
// they share what their rosters and holdings then say, each naming the other's class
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
                6 | 14 if at.is_none() => at = Some((i, w.link(i, 1 - i, [&[], &[]]))),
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
        w.cut(0, 1);
        // a store restored is found so, and met again
        for d in [0, 1] {
            if w.links.is_empty() {
                w.connect(d, 1 - d);
            }
        }
        let role = |n: u8| w.nodes[0].facts.roster(&t(n)).get(&a(1)).and_then(|r| r.1);
        let want: Vec<Unit> = (1..3).filter(|n| w.nodes.iter().all(|x| x.facts.strongs.contains(&t(*n)))).filter_map(|n| Some(if role(n)? == Sync { Unit::kept(t(n)) } else { Unit::thing(t(n)) })).collect();
        let mut got = w.both(0, 1);
        got.sort_by_key(|u| u.tid);
        assert_eq!(got, want, "seed {seed}: {did:?}");
    }
}
