//! Nothing is answered to a bare name (spec/sync-opens.md §4 What a request is answered,
//! spec/sync-hostile.md §1): a peer that knows only a thing's tid, proving nothing, learns from a
//! node holding the thing nothing a random tid would not tell it: not whether the node holds it,
//! its head, nor any of its activity.

use crate::harness::history::world_of;
use crate::harness::{World, grant};
use osis_base::{Ak, BlobId, CommitId, Role, SyncId, Value};
use osis_crdt::{Op, PathOp};
use osis_engine::Mutation;
use osis_engine::sync::Holding;
use osis_proto::limits::{NO_RECORD_ID, REPLY_BUDGET, TOP_BIT};
use osis_proto::{DepositItem, Flow, FrameDecoder, Hello, Msg, OfferItem, Pull, encode_frame};
use osis_schema::core_types as ct;
use osis_sync::{ConnId, Input, NodeKey, Out};

/// A thing node 0 mints with its account as admin and holds, written twice; node 1's account
/// granted sync on it, held there kept unread. Its sync ID.
fn held() -> (World, SyncId) {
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
    let s = w.engine(0).sync_id_of(&t).unwrap().expect("T's sync ID");
    assert_eq!(w.engine(1).sync_holder(&s).unwrap().map(|x| x.1), Some(Holding::Unread), "node 1 keeps T unread");
    (w, s)
}

/// What a peer proving nothing elicits from node `i` naming `s` on a fresh connection `n`: the
/// answers to its requests (ids as sent), and whether the node's filter shows the one match
/// value a bare name gives (the empty path's mark, `kdf("path mark", "", "")`).
fn elicit(w: &mut World, i: usize, s: SyncId, n: u64) -> (Vec<Msg>, bool) {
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
    let asks = [
        Msg::Head { id: 2, sync_id: s, after: None },
        Msg::Delete { id: 3, sync_id: s, items: vec![osis_blob::DeleteItem { blob, by: Vec::new(), sig: osis_crypto::Signature([7; 64]) }] },
        Msg::Offer { id: TOP_BIT | 4, items: vec![OfferItem::Deposit(DepositItem { sync_id: s, blob: vec![0x53; 120], wrap: [5; 57], sig: osis_crypto::Signature([7; 64]) })] },
        Msg::Fetch { id: TOP_BIT | 5, max_reply: REPLY_BUDGET as u64, ids: vec![(s, vec![blob])] },
        Msg::Want { id: TOP_BIT | 6, max_reply: REPLY_BUDGET as u64, ids: vec![(s, vec![commit])] },
        Msg::Pull(Box::new(Pull { id: TOP_BIT | 7, cursor: None, joins: vec![(s, None)], inline_limit: 0, max_reply: REPLY_BUDGET as u64, follow: false, ephemeral: false, anchor: None })),
        Msg::Lost { id: TOP_BIT | 8, items: vec![(s, None)] },
    ];
    msgs.extend(asks.iter().map(bytes));
    for b in msgs {
        feed(w, Input::Bytes { conn, bytes: b }, &mut got, &mut hello);
    }
    let theirs = hello.expect("the node's Hello").challenge;
    // the filter it showed this connection, which keeps no record: its pair key is the
    // challenges' (spec/sync-opens.md §3)
    let r = *osis_crypto::kdf::pair_key(&challenge, &theirs).expose();
    let mark = osis_crypto::kdf::kdf("path mark", b"", b"");
    let beacon = osis_crypto::kdf::beacon(mark.expose(), &s.0, &r);
    let mut shown = false;
    for m in &got {
        if let Msg::Beacons { f, lo, hi, gcs, .. } = m {
            shown |= osis_proto::filter::decode_gcs(gcs, *lo, *hi).unwrap().contains(&osis_proto::filter::beacon_value(&beacon, *f));
        }
    }
    let ids: Vec<u32> = asks.iter().map(Msg::id).collect();
    // a cursor is sealed afresh per reply: it says nothing
    let answers = got
        .into_iter()
        .filter(|m| m.flow() == Flow::Reply && ids.contains(&m.id()))
        .map(|m| match m {
            Msg::PullReply(mut r) => {
                r.cursor = None;
                Msg::PullReply(r)
            }
            m => m,
        })
        .collect();
    (answers, shown)
}

// spec/sync-opens.md §4 (What a request is answered), spec/sync-hostile.md §1: a peer proving
// nothing that knows T's tid asks a reader of T and a node keeping T unread for T's head, a
// Delete, a Deposit, a Fetch, a Want, a Pull joining T and a Lost, and tests their filters for
// what T's tid alone can match: every answer is the one a random tid gets, and nothing shows.
#[test]
fn a_bare_name_learns_what_a_random_tid_learns_spec_sync_opens_4() {
    let (mut w, s) = held();
    let random = SyncId([0x9d; 15]);
    for i in [0, 1] {
        let (known, shown) = elicit(&mut w, i, s, 1);
        let (unknown, _) = elicit(&mut w, i, random, 2);
        assert!(!shown, "node {i}'s filter shows T to a bare name");
        let mask = |v: Vec<Msg>| format!("{v:?}").replace(&format!("{:?}", s), "S").replace(&format!("{:?}", random), "S");
        assert_eq!(mask(known), mask(unknown), "node {i} answers T's tid as a random one");
    }
}
