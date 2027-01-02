//! A fourth round of attacks on actors by who was once let in (see `attack`): what the mends of the third left beside them. Each test says what
//! should hold.

use crate::attack::*;
use crate::common::world::World;
use osis_base::{CommitId, Role};
use crate::common::Package;
use osis_schema::Codec as _;

use Role::*;

/// A vouch by `by` on `t`, dated `at`, for `names` against `against`.
fn word(m: &mut Forger, by: &osis_crypto::ActingSecrets, at: u64, t: osis_base::Tid, names: Vec<CommitId>, against: Vec<CommitId>) -> Package {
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

type Has = (Option<Role>, Option<String>, usize);

/// Mallory, of A at `role`, makes a grant and a text on T as F and keeps them to itself. Node 0 then revokes node 4 from A. With `speaks` Mallory, still
/// in, says a word as F for the two, which nobody else has. Then it is revoked too, all hear, and it shows them. Its role on T and the text, at nodes 0, 2,
/// and 3, before it shows them and after, and the forks these hold.
fn sleeper(role: Role, speaks: bool) -> [Vec<Has>; 2] {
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

// spec/validity.md Properties, What nobody had falls; notes/permissions.md, What is asked of it, 3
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

/// Node 1, Mallory, has `role` on A and is still in. It says on A that each current key of F's of level `level` is sealed to a stranger, three times,
/// each time of the keys then current. How many successions of F node 2 holds after each.
fn churns(role: Role, level: Role) -> Vec<usize> {
    use osis_schema::core_types as ct;
    let mut w = account(role, Write);
    let (a, f) = (w.is("A"), w.who("F"));
    let mut m = Forger::of(&w, 1);
    let by = m.first(w.who("#1"), Admin).unwrap();
    (0u64..3).map(|n| {
        let k = w.nodes[0].engine.core.perm().keys(&f).actors().ends(&f, false)[0].1;
        let key = match level {
            Admin => k.admin.unwrap(),
            Write => k.write,
            _ => k.read,
        };
        let to = w.who("#2");
        let at = w.nodes[2].engine.identity().key().id();
        let said = ct::Seeds { seals: [(ct::SeedId { of: f, key, to }, ct::SeedSeal { keys: [at].into(), sealed: osis_base::Value::bytes(&[0; 32]) })].into(), earlier: Default::default() };
        let (id, k) = w.ear.hiding(w.nodes[1].engine.identity().key(), &a).pop().unwrap();
        let sealed = osis_crypto::seal_hidden(&a, "seeds.0", &id, &k, &osis_schema::Codec::to_value(&said).to_bytes(), &mut osis_crypto::SeededRng::from_u64(n)).unwrap();
        let p = m.role(&by, now(&w), &[(a, "seeds.0", osis_schema::Codec::to_value(&ct::Hidden::from([(id, sealed)])))], |_| ());
        show(&mut w, &[0, 3, 4], &p);
        w.tell();
        w.successions(2, "F").len()
    }).collect()
}

// spec/permissions.md §1.2: a reader writes nothing. What one says of seals replaces no keys
#[test]
fn a_reader_replaces_nobodys_keys() {
    assert!(churns(Write, Write)[0] > 0, "control: a writer's word does");
    let all = [Admin, Write, Read].map(|l| churns(Read, l));
    assert_eq!(all, [vec![0; 3], vec![0; 3], vec![0; 3]], "by its word of the keys for admin, for write, for read");
}
