//! spec/crypto.md §7 Checked keys, spec/commits.md §4 Unjudgeable: a part whose commit lists for
//! its thing a level-1 or level-3 key no held keyset places is unjudgeable until one does.
use crate::util::*;
use held_model::*;

/// `keys.0` (a role-class aspect).
const KEYS: Aspect = Aspect { name: 101, admin_only: false, signal: false };
/// The keys node 0 (minted with a key, `T`'s mint admin) places: delete key 1, write key 2.
const PLACED: [(KeyLevel, KeyId); 2] = [(KeyLevel::Admin, 1), (KeyLevel::Writer, 2)];

/// A role commit by `author` at hour `h` placing `places` on `thing`.
fn placing(id: CommitId, author: NodeId, h: u64, thing: ThingId, places: &[(KeyLevel, KeyId)]) -> Commit {
    let p = Part { thing, aspect: KEYS, keys: Keys { listed: vec![], places: places.to_vec() }, ..part(KEYS, PurgeBy::Admin, vec![]) };
    Commit { kind: CommitKind::Role, ..content(id, author, h, vec![p]) }
}

/// Node 0's write of `v` on `T` at hour `h` listing `keys`.
fn listing(id: CommitId, h: u64, keys: &[(KeyLevel, KeyId)], v: i64) -> Commit {
    let mut c = reg(id, MINT_ADMIN, h, REG, PurgeBy::AuthorOrAdmin, v);
    c.parts[0].keys.listed = keys.to_vec();
    c
}

const REG: Aspect = Aspect { name: 1, admin_only: false, signal: false };

fn judged(commits: Vec<Commit>, c: CommitId) -> (Option<bool>, Option<Value>) {
    let h = held(5, commits);
    let o = evaluate(&h);
    (o.valid.get(&(c, 0)).copied().filter(|_| o.applied.contains(&c)), o.reads.get(&(T, REG)).cloned().flatten())
}

// A write on `T` listing keys node 0 (up `T`'s record chain) places: right once a valid `keys.0`
// write before it on node 0 places them; with none held it applies nowhere and reads nothing,
// whatever else is held.
#[test]
fn a_listed_key_is_right_once_a_held_keyset_places_it_spec_crypto_7() {
    let s = placing(20, MINT_ADMIN, 1, MINT_ADMIN, &PLACED);
    let w = listing(21, 2, &PLACED, 7);
    assert_eq!(judged(vec![s.clone(), w.clone()], 21), (Some(true), int(7)), "the keyset placed before it");
    let (v, r) = judged(vec![w.clone()], 21);
    assert_ne!(v, Some(true));
    assert_eq!(r, None, "no held keyset: unjudgeable, applies nowhere");
    let o = evaluate(&held(5, vec![w.clone()]));
    assert!(!o.applied.contains(&21) && o.revisit.contains(&21), "every part unjudgeable: the commit pends, not held");
    // control: a keyset placed after the write places nothing for it
    let late = placing(20, MINT_ADMIN, 3, MINT_ADMIN, &PLACED);
    assert_eq!(judged(vec![late, w.clone()], 21).1, None, "a keyset placed after the write");
    // control: a keyset written by a node holding no role on node 0 is no valid write
    let forged = placing(20, 1, 1, MINT_ADMIN, &PLACED);
    assert_eq!(judged(vec![forged, w], 21).1, None, "a keyset placed by an invalid write");
}

// A key counts at its own level only: the write key listed at the admin level is not right.
#[test]
fn a_key_is_placed_at_its_level_alone_spec_crypto_7() {
    let s = placing(20, MINT_ADMIN, 1, MINT_ADMIN, &PLACED);
    let w = listing(21, 2, &[(KeyLevel::Admin, 2), (KeyLevel::Writer, 2)], 7);
    assert_eq!(judged(vec![s, w], 21).1, None, "the write key at the admin level");
}
