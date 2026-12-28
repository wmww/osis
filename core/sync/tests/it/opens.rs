//! `osis_sync::opens` alone (spec/sync-opens.md §2-§6): nodes whose grants are plain facts (`Facts`), joined by
//! links that carry messages in order. A test states what each node holds and reads what the two share.

use osis_base::{Actor, CommitId, KeyActorId, Role, Tid, Value};
use osis_blob::{Certificates, Unit};
use osis_crypto::{NodeRng, SeededRng};
use osis_engine::sync::{By, Proved, Roles};
use osis_proto::msg::Flow;
use osis_proto::{Id, Msg, SourceClass, UnitsKind};
use osis_store::{MemoryBackend, MemoryRoot};
use osis_sync::Store;
use osis_sync::opens::{Bind, Ctx, Due, Holds, Moved, Naming, Opens, Wire};
use osis_sync::session::{Incoming, To};
use osis_sync::types::ConnId;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// What a thing's write says: whose role, and what it is from then on.
type Write = (Actor, Option<Role>);

/// Whom each set of key actors counts as.
type Counted = BTreeMap<BTreeSet<KeyActorId>, BTreeMap<Actor, Role>>;

/// The writes held of each thing, by number.
type Held = BTreeMap<Tid, BTreeMap<u8, Write>>;

fn t(n: u8) -> Tid {
    Tid::from_bytes([n; 24])
}

/// Node `n`'s node root, and its key actor.
fn node(n: usize) -> Tid {
    t(200 + n as u8)
}

fn key(n: usize) -> KeyActorId {
    KeyActorId([100 + n as u8; 32])
}

fn a(n: usize) -> Actor {
    Actor::Key(key(n))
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
    /// The actors whose permissions units it syncs, each with the things that reach it in one step.
    actors: BTreeMap<Tid, BTreeSet<Tid>>,
    proven: BTreeMap<ConnId, Proved>,
    was: Was,
    /// What `counts` said by the writes held then.
    counted: std::cell::RefCell<(Held, Counted)>,
}

/// What `due` compares with.
#[derive(Clone, Default)]
struct Was {
    units: BTreeMap<Unit, Naming>,
    peers: BTreeMap<ConnId, Roles>,
    lost: BTreeMap<Tid, u8>,
}

impl Facts {
    fn new(me: usize) -> Facts {
        Facts { me, rng: SeededRng::from_u64(me as u64), strongs: BTreeSet::new(), writes: BTreeMap::new(), kept: BTreeSet::new(), actors: BTreeMap::new(), proven: BTreeMap::new(), was: Was::default(), counted: Default::default() }
    }

    fn grants(&self, x: &Tid) -> BTreeMap<Actor, (u8, Option<Role>)> {
        self.writes.get(x).into_iter().flatten().map(|(n, (a, r))| (*a, (*n, *r))).collect()
    }

    /// The actors one with these key actors acts as, each with the most it gets by one: the walk up the grants held.
    fn counts(&self, keys: &BTreeSet<KeyActorId>) -> BTreeMap<Actor, Role> {
        let mut at = self.counted.borrow_mut();
        if at.0 != self.writes {
            *at = (self.writes.clone(), BTreeMap::new());
        }
        at.1.entry(keys.clone()).or_insert_with(|| self.count(keys)).clone()
    }

    fn count(&self, keys: &BTreeSet<KeyActorId>) -> BTreeMap<Actor, Role> {
        let mut out: BTreeMap<Actor, Role> = keys.iter().map(|k| (Actor::Key(*k), Role::Admin)).chain([(Actor::PUBLIC, Role::Admin)]).collect();
        loop {
            let before = out.clone();
            for x in self.writes.keys() {
                let role = self.grants(x).iter().filter_map(|(a, r)| Some(r.1?.min(*before.get(a)?))).max();
                if let Some(r) = role {
                    out.insert(Actor::Thing(*x), r);
                }
            }
            if out == before {
                return out;
            }
        }
    }

    fn acts(&self) -> BTreeMap<Actor, Role> {
        self.counts(&[key(self.me)].into())
    }

    fn units_now(&self, acts: &BTreeMap<Actor, Role>) -> BTreeMap<Unit, Naming> {
        let mut out = BTreeMap::new();
        let of = |class, to| Naming { class, to, on: BTreeSet::new(), acts: false };
        for x in &self.strongs {
            let to: Roles = self.grants(x).into_iter().filter_map(|(a, (_, r))| Some((By::Actor(a), r?))).collect();
            match acts.get(&Actor::Thing(*x)) {
                Some(Role::Sync) => drop(out.insert(Unit::kept(*x), of(SourceClass::Store, to))),
                Some(_) => {
                    if self.kept.contains(x) {
                        out.insert(Unit::kept(*x), of(SourceClass::Reader, to.clone()));
                    }
                    out.insert(Unit::thing(*x), of(SourceClass::Reader, to));
                }
                None if self.writes.get(x).is_none_or(|w| w.is_empty()) => drop(out.insert(Unit::thing(*x), of(SourceClass::Wanted, Roles::new()))),
                // its role ended: held as it was until let go
                None => drop(out.insert(Unit::thing(*x), of(SourceClass::Reader, to))),
            }
        }
        out.extend(self.actors.iter().map(|(m, on)| (Unit::permissions(*m), Naming { on: on.clone(), acts: acts.contains_key(&Actor::Thing(*m)), ..of(SourceClass::Open, Roles::new()) })));
        out
    }
}

impl Holds for Facts {
    fn rng(&mut self) -> &mut dyn NodeRng {
        &mut self.rng
    }

    fn due(&mut self) -> Due {
        let acts = self.acts();
        let gone = |x: &Tid| if acts.contains_key(&Actor::Thing(*x)) { None } else { self.grants(x).iter().filter(|(a, r)| acts.contains_key(a) && r.1.is_none()).map(|(_, r)| r.0).max() };
        let now = Was {
            units: self.units_now(&acts),
            peers: self.proven.iter().map(|(c, p)| (*c, self.served_as(p))).collect(),
            lost: self.strongs.iter().filter_map(|x| Some((*x, gone(x)?))).collect(),
        };
        let was = std::mem::replace(&mut self.was, now.clone());
        fn moved<K: Ord + Copy, V: PartialEq>(a: &BTreeMap<K, V>, b: &BTreeMap<K, V>) -> BTreeSet<K> {
            a.keys().chain(b.keys()).filter(|k| a.get(k) != b.get(k)).copied().collect()
        }
        Due {
            units: moved(&was.units, &now.units),
            peers: moved(&was.peers, &now.peers),
            lost: moved(&was.lost, &now.lost).into_iter().map(|x| (x, now.lost.get(&x).map(|n| commit(*n)))).collect(),
        }
    }

    fn naming(&mut self, s: &Unit) -> Option<Naming> {
        self.was.units.get(s).cloned()
    }

    fn actors(&mut self, p: &Proved) -> Roles {
        self.served_as(p)
    }

    fn follow(&mut self, conn: ConnId, p: Option<Proved>) {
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

    fn ended(&mut self, x: &Tid, p: &Proved) -> BTreeSet<CommitId> {
        let (mut grants, as_) = (self.grants(x), self.served_as(p));
        grants.retain(|a, _| as_.contains_key(&By::Actor(*a)));
        let role = grants.values().filter_map(|r| r.1).max();
        // where a role is left, what fell to it from read; else what went
        let fell = |a: &Actor, n: u8| self.writes[x].range(..n).any(|(_, w)| w.0 == *a && w.1 > Some(Sync));
        let ended = |a: &Actor, r: &(u8, Option<Role>)| match role {
            None => r.1.is_none(),
            Some(Sync) => r.1 == Some(Sync) && fell(a, r.0),
            Some(_) => false,
        };
        grants.iter().filter(|(a, r)| ended(a, r)).map(|(_, r)| commit(r.0)).collect()
    }

    fn given(&mut self, x: &Tid) -> BTreeSet<CommitId> {
        let acts = self.acts();
        self.grants(x).into_iter().filter(|(a, r)| acts.contains_key(a) && r.1.is_some()).map(|(_, r)| commit(r.0)).collect()
    }

    fn shown(&mut self, seeds: &BTreeSet<CommitId>) -> Certificates {
        let all = self.writes.iter().flat_map(|(x, w)| w.iter().map(move |(n, w)| (*x, *n, *w)));
        let value = |(x, n, (a, r)): (Tid, u8, Write)| {
            let actor = match a {
                Actor::Thing(t) => Value::bytes(t.as_bytes()),
                Actor::Key(k) => Value::bytes(&k.0),
            };
            Value::List(vec![Value::bytes(x.as_bytes()), Value::uint(n.into()), actor, Value::uint(r.map_or(0, |r| r as u64 + 1))])
        };
        Certificates { commits: all.filter(|w| seeds.contains(&commit(w.1))).map(value).collect(), ..Certificates::default() }
    }

    fn take(&mut self, shown: &Certificates) -> osis_sync::Result<()> {
        for v in &shown.commits {
            let Value::List(v) = v else { panic!("no write") };
            let bytes = |i: usize| v[i].as_bytes().unwrap().to_vec();
            let actor = match bytes(2) {
                b if b.len() == 24 => Actor::Thing(Tid::from_bytes(b.try_into().unwrap())),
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
    /// What the key actors a peer proved give it.
    fn served_as(&self, p: &Proved) -> Roles {
        self.counts(p).into_iter().map(|(a, r)| (By::Actor(a), r)).collect()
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
            let store = Store::open(crate::harness::alone(&MemoryBackend::new(), &MemoryRoot::default()), Box::new(SeededRng::from_u64(50 + i as u64))).unwrap();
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

    /// Each of `on` syncs actor `m`'s permissions unit, for `by`, and holds write `n` of it, but not the actor.
    fn inside(&mut self, on: &[usize], m: Tid, by: Tid, n: u8, w: Write) {
        for i in on {
            self.nodes[*i].facts.actors.entry(m).or_default().insert(by);
            self.nodes[*i].facts.writes.entry(m).or_default().insert(n, w);
        }
    }

    /// `i` dials `j`: both ends up and proven.
    fn link(&mut self, i: usize, j: usize) -> (ConnId, ConnId) {
        self.conns += 1;
        let (ci, cj) = (ConnId(self.conns), ConnId(self.conns | ConnId::ACCEPTED));
        let challenge = |n: u64| *blake(&[n as u8, self.conns as u8]);
        let (d, l) = (challenge(1), challenge(2));
        for (n, c, dialer, own, peer, of) in [(i, ci, true, d, l, j), (j, cj, false, l, d, i)] {
            let bind = Bind { dialer, own_challenge: own, peer_challenge: peer, listener_key: [9; 32], rank: self.rank };
            let peer = match self.silent.contains(&of) {
                true => osis_sync::session::Proven::default(),
                false => osis_sync::session::Proven { node: Some(node(of)), keys: [key(of)].into() },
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
use SourceClass::{Open, Reader, Store as Blind, Wanted};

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
    // one that takes no such thing up is shown nothing for it, as a server of many would show every stranger
    w.writes(&[0], t(2), 1, (Actor::PUBLIC, Some(Read)));
    w.run();
    assert!(!w.sent.iter().any(|(_, m)| matches!(m, Msg::Show { .. })));
}

/// Thing 1, which actor 9 reads: held by nodes 0 and 1, node 1 by the actor alone, whose grant `0` holds or not.
fn through_an_actor(held: bool) -> Nodes {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
    w.writes(&[0, 1], t(1), 2, (Actor::Thing(t(9)), Some(Read)));
    w.inside(if held { &[0, 1] } else { &[1] }, t(9), t(1), 3, (a(1), Some(Read)));
    w.nodes[0].facts.actors.entry(t(9)).or_default().insert(t(1));
    w
}

// promise: own-proof-opens
// §3: a member of an actor is served what the actor reads by the grant the server holds, and no more once it holds
// its revoke, at whatever moment, with no key made
#[test]
fn a_member_is_served_until_its_revoke_is_held() {
    let mut w = through_an_actor(true);
    w.connect(1, 0);
    assert_eq!(w.both(0, 1), [Unit::thing(t(1)), Unit::permissions(t(9))]);
    w.inside(&[0], t(9), t(1), 4, (a(1), None));
    w.nodes[0].settle();
    assert!(!w.shares(0, 1).contains_key(&Unit::thing(t(1))));
    w.run();
    assert_eq!(w.both(0, 1), [Unit::permissions(t(9))], "which is anyone's");
}

// promise: own-proof-opens
// §5: a record's shared set is served to nobody before this connection's proofs give it: what a peer no longer
// has a role on is shared at no moment of the next connection, and what it has is taken back at none
#[test]
fn a_reconnect_serves_by_its_own_proofs() {
    let mut w = through_an_actor(true);
    w.connect(1, 0);
    w.cut(0, 1);
    w.nodes[0].moved.clear();
    w.connect(1, 0);
    assert!(w.shares(0, 1).contains_key(&Unit::thing(t(1))));
    assert!(matches!(w.nodes[0].moved[..], [Moved::Taken(..)]), "taken as it stood: {:?}", w.nodes[0].moved);
    // it was revoked from the actor while away
    w.cut(0, 1);
    w.inside(&[0], t(9), t(1), 4, (a(1), None));
    w.nodes[0].moved.clear();
    w.connect(1, 0);
    let moved = &w.nodes[0].moved;
    let gone = moved.iter().position(|m| matches!(m, Moved::Gone(_, s) if *s == Unit::thing(t(1))));
    let taken = moved.iter().position(|m| matches!(m, Moved::Taken(..)));
    assert!(gone.is_some() && gone < taken, "gone before the connection has it: {moved:?}");
}

// ---- §4 Naming, Answering: permissions units ----

// §4 Naming: node 0 lacks node 1's grant on the actor, so the two share nothing yet. Node 1 names it the actor's
// unit, whichever lists, and once the grant came by it node 1 is served
#[test]
fn a_member_whose_grant_a_node_lacks_hands_it_over() {
    for wants in [false, true] {
        for more in [0, 1] {
            let mut w = through_an_actor(false);
            if wants {
                w.nodes[1].facts.writes.remove(&t(1));
                w.nodes[1].facts.actors.insert(t(9), BTreeSet::new());
            }
            // which side lists turns on who names more
            for n in 10..12 {
                w.writes(&[more], t(n), 1, (a(1 - more), Some(Read)));
                w.writes(&[more], t(n), 2, (a(more), Some(Writes)));
            }
            w.connect(1, 0);
            let shared = w.shares(0, 1);
            assert_eq!(shared.get(&Unit::permissions(t(9))), Some(&(Open, Open)), "wants {wants}, {more} names more");
            assert!(!shared.contains_key(&Unit::thing(t(1))));
            // the grant came with that unit
            w.inside(&[0], t(9), t(1), 3, (a(1), Some(Read)));
            w.run();
            assert!(w.shares(0, 1).contains_key(&Unit::thing(t(1))), "wants {wants}, {more} names more");
        }
    }
}

// promise: peer-word-bounded
// §4 Answering: whoever names an actor's unit shares it and nothing else, and counts for nothing: no pass waits for it,
// no place or connection is kept for it, and no record of it stays
#[test]
fn a_stranger_naming_an_actors_unit_holds_nobody_up() {
    let m = t(9);
    let mut w = Nodes::new(2);
    w.writes(&[0], t(1), 1, (a(0), Some(Read)));
    w.writes(&[0], t(1), 2, (Actor::Thing(m), Some(Read)));
    w.nodes[0].facts.actors.insert(m, [t(1)].into());
    // which it knows by some thing of its own
    w.nodes[1].facts.actors.insert(m, [t(2)].into());
    w.writes(&[1], t(2), 1, (a(1), Some(Writes)));
    w.writes(&[1], t(2), 2, (a(0), Some(Read)));
    let (_, c0) = w.connect(1, 0);
    let s = Unit::permissions(m);
    assert_eq!(w.both(0, 1), [s]);
    let waited = |w: &Nodes| w.nodes[0].opens.waited(&s);
    w.nodes[0].opens.answered_a_pull(c0);
    let o = &w.nodes[0].opens;
    assert!(!waited(&w) && !o.shares_any(c0) && o.records_holding(&s).is_empty());
    assert!(!o.idle(c0, |_| false) && o.idle(c0, |_| true), "kept until its entries are read");
    // the one that names it for a thing this peer has a role on counts it
    assert_eq!(w.nodes[1].opens.records_holding(&s).len(), 1);
    w.cut(0, 1);
    assert_eq!(w.nodes[0].opens.records_in_memory(), 0);
    // and it is found again, by both alike
    let (c0, _) = w.connect(0, 1);
    w.nodes[0].opens.answered_a_pull(c0);
    assert_eq!(w.both(0, 1), [s]);
    // given a role on what reaches the actor it counts, until that ends
    w.writes(&[0], t(1), 3, (a(1), Some(Read)));
    w.run();
    assert!(waited(&w) && w.nodes[0].opens.shares_any(c0));
    w.writes(&[0], t(1), 4, (a(1), None));
    w.run();
    assert!(!waited(&w) && !w.nodes[0].opens.shares_any(c0));
}

// everything a peer sends waits until its proofs are in and the record is agreed: a statement before that is answered
// by them
#[test]
fn what_comes_before_the_record_waits() {
    let mut w = through_an_actor(true);
    let (_, c0) = w.link(1, 0);
    let size = Msg::Units { kind: UnitsKind::Size, n: 0, round: 1, units: Vec::new(), more: false, at: None };
    assert!(w.nodes[0].opens.holds_back(c0, &Incoming::Push(size)));
    w.run();
    assert!(w.both(0, 1).contains(&Unit::thing(t(1))));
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
    for (role, unit, class) in [(Read, Unit::thing(t(1)), Reader), (Sync, Unit::kept(t(1)), Blind)] {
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

// §5 Positions: a unit this side comes to hold as another class while its peer is away keeps nothing of where it stood
// there, so the next connection reads it from the start
#[test]
fn a_unit_whose_class_moves_while_its_peer_is_away_is_shared_anew() {
    let mut w = Nodes::new(3);
    let kept = Unit::kept(t(1));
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
                assert_eq!(w.both(0, 1), [Unit::kept(t(1))], "held after {came}, cut after {cut}, restarts {restarts:?}");
            }
        }
    }
}

// §4 Naming, spec/sync-judgement.md §2 Reach: an actor's unit is named to a peer a thing reaching it may be named to, at
// any number of steps, and goes with the last such
#[test]
fn a_permissions_unit_is_named_where_a_thing_shared_reaches_it() {
    let (x, m, n) = (t(1), t(8), t(9));
    let mut w = Nodes::new(3);
    for i in 0..3 {
        w.writes(&[0, 1, 2], x, i, (a(i.into()), Some(Read)));
        w.nodes[usize::from(i)].facts.actors.extend([(m, [x].into()), (n, [m].into())]);
    }
    for (i, j) in [(0, 1), (1, 2)] {
        w.connect(i, j);
        assert_eq!(w.both(i, j), [Unit::permissions(m), Unit::permissions(n), Unit::thing(x)].into_iter().collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>());
    }
    w.nodes[0].facts.strongs.remove(&x);
    w.nodes[0].facts.actors.clear();
    w.run();
    assert_eq!(w.both(0, 1), []);
}

// §4 Statements: two that name an actor's unit for the other's sake alone, one of which lets it go and takes it up again,
// come to rest whatever words cross
#[test]
fn two_naming_a_unit_for_each_others_sake_come_to_rest() {
    let (x, m) = (t(1), t(9));
    for steps in 0..4u32.pow(4) {
        let mut w = Nodes::new(2);
        w.reads(0, 1, 1);
        // each syncs it for a thing of its own as well
        let of = |i: usize| [x, t(2 + i as u8)].into();
        for i in [0, 1] {
            w.nodes[i].facts.actors.insert(m, of(i));
        }
        let c = w.connect(0, 1);
        for i in [0, 1] {
            w.nodes[i].facts.strongs.remove(&x);
        }
        w.nodes.iter_mut().for_each(Node::settle);
        for n in 0..4 {
            match steps / 4u32.pow(n) % 4 {
                0 => drop(w.deliver(0, 1, c.0, c.1)),
                1 => drop(w.deliver(1, 0, c.1, c.0)),
                i => {
                    let f = &mut w.nodes[i as usize - 2].facts;
                    if f.actors.remove(&m).is_none() {
                        f.actors.insert(m, of(i as usize - 2));
                    }
                }
            }
            w.nodes.iter_mut().for_each(Node::settle);
        }
        // `run` says where they do not
        w.run();
        w.both(0, 1);
        assert!([c.0, c.1].iter().zip(&w.nodes).all(|(c, n)| !n.opens.shares_any(*c)));
    }
}

// §4 Statements: node 1 names an actor's unit only as node 0 does. Node 0 lets it go and names it anew, as node 1's word
// that it names it no more is on its way: the answer to that word takes nothing from what node 0 named since.
#[test]
fn a_unit_named_anew_as_the_peer_lets_it_go_is_shared_at_both() {
    let (x, m) = (t(1), t(9));
    let mut w = Nodes::new(2);
    w.reads(0, 1, 1);
    w.nodes[1].facts.strongs.remove(&x);
    w.nodes[0].facts.actors.insert(m, [x].into());
    w.nodes[1].facts.actors.insert(m, [t(2)].into());
    let c = w.connect(0, 1);
    assert_eq!(w.both(0, 1), [Unit::permissions(m)]);
    w.nodes[0].facts.actors.remove(&m);
    w.nodes[0].settle();
    while w.deliver(0, 1, c.0, c.1) {}
    w.nodes[1].settle();
    w.nodes[0].facts.actors.insert(m, [x].into());
    w.nodes[0].settle();
    while w.deliver(0, 1, c.0, c.1) {}
    w.run();
    assert_eq!(w.both(0, 1), [Unit::permissions(m)]);
}

// §4 Wanted: what this node wants is pulled from whoever repeats the name it was told and says it holds it, and served to
// none but whom the grants give a role; an actor's unit is served to anyone
#[test]
fn a_wanted_thing_is_served_by_the_grants_alone() {
    let (x, m) = (t(1), t(9));
    let mut w = Nodes::new(2);
    w.nodes[0].facts.strongs.insert(x);
    w.nodes[0].facts.actors.insert(m, [x].into());
    let (c0, _) = w.connect(0, 1);
    let says = |unit: Unit, class| Incoming::Push(Msg::Units { kind: UnitsKind::Name, n: 0, round: 0, units: vec![osis_proto::Named::new(unit.name(), Some(class))], more: false, at: None });
    let say = |w: &mut Nodes| {
        w.nodes[0].took(c0, says(Unit::thing(x), Reader));
        w.nodes[0].took(c0, says(Unit::permissions(m), Open));
    };
    let given = |w: &Nodes| [Unit::thing(x), Unit::permissions(m)].map(|s| w.shares(0, 1).contains_key(&s).then(|| w.nodes[0].opens.gives(c0, &s)));
    say(&mut w);
    assert_eq!(given(&w), [Some(false), Some(true)]);
    w.writes(&[0], x, 1, (a(0), Some(Read)));
    w.writes(&[0], x, 2, (a(1), Some(Read)));
    w.nodes[0].settle();
    say(&mut w);
    assert_eq!(given(&w), [Some(true); 2]);
}

// Properties (A node wanting a thing tells nothing of its grants): beside it a node names the actors it acts through, at
// any depth, and no other the peer did not name first, whatever it learned of the grants elsewhere
#[test]
fn a_wanted_thing_names_a_peer_only_the_actors_acted_through() {
    let (x, m, n, o) = (t(1), t(7), t(8), t(9));
    let mut w = Nodes::new(2);
    w.nodes[0].facts.strongs.insert(x);
    // node 0 is in m, m in n; that o is on x it learned elsewhere
    w.inside(&[0], m, n, 1, (a(0), Some(Read)));
    w.inside(&[0], n, x, 2, (Actor::Thing(m), Some(Read)));
    w.nodes[0].facts.actors.insert(o, [x].into());
    w.connect(0, 1);
    let named = |w: &Nodes, s: Unit| w.sent.iter().any(|(i, msg)| *i == 0 && matches!(msg, Msg::Units { units, .. } if units.iter().any(|u| u.unit == s.name() && u.class.is_some())));
    assert_eq!([m, n, o].map(|x| named(&w, Unit::permissions(x))), [true, true, false]);
    // but one the peer names
    w.nodes[1].facts.actors.insert(o, [t(2)].into());
    w.writes(&[1], t(2), 1, (a(0), Some(Read)));
    w.writes(&[1], t(2), 2, (a(1), Some(Read)));
    w.run();
    assert_eq!(w.shares(0, 1).get(&Unit::permissions(o)), Some(&(Open, Open)));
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
    assert_eq!(w.nodes[1].facts.grants(&t(1))[&a(1)], (3, None), "told");
    assert_eq!(w.both(0, 1), []);
    let mut w = ended();
    w.cut(0, 1);
    w.connect(1, 0);
    assert_eq!(w.nodes[1].facts.grants(&t(1))[&a(1)], (3, None), "told as it comes back");
    assert_eq!(w.both(0, 1), []);
}

// §6 Telling: a party that never met this node, so shared nothing with it, names a thing it read by a role that has
// ended or fallen to sync since: it is told the write all the same
#[test]
fn a_party_is_told_how_its_role_ended_at_a_first_meeting() {
    for (left, shared) in [(None, vec![]), (Some(Sync), vec![Unit::kept(t(1))])] {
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
    assert_eq!(w.both(0, 1), [Unit::kept(t(1))]);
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
        assert_eq!(w.both(0, 1), [Unit::thing(t(1))], "node {lister} lists");
        assert_eq!(w.nodes[0].facts.grants(&t(1))[&a(1)], (4, Some(Read)));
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
    // node 1 learns it was revoked, the others have not
    w.writes(&[1], t(1), 4, (a(1), None));
    assert!(!w.nodes[1].opens.passed_on(&t(1), commit(4)), "not before opens saw it");
    w.nodes[1].settle();
    assert!(w.nodes[1].opens.passed_on(&t(1), commit(4)));
    assert!(w.nodes[1].ends.conns[&c1].out.iter().any(|m| matches!(m, Msg::Show { .. })));
    w.nodes[1].facts.strongs.remove(&t(1));
    w.run();
    for i in [0, 2] {
        assert_eq!(w.nodes[i].facts.grants(&t(1))[&a(1)], (4, None), "node {i} heard");
    }
    assert_eq!(w.both(1, 0), []);
}

// §6, spec/sync-set.md §3 To be waited for: a peer sharing a thing is, away or not; one the grants give no role
// is not
#[test]
fn a_peer_is_waited_for_while_the_grants_give_it_a_role() {
    let mut w = Nodes::new(2);
    w.writes(&[0, 1], t(1), 1, (a(0), Some(Writes)));
    w.writes(&[0, 1], t(1), 2, (a(1), Some(Read)));
    w.connect(0, 1);
    let waited = |w: &Nodes| w.nodes[0].opens.waited(&Unit::thing(t(1)));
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

// §1: of two one side dialed, the later stays, as it gave the first up, whatever their rank; of two that cross,
// the one of better rank, in whatever order they came up
#[test]
fn the_later_of_one_dialer_stays_and_else_the_better_rank() {
    for (second, ranks, stays) in [((0, 1), [0, 1], 2), ((0, 1), [1, 0], 2), ((1, 0), [0, 1], 1), ((1, 0), [1, 0], 2)] {
        for run_first in [false, true] {
            let mut w = Nodes::new(2);
            w.reads(0, 1, 1);
            w.rank = ranks[0];
            let one = w.link(0, 1);
            if run_first {
                w.exchange(&[(0, 1, one)]);
            }
            w.rank = ranks[1];
            let two = w.link(second.0, second.1);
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

// §5: where either side proved no node root the two share by what is proven, and neither keeps anything of it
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
                assert!(!n.opens.waited(&Unit::thing(t(1))), "nobody to wait for");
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
    let waited = |w: &Nodes| (1..4).map(|n| w.nodes[0].opens.waited(&Unit::thing(t(n)))).collect::<Vec<_>>();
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
    let waited = |w: &Nodes, n: u8| w.nodes[0].opens.waited(&Unit::thing(t(n)));
    assert!(waited(&w, 2), "named, no answer read");
    assert!(!waited(&w, 3), "one the grants do not name is waited for by nobody");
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
    let named = osis_proto::Named::new(Unit::thing(t(77)).name(), Some(Reader));
    for (kind, round, units) in [(UnitsKind::Name, 0, vec![named.clone()]), (UnitsKind::List, 1, Vec::new()), (UnitsKind::List, 1, vec![named; 9])] {
        w.nodes[0].took(c0, Incoming::Push(Msg::Units { kind, n: 0, round, units, more: true, at: None }));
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
// connections and their memory, come back from a copy of their store, drop records past the budget; met once more
// they share what their grants and holdings then say, each naming the other's class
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
        w.cut(0, 1);
        // a store restored is found so, and met again
        for d in [0, 1] {
            if w.links.is_empty() {
                w.connect(d, 1 - d);
            }
        }
        let role = |n: u8| w.nodes[0].facts.grants(&t(n)).get(&a(1)).and_then(|r| r.1);
        let want: Vec<Unit> = (1..3).filter(|n| w.nodes.iter().all(|x| x.facts.strongs.contains(&t(*n)))).filter_map(|n| Some(if role(n)? == Sync { Unit::kept(t(n)) } else { Unit::thing(t(n)) })).collect();
        let mut got = w.both(0, 1);
        got.sort_by_key(|u| u.tid);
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
    w.nodes[0].opens.answered_a_pull(c0);
    let units = vec![osis_proto::Named::new(Unit::kept(t(1)).name(), Some(Blind))];
    w.nodes[0].took(c0, Incoming::Push(Msg::Units { kind: UnitsKind::Name, n: 0, round: 0, units, more: false, at: None }));
    w.run();
    let waited = |w: &Nodes| w.nodes[0].opens.waited(&Unit::thing(t(1)));
    assert!(!waited(&w));
    w.nodes[0].facts.writes.entry(t(1)).or_default().insert(2, (a(1), Some(Sync)));
    w.nodes[0].settle();
    assert!(waited(&w));
}
