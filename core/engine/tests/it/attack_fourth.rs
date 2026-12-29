//! A fourth round of attacks on actors by who was once let in (see `attack`): what the mends of the third left beside them. Each test says what
//! should hold.

use crate::attack::*;
use crate::common::world::World;
use osis_base::{CommitId, Role};
use osis_engine::peer::Package;
use osis_schema::Codec as _;

use Role::*;

/// A vouch by `by` on `t`, dated `at`, for `names` against `against`.
fn word(m: &mut Forger, by: &osis_crypto::ActingKeys, at: u64, t: osis_base::Tid, names: Vec<CommitId>, against: Vec<CommitId>) -> Package {
    m.role(by, at, &[(t, "vouches.0", osis_base::Time(at).to_value())], |cb| {
        cb.list = Some(names.into());
        cb.role.as_mut().unwrap().against = against;
    })
}

/// What node 1, Mallory, wrote and told nobody, on a copy of its node.
fn kept(w: &mut World, does: impl FnOnce(&mut osis_engine::Engine)) -> Vec<Package> {
    let mut by = w.nodes[1].copy().unwrap();
    let had: std::collections::BTreeSet<_> = by.engine.commit_ids().into_iter().collect();
    does(&mut by.engine);
    let new: Vec<_> = by.engine.commit_ids().into_iter().filter(|c| !had.contains(c)).collect();
    new.iter().map(|c| by.engine.package(c).unwrap().unwrap()).collect()
}

/// Mallory, of A at `role`, makes a grant and a text on T as F and keeps them to itself. Node 0 then revokes node 4 from A. With `speaks` Mallory, still
/// in, says a word as F for the two, which nobody else has. Then it is revoked too, all hear, and it shows them. Its role on T and the text, at nodes 0, 2,
/// and 3, before it shows them and after, and the forks these hold.
fn sleeper(role: Role, speaks: bool) -> [Vec<(Option<Role>, Option<String>, usize)>; 2] {
    let mut w = account(role, Admin);
    let (t, me, f) = (w.is("T"), w.who("#1"), w.who("F"));
    let made = kept(&mut w, |e| {
        if role == Admin {
            e.grant(&t, me, &crate::common::grant(Admin)).unwrap();
        }
        let mut m = osis_engine::Mutation::new();
        m.set(t, &crate::common::REG, &crate::common::s("from the grave")).unwrap();
        e.commit(m).unwrap();
    });
    assert_eq!(made.len(), if role == Admin { 2 } else { 1 }, "control");
    w.tick();
    w.revokes(0, "A", "#4").unwrap();
    w.tell();
    if speaks {
        let s = w.successions(2, "F").pop().unwrap().id();
        let mut m = Forger::of(&w, 1);
        let k = w.nodes[1].engine.core.perm().keys(&f).actors().ends(&f, false)[0].1;
        let by = m.by_key(f, if role == Admin { k.admin.unwrap() } else { k.write }).unwrap();
        let mut names: Vec<_> = made.iter().map(|p| p.id).collect();
        names.sort();
        let v = word(&mut m, &by, now(&w), t, names, vec![s.into()]);
        show(&mut w, &[0, 1, 2, 3, 5], &v);
        w.tell();
    }
    w.revokes(0, "A", "#1").unwrap();
    w.away = [1].into();
    w.tell();
    let state = |w: &mut World| [0, 2, 3].map(|i| (w.nodes[i].engine.core.role_now(&me, &t), w.reads(i, "T"), w.nodes[i].engine.forks_held().len())).to_vec();
    let was = state(&mut w);
    for p in &made {
        show(&mut w, &[0, 2, 3], p);
    }
    w.tell();
    [was, state(&mut w)]
}

// spec/validity.md Properties, What nobody had falls; actor-keys.md, What is wanted 3
#[test]
#[ignore = "a fault: a word against one succession is not asked again when a later one takes the keys of who said it (spec/actors.md §5.2)"]
fn a_word_said_ahead_lets_nobody_back_in() {
    for role in [Admin, Write] {
        for speaks in [false, true] {
            let [was, is] = sleeper(role, speaks);
            assert_eq!(is, was, "{role:?}, Mallory spoke for it: {speaks}");
        }
    }
}
