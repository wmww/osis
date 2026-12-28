//! What somebody gives adds sets and takes none away (spec/actors.md §2): random successions made up beside honest ones, by who
//! holds some of an actor's keys and copies any public ones.

use crate::common::{cid, key, ms, tid};
use osis_base::{ActorKeyId, CommitId, Role, Tid};
use osis_perm::{Gives, Keys, Moves, Perm, Succession};
use roles_model::Rng;
use std::collections::{BTreeMap, BTreeSet};

const LEVELS: [Role; 3] = [Role::Admin, Role::Write, Role::Read];
fn f() -> Tid {
    tid(1)
}
fn first() -> (CommitId, Keys) {
    (CommitId::first_set(&f()), Keys { admin: Some(key(1)), write: key(2), read: key(2) })
}
fn start() -> Perm {
    let mut p = Perm::default();
    p.sync(&Moves { records: &[(f(), Some(f()))], actors: &[(f(), Some(first().1))], ..Moves::default() }, &BTreeMap::new());
    p.end_batch();
    p
}
fn at(k: &Keys, lower: bool) -> Option<ActorKeyId> {
    if lower { Some(k.write) } else { k.admin }
}
fn sets(of: &[Succession]) -> Vec<(CommitId, Keys)> {
    std::iter::once(first()).chain(of.iter().filter_map(|s| if let Gives::Keys(k) = s.gives { Some((s.id, k)) } else { None })).collect()
}

/// The build that goes by keys: each replaces every set held that has a key it is signed with.
fn by_keys(all: &[Succession]) -> Vec<Succession> {
    let of = |s: &Succession| {
        let lower = matches!(s.gives, Gives::Keys(k) if k.admin.is_none());
        sets(all).into_iter().filter(|x| x.0 != s.id && at(&x.1, lower).is_some_and(|k| s.signed.contains(&k))).map(|x| x.0).collect()
    };
    all.iter().map(|s| Succession { names: of(s), ..s.clone() }).collect()
}

struct World<'a> {
    rng: Rng,
    all: Vec<Succession>,
    keys: u32,
    build: &'a dyn Fn(&[Succession]) -> Vec<Succession>,
}

impl World<'_> {
    fn fresh(&mut self) -> ActorKeyId {
        self.keys += 1;
        key(100 + self.keys)
    }
    /// A succession that replaces one of `may` or two; `copies`: the keys it may give again.
    fn next(&mut self, id: usize, may: &[(CommitId, Keys)], lower: bool, copies: &[ActorKeyId]) -> Option<Succession> {
        let may: Vec<_> = may.iter().filter_map(|x| Some((x.0, at(&x.1, lower)?))).collect();
        let of: Vec<(CommitId, ActorKeyId)> = (0..1 + self.rng.below(3) / 2).filter_map(|_| may.get(self.rng.below(may.len().max(1))).copied()).collect();
        let mut give = || if !copies.is_empty() && self.rng.below(3) > 0 { copies[self.rng.below(copies.len())] } else { self.fresh() };
        let (admin, write, read) = (give(), give(), give());
        let (names, signed): (BTreeSet<CommitId>, BTreeSet<ActorKeyId>) = of.into_iter().unzip();
        let gives = Gives::Keys(Keys { admin: (!lower).then_some(admin), write, read });
        (!names.is_empty()).then(|| Succession { id: cid(id), actor: f(), ts: ms(10 + self.rng.below(40) as u64), received: 100 + id as u64, signed: signed.into_iter().collect(), gives, names: names.into_iter().collect(), inner_author: None })
    }
    /// All given a node, the last of them new.
    fn give(&self, p: &mut Perm) {
        let all = (self.build)(&self.all);
        p.sync(&Moves { successions: &all, ..Moves::default() }, &BTreeMap::new());
        p.end_batch();
    }
}

fn current(p: &Perm) -> Vec<BTreeSet<Keys>> {
    LEVELS.iter().map(|&l| p.actors().current(&f(), l, false).into_iter().collect()).collect()
}
fn ends(p: &Perm) -> Vec<BTreeSet<CommitId>> {
    LEVELS.iter().map(|&l| p.actors().ends(&f(), l).into_iter().map(|x| x.0).collect()).collect()
}

/// What goes wrong in world `i`, if anything (`moves`: with what moves a node that held the honest ones); and whether a new node saw a fork.
fn one(i: u64, moves: bool, build: &dyn Fn(&[Succession]) -> Vec<Succession>) -> (Option<&'static str>, bool) {
    let mut w = World { rng: Rng::thread(0xa3e, i as usize), all: vec![], keys: 0, build };
    let mut p = start();
    let honest = 2 + w.rng.below(6);
    for id in 0..honest {
        // honest ones replace what is current, now and then a rival's
        let l = w.rng.below(3) == 0;
        let level = if l { Role::Write } else { Role::Admin };
        let may = if w.rng.below(4) == 0 { sets(&w.all) } else { p.actors().ends(&f(), level) };
        let Some(s) = w.next(20 + id, &may, l, &[]) else { continue };
        w.all.push(s);
        w.give(&mut p);
    }
    let (was, had, stood) = (current(&p), ends(&p), w.all.iter().map(|s| s.id).filter(|s| p.actors().counts(s)).collect::<Vec<_>>());
    let ours: BTreeSet<CommitId> = sets(&w.all).into_iter().map(|x| x.0).collect();
    // (what a line ends with, gone by here or not)
    let now: BTreeSet<ActorKeyId> = LEVELS.iter().flat_map(|&l| p.actors().ends(&f(), l)).map(|x| x.1).chain(was.iter().flatten().copied()).flat_map(|k| [k.admin.unwrap_or(k.write), k.write, k.read]).collect();
    let public: Vec<ActorKeyId> = sets(&w.all).iter().flat_map(|x| [x.1.admin.unwrap_or(x.1.write), x.1.write, x.1.read]).collect();
    // who holds replaced keys alone, or any
    let any = w.rng.below(3) == 0;
    let held: BTreeSet<ActorKeyId> = public.iter().copied().filter(|k| any || !now.contains(k)).filter(|_| w.rng.below(4) > 0).collect();
    let mut own: BTreeSet<ActorKeyId> = BTreeSet::new();
    let n = w.all.len();
    for id in 0..1 + w.rng.below(6) {
        let l = w.rng.below(3) == 0;
        let may: Vec<(CommitId, Keys)> = sets(&w.all).into_iter().filter(|x| at(&x.1, l).is_some_and(|k| held.contains(&k) || own.contains(&k))).collect();
        let before = w.keys;
        // (IDs on either side of the honest ones)
        let id = if w.rng.below(2) == 0 { id } else { 40 + id };
        if let Some(s) = w.next(id, &may, l, &public) {
            own.extend((before + 1..=w.keys).map(|k| key(100 + k)));
            w.all.push(s);
        }
    }
    let made = w.all.len() > n;
    w.give(&mut p);
    if stood.iter().any(|s| !p.actors().counts(s)) {
        return (Some("one that counted counts for nothing"), false);
    }
    if ends(&p).iter().zip(&had).any(|(now, had)| now.intersection(&ours).any(|s| !had.contains(s))) {
        return (Some("a replaced set is current again"), false);
    }
    if moves && !held.iter().any(|k| now.contains(k)) && current(&p) != was {
        return (Some("replaced keys move a node"), false);
    }
    // one that hears all at once goes by both, and says so
    let mut q = start();
    w.all.truncate(if made { w.all.len() } else { n });
    w.give(&mut q);
    let fork = !q.actors().forks().is_empty();
    let mut alone = start();
    w.all.truncate(n);
    w.give(&mut alone);
    if !held.iter().any(|k| now.contains(k)) && current(&q) != current(&alone) && !fork {
        return (Some("a new node reads otherwise and shows no fork"), fork);
    }
    (None, fork)
}

// spec/actors.md §2
#[test]
fn what_one_gives_takes_nothing_away() {
    let mut forks = 0;
    for i in 0..3000 {
        let (bad, fork) = one(i, false, &|all| all.to_vec());
        assert_eq!(bad, None, "world {i}");
        forks += u32::from(fork);
    }
    assert!(forks > 100, "{forks}");
    // control: by keys, each of these goes wrong
    let wrong: BTreeSet<&str> = (0..3000).filter_map(|i| one(i, false, &by_keys).0).collect();
    assert!(["one that counted counts for nothing", "a replaced set is current again"].iter().all(|x| wrong.contains(x)), "{wrong:?}");
}

// spec/actors.md §3.3
#[test]
#[ignore = "issues/a-join-goes-round-a-pick.md"]
fn repro_replaced_keys_move_no_node() {
    let bad: Vec<u64> = (0..3000).filter(|&i| one(i, true, &|all| all.to_vec()).0.is_some()).collect();
    assert!(bad.is_empty(), "{bad:?}");
}
