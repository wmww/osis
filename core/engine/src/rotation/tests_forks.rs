//! Exclusion under a fork (spec/validity.md §5.4; notes/forks-principle.md, Properties 3-5),
//! a randomized differential over fork stories. Admins a (peer 0) and b (peer 1) of actor t
//! (Bob's) remove each other, b's removal stamped later; t reads y; Bob (peer 2) and Carol
//! (peer 3) administer y and y2, so each is valid on both sides. Then a random story: Bob and
//! Carol hear each removal at some step or not; the four pass commits to one another; Bob and
//! Carol write, rotate (Bob t too), grant t on y2, switch sides, or, hostile, box t at the
//! newest keyset of t they take in into an epoch of another side they hold; everyone runs its
//! duties; a or b signs junk role parts stamped while it only read t (applying in no pass).
//! Observers 4-6 read y, y2 and t:
//! - **no cross-side keys**: a write on y or y2 by a node holding the fight and reading one
//!   side, under an epoch boxing t at the writer, made since the fight or boxing t at a keyset
//!   made since (one boxing t nowhere, or from before the fight and boxing it only at keysets
//!   from before, is shared, and a writer not holding the fight races: notes/
//!   forks-principle.md, What leaks or stays open), is opened by no party that side removed,
//!   from every box any
//!   peer holds, but through a box that had not reached the writer, a box forced in, or a
//!   keyset of t made knowing neither removal (the races there);
//! - **a grant gives its role on every side**: a node holding a grant of t on y2 reads t holding it;
//! - **convergence**: observers 4 and 5 take one side and every commit in their own orders, 5
//!   none of the junk: they read alike (rosters, content, established epochs, defeated);
//! - **letting go**: observer 6, on that side, takes only what 4 holds applied (none of what
//!   it excludes whole) and reads as 4 does.
//!
//! Fails with exclusion disabled (`Core::keyset_names_held`, `cause_held` ignoring the defeated
//! set: a side's writes reach the party it removed through the other side's history), with a
//! box put later naming what its epoch does not read as fresh (`members::late_stale` finding
//! nothing: a grant boxes t into an epoch the other side takes in and hands on), and with
//! junk making or joining fights (`Walk::fork_lowerings` reading every seed and lowering). The
//! focused tests below hold what its stories seldom reach.

#![allow(clippy::unwrap_used)]
use super::tests::{Rng, held_by, held_secrets, opens_by, synced, Key, T0};
use crate::flows::Lowering;
use crate::local_peer::LocalPeer;
use crate::Mutation;
use osis_base::{Ak, CommitId, Role, Tid, Time, Ts, Value};
use osis_schema::core_types as ct;
use std::collections::{BTreeMap, BTreeSet};

const A: usize = 0;
const B: usize = 1;
const BOB: usize = 2;
const CAROL: usize = 3;
const OBSERVERS: [usize; 3] = [4, 5, 6];
const REG: &str = "t:reg.0";

fn grant(role: Role) -> ct::Grant {
    super::tests::grant(role)
}

/// The world before the fight: (peers, t, y, y2, every peer's tid). Built once.
fn world() -> (LocalPeer, Tid, Tid, Tid, Vec<Tid>) {
    let (lp, (t, y, y2, ps)) = LocalPeer::cached("rotation::tests_forks::world", || {
        let mut lp = synced(7);
        let ps: Vec<Tid> = (0..7).map(|i| lp.peers[i].engine.tid()).collect();
        let made = |lp: &mut LocalPeer, actor: bool| {
            let e = &mut lp.peers[BOB].engine;
            let mut m = Mutation::new();
            let x = if actor { e.new_actor_in(&mut m, ps[BOB]) } else { e.new_thing(&mut m, ps[BOB]) };
            m.set(x, &Ak::new(REG).unwrap(), &Value::Int(0)).unwrap();
            e.commit(m).unwrap().unwrap();
            lp.hold(x);
            x
        };
        let t = made(&mut lp, true);
        let (y, y2) = (made(&mut lp, false), made(&mut lp, false));
        // a and b read t first: their junk, stamped then, rests on grants giving no admin
        for p in [A, B] {
            lp.peers[BOB].engine.grant(&t, &ps[p], &grant(Role::Read)).unwrap();
        }
        lp.sync_all().unwrap();
        // a window before a and b hold t, where their junk is stamped
        lp.advance(10_000);
        let e = &mut lp.peers[BOB].engine;
        for p in [A, B] {
            e.grant(&t, &ps[p], &grant(Role::Admin)).unwrap();
        }
        for x in [y, y2] {
            e.grant(&x, &ps[CAROL], &grant(Role::Admin)).unwrap();
        }
        e.grant(&y, &t, &grant(Role::Read)).unwrap();
        for o in OBSERVERS {
            for x in [t, y, y2] {
                e.grant(&x, &ps[o], &grant(Role::Read)).unwrap();
            }
        }
        lp.sync_all().unwrap();
        lp.advance(1_000);
        (lp, (t, y, y2, ps))
    });
    (lp, t, y, y2, ps)
}

/// Delivers `ids` of peer `from` to `to` as a sync carries them (the parts of the units `to`
/// syncs, certificates among them).
fn send(lp: &mut LocalPeer, from: usize, to: usize, ids: &[CommitId]) {
    for id in ids {
        let synced = lp.synced(to).unwrap();
        let Some(parts) = lp.peers[from].engine.sent_parts(id, &synced).unwrap() else { continue };
        let Some(pk) = lp.peers[from].engine.package_of_parts(id, &parts).unwrap() else { continue };
        lp.deliver(to, &pk).unwrap();
    }
}

/// The party peer `i`'s reading of t removed: a when it reads b admin and not a, b the other
/// way round; none otherwise.
fn removed_at(lp: &LocalPeer, i: usize, t: Tid, ps: &[Tid]) -> Option<usize> {
    let r = lp.peers[i].engine.roster(&t);
    match (r.contains_key(&ps[A]), r.contains_key(&ps[B])) {
        (false, true) => Some(A),
        (true, false) => Some(B),
        _ => None,
    }
}

/// Peer `i` takes the side trusting fight lowering `c` (`Engine::side_with`).
fn side_with(lp: &mut LocalPeer, i: usize, c: CommitId) {
    lp.peers[i].engine.side_with(c);
}

/// Boxes of a `secrets.0` state, by field (`boxes` 0, `readers` 2) and key.
type Boxes = BTreeMap<(u8, ct::BoxKey), ct::SecretBox>;

/// The boxes of `st` at the epoch of `k`.
fn at_epoch(st: &ct::Secrets, k: &Key) -> Boxes {
    let at = |bk: &ct::BoxKey| osis_keys::aspects::from_schema(&bk.epoch).ok() == Some(k.2);
    let mut out = Boxes::new();
    for (f, m) in [(0, &st.boxes), (2, &st.readers)] {
        out.extend(m.iter().filter(|(bk, _)| at(bk)).map(|(bk, b)| ((f, bk.clone()), b.clone())));
    }
    out
}

/// A forced commit and the boxes it puts: (commit, thing, field and key, box).
type Forced = (CommitId, Tid, Vec<((u8, ct::BoxKey), ct::SecretBox)>);

/// Peer `i` boxes holder `m` at keyset `to` into read epoch `e` of `x` (its secret held),
/// signed past its writer rules.
fn force_box(lp: &mut LocalPeer, i: usize, x: Tid, m: Tid, e: &osis_crypto::Epoch, to: (osis_crypto::Epoch, osis_crypto::KemPublicKey)) -> Option<Forced> {
    let s = lp.peers[i].engine.epochs(&x).unwrap().read.secret(e).unwrap().secret().clone();
    let mut one = osis_keys::ThingEpochs::default();
    one.role_mut(Role::Read).set_secret(*e, s);
    one.role_mut(Role::Read).set_established(*e, osis_keys::Provenance::Fixed);
    let rcpt = osis_keys::Recipient { holder: m, role: Role::Read, keys: osis_keys::HolderKeys { keysets: [(Role::Read, vec![to])].into(), own: Default::default() }, floor: 0 };
    let w = lp.peers[i].engine.run(|tx| Ok(osis_keys::box_holder(&x, &one, &osis_keys::HistoryBoxes::new(), &rcpt, &[Role::Read].into(), &mut *tx.rng)?)).unwrap();
    let w = w?;
    let mut mu = Mutation::new();
    crate::flows::put_secrets(&mut mu, x, &w, true).unwrap();
    let c = lp.peers[i].engine.commit_hostile(mu).ok()??;
    let boxes = w.boxes.iter().map(|(k, b)| ((0, k.clone()), b.clone())).chain(w.readers.iter().map(|(k, b)| ((2, k.clone()), b.clone()))).collect();
    Some((c, x, boxes))
}

/// Whether keyset `e` of role `r` of `t`, as some peer holds a body of it, carries none of
/// the lowerings `fight`: made by a node holding neither removal.
fn unknowing(lp: &LocalPeer, t: Tid, r: Role, e: &osis_crypto::Epoch, fight: &[CommitId]) -> bool {
    lp.peers.iter().any(|p| p.engine.core.ix.keysets.get(&(t, r, *e)).is_some_and(|k| fight.iter().all(|c| !k.lowerings.contains(c))))
}

/// What an observer reads: rosters, registers, established epochs, defeated commits.
type Reading = (Vec<BTreeMap<Tid, osis_perm::Grant>>, Vec<Option<Value>>, BTreeSet<Key>, BTreeSet<CommitId>);

fn reading(lp: &mut LocalPeer, i: usize, things: &[Tid]) -> Reading {
    reading_of(&mut lp.peers[i].engine, things)
}

fn reading_of(e: &mut crate::Engine, things: &[Tid]) -> Reading {
    let rosters = things.iter().map(|x| e.roster(x)).collect();
    let regs = things.iter().map(|x| e.get(x, &Ak::new(REG).unwrap()).unwrap()).collect();
    let mut est = BTreeSet::new();
    for x in things {
        let v = e.epochs(x).unwrap_or_default();
        for r in osis_keys::ROLES {
            est.extend(v.role(r).current().into_iter().map(|ep| (*x, r, ep)));
        }
    }
    (rosters, regs, est, e.core.ix.defeated.iter().copied().collect())
}

/// Delivers `order` to observer `o`, each commit from a peer holding it.
fn deliver(lp: &mut LocalPeer, o: usize, order: &[CommitId], author: &dyn Fn(&LocalPeer, &CommitId) -> usize) {
    for c in order {
        let from = author(lp, c);
        send(lp, from, o, &[*c]);
    }
}

/// Fails naming what of two readings differs.
fn alike(seed: u64, what: &str, x: &Reading, y: &Reading) {
    for (i, (a, b)) in x.0.iter().zip(&y.0).enumerate() {
        assert_eq!(a, b, "seed {seed}: {what}: roster of thing {i} differs");
    }
    assert_eq!(x.1, y.1, "seed {seed}: {what}: registers differ");
    let d: Vec<_> = x.2.symmetric_difference(&y.2).collect();
    assert!(d.is_empty(), "seed {seed}: {what}: current epochs differ: {d:?}");
    let d: Vec<_> = x.3.symmetric_difference(&y.3).collect();
    assert!(d.is_empty(), "seed {seed}: {what}: defeated differs: {d:?}");
}

/// What one story found: writes checked, writes made on a side, observers' choices.
#[derive(Default, Debug)]
struct Tally {
    sided_writes: usize,
    y2_grants: usize,
    junk: usize,
    forced: usize,
    /// Switches to the side other than the observers'.
    switched: usize,
}

/// One seed of the story; panics on a property failing.
fn story(seed: u64) -> Tally {
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let (mut lp, t, y, y2, ps) = world();
    // epochs from before the fight: shared, whoever holds them may hand them on (not checked)
    let shared: BTreeSet<Key> = (0..lp.peers.len()).flat_map(|i| held_by(&lp, i, &[t, y, y2])).collect();
    let mut made: Vec<CommitId> = Vec::new();
    let new_at = |lp: &LocalPeer, i: usize, before: &BTreeSet<CommitId>| -> Vec<CommitId> { lp.peers[i].engine.commit_ids().into_iter().filter(|c| !before.contains(c)).collect() };
    // the fight: b's removal of a stamped later than a's of b, neither seeing the other
    lp.peers[B].clock.advance(5_000);
    let mut fight = Vec::new();
    for (p, other) in [(B, A), (A, B)] {
        let before: BTreeSet<CommitId> = lp.peers[p].engine.commit_ids().into_iter().collect();
        lp.peers[p].engine.lower(&t, &Lowering { holder: ps[other], new: None, retain: None }).unwrap();
        fight.extend(new_at(&lp, p, &before));
    }
    made.extend(&fight);
    const STEPS: u64 = 24;
    // when Bob and Carol hear each removal of the fight (none: from what peers pass on)
    let mut hears: Vec<(u64, usize, usize)> = Vec::new();
    for n in [BOB, CAROL] {
        for k in [0, 1] {
            if rng.next(5) != 0 {
                hears.push((rng.next(STEPS / 2), n, k));
            }
        }
    }
    let mut tally = Tally::default();
    let mut junk: BTreeSet<CommitId> = BTreeSet::new();
    // (thing, root, epoch, party the writer's side removed)
    // with the boxes at that epoch the writer held as it wrote (`at_epoch`) and the forced
    // commits it held
    let mut writes: Vec<(Key, usize, Boxes, BTreeSet<CommitId>)> = Vec::new();
    let mut grants_y2: Vec<CommitId> = Vec::new();
    let mut forced: Vec<Forced> = Vec::new();
    // where Bob or Carol may force a box (the hostile step below): (peer, thing, epoch, keyset of t)
    let forcible = |lp: &LocalPeer| {
        let mut can = Vec::new();
        for n in [BOB, CAROL] {
            let k = lp.peers[n].engine.core.keysets_of(&t).filter(|k| k.0 == Role::Read).max_by_key(|k| k.1.n()).map(|k| k.1);
            let (Some(_), Some(k)) = (removed_at(lp, n, t, &ps), k) else { continue };
            for x in [y, y2] {
                let v = lp.peers[n].engine.epochs(&x).unwrap_or_default();
                can.extend(v.read.epochs().filter(|(_, i)| i.secret.is_some() && i.established.is_none()).map(|(e, _)| (n, x, *e, k)));
            }
        }
        can
    };
    let actors = [A, B, BOB, CAROL];
    for step in 0..STEPS {
        for &(_, n, k) in hears.iter().filter(|h| h.0 == step) {
            send(&mut lp, [B, A][k], n, &[fight[k]]);
        }
        let before: BTreeMap<usize, BTreeSet<CommitId>> = actors.iter().map(|&i| (i, lp.peers[i].engine.commit_ids().into_iter().collect())).collect();
        lp.advance(1 + rng.next(500));
        match rng.next(11) {
            0..=2 => {
                // one peer passes what it holds of the story to another, whole or one commit
                let (from, to) = (actors[rng.next(4) as usize], actors[rng.next(4) as usize]);
                let held: Vec<CommitId> = made.iter().filter(|c| lp.peers[from].engine.core.ix.commits.contains_key(c)).copied().collect();
                if from != to && !held.is_empty() {
                    let ids = if rng.next(3) == 0 { vec![held[rng.next(held.len() as u64) as usize]] } else { held };
                    send(&mut lp, from, to, &ids);
                }
            }
            3 | 4 => {
                let (n, x) = ([BOB, CAROL][rng.next(2) as usize], [y, y2][rng.next(2) as usize]);
                lp.role_duties(n).unwrap();
                let mut m = Mutation::new();
                m.set(x, &Ak::new(REG).unwrap(), &Value::Int(rng.next(1000) as i64)).unwrap();
                if let Ok(Some(c)) = lp.peers[n].commit(m) {
                    let h = lp.peers[n].engine.header(&c).unwrap();
                    if let (Some(p), Some(w)) = (removed_at(&lp, n, t, &ps), h.epoch_of(&x)) {
                        let k = (w.root(&x), Role::Read, w.epoch);
                        let held = lp.peers[n].engine.get_typed(&k.0, &ct::SECRETS).unwrap().unwrap_or_default();
                        let boxes = at_epoch(&held, &k);
                        // its epoch reaches t where the writer holds a box to t there: one boxing
                        // t nowhere is shared, whatever role t holds, as is one from before the
                        // fight boxing t only at keysets from before it. A writer not holding
                        // the fight is the race (What leaks or stays open)
                        let knows = fight.iter().all(|c| lp.peers[n].engine.core.ix.commits.contains_key(c));
                        let to_t: Vec<Vec<osis_crypto::Epoch>> = boxes.iter().filter(|((_, bk), _)| bk.holder.0 == t).map(|(_, b)| osis_keys::box_keysets(b)).collect();
                        let sided = !shared.contains(&k) || to_t.iter().flatten().any(|j| !shared.contains(&(t, Role::Read, *j)));
                        if knows && sided && !to_t.is_empty() {
                            let seen = forced.iter().map(|f| f.0).filter(|c| lp.peers[n].engine.core.ix.commits.contains_key(c)).collect();
                            writes.push((k, p, boxes, seen));
                        }
                    }
                }
            }
            5 => {
                // Bob, t's mint admin and valid on both sides, also rotates t: on a side, its
                // keyset carries that side's removal, and is valid but not taken in on the other
                let (n, x) = [(BOB, y), (BOB, y2), (BOB, t), (CAROL, y), (CAROL, y2)][rng.next(5) as usize];
                let _ = lp.peers[n].engine.rotate_leaving_out(&x, &[Role::Read], &[]);
            }
            6 => {
                lp.role_duties(actors[rng.next(4) as usize]).unwrap();
            }
            7 => {
                // a grant of t on y2, made on whatever side its granter reads
                let n = [BOB, CAROL][rng.next(2) as usize];
                if !lp.peers[n].engine.roster(&y2).contains_key(&t) {
                    let before: BTreeSet<CommitId> = lp.peers[n].engine.commit_ids().into_iter().collect();
                    lp.peers[n].engine.grant(&y2, &t, &grant(Role::Read)).unwrap();
                    grants_y2.extend(new_at(&lp, n, &before).into_iter().filter(|c| lp.peers[n].engine.header(c).is_some_and(|h| h.aspects.iter().any(|a| a.tid == y2 && a.ak.as_str() == "roles.0"))));
                    tally.y2_grants += 1;
                }
            }
            8 | 9 if !forcible(&lp).is_empty() => {
                // Bob or Carol, reading a side, boxes t at the newest keyset of t it takes in
                // into an epoch of y or y2 whose secret it holds and does not take in (another
                // side's), as a hostile admin may: where that epoch is taken in, the box is at a
                // waiting keyset. Not into one it takes in: that it may hand to anyone of its
                // own side, as any holder of a secret may
                let can = forcible(&lp);
                let (n, x, e, k) = can[rng.next(can.len() as u64) as usize];
                if let Some(kem) = lp.peers[n].engine.keyset_kem(&t, Role::Read, &k).unwrap()
                    && let Some(f) = force_box(&mut lp, n, x, t, &e, (k, kem))
                {
                    forced.push(f);
                    tally.forced += 1;
                }
            }
            8 => {
                let (n, k, trust) = ([BOB, CAROL][rng.next(2) as usize], rng.next(64), rng.next(2) == 0);
                lp.peers[n].engine.choose_listed(k, trust);
            }
            _ => {
                // a or b signs a lowering of the other's grant on t stamped while it only read t:
                // no pass applies it
                let (p, other) = [(A, B), (B, A)][rng.next(2) as usize];
                let mut m = Mutation::new();
                lp.peers[p].engine.run(|tx| crate::flows::grants::removal(tx, &mut m, t, ps[other])).unwrap();
                m.frontier(osis_perm::Frontier::new(Vec::<CommitId>::new()));
                m.ts = Some(Ts::make(Time(T0.0 + 1_000 + rng.next(8_000)), 0).unwrap());
                m.unchecked();
                lp.peers[p].engine.core.skip_writer_rules = true;
                if let Ok(Some(c)) = lp.peers[p].commit(m) {
                    junk.insert(c);
                    tally.junk += 1;
                }
                lp.peers[p].engine.core.skip_writer_rules = false;
            }
        }
        for &i in &actors {
            made.extend(new_at(&lp, i, &before[&i]));
        }
        made.sort();
        made.dedup();
    }
    tally.sided_writes = writes.len();

    // no cross-side keys: from every box any peer holds, with what its own node holds
    let things = [t, y, y2];
    let mut states: Vec<(Tid, ct::Secrets)> = Vec::new();
    let mut secrets = BTreeMap::new();
    for p in &mut lp.peers {
        for x in things {
            if let Some(s) = p.engine.get_typed(&x, &ct::SECRETS).unwrap() {
                states.push((x, s));
            }
        }
        secrets.extend(held_secrets(&*p, &things));
    }
    // a box at the write's epoch that had not reached the writer does not stop its write
    // (notes/forks-principle.md, What leaks or stays open: Races), and a box forced in hands
    // its epoch and that epoch's history to the holder it names: left out, unless the writer
    // held it
    for (k, p, seen, seen_forced) in &writes {
        let unseen: Vec<(Tid, u8, ct::BoxKey, ct::SecretBox)> = forced.iter().filter(|f| !seen_forced.contains(&f.0)).flat_map(|f| f.2.iter().map(|((fd, bk), b)| (f.1, *fd, bk.clone(), b.clone()))).collect();
        let states: Vec<(Tid, ct::Secrets)> = states
            .iter()
            .map(|(x, st)| {
                let mut st = st.clone();
                for (f, m) in [(0, &mut st.boxes), (2, &mut st.readers)] {
                    m.retain(|bk, b| !unseen.iter().any(|u| u.0 == *x && u.1 == f && u.2 == *bk && u.3 == *b) && (*x != k.0 || osis_keys::aspects::from_schema(&bk.epoch).ok() != Some(k.2) || seen.get(&(f, bk.clone())) == Some(b)));
                }
                (*x, st)
            })
            .collect();
        // what the party holds of t, and the epochs from before the fight: what it holds of y
        // and y2 since is opened here, so a box left out above gives it nothing
        let known: BTreeSet<Key> = held_by(&lp, *p, &things).into_iter().filter(|x| x.0 == t || shared.contains(x)).collect();
        let opened = opens_by(&lp, &states, &secrets, ps[*p], known, &BTreeSet::new());
        if opened.contains_key(k) {
            // the way it came, step by step
            let mut way = Vec::new();
            let mut race = false;
            let mut at = *k;
            while let Some(v) = opened.get(&at) {
                way.push(format!("{at:?} by {v:?}"));
                match v {
                    super::tests::Via::History(h) => at = *h,
                    super::tests::Via::Box(_, r, _, holder, ks) if *holder != ps[*p] => {
                        // a keyset of t made since the fight knowing neither removal: main's race
                        // of a keyset made without knowing a removal (What leaks or stays open)
                        race |= *holder == t && ks.iter().any(|e| !shared.contains(&(t, *r, *e)) && unknowing(&lp, t, *r, e, &fight));
                        match ks.first() {
                            Some(e) => at = (*holder, *r, *e),
                            None => break,
                        }
                    }
                    _ => break,
                }
            }
            assert!(race, "seed {seed}: the party removed on a side ({p}) opens {k:?}, a write's epoch made there:\n{}", way.join("\n"));
        }
    }
    // a grant gives its role wherever held, whichever side made it
    for n in [BOB, CAROL] {
        if grants_y2.iter().any(|c| lp.peers[n].engine.core.ix.commits.contains_key(c)) {
            assert!(lp.peers[n].engine.roster(&y2).contains_key(&t), "seed {seed}: peer {n} holds a grant of t on y2 and reads t holding nothing there");
        }
    }

    // observers: the fight first, a side taken, then the rest in their own orders
    let author = |lp: &LocalPeer, c: &CommitId| actors.into_iter().find(|&i| lp.peers[i].engine.core.ix.commits.contains_key(c)).unwrap();
    let side_a = rng.next(2) == 0;
    for o in OBSERVERS {
        for c in &fight {
            let from = author(&lp, c);
            send(&mut lp, from, o, &[*c]);
        }
        lp.peers[o].engine.choose_every(!side_a);
    }
    let rest: Vec<CommitId> = made.iter().filter(|c| !fight.contains(c)).copied().collect();
    let shuffled = |rng: &mut Rng, mut v: Vec<CommitId>| {
        for i in (1..v.len()).rev() {
            v.swap(i, rng.next(i as u64 + 1) as usize);
        }
        v
    };
    let (o1, o2, o3) = (OBSERVERS[0], OBSERVERS[1], OBSERVERS[2]);
    let order = shuffled(&mut rng, rest.clone());
    deliver(&mut lp, o1, &order, &author);
    let order = shuffled(&mut rng, rest.iter().filter(|c| !junk.contains(c)).copied().collect());
    deliver(&mut lp, o2, &order, &author);
    // what o1 excludes whole it holds as waiting, not applied: o3 never takes it
    let applied: Vec<CommitId> = rest.iter().filter(|c| lp.peers[o1].engine.core.ix.commits.contains_key(c)).copied().collect();
    let order = shuffled(&mut rng, applied);
    deliver(&mut lp, o3, &order, &author);
    let r1 = reading(&mut lp, o1, &things);
    alike(seed, "observers on one side holding one set (but junk)", &r1, &reading(&mut lp, o2, &things));
    alike(seed, "letting go of what is excluded", &r1, &reading(&mut lp, o3, &things));
    // switching: o1 takes either side of the fight, again and again, and reads as itself
    // opened afresh on that side (a fresh open judges every held part from its trust set)
    for k in 0..3 {
        side_with(&mut lp, o1, fight[rng.next(2) as usize]);
        let mut fresh = lp.peers[o1].fork(seed ^ k).unwrap();
        fresh.reexamine().unwrap();
        alike(seed, &format!("switch {k}: switched and opened afresh"), &reading(&mut lp, o1, &things), &reading_of(&mut fresh.engine, &things));
        tally.switched += usize::from(removed_at(&lp, o1, t, &ps) != removed_at(&lp, o2, t, &ps));
    }
    tally
}

/// The world past the fight, b's removal of a stamped later: Bob holds it first (b's side), and
/// a's removal of b after it where `both`; Carol holds a's first (a's side), then b's. Returns
/// also the fight: (b's removal, a's).
fn sided(both: bool) -> (LocalPeer, Tid, Tid, Tid, Vec<Tid>, (CommitId, CommitId)) {
    let (lp, t, y, y2, ps) = world();
    sided_from(lp, t, y, y2, ps, both)
}

fn sided_from(mut lp: LocalPeer, t: Tid, y: Tid, y2: Tid, ps: Vec<Tid>, both: bool) -> (LocalPeer, Tid, Tid, Tid, Vec<Tid>, (CommitId, CommitId)) {
    lp.peers[B].clock.advance(5_000);
    let mut fight = Vec::new();
    for (p, other) in [(B, A), (A, B)] {
        fight.extend(lp.peers[p].engine.lower(&t, &Lowering { holder: ps[other], new: None, retain: None }).unwrap().commits);
    }
    let (w, r) = (fight[0], fight[1]);
    send(&mut lp, B, BOB, &[w]);
    if both {
        send(&mut lp, A, BOB, &[r]);
    }
    send(&mut lp, A, CAROL, &[r]);
    send(&mut lp, B, CAROL, &[w]);
    assert_eq!(removed_at(&lp, CAROL, t, &ps), Some(B), "Carol on a's side");
    assert_eq!(removed_at(&lp, BOB, t, &ps), Some(A), "Bob on b's side");
    (lp, t, y, y2, ps, (w, r))
}

// spec/validity.md §5.4 Exclusion (Taken in); spec/keys.md §12 Taken in for keys; notes/
// forks-principle.md, Roles and keys: a grant made on one side gives its role on the other
// and no keys. Bob holds b's removal of a first (b's side) and grants t read on y2, boxing t at
// the keyset b's removal rotated t to. Carol holds a's removal first: there b was removed
// before it, so that keyset is held invalid, and it carries b's removal, which her reading
// defeats. She reads t holding read on y2 and seals t nothing for it. Fails where a keyset held
// invalid is taken in whatever it names: Carol seals t at her side's keyset, and her next
// rotation's history hands a what Bob's side wrote under y2.
#[test]
fn a_grant_made_on_one_side_gives_no_keys_on_the_other() {
    let (mut lp, t, _, y2, _, _) = sided(true);
    let g = lp.peers[BOB].engine.grant(&y2, &t, &grant(Role::Read)).unwrap().commits;
    send(&mut lp, BOB, CAROL, &g);
    let k = lp.peers[BOB].engine.core.keysets_of(&t).filter(|k| k.0 == Role::Read).max_by_key(|k| k.1.n()).unwrap().1;
    assert!(lp.peers[CAROL].engine.core.keyset_invalid(&t, Role::Read, &k), "the keyset Bob boxes t at is held invalid at Carol");
    assert!(lp.peers[CAROL].engine.roster(&y2).contains_key(&t), "the role stands at Carol");
    let cap = lp.peers[CAROL].engine.run(|tx| Ok(super::members::seal_role(tx.core, &y2, &t, Role::Read))).unwrap();
    assert_eq!(cap, None, "Carol seals t nothing on the strength of Bob's grant");
}

// spec/keys.md §12 Taken in for keys (each grant its path runs through); notes/forks-principle.md,
// Roles and keys: a grant across sides gives its role and no keys, however many grants removed.
// t reads y from before the fight. Bob (b's side) raises t to admin on y. At a's side that role
// stands with no keys beyond t's read, and a, t's admin there, grants z (a fresh actor of a's)
// read on y through t. Carol (a's side) seals z nothing: its path runs through Bob's raise, which
// she takes in for its role alone. Fails with a grant taken in for keys whatever its path: Carol
// seals z read, and her re-seal hands y's history to a party whose role rests on a grant made on
// the other side.
#[test]
fn a_grant_through_a_grant_across_sides_gives_no_keys() {
    let (mut lp, t, y, _, ps, _) = sided(true);
    lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap();
    // every peer holds all of it: each keeps its side (a its own removal of b)
    lp.sync_all().unwrap();
    assert_eq!(removed_at(&lp, CAROL, t, &ps), Some(B), "Carol still on a's side");
    assert_eq!(lp.peers[CAROL].engine.run(|tx| Ok(super::members::seal_role(tx.core, &y, &t, Role::Admin))).unwrap(), Some(Role::Read), "t sealed at its read alone at Carol");
    let z = {
        let e = &mut lp.peers[A].engine;
        let mut m = Mutation::new();
        let z = e.new_actor_in(&mut m, ps[A]);
        e.commit(m).unwrap().unwrap();
        z
    };
    let zg = lp.peers[A].engine.grant(&y, &z, &grant(Role::Read)).unwrap().commits;
    let c = grant_commit(&lp, A, y, &zg);
    let h = lp.peers[A].engine.header(&c).unwrap();
    assert!(matches!(&h.path, osis_commit::Paths::One(p) if p.things.contains(&t)), "a grants through t: {:?}", h.path);
    send(&mut lp, A, CAROL, &zg);
    assert!(lp.peers[CAROL].engine.roster(&y).contains_key(&z), "the role stands at Carol");
    let cap = lp.peers[CAROL].engine.run(|tx| Ok(super::members::seal_role(tx.core, &y, &z, Role::Read))).unwrap();
    assert_eq!(cap, None, "Carol seals z nothing: its path runs through a grant across sides");
}

// spec/keys.md §12 Taken in for keys (each grant its path runs through, as it stood when the
// write applied): no fight. Carol, y's admin, rewrites her own grant (a timed admin, a
// self-removal that lowers), then grants z read on y. Bob seals z read: z's grant rests on
// Carol's self-write, and that on Bob's grant of her before it. Fails with a hop judged by the
// holder's newest write: Carol's self-write rests on itself.
#[test]
fn a_grant_after_its_granter_rewrote_its_own_grant_gives_keys() {
    let (mut lp, _, y, _, ps) = world();
    let timed = ct::Grant { until: Some(Time(4_000_000_000_000)), ..grant(Role::Admin) };
    lp.peers[CAROL].engine.grant(&y, &ps[CAROL], &timed).unwrap();
    let z = {
        let e = &mut lp.peers[CAROL].engine;
        let mut m = Mutation::new();
        let z = e.new_actor_in(&mut m, ps[CAROL]);
        e.commit(m).unwrap().unwrap();
        z
    };
    lp.peers[CAROL].engine.grant(&y, &z, &grant(Role::Read)).unwrap();
    lp.sync_all().unwrap();
    assert!(lp.peers[BOB].engine.roster(&y).contains_key(&z), "the role stands at Bob");
    let cap = lp.peers[BOB].engine.run(|tx| Ok(super::members::seal_role(tx.core, &y, &z, Role::Read))).unwrap();
    assert_eq!(cap, Some(Role::Read), "Bob seals z read");
}

// spec/keys.md §5 Stale (a box at a keyset whose body is held and waits); notes/forks-principle.md,
// What leaks or stays open (Forced rotations): Bob, t's mint admin and valid on both sides,
// holds b's removal first and rotates t, his keyset carrying it. Carol holds a's removal first
// and rotates y; Bob, holding that epoch's secret as y's admin, boxes t at his keyset into it.
// At Carol his keyset is valid and waits, so the box is stale and she writes under that epoch no
// more. Fails with a box at a waiting keyset read as fresh: Carol writes under it, and b, in
// Bob's keyset, reads what she writes on a's side.
#[test]
fn a_box_at_the_other_sides_keyset_makes_its_epoch_stale() {
    let (mut lp, t, y, _, _, _) = sided(true);
    let bobs_t = lp.peers[BOB].engine.rotate_leaving_out(&t, &[Role::Read], &[]).unwrap().unwrap();
    let carols_y = lp.peers[CAROL].engine.rotate_leaving_out(&y, &[Role::Read], &[]).unwrap().unwrap();
    send(&mut lp, BOB, CAROL, &[bobs_t]);
    send(&mut lp, CAROL, BOB, &[carols_y]);
    let e = lp.peers[CAROL].engine.epochs(&y).unwrap().read.newest_held().unwrap().0;
    assert!(lp.peers[CAROL].engine.epochs(&y).unwrap().read.is_established(&e));
    let k = lp.peers[BOB].engine.core.keysets_of(&t).filter(|k| k.0 == Role::Read).max_by_key(|k| k.1.n()).unwrap().1;
    let c = &lp.peers[CAROL].engine.core;
    assert!(c.keyset(&t, Role::Read, &k).is_none() && c.ix.keysets.contains_key(&(t, Role::Read, k)), "Bob's keyset of t is valid and waits at Carol");
    let kem = lp.peers[BOB].engine.keyset_kem(&t, Role::Read, &k).unwrap().unwrap();
    let forced = force_box(&mut lp, BOB, y, t, &e, (k, kem)).unwrap();
    send(&mut lp, BOB, CAROL, &[forced.0]);
    assert!(super::tests::blocked_at(&mut lp, CAROL, y).contains(&Role::Read), "the box at Bob's keyset makes Carol's epoch stale");
}

// spec/keys.md §1 (the rotation commit of an epoch: its record, live or removed), §10 (rotator
// departure); notes/forks-principle.md: a keyset another side's rotation removed still names its
// rotator at a node keying from snapshots. Bob (valid on both sides) makes peer 4 an admin of t;
// 4, holding neither removal, rotates t's read (kP); Bob, holding b's removal first, rotates t, his keyset listing kP: at a's
// side that keyset waits, so kP stays current there though its record is removed. a snapshots
// t's `keys.0` and `secrets.0`; observer 5, on a's side, keys from them without 4's rotation and
// finds kP's rotation commit and rotator, taking kP in only once it holds that commit (spec/keys.md
// §9: an epoch is judged by its rotation commit alone); once Bob removes 4, it sees 4's rotator
// departure.
#[test]
fn a_rotator_seen_from_a_snapshot_past_another_sides_removal() {
    let (mut lp, t, _, _, ps, (w, r)) = sided(true);
    let (p, o) = (OBSERVERS[0], OBSERVERS[1]);
    let pg = lp.peers[BOB].engine.grant(&t, &ps[p], &grant(Role::Admin)).unwrap().commits;
    send(&mut lp, BOB, p, &pg);
    lp.advance(1_000);
    let p_rot = lp.peers[p].engine.rotate_leaving_out(&t, &[Role::Read], &[]).unwrap().unwrap();
    let kp = lp.peers[p].engine.epochs(&t).unwrap().read.newest_held().unwrap().0;
    send(&mut lp, p, BOB, &[p_rot]);
    lp.advance(1_000);
    let bobs = lp.peers[BOB].engine.rotate_leaving_out(&t, &[Role::Read], &[]).unwrap().unwrap();
    send(&mut lp, BOB, A, &pg);
    send(&mut lp, p, A, &[p_rot]);
    send(&mut lp, BOB, A, &[bobs]);
    let k: ct::Keys = lp.peers[A].engine.get_typed(&t, &ct::KEYS).unwrap().unwrap();
    assert!(!k.read.contains_key(&osis_keys::aspects::to_schema(&kp)), "Bob's rotation removed kP's entry at a");
    assert!(lp.peers[A].engine.epochs(&t).unwrap().read.is_current(&kp), "kP current at a, Bob's keyset waiting there");
    let snaps: Vec<CommitId> = ["keys.0", "secrets.0"].iter().map(|ak| lp.peers[A].engine.snapshot(&t, &Ak::new(*ak).unwrap()).unwrap().unwrap()).collect();
    send(&mut lp, A, o, &[r]);
    send(&mut lp, B, o, &[w]);
    send(&mut lp, BOB, o, &pg);
    send(&mut lp, BOB, o, &[bobs]);
    send(&mut lp, A, o, &snaps);
    let e = &lp.peers[o].engine;
    assert!(!e.core.ix.commits.contains_key(&p_rot), "5 lacks 4's rotation");
    assert_eq!(removed_at(&lp, o, t, &ps), Some(B), "5 on a's side");
    let e = &lp.peers[o].engine;
    assert_eq!(e.core.ix.epoch_intro.get(&(t, Role::Read, kp)).map(|i| i.commit).zip(e.core.rotator(&t, Role::Read, &kp)), Some((p_rot, ps[p])), "kP's rotation commit and rotator, from its removed record");
    assert!(!e.epochs(&t).unwrap().read.is_established(&kp), "kP not established at 5 without its rotation commit");
    send(&mut lp, p, o, &[p_rot]);
    assert!(lp.peers[o].engine.epochs(&t).unwrap().read.is_current(&kp), "kP current at 5");
    let before = lp.commit_ids(BOB);
    lp.peers[BOB].engine.lower(&t, &Lowering { holder: ps[p], new: None, retain: None }).unwrap();
    let rm: Vec<CommitId> = lp.commit_ids(BOB).difference(&before).copied().collect();
    send(&mut lp, BOB, o, &rm);
    let deps = lp.peers[o].engine.departures(&t).unwrap();
    assert!(deps.iter().any(|d| d.holder == ps[p] && d.grant.is_none()), "5 sees 4's rotator departure: {deps:?}");
}

/// The read keysets of `x` peer `i` holds a valid body of.
fn read_keysets(lp: &LocalPeer, i: usize, x: Tid) -> BTreeSet<osis_crypto::Epoch> {
    lp.peers[i].engine.core.keysets_noted(&x).filter(|k| k.0 == Role::Read).map(|k| k.1).collect()
}

/// The commit of `ids` granting on `x` (its `roles.0` part).
fn grant_commit(lp: &LocalPeer, i: usize, x: Tid, ids: &[CommitId]) -> CommitId {
    *ids.iter().find(|c| lp.peers[i].engine.header(c).is_some_and(|h| h.aspects.iter().any(|a| a.tid == x && a.ak.as_str() == "roles.0"))).unwrap()
}

// spec/keys.md §12 Seal, §5 Stale (a box put later); notes/forks-principle.md, A box put later:
// Bob, holding the fight on b's side, grants t read on y2. A box at y2's epoch from before the
// fight naming his keyset of t, which carries b's removal, would be stale, so the grant rotates
// y2's read in its own commit and boxes t there; at Carol that epoch names the lowering she
// defeats, and waits. Fails with Seal giving the late box: the grant boxes t into the epoch from
// before the fight, which Carol takes in, and her side's history hands on what Bob writes there.
#[test]
fn a_grant_holding_the_fight_rotates_in_its_commit() {
    let (mut lp, t, _, y2, _, _) = sided(true);
    let before = read_keysets(&lp, BOB, y2);
    let ids = lp.peers[BOB].engine.grant(&y2, &t, &grant(Role::Read)).unwrap().commits;
    let g = grant_commit(&lp, BOB, y2, &ids);
    let new: Vec<osis_crypto::Epoch> = read_keysets(&lp, BOB, y2).difference(&before).copied().collect();
    assert_eq!(new.len(), 1, "the grant makes one read epoch of y2");
    let e = new[0];
    assert_eq!(lp.peers[BOB].engine.core.ix.epoch_intro.get(&(y2, Role::Read, e)).map(|x| x.commit), Some(g), "in its own commit");
    let st = lp.peers[BOB].engine.get_typed(&y2, &ct::SECRETS).unwrap().unwrap();
    assert!(st.boxes.keys().any(|k| k.holder.0 == t && k.role == Role::Read && osis_keys::aspects::from_schema(&k.epoch).ok() == Some(e)), "boxing t there");
    send(&mut lp, BOB, CAROL, &ids);
    let v = lp.peers[CAROL].engine.epochs(&y2).unwrap();
    assert!(!v.read.is_established(&e), "the grant's epoch waits at Carol");
}

// spec/keys.md §5 Stale (a box put later); notes/forks-principle.md, A box put later: Bob holds
// b's removal alone, no fight, and grants t read on y2, boxing t at his keyset of t (which carries
// that removal) into y2's epoch from before the fight. Once he holds a's removal too, that box
// names a fork lowering its epoch does not, and is stale: the epoch is blocked at Bob, as at
// Carol, where his keyset is not taken in. Fails at Bob with the rule off: his keyset is held,
// taken in and listed by none.
#[test]
fn a_box_put_before_the_fight_was_held_is_stale_once_it_is() {
    let (mut lp, t, _, y2, _, (_, r)) = sided(false);
    let before = read_keysets(&lp, BOB, y2);
    let ids = lp.peers[BOB].engine.grant(&y2, &t, &grant(Role::Read)).unwrap().commits;
    assert_eq!(read_keysets(&lp, BOB, y2), before, "holding no fight, the grant rotates nothing");
    assert!(!super::tests::blocked_at(&mut lp, BOB, y2).contains(&Role::Read));
    send(&mut lp, A, BOB, &[r]);
    assert!(super::tests::blocked_at(&mut lp, BOB, y2).contains(&Role::Read), "stale at Bob once he holds the fight");
    send(&mut lp, BOB, CAROL, &ids);
    assert!(super::tests::blocked_at(&mut lp, CAROL, y2).contains(&Role::Read), "stale at Carol");
}

// spec/keys.md §11 Blocked, §12 Taken in for keys; notes/
// forks-principle.md, A box put later, Roles and keys (ForkGrant `FG_waits_churn`, `KeyHolder`):
// Bob, on b's side, grants t read on y2, rotating it; Carol, on a's side, rotates y2 without t;
// both pass their commits and do their duties and re-seals. Each side settles: Bob's epoch,
// naming b's removal, waits at Carol, and Carol, reading t a holder by Bob's grant but sealing
// it nothing (not taken in for keys there), does not count it left out with nothing recorded.
// Fails where such a holder counts: each epoch of Carol's leaves t out, so she rotates on every
// round, and Bob, finding t left out of her epochs, with her.
#[test]
fn sides_settle_with_a_grant_on_one() {
    let (mut lp, t, _, y2, _, _) = sided(true);
    let mut made = lp.peers[BOB].engine.grant(&y2, &t, &grant(Role::Read)).unwrap().commits;
    made.extend(lp.peers[CAROL].engine.rotate_leaving_out(&y2, &[Role::Read], &[]).unwrap());
    let mut counts = Vec::new();
    for _ in 0..4 {
        for (from, to) in [(BOB, CAROL), (CAROL, BOB)] {
            let held: Vec<CommitId> = made.iter().copied().filter(|c| lp.peers[from].engine.core.ix.commits.contains_key(c)).collect();
            send(&mut lp, from, to, &held);
        }
        for n in [BOB, CAROL] {
            made.extend(lp.role_duties(n).unwrap());
            made.extend(lp.peers[n].engine.run_upkeep(&y2).unwrap().commits);
        }
        counts.push((read_keysets(&lp, BOB, y2).len(), read_keysets(&lp, CAROL, y2).len()));
    }
    assert_eq!(counts[2], counts[3], "y2's read rotations settle: {counts:?}");
}

// spec/validity.md §5.4 Exclusion: the differential above.
/// Seeds: OSIS_FORKS_START, OSIS_FORKS_SEEDS (default 0..400, a tenth at small size).
#[test]
#[ignore = "property"]
fn fork_stories_keep_sides_apart_large() {
    let range = osis_base::testenv::Seeds::from_env("OSIS_FORKS_START", "OSIS_FORKS_SEEDS", osis_base::testenv::large(0..400));
    let tallies = range.run("rotation::tests_forks::fork_stories_keep_sides_apart_large", replay, story);
    osis_base::testenv::reach_floor("stories with a write checked on a side", tallies.iter().map(|t| usize::from(t.sided_writes > 0)), 1, 2);
    osis_base::testenv::reach_floor("stories with a grant of t on y2", tallies.iter().map(|t| usize::from(t.y2_grants > 0)), 1, 4);
    osis_base::testenv::reach_floor("stories with junk", tallies.iter().map(|t| usize::from(t.junk > 0)), 1, 4);
    osis_base::testenv::reach_floor("stories with a box forced into another side's epoch", tallies.iter().map(|t| usize::from(t.forced > 0)), 1, 8);
    osis_base::testenv::reach_floor("stories switching to the other side", tallies.iter().map(|t| usize::from(t.switched > 0)), 1, 2);
}

fn replay(s: u64) -> String {
    format!("OSIS_FORKS_START={s} OSIS_FORKS_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact rotation::tests_forks::fork_stories_keep_sides_apart_large")
}

// spec/validity.md §5.2 A side is an answer, §5.4 Exclusion; spec/commits.md §4 Judged
// again: Bob, on b's side, grants t read on y2 (rotating it: its epoch names b's removal)
// and writes y2 under that epoch. Switching to a's side excludes the epoch, so his own write,
// applied, waits; switching back takes it in again. Fails where a choice takes in nothing (the
// write stays pending back on b's side).
#[test]
fn a_write_waits_on_the_side_excluding_its_epoch_and_returns_on_switching_back() {
    let (mut lp, t, _, y2, ps, (w, r)) = sided(true);
    lp.peers[BOB].engine.grant(&y2, &t, &grant(Role::Read)).unwrap();
    let mut m = Mutation::new();
    m.set(y2, &Ak::new(REG).unwrap(), &Value::Int(7)).unwrap();
    let c = lp.peers[BOB].commit(m).unwrap().unwrap();
    let read = |lp: &mut LocalPeer| (lp.peers[BOB].engine.get(&y2, &Ak::new(REG).unwrap()).unwrap(), lp.peers[BOB].engine.pending().iter().any(|p| p.0 == c));
    assert_eq!(read(&mut lp), (Some(Value::Int(7)), false));
    side_with(&mut lp, BOB, r);
    assert_eq!(removed_at(&lp, BOB, t, &ps), Some(B), "Bob on a's side");
    assert_eq!(read(&mut lp), (Some(Value::Int(0)), true), "his write waits there");
    side_with(&mut lp, BOB, w);
    assert_eq!(removed_at(&lp, BOB, t, &ps), Some(A), "Bob back on b's side");
    assert_eq!(read(&mut lp), (Some(Value::Int(7)), false), "his write joins again");
}

// notes/forks-principle.md, The store (a trial switch per side): `Engine::trial_sides` reads the node
// as the other side reads it and leaves nothing of it. Bob, on b's side, holds his write under
// the epoch b's side made; inside a trial of a's side it waits, and after it the write is
// applied, the side recorded as before, and an open and a rebuild equal the node (the index
// check). Fails where the trial is a choice not undone, or undoes the store but not the indexes.
#[test]
fn a_trial_switch_reads_the_other_side_and_leaves_nothing() {
    let (mut lp, t, _, y2, ps, (w, _)) = sided(true);
    lp.peers[BOB].engine.grant(&y2, &t, &grant(Role::Read)).unwrap();
    let mut m = Mutation::new();
    m.set(y2, &Ak::new(REG).unwrap(), &Value::Int(7)).unwrap();
    let c = lp.peers[BOB].commit(m).unwrap().unwrap();
    let e = &mut lp.peers[BOB].engine;
    let (op, holder) = e.dispute_of(w).unwrap();
    let before = (e.side_of(w), e.roster(&t));
    let a = ps[A];
    let inside = e.trial_sides(&[(osis_perm::WriteId(w, op), holder, false)], |tx| (tx.core.ix.pending.contains_key(&c), tx.core.roster_of(&t).contains_key(&a))).unwrap();
    assert_eq!(inside, (true, true), "on a's side: the write waits and a stands");
    assert_eq!((e.side_of(w), e.roster(&t)), before, "the side and roster as before");
    assert!(!e.core.ix.pending.contains_key(&c));
    assert_eq!(e.get(&y2, &Ak::new(REG).unwrap()).unwrap(), Some(Value::Int(7)));
    e.check_index();
}

// spec/keys.md §9 Established; notes/forks-principle.md, Roles and keys, Through the role: a
// grant across sides gives its role and no keys, so nothing done through that role gives keys
// either. Bob (b's side) raises t to admin on y. At a's side t holds y's keys at read alone; a,
// t's member there, rotates y's write role through the raise (a hand-made rotation: a's own node
// counts the role at read alone), holding the new epoch's secret as its rotator. Carol takes no
// such epoch in. Fails with the path not read for Established: Carol takes it in and writes
// under it, write keys by a grant made on the other side.
#[test]
fn a_rotation_through_a_grant_across_sides_gives_no_keys() {
    let (mut lp, t, y, _, ps, _) = sided(true);
    lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap();
    lp.sync_all().unwrap();
    assert_eq!(removed_at(&lp, CAROL, t, &ps), Some(B), "Carol on a's side");
    let c = lp.peers[A].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    send(&mut lp, A, CAROL, &[c]);
    let made: Vec<_> = held_by(&lp, A, &[y]).into_iter().filter(|k| k.1 == Role::Write).collect();
    assert!(!made.is_empty(), "a holds the write epoch it made");
    let v = lp.peers[CAROL].engine.epochs(&y).unwrap();
    assert!(made.iter().all(|k| !v.write.is_established(&k.2)), "Carol takes in no write epoch a made through Bob's raise");
    // a held no write secret of y: Carol adds none to the epoch's history
    let adds = lp.peers[CAROL].engine.run_upkeep(&y).unwrap().commits;
    send(&mut lp, CAROL, A, &adds);
    let now: Vec<_> = held_by(&lp, A, &[y]).into_iter().filter(|k| k.1 == Role::Write).collect();
    assert_eq!(now, made, "a gains no earlier write epoch of y");
}

// spec/keys.md §2 Who rotates, §9 Established: a rotation states a path over the grants as taken
// in for keys. Bob (b's side) raises t to admin on y; Carol (a's side) grants a write on y. a
// reaches y at admin through t (taken in at read alone at a's side) and at write by its own
// grant, and rotates y's write role by its own grant: its epoch is established at its own node.
// Fails with the path stated for a's full role: it runs through Bob's raise, and the epoch waits
// at a itself.
#[test]
fn a_rotation_states_a_path_taken_in_for_keys() {
    let (mut lp, t, y, _, ps, _) = sided(true);
    lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap();
    lp.peers[CAROL].engine.grant(&y, &ps[A], &grant(Role::Write)).unwrap();
    lp.sync_all().unwrap();
    assert_eq!(removed_at(&lp, A, t, &ps), Some(B), "a on its own side");
    let before = held_by(&lp, A, &[y]);
    let c = lp.peers[A].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    let h = lp.peers[A].engine.header(&c).unwrap();
    assert!(matches!(&h.path, osis_commit::Paths::One(p) if !p.things.contains(&t)), "a rotates by its own grant: {:?}", h.path);
    let made: Vec<_> = held_by(&lp, A, &[y]).difference(&before).filter(|k| k.1 == Role::Write).copied().collect();
    let v = lp.peers[A].engine.epochs(&y).unwrap();
    assert!(!made.is_empty() && made.iter().all(|k| v.write.is_established(&k.2)), "its epoch is established at a");
}

// spec/keys.md §2 Who rotates; notes/forks-principle.md, Roles and keys, Through the role: a
// counts a grant for rotating at most at what it is taken in for keys at. Bob (b's side) raises
// t to admin on y; at a's side t holds y's keys at read alone, so a's node may rotate nothing of
// y, and its upkeep of y rotates nothing. Fails with the role counted whole: a may rotate all
// four roles, and each rotation it makes waits.
#[test]
fn a_grant_across_sides_counts_for_rotating_at_its_keys() {
    let (mut lp, t, y, _, _, _) = sided(true);
    lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap();
    lp.sync_all().unwrap();
    let me = lp.peers[A].engine.core.tid();
    assert!(super::departures::may_rotate(&lp.peers[A].engine.core, &me, &y).is_empty(), "a may rotate nothing of y");
    let keysets = |lp: &LocalPeer| lp.peers[A].engine.core.keysets_noted(&y).count();
    let before = keysets(&lp);
    lp.peers[A].engine.run_upkeep(&y).unwrap();
    assert_eq!(keysets(&lp), before, "a's upkeep rotates nothing of y");
}

// spec/keys.md §2 Who rotates, §9 Established: a rotation rests on its path at the role rotating
// needs. t writes y from before the fight; Bob (b's side) raises it to admin. At a's side t is
// sealed at write, so a may rotate y's write role through t, and its epoch is established at a
// and Carol. Fails with the path read at each grant's full role: a's own epoch waits, and every
// upkeep of y at a rotates again.
#[test]
fn a_grant_raised_across_sides_rotates_at_its_keys() {
    let (mut lp, t, y, y2, ps) = world();
    lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Write)).unwrap();
    lp.sync_all().unwrap();
    lp.advance(1_000);
    let (mut lp, t, y, _, ps, _) = sided_from(lp, t, y, y2, ps, true);
    lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap();
    lp.sync_all().unwrap();
    assert_eq!(removed_at(&lp, A, t, &ps), Some(B), "a on its own side");
    let before = held_by(&lp, A, &[y]);
    let c = lp.peers[A].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    let h = lp.peers[A].engine.header(&c).unwrap();
    assert!(matches!(&h.path, osis_commit::Paths::One(p) if p.things.contains(&t)), "a rotates through t: {:?}", h.path);
    send(&mut lp, A, CAROL, &[c]);
    let made: Vec<_> = held_by(&lp, A, &[y]).difference(&before).filter(|k| k.1 == Role::Write).copied().collect();
    assert!(!made.is_empty());
    for i in [A, CAROL] {
        let v = lp.peers[i].engine.epochs(&y).unwrap();
        assert!(made.iter().all(|k| v.write.is_established(&k.2)), "its epoch is established at {i}");
    }
    let keysets = |lp: &LocalPeer| lp.peers[A].engine.core.keysets_noted(&y).count();
    lp.peers[A].engine.run_upkeep(&y).unwrap();
    let settled = keysets(&lp);
    lp.peers[A].engine.run_upkeep(&y).unwrap();
    assert_eq!(keysets(&lp), settled, "a's upkeep of y settles");
}

// spec/keys.md §9 Established (an epoch judged by its rotation commit alone); notes/
// forks-principle.md, Roles and keys, Through the role: Bob (b's side) raises t to admin on y; a,
// t's member at a's side, rotates y's write role through the raise (its epoch waits at a and
// Carol), then, hostile, snapshots y's `keys.0` and `secrets.0` keying it. Observer 4, on a's
// side, keys y from the snapshots without the rotation commit and takes no such epoch in. Fails
// with an epoch established from a snapshot, its writer trusted, where its rotation commit is not
// held.
#[test]
fn a_snapshot_through_a_grant_across_sides_keys_nothing() {
    let (mut lp, t, y, _, ps, (w, r)) = sided(true);
    let o = OBSERVERS[0];
    let raise = lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap().commits;
    for p in [A, CAROL] {
        send(&mut lp, BOB, p, &raise);
    }
    let c = lp.peers[A].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    let made: Vec<_> = held_by(&lp, A, &[y]).into_iter().filter(|k| k.1 == Role::Write).map(|k| k.2).collect();
    assert!(!made.is_empty(), "a holds the write epoch it made");
    lp.peers[A].engine.core.vouch_all = true;
    let snaps: Vec<CommitId> = ["keys.0", "secrets.0"].iter().map(|ak| lp.peers[A].engine.snapshot(&y, &Ak::new(*ak).unwrap()).unwrap().unwrap()).collect();
    send(&mut lp, A, o, &[r]);
    send(&mut lp, B, o, &[w]);
    send(&mut lp, BOB, o, &raise);
    send(&mut lp, A, o, &snaps);
    assert_eq!(removed_at(&lp, o, t, &ps), Some(B), "4 on a's side");
    assert!(!lp.peers[o].engine.core.ix.commits.contains_key(&c), "4 lacks a's rotation");
    assert!(lp.peers[o].engine.core.ix.epoch_intro.get(&(y, Role::Write, made[0])).is_some(), "4 holds the epoch's record, from the snapshot");
    let v = lp.peers[o].engine.epochs(&y).unwrap();
    assert!(made.iter().all(|e| !v.write.is_established(e)), "4 takes in no write epoch a made through Bob's raise");
}

// spec/keys.md §1 (an epoch's rotation commit: the earliest held commit whose own body writes its
// record) and §9 Established: as a_snapshot_through_a_grant_across_sides_keys_nothing, but a's
// `keys.0` snapshot names a write of Bob's on y, which 4 holds and whose path rests, as the
// commit writing its epoch's record. 4 takes no such epoch in. Fails with the rotation commit read
// off the earliest record's dot: 4 judges Bob's write and takes a's epoch in.
#[test]
fn a_snapshot_dot_names_no_rotation_commit() {
    let (mut lp, t, y, _, ps, (w, r)) = sided(true);
    let o = OBSERVERS[0];
    let raise = lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap().commits;
    send(&mut lp, BOB, A, &raise);
    let c = lp.peers[A].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    let made: Vec<_> = held_by(&lp, A, &[y]).into_iter().filter(|k| k.1 == Role::Write).map(|k| k.2).collect();
    assert!(!made.is_empty(), "a holds the write epoch it made");
    // an honest commit on y with no `keys.0` part (so not yet in the snapshot's tables) whose
    // path rests: Bob's write
    let mut m = Mutation::new();
    m.set(y, &Ak::new(REG).unwrap(), &Value::Int(7)).unwrap();
    let g = lp.peers[BOB].engine.commit(m).unwrap().unwrap();
    send(&mut lp, BOB, A, &[g]);
    lp.peers[A].engine.core.vouch_all = true;
    let ss = lp.peers[A].engine.snapshot(&y, &Ak::new("secrets.0").unwrap()).unwrap().unwrap();
    lp.peers[A].engine.core.snap_swap = vec![(c.0.to_vec(), g.0.to_vec())];
    let ks = lp.peers[A].engine.snapshot(&y, &Ak::new("keys.0").unwrap()).unwrap().unwrap();
    lp.peers[A].engine.core.snap_swap.clear();
    send(&mut lp, A, o, &[r]);
    send(&mut lp, B, o, &[w]);
    send(&mut lp, BOB, o, &raise);
    send(&mut lp, BOB, o, &[g]);
    send(&mut lp, A, o, &[ks, ss]);
    assert_eq!(removed_at(&lp, o, t, &ps), Some(B), "4 on a's side");
    let e = &lp.peers[o].engine;
    assert!(!e.core.ix.commits.contains_key(&c), "4 lacks a's rotation");
    assert_eq!(e.core.ix.epoch_intro.get(&(y, Role::Write, made[0])).map(|i| (i.commit, i.own)), Some((g, false)), "the snapshot's record names Bob's write, which did not write it");
    let v = e.epochs(&y).unwrap();
    assert!(made.iter().all(|e| !v.write.is_established(e)), "4 takes in no write epoch a made through Bob's raise");
}

// spec/keys.md §9 Established (an epoch judged by its rotation commit alone; issues/
// keys-epoch-judged-by-its-rotation-commit.md, model `ForkIntake` `FI_built`): a snapshot judged
// apart from its writer holds nothing up. Bob raises t to admin on y; Carol rotates y's write role
// (e0), then again (e1, listing e0). a, t's member at Carol's side, snapshots y's `keys.0` and
// `secrets.0` keying e0 as a writer whose path rests would (`vouch_all`: a writer that never held
// what makes its path not taken in at the reader). Observer 4 holds those and Carol's second
// rotation, not her first: e0 is not established (its rotation commit not held) and e1 is. Fails
// with e0 judged by the snapshot's path where its rotation commit is not held: e0 waits at 4, and
// e1, listing it, with it, for good once e0 is superseded everywhere and its rotation commit goes.
#[test]
fn an_epoch_keyed_by_a_snapshot_alone_holds_up_nothing() {
    let (mut lp, t, y, _, ps, (w, r)) = sided(true);
    let o = OBSERVERS[0];
    let raise = lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap().commits;
    for p in [A, CAROL] {
        send(&mut lp, BOB, p, &raise);
    }
    let write_epochs = |lp: &LocalPeer, i: usize| held_by(lp, i, &[y]).into_iter().filter(|k| k.1 == Role::Write).map(|k| k.2).collect::<BTreeSet<_>>();
    let before = write_epochs(&lp, CAROL);
    let c0 = lp.peers[CAROL].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    let e0: Vec<_> = write_epochs(&lp, CAROL).difference(&before).copied().collect();
    assert_eq!(e0.len(), 1, "Carol made e0");
    send(&mut lp, CAROL, A, &[c0]);
    assert!(lp.peers[A].engine.epochs(&y).unwrap().write.is_established(&e0[0]), "a takes e0 in");
    lp.peers[A].engine.core.vouch_all = true;
    let snaps: Vec<CommitId> = ["keys.0", "secrets.0"].iter().map(|ak| lp.peers[A].engine.snapshot(&y, &Ak::new(*ak).unwrap()).unwrap().unwrap()).collect();
    let before = write_epochs(&lp, CAROL);
    let c1 = lp.peers[CAROL].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    let e1: Vec<_> = write_epochs(&lp, CAROL).difference(&before).copied().collect();
    assert_eq!(e1.len(), 1, "Carol made e1");
    assert!(lp.peers[CAROL].engine.epochs(&y).unwrap().write.is_established(&e1[0]), "e1 is established at Carol");
    send(&mut lp, A, o, &[r]);
    send(&mut lp, B, o, &[w]);
    send(&mut lp, BOB, o, &raise);
    send(&mut lp, A, o, &snaps);
    send(&mut lp, CAROL, o, &[c1]);
    assert_eq!(removed_at(&lp, o, t, &ps), Some(B), "4 on a's side");
    let e = &lp.peers[o].engine;
    assert!(!e.core.ix.commits.contains_key(&c0), "4 lacks e0's rotation commit");
    let v = e.epochs(&y).unwrap();
    assert!(!v.write.is_established(&e0[0]), "e0 is not established at 4");
    assert!(v.write.is_established(&e1[0]), "e1 is established at 4");
}

// spec/keys.md §1, §9 Established: as a_snapshot_through_a_grant_across_sides_keys_nothing, but
// a re-writes its epoch's keyset and history box in a second rotation commit through the same
// raise. Observer 4 holds a `keys.0` snapshot carrying the first's record and the second, not the
// first: the second is the earliest held commit whose own body writes the record, so the epoch's
// rotation commit there, and 4 takes no such epoch in. Fails with an epoch whose rotation commit
// is not held established by a re-write unjudged.
#[test]
fn a_rewritten_epoch_through_a_grant_across_sides_keys_nothing() {
    let (mut lp, t, y, _, _, (w, r)) = sided(true);
    let o = OBSERVERS[0];
    let raise = lp.peers[BOB].engine.grant(&y, &t, &grant(Role::Admin)).unwrap().commits;
    send(&mut lp, BOB, A, &raise);
    let c = lp.peers[A].engine.rotate_leaving_out(&y, &[Role::Write], &[]).unwrap().unwrap();
    let made: Vec<_> = held_by(&lp, A, &[y]).into_iter().filter(|k| k.1 == Role::Write).map(|k| k.2).collect();
    let ks = lp.peers[A].engine.snapshot(&y, &Ak::new("keys.0").unwrap()).unwrap().unwrap();
    let h = lp.peers[A].engine.header(&c).unwrap();
    let ai = |ak: &str| h.aspects.iter().position(|a| a.tid == y && a.ak.as_str() == ak).unwrap();
    let (kai, sai) = (ai("keys.0"), ai("secrets.0"));
    let (kw, sw) = lp.peers[A].engine.run(|tx| {
        let mut d = |x| match crate::apply::held_part(tx, &c, x).unwrap() {
            Some(osis_commit::Decoded::Delta(d)) => d.fragment,
            _ => unreachable!("a holds its rotation's parts"),
        };
        Ok((crate::apply::keys::keys_write(&d(kai)), crate::apply::keys::secrets_write(&d(sai))))
    }).unwrap();
    lp.advance(10);
    let mut mu = Mutation::new();
    crate::flows::put_keysets(&mut mu, y, &kw).unwrap();
    crate::flows::put_secrets(&mut mu, y, &sw, false).unwrap();
    let again = lp.peers[A].engine.commit_hostile(mu).unwrap().unwrap();
    send(&mut lp, A, o, &[r]);
    send(&mut lp, B, o, &[w]);
    send(&mut lp, BOB, o, &raise);
    send(&mut lp, A, o, &[ks, again]);
    let e = &lp.peers[o].engine;
    assert!(!e.core.ix.commits.contains_key(&c) && e.core.ix.commits.contains_key(&again), "4 holds the re-write alone");
    assert_eq!(e.core.ix.epoch_intro.get(&(y, Role::Write, made[0])).map(|i| i.commit), Some(again), "the epoch's rotation commit is the re-write");
    let v = e.epochs(&y).unwrap();
    assert!(v.write.get(&made[0]).is_some_and(|i| i.rotations.contains_key(&again)), "the re-write counts as a rotation commit of it");
    assert!(made.iter().all(|e| !v.write.is_established(e)), "4 takes in no write epoch a made through Bob's raise");
}
