//! osis-chat's shared rules at the osis API (notes/chat.md, The osis-chat crate): creation, the
//! edit model, what was not shown yet, holding. Nodes in memory on one manual clock; commits travel
//! between them by hand (`deliver`) where no sync is needed for what is checked, else over an
//! in-process test network (`ManualNet`, `drive`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod chat;

use osis::internals::{Internals as _, ManualClock, ManualNet};
use osis::{Osis, Time};
use osis::internals::MemStore;
use std::sync::Arc;

/// A grant of `role` and no more: it reads everything, and adds nobody.
pub fn full(role: osis::Role) -> Option<osis::Grant> {
    Some(osis::Grant { role, may_grant: false, history: true })
}

pub const T0: u64 = 1_700_000_000_000;

pub fn clock() -> Arc<ManualClock> {
    Arc::new(ManualClock::new(Time(T0)))
}

/// A fresh node `seed` on clock `c`.
pub fn node(seed: u64, c: &Arc<ManualClock>) -> Osis {
    let mut o = osis::internals::Opening::new(osis::internals::Place::Memory(MemStore::new()), None);
    o.knobs.seed = Some(seed);
    o.knobs.clock = Some(c.clone());
    osis::internals::create(o).unwrap()
}

/// A fresh node `seed` on `net`, at `c`.
pub fn on(net: &ManualNet, seed: u64, c: &Arc<ManualClock>) -> Osis {
    dialing(net, seed, c, &[])
}

/// A fresh node `seed` on `net`, at `c`, dialing `dial`.
pub fn dialing(net: &ManualNet, seed: u64, c: &Arc<ManualClock>, dial: &[osis::Address]) -> Osis {
    let mut o = osis::internals::Opening::new(osis::internals::Place::Memory(MemStore::new()), None);
    o.knobs.seed = Some(seed);
    o.knobs.clock = Some(c.clone());
    o.knobs.net = Some(net.clone());
    o.net = Some(osis::internals::dialing(dial.to_vec()));
    osis::internals::create(o).unwrap()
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

/// Delivers every commit `from` holds to `to` as one pass (`osis::internals::deliver`), `to` having met `from` (`osis::internals::meet`).
pub fn deliver(from: &Osis, to: &Osis) {
    osis::internals::meet(to, from, from.actor()).unwrap();
    for r in osis::internals::deliver(from, to).unwrap() {
        r.unwrap();
    }
}

/// How many commits `db` holds.
pub fn commits(db: &Osis) -> usize {
    db.engine(|e| e.commit_ids().len())
}
