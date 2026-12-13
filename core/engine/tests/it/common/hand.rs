//! The hand world (notes/test-harnesses.md, Hand worlds): peers write on one thing D, and a fresh
//! node of an account granted read on D is handed what every node holds (`Base`), then the
//! commits a test picks, in the order it picks, at the time it picks; the test reads its verdicts.

use super::{grant, net, set_grant, T0};
use osis_base::{CommitId, Role, Tid, Time};
use osis_engine::local_peer::{LocalPeer, Package, Peer};
use osis_engine::Mutation;

/// The fresh node's seed: apart from the world's peers (seeds 0 to 2).
const FRESH: u64 = 3;

/// The fresh node's account, as `world` grants it read on D.
pub fn fresh_account() -> Peer {
    Peer::new(FRESH, T0).unwrap()
}

/// Alice (0) is mint admin of D, Bob (1) writes, Carol (2) is an admin, the fresh account reads;
/// with what every node holds then: built once (`LocalPeer::cached`).
pub fn world() -> (LocalPeer, Tid, Base) {
    let (lp, (d, base)) = LocalPeer::cached("hand::world", || {
        let (mut lp, d) = build();
        let base = Base::of(&mut lp);
        (lp, (d, base))
    });
    (lp, d, base)
}

fn build() -> (LocalPeer, Tid) {
    let mut lp = net(3, 0);
    let mut m = Mutation::new();
    let ids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
    let d = lp.peers[0].engine.new_thing(&mut m, ids[0]);
    lp.peers[0].commit(m).unwrap().unwrap();
    lp.hold(d);
    set_grant(&mut lp.peers[0].engine, d, ids[1], Some(grant(Role::Write)), None);
    set_grant(&mut lp.peers[0].engine, d, ids[2], Some(grant(Role::Admin)), None);
    // granted read on D: what it is handed of D applies (content of a thing outside its node
    // closure waits, spec/commits.md §4 Outside the node closure)
    let mut f = fresh_account();
    lp.meet(0, &mut f).unwrap();
    set_grant(&mut lp.peers[0].engine, d, f.engine.tid(), Some(grant(Role::Read)), None);
    lp.sync_all().unwrap();
    lp.advance(1_000);
    (lp, d)
}

/// Peer `i` commits `m`; the clock moves on a second.
pub fn write(lp: &mut LocalPeer, i: usize, m: Mutation) -> CommitId {
    let c = lp.peers[i].commit(m).unwrap().unwrap();
    lp.advance(1_000);
    c
}

/// Peer `i`'s package of `c`.
pub fn pack(lp: &mut LocalPeer, i: usize, c: &CommitId) -> Package {
    lp.peers[i].engine.package(c).unwrap().unwrap()
}

/// What every node holds before the writes under test: peer 0's commits by stamp, and its
/// locators of what it granted the fresh account (what that node is told).
#[derive(Clone)]
pub struct Base {
    packs: Vec<Package>,
    told: Vec<osis_blob::Locator>,
}

impl Base {
    fn of(lp: &mut LocalPeer) -> Base {
        let ids = lp.peers[0].engine.commit_ids();
        let mut x: Vec<(osis_base::Ts, Package)> = ids.iter().map(|c| (lp.peers[0].engine.header(c).unwrap().ts, pack(lp, 0, c))).collect();
        x.sort_by_key(|x| x.0);
        let me = fresh_account().engine.tid();
        let e = &mut lp.peers[0].engine;
        let told = e.grants_of(&me).into_iter().filter_map(|t| e.locator(&t, Vec::new()).unwrap()).collect();
        Base { packs: x.into_iter().map(|x| x.1).collect(), told }
    }

    /// A node of the fresh account holding `d`, at wall time `at`, handed the base then `order`.
    pub fn fresh(&self, d: Tid, order: &[&Package], at: Time) -> Peer {
        let mut p = fresh_account();
        p.engine.hold(osis_base::Strong(d)).unwrap();
        for l in &self.told {
            p.engine.follow_locator(l).unwrap();
        }
        p.clock.set(at);
        for x in self.packs.iter().chain(order.iter().copied()) {
            p.engine.ingest(&x.bytes, x.blobs.clone()).unwrap();
        }
        p
    }
}
