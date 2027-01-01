//! osis-account at the osis API: making an account, pairing and revoking a node, contacts, realms.
//! Nodes in memory on one manual clock, over an in-process test network (`ManualNet`, `drive`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod account;
mod attack_more;
mod stories;

use osis::internals::Internals as _;
use osis::internals::{ManualClock, ManualNet, Opening};
use osis::{Osis, Time};
use osis::internals::MemStore;
use osis_account::Account;
use std::sync::Arc;

pub const T0: u64 = 1_700_000_000_000;

pub fn clock() -> Arc<ManualClock> {
    Arc::new(ManualClock::new(Time(T0)))
}

/// A grant of `role` and no more: it reads everything, and adds nobody.
pub fn full(role: osis::Role) -> Option<osis::Grant> {
    Some(osis::Grant { role, may_grant: false, history: true })
}

/// Whether `by`'s `holds.0` holds a strong to `t`.
pub fn holds(db: &Osis, by: osis::Tid, t: osis::Tid) -> bool {
    db.at(by, osis::core::HOLDS).get().unwrap().unwrap_or_default().contains(&osis::Ref::Strong(osis::Strong(t)))
}

/// Who made the newest edit of `t`, and when.
pub fn last(db: &Osis, t: osis::Tid) -> osis::Commit {
    db.history(&osis::Scope::Thing(t), osis::Start::Newest, 1).unwrap().items.remove(0)
}

/// A fresh store's opening, seeded `seed`, on `net` at `c`, dialing `dial`.
pub fn opening(net: &ManualNet, seed: u64, c: &Arc<ManualClock>, dial: Vec<osis::Address>) -> Opening {
    let mut o = osis::internals::Opening::new(osis::internals::Place::Memory(MemStore::new()), None);
    o.knobs.seed = Some(seed);
    o.knobs.clock = Some(c.clone());
    o.knobs.net = Some(net.clone());
    o.net = Some(osis::internals::dialing(dial));
    // `OSIS_NODE_TRACE=all|<only>`: each node's trace on stderr, headed by its seed
    // (notes/sync-test-harness.md, Trace)
    if std::env::var_os("OSIS_NODE_TRACE").is_some()
        && let Some(v) = osis::internals::base::testenv::str_var("OSIS_NODE_TRACE")
    {
        let only = osis::internals::sync_trace::Only::parse(if v == "all" { "" } else { &v });
        o.knobs.trace = Some((only, Arc::new(move |l: &str| eprintln!("s{seed} {l}"))));
    }
    o
}

/// A fresh node `seed` on `net` with an account of its own, listening at the address returned.
pub fn person(net: &ManualNet, seed: u64, c: &Arc<ManualClock>) -> (Osis, Account, osis::Address) {
    let db = osis::internals::create(opening(net, seed, c, Vec::new())).unwrap();
    let a = Account::make(&db).unwrap();
    let addr = db.listen(&["peer://127.0.0.1:1"]).unwrap().remove(0);
    (db, a, addr)
}

/// A new node `seed` paired into `a`'s account at `db`, configured to dial nothing: it reaches
/// `db` as the offer says; synced.
pub fn pair(net: &ManualNet, first: &(Osis, Account, osis::Address), seed: u64, c: &Arc<ManualClock>) -> Osis {
    let (db, a, _) = first;
    let b = join(net, db, a, opening(net, seed, c, Vec::new()));
    drive(net, synced(&b, b.node_root()));
    b
}

/// Ready once thing `t` of `db` is synced, or with the node root everything.
pub fn synced(db: &Osis, t: osis::Tid) -> impl std::future::Future<Output = ()> {
    std::future::poll_fn(move |_| match db.status(t) {
        Ok(s) if s.state == osis::SyncState::Synced => std::task::Poll::Ready(()),
        _ => std::task::Poll::Pending,
    })
}

/// The node opened by `o` paired into `a`'s account at `db`: `pair` there, `Offering::accept` here, both
/// run together until each is done.
pub fn join(net: &ManualNet, db: &Osis, a: &Account, o: Opening) -> Osis {
    let offering = a.offer_pairing(db).unwrap();
    let joining = osis_account::pair(osis::internals::create(o).unwrap(), offering.offer()).unwrap();
    let request = joining.request().clone();
    let (mut accept, mut finish) = (std::pin::pin!(offering.accept(&request)), std::pin::pin!(joining.finish()));
    let (mut node, mut got) = (None, None);
    drive(net, std::future::poll_fn(|cx| {
        if node.is_none() && let std::task::Poll::Ready(r) = accept.as_mut().poll(cx) {
            node = Some(r.unwrap());
        }
        if got.is_none() && let std::task::Poll::Ready(r) = finish.as_mut().poll(cx) {
            got = Some(r.unwrap());
        }
        if node.is_some() && got.is_some() { std::task::Poll::Ready(()) } else { std::task::Poll::Pending }
    }));
    let (b, acc) = got.unwrap();
    assert_eq!((acc, node), (*a, Some(b.actor())));
    b
}

/// Node 1 with an account of its own and node 2 paired into it, on one net and clock.
pub fn paired() -> (ManualNet, Arc<ManualClock>, (Osis, Account, osis::Address), Osis) {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let first = person(&net, 1, &c);
    let b = pair(&net, &first, 2, &c);
    (net, c, first, b)
}

/// Runs `f` to its end, running `net` between polls.
pub fn drive<T>(net: &ManualNet, f: impl std::future::Future<Output = T>) -> T {
    let mut f = std::pin::pin!(f);
    for _ in 0..20 {
        if let std::task::Poll::Ready(r) = f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
            return r;
        }
        net.run();
    }
    panic!("did not resolve");
}
