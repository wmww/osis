//! What the two-node and two-account tests share: a node on a manual clock, and commits
//! delivered by hand (the engine-level path of core's tests).
use osis::internals::ManualClock;
use osis::{Osis, Role};
use osis::internals::MemStore;
use std::sync::Arc;

/// A new node in `o` with an account of its own (osis-account), as the app makes one.
/// A grant of `role` and no more: it reads everything, and adds nobody.
pub fn full(role: osis::Role) -> Option<osis::Grant> {
    Some(osis::Grant { role, may_grant: false, history: true })
}

pub fn created(o: osis::internals::Opening) -> Osis {
    let db = osis::internals::create(o).unwrap();
    osis_account::Account::make(&db).unwrap();
    db
}

/// The app's account over a fresh in-memory node, its home seeded.
pub fn data() -> osis_kit::store::Data {
    osis_app::store::data(created(osis::internals::Opening::memory())).unwrap()
}

fn acting(db: &Osis) -> osis::Result<osis_account::Account> {
    osis_account::Account::of(db)?.ok_or_else(|| osis::Error::Invalid("this node acts for no account".into()))
}

/// The person `db` acts for, as others know them.
pub fn account(db: &Osis) -> osis::Result<osis::ActorId> {
    Ok(acting(db)?.actor())
}

/// What holds what they make.
pub fn home(db: &Osis) -> osis::Result<osis::Tid> {
    Ok(acting(db)?.home())
}

/// Saves `text` in a form row, as Enter or leaving its field does.
pub fn save(d: &osis_kit::store::Data, row: &osis_kit::view::FormRow, text: &str) -> osis::Result<()> {
    row.save.as_ref().expect("an input row").run(&osis_kit::view::Act::new(d, &osis_kit::view::WindowState::default()), &osis_kit::view::Input::Text(text.into()))
}

/// Drags the favorite at `from` to the place of the one at `to`.
pub fn drag(d: &osis_kit::store::Data, from: usize, to: usize) -> osis::Result<()> {
    let mut f = d.favorites()?;
    let x = f.remove(from);
    d.move_favorite(x, &f[to..])
}

/// The clock a test's nodes share, at a fixed start.
pub fn clock() -> Arc<ManualClock> {
    Arc::new(ManualClock::new(osis::Time(1_760_000_000_000)))
}

/// A fresh in-memory node of its own account, seeded `seed`, on `clock`.
pub fn node(seed: u64, clock: &Arc<ManualClock>) -> Osis {
    created(cfg(seed, clock))
}

pub fn cfg(seed: u64, clock: &Arc<ManualClock>) -> osis::internals::Opening {
    let mut c = osis::internals::Opening::new(osis::internals::Place::Memory(MemStore::new()), None);
    c.knobs.seed = Some(seed);
    c.knobs.clock = Some(clock.clone());
    c
}

/// `deliver` both ways, twice: what either answers to the other's commits arrives too.
pub fn sync(a: &Osis, b: &Osis) {
    for _ in 0..2 {
        deliver(a, b);
        deliver(b, a);
    }
}

/// Every commit `from` holds that `to` takes, as one pass (`osis::internals::deliver`; another
/// account's private commits it cannot use are refused; one account's own all apply). Of another account, `to`'s account is first made
/// `from`'s contact (`from` grants it read on its profile, as redeeming a contact link would, and `to` holds the
/// profile): each then knows the other, and what judges `from`'s writes stays at `to`
/// (spec/history.md §12 What a held thing needs).
pub fn deliver(from: &Osis, to: &Osis) {
    let account = |d: &Osis| osis_account::Account::of(d).unwrap().unwrap();
    let (root, who) = (account(to), account(from));
    let other = who != root;
    if other {
        let profile = who.realm().profile(from).unwrap().unwrap();
        if !from.at(profile, osis::core::GRANTS).get().unwrap().unwrap_or_default().contains_key(&root.actor()) {
            osis::internals::introduced(to, root.actor(), from, || from.set_role(profile, root.actor(), crate::common::full(Role::Read), Default::default())).unwrap().unwrap();
        }
        if !to.at(root.home(), osis::core::HOLDS).get().unwrap().unwrap_or_default().contains(&osis::Ref::Strong(osis::Strong(profile))) {
            let mut w = to.write();
            w.at(root.home(), osis::core::HOLDS).add(&osis::Strong(profile)).unwrap();
            w.commit().unwrap();
        }
    }
    for r in osis::internals::deliver(from, to).unwrap() {
        assert!(r.is_ok() || other, "{r:?}");
    }
}
