//! Nothing is answered to a bare name (spec/sync-opens.md §3): a peer that knows only a thing's tid, proving nothing, learns from a
//! node holding the thing nothing a random tid would not tell it: not whether the node holds it,
//! nor any of its activity. Nor whether another actor of the node's knows it.

use crate::harness::history::world_of;
use crate::harness::{Account, World, grant};
use osis_base::{Ak, BlobId, CommitId, Role, Tid, Value};
use osis_crdt::{Op, PathOp};
use osis_engine::Mutation;
use osis_engine::sync::Holding;
use osis_proto::limits::{NO_RECORD_ID, REPLY_BUDGET, TOP_BIT};
use osis_proto::{Flow, FrameDecoder, Hello, Msg, Pull, encode_frame};
use osis_schema::core_types as ct;
use osis_sync::{ConnId, Input, NodeKey, Out};

/// A thing node 0 mints with its account as admin and holds, written twice; node 1's account
/// granted sync on it, held there kept in a blind store. Its unit.
fn held() -> (World, Tid) {
    let mut w = world_of(0, 2, 2);
    let Account { actor: d, home, .. } = w.node(0).account.unwrap();
    let ak = Ak::new("x:v.0").unwrap();
    let t = w.write(0, |e| {
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, d);
        m.set(t, &ak, &Value::Int(1)).unwrap();
        m.op(home, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
        t
    });
    let Account { actor: carol, home: theirs, .. } = w.node(1).account.unwrap();
    w.told(0, t, carol, &grant(Role::Sync)).unwrap();
    w.run();
    w.write(1, |e| {
        let mut m = Mutation::new();
        m.op(theirs, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &ak, &Value::Int(2)).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
    let s = t;
    assert_eq!(w.store(1).holding(&osis_blob::Unit::Kept(s)), Some(Holding::Kept), "node 1 keeps T in a blind store");
    (w, s)
}

/// A dialer played by hand, on a connection of its own to node `to`.
struct Dialer {
    to: usize,
    conn: ConnId,
    dec: FrameDecoder,
    taken: u64,
    hello: Option<Hello>,
    got: Vec<Msg>,
    closed: bool,
}

/// Its Hello's challenge.
const CHALLENGE: [u8; 32] = [0x3c; 32];

impl Dialer {
    /// The `n`th, up and greeted.
    fn new(w: &mut World, to: usize, n: u64) -> Dialer {
        let conn = ConnId(ConnId::ACCEPTED | (7_000 + n));
        let mut d = Dialer { to, conn, dec: FrameDecoder::new(), taken: 0, hello: None, got: Vec::new(), closed: false };
        let (listener, now) = (w.node(to).key, w.now().0);
        d.feed(w, Input::Up { conn, peer: NodeKey([0xe0; 32]), rank: 0, dialed: false, listener });
        d.feed(w, Input::Bytes { conn, bytes: encode_frame(&Hello::new(now, CHALLENGE).encode()) });
        assert!(d.hello.is_some(), "the node's Hello");
        d
    }

    fn feed(&mut self, w: &mut World, input: Input) {
        self.step(w, input);
        self.step(w, Input::Taken { conn: self.conn, bytes: self.taken });
    }

    fn step(&mut self, w: &mut World, input: Input) {
        for o in w.probe(self.to, input) {
            match o {
                Out::Send(c, b) if c == self.conn => {
                    self.taken += b.len() as u64;
                    self.dec.push(&b);
                }
                Out::Close(c) if c == self.conn => self.closed = true,
                _ => {}
            }
        }
        while let Some(f) = self.dec.next_frame().unwrap() {
            match self.hello {
                None => self.hello = Some(Hello::decode(&f).unwrap()),
                Some(_) => self.got.push(Msg::decode(&f).unwrap()),
            }
        }
    }

    fn say(&mut self, w: &mut World, m: &Msg) {
        let bytes = encode_frame(&m.encode());
        self.feed(w, Input::Bytes { conn: self.conn, bytes });
    }
}

/// What a peer proving nothing elicits from node `i` naming `s` on a fresh connection `n`: the
/// answers to its requests (ids as sent).
fn elicit(w: &mut World, i: usize, s: Tid, n: u64) -> Vec<Msg> {
    let mut d = Dialer::new(w, i, n);
    d.say(w, &Msg::Seek { id: 1, tags: vec![[0x33; 32]] });
    d.say(w, &Msg::NoRecord { id: NO_RECORD_ID });
    let (blob, commit) = (BlobId([0x51; 32]), CommitId([0x52; 32]));
    // T's kept unit: node 1 keeps T in a blind store, and its readers hold it to serve node 1
    let u = osis_blob::Unit::Kept(s).name();
    let k = w.engine(i).identity().acting_keys().unwrap();
    let asks = [
        Msg::Delete { id: 3, unit: u, items: vec![osis_blob::DeleteItem { blob, salt: None, by: k.by().clone(), sigs: k.sign(osis_crypto::Domain::Delete, &[7; 32], &mut osis_crypto::SeededRng::from_u64(7)).unwrap() }] },
        Msg::Fetch { id: TOP_BIT | 5, max_reply: REPLY_BUDGET as u64, ids: vec![(u, vec![blob])] },
        Msg::Want { id: TOP_BIT | 6, max_reply: REPLY_BUDGET as u64, ids: vec![(u, vec![osis_proto::WantId { commit, ends: None }])] },
        Msg::Pull(Box::new(Pull { id: TOP_BIT | 7, cursor: None, joins: vec![(u, None)], inline_limit: 0, max_reply: REPLY_BUDGET as u64, follow: false, ephemeral: false })),
    ];
    asks.iter().for_each(|m| d.say(w, m));
    let ids: Vec<u32> = asks.iter().map(Msg::id).collect();
    // a cursor is sealed afresh per reply: it says nothing
    d.got
        .into_iter()
        .filter(|m| m.flow() == Flow::Reply && ids.contains(&m.id()))
        .map(|m| match m {
            Msg::PullReply(mut r) => {
                r.cursor = None;
                Msg::PullReply(r)
            }
            m => m,
        })
        .collect()
}

// spec/sync-opens.md §3: a peer proving
// nothing that knows T's tid asks a reader of T and a node keeping T in a blind store for a
// Delete, a Fetch, a Want and a Pull joining T: every answer is the one a
// random tid gets, also once the public holds a role on T.
#[test]
fn a_bare_name_learns_what_a_random_tid_learns() {
    let (mut w, s) = held();
    let random = Tid::from_bytes([0x9d; 24]);
    // a unit is named on the wire by its kind and its thing's address
    let names = |t: Tid| [osis_blob::Unit::Thing(t), osis_blob::Unit::Kept(t)].map(|u| format!("{:?}", u.name()));
    let mask = |v: &[Msg]| {
        let mut out = format!("{v:?}").replace(&format!("{:?}", s), "S").replace(&format!("{:?}", random), "S");
        for n in names(s).into_iter().chain(names(random)) {
            out = out.replace(&n, "S");
        }
        out
    };
    let mut n = 0;
    let mut ask = |w: &mut World, i: usize, s: Tid| {
        n += 1;
        elicit(w, i, s, n)
    };
    for i in [0, 1] {
        let (known, unknown) = (ask(&mut w, i, s), ask(&mut w, i, random));
        assert_eq!(mask(&known), mask(&unknown), "node {i} answers T's tid as a random one");
    }
    w.write(0, |e| e.grant(&s, osis_base::ActorId::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    for i in [0, 1] {
        let (known, unknown) = (ask(&mut w, i, s), ask(&mut w, i, random));
        assert_eq!(mask(&known), mask(&unknown), "node {i} answers as for a random tid: nothing of T is shared here");
    }
}

// spec/sync-opens.md §2 Proof, Properties (What a peer learns): node 1's account shows itself, truly or not, to node 0 by the
// name of its node root, which nothing names it beside. It is answered as an actor nobody knows: that node 0 holds its keys would
// tell that the account beside which it is named is node 0's too. By the account's name it is known
#[test]
fn an_actor_known_to_another_of_the_nodes_is_known_to_none() {
    let mut w = crate::harness::contacts();
    let theirs = w.node(1).account.unwrap().actor;
    let (known, unknown) = (w.engine(1).shows(&theirs).unwrap(), crate::harness::writer(7));
    let (root, account) = (w.engine(0).node_actor(), w.node(0).account.unwrap().actor);
    let names = w.engine(0).names();
    let key = w.node(0).key.0;
    let mut n = 0;
    let mut answers = |own: osis_base::ActorId, by: &osis_crypto::ActingSecrets, honest: bool| {
        n += 1;
        let mut d = Dialer::new(&mut w, 0, n);
        let (name, theirs) = (names.iter().find(|x| x.0 == own).unwrap().1, d.hello.as_ref().unwrap().challenge);
        d.say(&mut w, &Msg::Seek { id: TOP_BIT | 1, tags: vec![osis_crypto::kdf::seek_tag(&name, &key, &CHALLENGE, &theirs)] });
        assert!(matches!(d.got.last(), Some(Msg::Found { found: Some((_, p)), .. }) if p.by.actor == own));
        d.got.clear();
        let over = if honest { theirs } else { [0; 32] };
        let proof = osis_proto::Proof::sign(by, false, &over, &key, &mut osis_crypto::SeededRng::from_u64(n)).unwrap();
        d.say(&mut w, &Msg::Prove { id: TOP_BIT | 2, name: [7; 32], proof });
        d.say(&mut w, &Msg::Resume { id: TOP_BIT | 3, nonce: [5; 32], tags: Vec::new() });
        (d.got.iter().map(Msg::kind).collect::<Vec<_>>(), d.closed)
    };
    for honest in [true, false] {
        assert_eq!(answers(root, &known, honest), answers(root, &unknown, honest), "honest: {honest}");
        assert_ne!(answers(account, &known, honest), answers(account, &unknown, honest), "control");
    }
}
