//! LAN discovery (`P2p::discover`) over LAN segments of the in-process NAT model: joins,
//! announcements, what a receiver dials, route ranks. spec/sync-transport.md §4.

use osis_transport::lan::{PORT, broadcast};
use crate::common::{ip, now_or_never};
use osis_transport::*;

/// A host at `at` on LAN segment `seg`.
fn on_lan(net: &Net, at: &str, seg: &str) -> MemUdp {
    let u = net.udp(ip(at), None);
    u.on_lan(seg, ip(at));
    u
}

/// The dialable key of each node here.
const ME: PublicKey = [1; 32];

fn cfg() -> LanConfig {
    LanConfig { to: vec![broadcast(PORT)], listen: vec!["peer://0.0.0.0:0".into()], ..LanConfig::default() }
}

/// A P2P transport on `udp` running discovery by `cfg()`.
fn node(udp: MemUdp) -> P2p<MemUdp> {
    P2p::new(udp).lan(cfg())
}

type D = Discovery<P2pConn<MemConn>>;
type Events = Vec<Found<P2pConn<MemConn>>>;

/// Runs everything to rest, then takes the events `d` has, without waiting.
fn drain(sched: &mut Sched, mut d: D) -> (D, Events) {
    sched.run();
    sched.block_on(async move {
        let mut out = Vec::new();
        while let Some(Some(f)) = now_or_never(d.next()).await {
            out.push(f);
        }
        (d, out)
    })
    .unwrap()
}

fn dials(found: &Events) -> Vec<Address> {
    found.iter().filter_map(|f| if let Found::Dial(a, tag) = f { assert!(tag.is(&ME, &a.key)); Some(a.clone()) } else { None }).collect()
}

/// Discovery started on each of `hosts` (all at once), run to rest.
fn start(sched: &mut Sched, hosts: Vec<P2p<MemUdp>>) -> Vec<D> {
    sched.block_on(async move {
        let mut out = Vec::new();
        for h in &hosts {
            out.push(h.discover(ME).await.unwrap());
        }
        out
    })
    .unwrap()
}

// spec/sync-transport.md §4 (joining; dialing): each node on a segment hands up every other
// node's join once (repeats and its own announcements ignored), at the sender's address and
// announced port; a node on another segment hears nothing; a rejoin is a fresh key, which the
// others hand up again.
#[test]
fn joins_are_dialed_once_per_key() {
    let net = Net::new(0);
    let mut sched = Sched::new(0, Some(net.clone()));
    let hosts = vec![
        node(on_lan(&net, "10.0.0.1", "home")),
        node(on_lan(&net, "10.0.0.2", "home")),
        node(on_lan(&net, "10.9.0.3", "away")),
    ];
    let mut ds = start(&mut sched, hosts).into_iter();
    let (da, db, dc) = (ds.next().unwrap(), ds.next().unwrap(), ds.next().unwrap());
    let (da, ea) = drain(&mut sched, da);
    let (db, eb) = drain(&mut sched, db);
    let (dc, ec) = drain(&mut sched, dc);
    let (to_b, to_a) = (dials(&ea), dials(&eb));
    assert_eq!(to_b.len(), 1, "{to_b:?}");
    assert_eq!(to_a.len(), 1, "{to_a:?}");
    assert!(to_b[0].url.starts_with("peer://10.0.0.2:") && to_a[0].url.starts_with("peer://10.0.0.1:"), "{to_b:?} {to_a:?}");
    assert_ne!(to_a[0].key, to_b[0].key);
    assert!(ec.is_empty(), "another segment hears nothing");
    db.rejoin();
    let (da, ea) = drain(&mut sched, da);
    let again = dials(&ea);
    assert_eq!(again.len(), 1, "{again:?}");
    assert_ne!(again[0].key, to_b[0].key, "a fresh key per join");
    assert!(again[0].url.starts_with("peer://10.0.0.2:"));
    drop((da, db, dc));
}

// spec/sync-transport.md §4 (answering): a node that comes once the others stopped announcing hears
// where each of them is, and they hear it.
#[test]
fn a_newcomer_learns_who_is_there() {
    let net = Net::new(3);
    let mut sched = Sched::new(3, Some(net.clone()));
    let da = start(&mut sched, vec![node(on_lan(&net, "10.0.0.1", "home"))]).remove(0);
    let (da, ea) = drain(&mut sched, da);
    assert!(ea.is_empty(), "alone");
    let db = start(&mut sched, vec![node(on_lan(&net, "10.0.0.2", "home"))]).remove(0);
    let (db, eb) = drain(&mut sched, db);
    let (da, ea) = drain(&mut sched, da);
    let (to_b, to_a) = (dials(&ea), dials(&eb));
    assert_eq!((to_a.len(), to_b.len()), (1, 1), "{to_a:?} {to_b:?}");
    assert!(to_a[0].url.starts_with("peer://10.0.0.1:"), "{to_a:?}");
    drop((da, db));
}

// spec/sync-transport.md §4: a node whose announcement socket failed once still hears who comes
#[test]
fn hearing_outlives_a_socket_error() {
    let net = Net::new(4);
    let mut sched = Sched::new(4, Some(net.clone()));
    let at = on_lan(&net, "10.0.0.1", "home");
    let da = start(&mut sched, vec![node(at.clone())]).remove(0);
    let (da, _) = drain(&mut sched, da);
    at.lan_fails();
    let (da, _) = drain(&mut sched, da);
    let db = start(&mut sched, vec![node(on_lan(&net, "10.0.0.2", "home"))]).remove(0);
    let (da, ea) = drain(&mut sched, da);
    assert_eq!(dials(&ea).len(), 1);
    drop((da, db));
}

// spec/sync-transport.md §4 (Announcement): who was answered by a node learns nothing of who knows that one by sending the answer
// again: to anybody but the join it answered it is a stranger's
#[test]
fn an_answer_sent_again_is_nobodys() {
    let net = Net::new(5);
    let mut sched = Sched::new(5, Some(net.clone()));
    let d = start(&mut sched, vec![node(on_lan(&net, "10.0.0.1", "home"))]).remove(0);
    let (d, _) = drain(&mut sched, d);
    let (home, away) = (on_lan(&net, "10.0.0.2", "home"), on_lan(&net, "10.9.0.2", "away"));
    let answer = sched
        .block_on(async move {
            let sock = osis_transport::p2p::Udp::lan(&home, 0).await.unwrap();
            sock.announce(&lan::Announce { key: [9; 32], tag: lan::TO_ALL, port: 7000 }, broadcast(PORT)).await.unwrap();
            sock.recv().await.unwrap().0
        })
        .unwrap();
    assert_eq!(answer.tag, lan::tag(&ME, &answer.key, &[9; 32]));
    let knows = start(&mut sched, vec![node(on_lan(&net, "10.9.0.1", "away"))]).remove(0);
    let (knows, _) = drain(&mut sched, knows);
    sched
        .block_on(async move {
            let sock = osis_transport::p2p::Udp::lan(&away, 0).await.unwrap();
            sock.announce(&answer, broadcast(PORT)).await.unwrap();
        })
        .unwrap();
    let (knows, heard) = drain(&mut sched, knows);
    assert!(matches!(heard[..], [Found::Dial(ref a, tag)] if a.key == answer.key && !tag.is(&ME, &a.key)));
    drop((d, knows));
}

// spec/sync-transport.md §1 (route rank), §4: a connection to a LAN listener is rank 0 at both
// ends; the same node's dialable listener is rank 1.
#[test]
fn lan_connection_ranks_zero_at_both_ends() {
    let net = Net::new(1);
    let mut sched = Sched::new(1, Some(net.clone()));
    let (a, b) = (node(on_lan(&net, "10.0.0.1", "home")), node(on_lan(&net, "10.0.0.2", "home")));
    let mut ds = start(&mut sched, vec![a.clone(), b.clone()]).into_iter();
    let (da, db) = (ds.next().unwrap(), ds.next().unwrap());
    let (da, ea) = drain(&mut sched, da);
    let (db, _) = drain(&mut sched, db);
    let to_b = dials(&ea).pop().unwrap();
    let (a2, b2) = (a, b);
    let (c, dialable) = sched
        .block_on(async move {
            let c = a2.dial(&to_b).await.unwrap();
            let l = b2.listen(ListenConfig { url: "peer://10.0.0.2:7000".into(), secret: StaticSecret::from_bytes([5; 32]) }).await.unwrap();
            let d = a2.dial(&l.address()).await.unwrap();
            (c, (d.rank(), l))
        })
        .unwrap();
    assert_eq!(c.rank(), RANK_LAN);
    assert_eq!(dialable.0, RANK_DIRECT);
    let (db, eb) = drain(&mut sched, db);
    let served: Vec<_> = eb.iter().filter_map(|f| if let Found::Conn(c, _) = f { Some(c.rank()) } else { None }).collect();
    assert_eq!(served, vec![RANK_LAN], "the LAN listener's connection, handed up");
    drop((da, db));
}

// spec/sync-transport.md §1 (route rank), §4: an announcement of a key that is not a LAN
// listener's (a node announcing its dialable key at its dialable listener) cannot make a rank 0
// connection: the dialer ranks it 1, as the listener does.
#[test]
fn an_announced_dialable_key_ranks_one_at_both_ends() {
    let net = Net::new(2);
    let mut sched = Sched::new(2, Some(net.clone()));
    let bu = on_lan(&net, "10.0.0.2", "home");
    let (a, b) = (node(on_lan(&net, "10.0.0.1", "home")), node(bu.clone()));
    let mut ds = start(&mut sched, vec![a.clone()]).into_iter();
    let da = ds.next().unwrap();
    let (b2, l2) = (b, bu);
    let mut l = sched
        .block_on(async move {
            let l = b2.listen(ListenConfig { url: "peer://10.0.0.2:7000".into(), secret: StaticSecret::from_bytes([5; 32]) }).await.unwrap();
            let sock = osis_transport::p2p::Udp::lan(&l2, 0).await.unwrap();
            let key = l.address().key;
            sock.announce(&lan::Announce { key, tag: lan::TO_ALL, port: 7000 }, broadcast(PORT)).await.unwrap();
            let (a, from) = sock.recv().await.unwrap();
            sock.announce(&lan::Announce { key, tag: lan::tag(&ME, &key, &a.key), port: 7000 }, from).await.unwrap();
            l
        })
        .unwrap();
    let (da, ea) = drain(&mut sched, da);
    let to_b = dials(&ea);
    assert_eq!(to_b.len(), 1, "{to_b:?}");
    assert_eq!(to_b[0].url, "peer://10.0.0.2:7000");
    let (c, s) = sched
        .block_on(async move {
            let c = a.dial(&to_b[0]).await.unwrap();
            let s = l.accept().await.unwrap();
            (c.rank(), s.rank())
        })
        .unwrap();
    assert_eq!((c, s), (RANK_DIRECT, RANK_DIRECT));
    drop(da);
}

// spec/sync-transport.md §4 (dialing), spec/sync.md §2 Bounded input, no unbounded work from peer input:
// a flood of announcements of distinct keys is handed up paced, and what a join remembers stays
// within `LanConfig::recent` however many keys come; a repeat within that span is not handed
// up again.
#[test]
fn a_flood_of_keys_is_bounded() {
    let c = cfg();
    let cap = c.recent();
    assert_eq!(cap, (c.repeats as usize + 1) * (c.gap_ms / c.pace_ms) as usize + 1);
    let mut j = lan::Joined::new(Some((ME, [0; 32], 9)), cap);
    let from: std::net::SocketAddr = "10.0.0.5:47380".parse().unwrap();
    let key = |i: u32| {
        let mut k = [1u8; 32];
        k[..4].copy_from_slice(&i.to_be_bytes());
        k
    };
    let n = u32::try_from(cap).unwrap();
    let mut hear = |i: u32| {
        let h = j.heard(&lan::Announce { key: key(i), tag: [7; 32], port: 9 }, from);
        assert_eq!(h.answer.is_some(), h.dial.is_some());
        h.dial.is_some()
    };
    assert!((0..n).all(&mut hear));
    // every one of the last `cap` is still known
    assert!(!(0..n).any(&mut hear));
    for i in 0..10 * n {
        hear(1_000_000 + i);
    }
    // the newest `cap` are known, so it holds no more than `cap`: the one before them is forgotten
    assert!(!hear(1_000_000 + 10 * n - 1));
    assert!(hear(1_000_000 + 10 * n - 1 - n), "past cap, forgotten");
    // pace 0 counts as 1 ms; nothing is repeated: one key
    assert_eq!(LanConfig { pace_ms: 0, repeats: 0, gap_ms: 0, ..cfg() }.recent(), 1);
}
