//! Holders (spec/keys.md §12 Sealing): the keyset a box to a holder is sealed to (Seal),
//! when such a box is stale (Stale), and key access over grants for keys (no key cycles; tainted
//! keysets and the knowing re-key). Pure functions of what a node holds; the engine gathers
//! their inputs. Nothing here looks at departures from a holder or below it: those reach
//! its boxers only as its new keysets.

use crate::epoch::newest_of;
use osis_base::Tid;
use osis_crypto::Epoch;
use std::collections::{BTreeMap, BTreeSet};

/// The keysets of one role of a holder that a node holds (spec/keys.md §5, held keyset).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keysets {
    /// Each held valid keyset, with the epochs its supersedes list names.
    pub valid: BTreeMap<Epoch, BTreeSet<Epoch>>,
    /// The held invalid keysets: every body the node holds writing one is invalid.
    pub invalid: BTreeSet<Epoch>,
}

impl Keysets {
    /// Whether held valid keyset `k` descends from `j`: its list names `j`, or names a held valid
    /// keyset that descends from `j`. Invalid and unheld keysets pass nothing on: a removed
    /// admin's forgery lists every keyset, so descent through it would prove nothing.
    pub fn descends(&self, k: &Epoch, j: &Epoch) -> bool {
        ancestors(*k, |x| self.parents(x)).contains(j)
    }

    /// The epochs held valid keyset `x` lists (none when it is not held valid).
    fn parents(&self, x: Epoch) -> Vec<Epoch> {
        self.valid.get(&x).map(|l| l.iter().copied().collect()).unwrap_or_default()
    }
}

/// The nodes `k` descends from over `parents`, `k` itself not among them unless on a cycle.
fn ancestors<N: Ord + Copy, I: IntoIterator<Item = N>>(k: N, parents: impl Fn(N) -> I) -> BTreeSet<N> {
    let mut seen = BTreeSet::new();
    let mut work = vec![k];
    while let Some(x) = work.pop() {
        for p in parents(x) {
            if seen.insert(p) {
                work.push(p);
            }
        }
    }
    seen
}

/// Whether `k` is or descends from (over `parents`) each of `anchors`.
fn joins<'a, N: Ord + Copy + 'a, I: IntoIterator<Item = N>>(k: N, anchors: impl IntoIterator<Item = &'a N>, parents: impl Fn(N) -> I) -> bool {
    let up = ancestors(k, parents);
    anchors.into_iter().all(|a| *a == k || up.contains(a))
}

/// What Seal (rule 1) gives for one role of holder M (`seal_keyset`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seal {
    /// Box M at these keysets: one, or, jointly (a box opening only for a holder of each), one
    /// per anchor where no keyset is past every anchor (they are concurrent).
    At(BTreeSet<Epoch>),
    /// M is left out of the role and the roles above, re-sealed once a keyset exists.
    Out,
}

/// Seal (rule 1): the keysets a rotation, grant or re-seal of A seals holder M to, for one
/// role. A candidate is a held valid keyset of M that is not `tainted`. The anchors are the
/// epochs of M the boxes to M at A's current epochs name, those held valid counting. M is sealed
/// at the newest candidate that is or descends from each anchor; with none, jointly at, per
/// anchor no other anchor descends from, the newest candidate that is or descends from it, those
/// another descends from dropped; `Out` when some anchor has none (no anchors: none at all).
/// Whether the sealer may make the box (a keyset blocked at it, a keyset A records M left out at
/// among them) is the engine's judgement of what Seal gives.
///
/// Invariant: A's boxes to M move only to keysets that are, together, past every anchor: a keyset
/// of M made without the knowledge an anchor was made with (a concurrent epoch rotated from an older keyset, made
/// beside it, perhaps winning the (n, nonce) order) never replaces it alone, so a party removed
/// from M by the anchor's rotation never reads A's content through A's next epoch's history box.
/// Where the anchors are concurrent (A's concurrent epochs sealed M at M's), M is sealed jointly: only a
/// holder of every anchor's keyset opens it, so a party removed from M at any of them does not, and no rotation of A
/// waits for a rotation of M (past every anchor) that only M's rotators can make: any of them may be gone for
/// good (Joint.tla). Leaving M out instead would drop the anchors: the next re-seal, finding no
/// box to M at A's current epochs, would seal M at its newest keyset, perhaps an ignorant one (a
/// Depth0.tla counterexample). A tainted keyset leaves M out: its re-key descends from it.
pub fn seal_keyset(keysets: &Keysets, anchors: &BTreeSet<Epoch>, tainted: &BTreeSet<Epoch>) -> Seal {
    let anchors: Vec<&Epoch> = anchors.iter().filter(|q| keysets.valid.contains_key(q)).collect();
    let candidates: Vec<&Epoch> = keysets.valid.keys().filter(|k| !tainted.contains(k)).collect();
    let joins_all = |k: &&&Epoch| joins(***k, anchors.iter().copied(), |x| keysets.parents(x));
    if let Some(k) = newest_of(candidates.iter().filter(joins_all).copied()) {
        return Seal::At(BTreeSet::from([k]));
    }
    let frontier = anchors.iter().filter(|a| !anchors.iter().any(|b| b != *a && keysets.descends(b, a)));
    let mut joint = BTreeSet::new();
    for a in frontier {
        let Some(k) = newest_of(candidates.iter().filter(|k| **k == *a || keysets.descends(k, a)).copied()) else { return Seal::Out };
        joint.insert(k);
    }
    let top: BTreeSet<Epoch> = joint.iter().filter(|k| !joint.iter().any(|x| x != *k && keysets.descends(x, k))).copied().collect();
    if top.is_empty() { Seal::Out } else { Seal::At(top) }
}

/// Stale (rule 2): whether a box of A to holder M naming M's epoch `k` is stale: `k` is
/// held invalid, `tainted`, or named by the supersedes list of a held valid keyset of M. A node
/// that may rotate A does not encrypt under an epoch of A with a stale box; it rotates first.
///
/// Invariant: once M's keyset rotated knowing a removal (it lists the keyset the removed party
/// opens), a removed admin's forgery is judged invalid, or a key cycle's grant is held, A's
/// writer holding that writes nothing under an epoch the removed party reaches. A keyset the
/// node holds nothing of is not stale: a co-writer may have sealed to a newer one not received
/// yet, and rotating onto an older one would move A off it (a staleness by "any newer keyset"
/// would move A onto an ignorant keyset).
pub fn stale(k: &Epoch, keysets: &Keysets, tainted: &BTreeSet<Epoch>) -> bool {
    keysets.invalid.contains(k) || tainted.contains(k) || keysets.valid.values().any(|l| l.contains(k))
}

/// The epochs at which `boxes` (a thing's held box keys of one role, as (holder, epoch)) box a
/// holder whose grant on it is keyless (`no_access`): for a holder M, its tainted keysets
/// (rule 4b); for the thing A a node may rotate, the current epochs it re-keys (the knowing
/// re-key, rule 4).
///
/// Invariant (4b, with the knowing re-key: one predicate): a box to a holder with a keyless grant
/// is a key cycle a sealer lacking the earlier grant formed; a node holding that grant never
/// seals to such a keyset nor encrypts under an epoch boxing one, so a party removed from an
/// thing on the cycle reads none of its new content once the writer holds the grants and the
/// cycle's commits. While a grant stays hidden from a sealer, its re-seals re-form the cycle and
/// each costs the knowing side one more rotation.
pub fn boxing_keyless(boxes: impl IntoIterator<Item = (Tid, Epoch)>, no_access: impl Fn(&Tid) -> bool) -> BTreeSet<Epoch> {
    boxes.into_iter().filter(|(h, _)| no_access(h)).map(|(_, e)| e).collect()
}

/// A grant for keys (spec/keys.md §2, key access): `holder`'s tenure on `target`, at `order`
/// in the agreed order (ties go by target, then holder).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant<K> {
    pub order: K,
    pub target: Tid,
    pub holder: Tid,
}

/// Key access (rule 4): the keyless grants, as (target, holder), among `grants` (those a node
/// holds). In the agreed order a grant gives key access unless its target's key already yields its holder's over the grants given key access
/// before it (the grant would close a cycle): the earlier grant wins.
///
/// Invariant: the grants given key access hold no cycle, so no thing's key yields its own
/// through others (a party removed from X reads nothing of X's new content through Y), and the
/// greedy choice keeps every grant that closes no cycle. Only a grant inside a strongly
/// connected component of all the grants can close one (any path between two of its things stays
/// inside it), so only those are judged one by one: a graph without cycles costs one pass.
pub fn key_access<K: Ord>(mut grants: Vec<Grant<K>>) -> BTreeSet<(Tid, Tid)> {
    grants.sort_by(|a, b| (&a.order, a.target, a.holder).cmp(&(&b.order, b.target, b.holder)));
    let comp = components(grants.iter().map(|g| (g.holder, g.target)));
    let mut keyed: BTreeMap<Tid, Vec<Tid>> = BTreeMap::new();
    let mut out = BTreeSet::new();
    for g in grants {
        if comp.get(&g.holder) == comp.get(&g.target) && yields(&keyed, g.target, g.holder) {
            out.insert((g.target, g.holder));
        } else {
            keyed.entry(g.holder).or_default().push(g.target);
        }
    }
    out
}

/// Whether `h`'s key yields `a`'s over `keyed` (holder -> targets with key access): `h` is `a`,
/// or holds a keyed grant on a thing whose key yields `a`'s.
fn yields(keyed: &BTreeMap<Tid, Vec<Tid>>, h: Tid, a: Tid) -> bool {
    let mut seen = BTreeSet::from([h]);
    let mut work = vec![h];
    while let Some(x) = work.pop() {
        if x == a {
            return true;
        }
        work.extend(keyed.get(&x).into_iter().flatten().filter(|t| seen.insert(**t)));
    }
    false
}

/// The strongly connected component of each thing of the directed graph `grants` (from, to), as
/// a component number (Kosaraju, iterative: chains have no depth bound).
fn components(grants: impl Iterator<Item = (Tid, Tid)>) -> BTreeMap<Tid, usize> {
    let mut out_: BTreeMap<Tid, Vec<Tid>> = BTreeMap::new();
    let mut in_: BTreeMap<Tid, Vec<Tid>> = BTreeMap::new();
    for (a, b) in grants {
        out_.entry(a).or_default().push(b);
        out_.entry(b).or_default();
        in_.entry(b).or_default().push(a);
        in_.entry(a).or_default();
    }
    // finish order on the forward graph
    let mut order = Vec::with_capacity(out_.len());
    let mut seen = BTreeSet::new();
    for s in out_.keys() {
        if !seen.insert(*s) {
            continue;
        }
        let mut stack = vec![(*s, 0usize)];
        while let Some((v, i)) = stack.last_mut() {
            let next = out_.get(v).and_then(|n| n.get(*i)).copied();
            *i += 1;
            match next {
                Some(w) => {
                    if seen.insert(w) {
                        stack.push((w, 0));
                    }
                }
                None => {
                    order.push(*v);
                    stack.pop();
                }
            }
        }
    }
    // components on the reverse graph, latest finish first
    let mut comp = BTreeMap::new();
    for (c, s) in order.iter().rev().enumerate() {
        if comp.contains_key(s) {
            continue;
        }
        comp.insert(*s, c);
        let mut work = vec![*s];
        while let Some(v) = work.pop() {
            for w in in_.get(&v).into_iter().flatten() {
                if !comp.contains_key(w) {
                    comp.insert(*w, c);
                    work.push(*w);
                }
            }
        }
    }
    comp
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(i: u8) -> Tid {
        Tid::from_bytes([i; 15])
    }

    fn ep(n: u64, k: u8) -> Epoch {
        Epoch::new(n, [k; 32]).unwrap()
    }

    fn g(order: u32, target: u8, holder: u8) -> Grant<u32> {
        Grant { order, target: t(target), holder: t(holder) }
    }

    fn set(xs: &[Epoch]) -> BTreeSet<Epoch> {
        xs.iter().copied().collect()
    }

    /// M's keysets: 1 at n 1; the knowing rotation 2 (n 2) listing 1; an ignorant keyset 3 (n 2,
    /// lower nonce: newer) listing 1 only through the pre-removal keyset 0 (n 1, listing nothing).
    fn concurrent_world() -> Keysets {
        let mut k = Keysets::default();
        k.valid.insert(ep(1, 1), set(&[]));
        k.valid.insert(ep(2, 9), set(&[ep(1, 1)]));
        k.valid.insert(ep(2, 0), set(&[ep(1, 1)]));
        k
    }

    // spec/keys.md §12 (Seal): the newest held valid keyset that is or descends from each
    // anchor; with no anchor, the newest; none: wait while the anchors are concurrent, else left out.
    #[test]
    fn seal_keyset_anchored() {
        let mut k = Keysets::default();
        assert_eq!(seal_keyset(&k, &set(&[]), &set(&[])), Seal::Out, "no keyset held: left out");
        k.valid.insert(ep(1, 1), set(&[]));
        k.valid.insert(ep(2, 5), set(&[ep(1, 1)]));
        // the knowing keyset kk (3) lists 2; the ignorant keyset f (3, lower nonce: newer) lists 1
        k.valid.insert(ep(3, 7), set(&[ep(2, 5)]));
        k.valid.insert(ep(3, 0), set(&[ep(1, 1)]));
        assert_eq!(seal_keyset(&k, &set(&[]), &set(&[])), Seal::At(BTreeSet::from([ep(3, 0)])), "no anchor: the newest");
        assert_eq!(seal_keyset(&k, &set(&[ep(3, 7)]), &set(&[])), Seal::At(BTreeSet::from([ep(3, 7)])), "anchored on kk, f does not descend from it");
        assert_eq!(seal_keyset(&k, &set(&[ep(2, 5)]), &set(&[])), Seal::At(BTreeSet::from([ep(3, 7)])), "f does not descend from 2");
        assert_eq!(seal_keyset(&k, &set(&[ep(1, 1)]), &set(&[])), Seal::At(BTreeSet::from([ep(3, 0)])), "both descend from 1");
        // a rotation listing both: it descends from every anchor
        k.valid.insert(ep(4, 3), set(&[ep(3, 7), ep(3, 0)]));
        assert_eq!(seal_keyset(&k, &set(&[ep(3, 7)]), &set(&[])), Seal::At(BTreeSet::from([ep(4, 3)])));
        // two concurrent anchors: only a keyset descending from both
        assert_eq!(seal_keyset(&k, &set(&[ep(3, 7), ep(3, 0)]), &set(&[])), Seal::At(BTreeSet::from([ep(4, 3)])));
        k.valid.remove(&ep(4, 3));
        assert_eq!(seal_keyset(&k, &set(&[ep(3, 7), ep(3, 0)]), &set(&[])), Seal::At(set(&[ep(3, 7), ep(3, 0)])), "no keyset descends from both anchors: jointly at both");
        assert_eq!(seal_keyset(&k, &set(&[ep(3, 7), ep(3, 0), ep(1, 1)]), &set(&[])), Seal::At(set(&[ep(3, 7), ep(3, 0)])), "an anchor another descends from adds nothing");
        assert_eq!(seal_keyset(&k, &set(&[ep(2, 5), ep(3, 0)]), &set(&[])), Seal::At(set(&[ep(3, 7), ep(3, 0)])), "per anchor its newest candidate");
        assert_eq!(seal_keyset(&k, &set(&[ep(3, 7), ep(3, 0)]), &set(&[ep(3, 0)])), Seal::Out, "an anchor with no candidate: left out");
        // a tainted keyset is never sealed to
        assert_eq!(seal_keyset(&k, &set(&[ep(2, 5)]), &set(&[ep(3, 7)])), Seal::At(BTreeSet::from([ep(2, 5)])), "the anchor itself");
        assert_eq!(seal_keyset(&k, &set(&[ep(2, 5)]), &set(&[ep(3, 7), ep(2, 5)])), Seal::Out, "everything it anchors to tainted: left out until the re-key");
        assert_eq!(seal_keyset(&k, &set(&[]), &set(&[ep(1, 1), ep(2, 5), ep(3, 7), ep(3, 0)])), Seal::Out, "no anchor, every keyset tainted");
        assert_eq!(seal_keyset(&k, &set(&[]), &set(&[ep(3, 0)])), Seal::At(BTreeSet::from([ep(3, 7)])));
        // an anchor not held valid does not count
        assert_eq!(seal_keyset(&k, &set(&[ep(9, 9)]), &set(&[])), Seal::At(BTreeSet::from([ep(3, 0)])));
    }

    // spec/keys.md §5 (Descends): through held valid keysets only; a forged keyset (invalid)
    // lists everything and passes nothing on.
    #[test]
    fn descent_skips_invalid_keysets() {
        let mut k = concurrent_world();
        // a forgery listing the knowing keyset, invalid here; an ignorant keyset made from it
        k.invalid.insert(ep(3, 4));
        k.valid.insert(ep(4, 0), set(&[ep(3, 4)]));
        assert!(!k.descends(&ep(4, 0), &ep(2, 9)), "through the forgery: no descent");
        assert_eq!(seal_keyset(&k, &set(&[ep(2, 9)]), &set(&[])), Seal::At(BTreeSet::from([ep(2, 9)])));
        // the same forgery held valid (its forger's removal unknown here) passes descent on
        k.invalid.clear();
        k.valid.insert(ep(3, 4), set(&[ep(2, 9), ep(2, 0)]));
        assert!(k.descends(&ep(4, 0), &ep(2, 9)));
        assert!(!k.descends(&ep(2, 0), &ep(2, 9)));
        assert!(!k.descends(&ep(9, 9), &ep(1, 1)), "an unheld keyset descends from nothing");
    }

    // spec/keys.md §5 (Stale): invalid, tainted or listed by a held valid keyset; an unknown
    // keyset, or one only newer than another, is not.
    #[test]
    fn stale_keysets() {
        let mut k = concurrent_world();
        let none = set(&[]);
        assert!(stale(&ep(1, 1), &k, &none), "listed by both rotations");
        assert!(!stale(&ep(2, 9), &k, &none), "a concurrent epoch is not stale for a newer one beside it");
        assert!(!stale(&ep(7, 7), &k, &none), "unknown");
        assert!(stale(&ep(2, 9), &k, &set(&[ep(2, 9)])), "tainted");
        k.invalid.insert(ep(5, 5));
        assert!(stale(&ep(5, 5), &k, &none), "held invalid");
        // listed whether or not the listed keyset is held
        k.valid.insert(ep(3, 3), set(&[ep(2, 9), ep(2, 8)]));
        assert!(stale(&ep(2, 8), &k, &none));
    }

    // spec/keys.md §5 (Tainted), §13 (knowing re-key): epochs boxing a holder with a keyless grant.
    #[test]
    fn boxing_keyless_epochs() {
        let boxes = vec![(t(1), ep(1, 1)), (t(2), ep(1, 1)), (t(2), ep(2, 2)), (t(3), ep(3, 3))];
        assert_eq!(boxing_keyless(boxes.clone(), |h| *h == t(2)), set(&[ep(1, 1), ep(2, 2)]));
        assert!(boxing_keyless(boxes, |_| false).is_empty());
    }

    // spec/keys.md §2 (Key access): the later grant of a 2-cycle is keyless, whichever comes
    // first; grants outside cycles keep key access; the mint admin's tenure wins.
    #[test]
    fn key_access_two_cycle() {
        // grants (target, holder): Y holds X first, X holds Y later
        let k = key_access(vec![g(1, 1, 2), g(2, 2, 1)]);
        assert_eq!(k, BTreeSet::from([(t(2), t(1))]));
        let k = key_access(vec![g(2, 1, 2), g(1, 2, 1)]);
        assert_eq!(k, BTreeSet::from([(t(1), t(2))]), "the other order");
        // a hidden earlier grant: the later one alone has key access
        assert!(key_access(vec![g(2, 2, 1)]).is_empty());
        // a thing holding a role on itself
        assert_eq!(key_access(vec![g(1, 3, 3)]), BTreeSet::from([(t(3), t(3))]));
        // ties by target, then holder
        assert_eq!(key_access(vec![g(1, 2, 1), g(1, 1, 2)]), BTreeSet::from([(t(2), t(1))]));
    }

    // a 3-cycle: the last grant closing it is keyless; a holder below the cycle and a thing
    // the cycle holds keep theirs; two cycles through one thing each lose their last grant.
    #[test]
    fn key_access_three_cycle_and_below() {
        // X(1) in Y(2) in Z(3) in X: Y holds X, Z holds Y, X holds Z (last); W(4) holds X; X holds V(5)
        let gs = vec![g(1, 1, 2), g(2, 2, 3), g(3, 3, 1), g(0, 1, 4), g(4, 5, 1)];
        assert_eq!(key_access(gs), BTreeSet::from([(t(3), t(1))]));
        // another cycle X <-> W added later shares X
        let gs = vec![g(1, 1, 2), g(2, 2, 3), g(3, 3, 1), g(0, 1, 4), g(5, 4, 1)];
        assert_eq!(key_access(gs), BTreeSet::from([(t(3), t(1)), (t(4), t(1))]));
        // a chord: Z holds X too, later: Z's key yields X's already (through Y), X's yields
        // nothing of Z's, so it closes no cycle
        let gs = vec![g(1, 1, 2), g(2, 2, 3), g(3, 3, 1), g(4, 1, 3)];
        assert_eq!(key_access(gs), BTreeSet::from([(t(3), t(1))]));
    }

    // the greedy result over random graphs has no cycle among keyed grants and keeps every grant
    // that closes none (the reference: a cycle check per grant in order over all grants).
    #[test]
    fn key_access_random_matches_reference() {
        let mut rng = osis_crypto::SeededRng::from_u64(0);
        let mut next = |m: u64| osis_crypto::RngCore::next_u64(&mut rng) % m;
        for _ in 0..300 {
            let n = 2 + next(6) as u8;
            let e = next(14) as u32;
            let gs: Vec<Grant<u32>> = (0..e).map(|i| g(next(5) as u32 * 100 + i, next(u64::from(n)) as u8, next(u64::from(n)) as u8)).collect();
            let mut dedup: BTreeMap<(Tid, Tid), Grant<u32>> = BTreeMap::new();
            for x in gs {
                dedup.entry((x.target, x.holder)).or_insert(x);
            }
            let gs: Vec<Grant<u32>> = dedup.into_values().collect();
            let got = key_access(gs.clone());
            let mut sorted = gs.clone();
            sorted.sort_by_key(|x| (x.order, x.target, x.holder));
            let mut keyed: BTreeMap<Tid, Vec<Tid>> = BTreeMap::new();
            let mut want = BTreeSet::new();
            for x in sorted {
                if yields(&keyed, x.target, x.holder) {
                    want.insert((x.target, x.holder));
                } else {
                    keyed.entry(x.holder).or_default().push(x.target);
                }
            }
            assert_eq!(got, want);
        }
    }
}
