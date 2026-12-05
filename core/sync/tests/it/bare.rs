//! Nothing is answered to a bare name (spec/sync-opens.md §4 What a request is answered,
//! spec/sync-hostile.md §1): a peer that knows only a thing's tid, proving nothing, learns from a
//! node holding the thing nothing a random tid would not tell it: not whether the node holds it,
//! its head, nor any of its activity.

use crate::harness::history::world_of;
use crate::harness::{World, grant};
use osis_base::{Ak, BlobId, CommitId, Role, Tid, Value};
use osis_crdt::{Op, PathOp};
use osis_engine::Mutation;
use osis_engine::sync::Holding;
use osis_proto::limits::{NO_RECORD_ID, REPLY_BUDGET, TOP_BIT};
use osis_proto::{DepositItem, Flow, FrameDecoder, Hello, Msg, OfferItem, Pull, encode_frame};
use osis_schema::core_types as ct;
use osis_sync::{ConnId, Input, NodeKey, Out};

/// A thing node 0 mints with its account as admin and holds, written twice; node 1's account
/// granted sync on it, held there kept unread. Its unit.
fn held() -> (World, Tid) {
    let mut w = world_of(0, 2, 2);
    let d = w.node(0).account.unwrap();
    let ak = Ak::new("x:v.0").unwrap();
    let t = w.write(0, |e| {
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, d);
        m.set(t, &ak, &Value::Int(1)).unwrap();
        m.op(d, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
        t
    });
    let carol = w.node(1).account.unwrap();
    w.told(0, t, carol, &grant(Role::Sync)).unwrap();
    w.run();
    w.write(1, |e| {
        let mut m = Mutation::new();
        m.op(carol, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &ak, &Value::Int(2)).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
    let s = w.engine(0).unit_tid_of(&t).unwrap().expect("T's unit");
    assert_eq!(w.engine(1).sync_holder(&osis_blob::Unit::kept(s)).unwrap().map(|x| x.1), Some(Holding::Unread), "node 1 keeps T unread");
    (w, s)
}

/// What a peer proving nothing elicits from node `i` naming `s` on a fresh connection `n`: the
/// answers to its requests (ids as sent).
fn elicit(w: &mut World, i: usize, s: Tid, n: u64) -> Vec<Msg> {
    let conn = ConnId(ConnId::ACCEPTED | (7_000 + n));
    let listener = w.node(i).key;
    let mut dec = FrameDecoder::new();
    let mut got: Vec<Msg> = Vec::new();
    let mut hello: Option<Hello> = None;
    let mut step = |w: &mut World, input: Input, got: &mut Vec<Msg>, hello: &mut Option<Hello>| {
        let mut sent = 0u64;
        for o in w.probe(i, input) {
            if let Out::Send(c, b) = o
                && c == conn
            {
                sent += b.len() as u64;
                dec.push(&b);
            }
        }
        while let Some(f) = dec.next_frame().unwrap() {
            match hello {
                None => *hello = Some(Hello::decode(&f).unwrap()),
                Some(_) => got.push(Msg::decode(&f).unwrap()),
            }
        }
        sent
    };
    let mut taken = 0;
    let mut feed = |w: &mut World, input: Input, got: &mut Vec<Msg>, hello: &mut Option<Hello>| {
        taken += step(w, input, got, hello);
        step(w, Input::Taken { conn, bytes: taken }, got, hello);
    };
    feed(w, Input::Up { conn, peer: NodeKey([0xe0; 32]), rank: 0, dialed: false, listener }, &mut got, &mut hello);
    let challenge = [0x3c; 32];
    let now = w.now().0;
    let bytes = |m: &Msg| encode_frame(&m.encode());
    let mut msgs = vec![encode_frame(&Hello::new(now, challenge).encode()), bytes(&Msg::Prove { id: 1, proofs: Vec::new(), copies: Default::default() }), bytes(&Msg::NoRecord { id: NO_RECORD_ID })];
    let (blob, commit) = (BlobId([0x51; 32]), CommitId([0x52; 32]));
    // T's kept unit: node 1 keeps T unread, and its readers hold it to serve node 1
    let u = osis_blob::Unit::kept(s).name();
    let asks = [
        Msg::Head { id: 2, unit_tid: s },
        Msg::Delete { id: 3, unit: u, items: vec![osis_blob::DeleteItem { blob, by: Vec::new(), sig: osis_crypto::Signature([7; 64]) }] },
        Msg::Offer { id: TOP_BIT | 4, items: vec![OfferItem::Deposit(DepositItem { unit: u, blob: vec![0x53; 120], wrap: [5; 57], sig: osis_crypto::Signature([7; 64]) })] },
        Msg::Fetch { id: TOP_BIT | 5, max_reply: REPLY_BUDGET as u64, ids: vec![(u, vec![blob])] },
        Msg::Want { id: TOP_BIT | 6, max_reply: REPLY_BUDGET as u64, ids: vec![(u, vec![commit])] },
        Msg::Pull(Box::new(Pull { id: TOP_BIT | 7, cursor: None, joins: vec![(u, None)], inline_limit: 0, max_reply: REPLY_BUDGET as u64, follow: false, ephemeral: false, anchor: None })),
        Msg::Lost { id: TOP_BIT | 8, items: vec![(u, None)] },
    ];
    msgs.extend(asks.iter().map(bytes));
    for b in msgs {
        feed(w, Input::Bytes { conn, bytes: b }, &mut got, &mut hello);
    }
    assert!(hello.is_some(), "the node's Hello");
    let ids: Vec<u32> = asks.iter().map(Msg::id).collect();
    // a cursor is sealed afresh per reply: it says nothing
    got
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

// spec/sync-opens.md §4 (What a request is answered), spec/sync-hostile.md §1: a peer proving
// nothing that knows T's tid asks a reader of T and a node keeping T unread for T's head, a
// Delete, a Deposit, a Fetch, a Want, a Pull joining T and a Lost: every answer is the one a
// random tid gets. Once the public holds a role on T, its Head is answered, and nothing else.
#[test]
fn a_bare_name_learns_what_a_random_tid_learns_spec_sync_opens_4() {
    let (mut w, s) = held();
    let random = Tid::from_bytes([0x9d; 15]);
    // a unit is named on the wire by its kind and its thing's address
    let names = |t: Tid| [osis_blob::Unit::thing(t), osis_blob::Unit::kept(t)].map(|u| format!("{:?}", u.name()));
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
    w.write(0, |e| e.grant(&s, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    for i in [0, 1] {
        let (known, unknown) = (ask(&mut w, i, s), ask(&mut w, i, random));
        assert!(matches!(&known[0], Msg::HeadReply { head, .. } if !head.sync.is_empty()), "node {i} answers the public Head: {:?}", known[0]);
        assert_eq!(mask(&known[1..]), mask(&unknown[1..]), "node {i} answers the rest as for a random tid");
    }
}
