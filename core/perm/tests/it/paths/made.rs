//! `Paths` over records whose every thing was made an actor first (spec/permissions.md §1.5 Making and close): the worlds
//! here, the model's among them, say nothing of makings. What a making gives has its own tests (making.rs).

use super::cid;
use osis_base::{Actor, KeyActorId, Role, Tid, Ts};
use osis_perm::WriteId;
use osis_perm::paths::{Commit, Delta, DeltaClass, Part, PartKind, Paths};
use std::collections::{BTreeMap, BTreeSet};

/// A making of `t`, signed as `author` by `key` along the record grants down to it.
pub fn making(id: u64, ts: Ts, (author, key): (Tid, KeyActorId), t: Tid) -> Commit {
    let kind = PartKind::Delta(Delta { aspect: osis_base::Ak::new("actor.0").unwrap(), needs: Role::Admin, purge_author: 0, class: DeltaClass::RoleClass });
    Commit { id: cid(id), ts, author, key, parts: vec![Part { on: t, path: vec![], direct: 0, kind }] }
}

/// A making of every thing of `records` whose chain ends at a key, before any other commit, each after that of its mint
/// admin.
pub fn makings(records: &BTreeMap<Tid, Actor>) -> Vec<Commit> {
    let top = |t: &Tid| {
        let (mut x, mut deep) = (*t, 0u64);
        while let Actor::Thing(a) = records.get(&x)? {
            (x, deep) = (*a, deep + 1);
            if deep > records.len() as u64 {
                return None;
            }
        }
        let Actor::Key(k) = records.get(&x)? else { return None };
        Some((deep, x, *k))
    };
    let all = records.keys().enumerate().filter_map(|(n, t)| Some((n as u64, *t, top(t)?)));
    all.map(|(n, t, (deep, x, k))| making((0xfe << 56) + (deep << 32) + n, Ts::ZERO, (x, k), t)).collect()
}

fn with<S: osis_perm::paths::Store>(mut p: Paths<S>, records: &BTreeMap<Tid, Actor>) -> Paths<S> {
    p.add(&makings(records));
    p
}

pub fn new(records: &BTreeMap<Tid, Actor>, trust: BTreeSet<WriteId>) -> Paths {
    with(Paths::new(records, trust), records)
}

pub fn single(records: &BTreeMap<Tid, Actor>, trust: BTreeSet<WriteId>) -> Paths {
    with(Paths::single(records, trust), records)
}

pub fn with_store<S: osis_perm::paths::Store>(records: &BTreeMap<Tid, Actor>, trust: BTreeSet<WriteId>, store: S) -> Paths<S> {
    with(Paths::with_store(records, trust, store), records)
}

pub fn evaluate(records: &BTreeMap<Tid, Actor>, trust: BTreeSet<WriteId>, commits: &[Commit]) -> Paths {
    let mut p = new(records, trust);
    p.add(commits);
    p
}
