//! The node closure as the spec states it (spec/sync-set.md §2), written from the spec alone: the
//! sync differential's model of what each node holds (`history::Model`), never from the engine.
//!
//! A thing's record names its mint admin (`World::parent`) or none (minted with a key: a node
//! thing, an account). Its record grant is an admin grant from its mint admin, standing until a
//! grant write on it names the mint admin.
//!
//! The node closure (`closure`): the least state where a strong from the node root or a thing read
//! reaches X whose record is known; X is read where the node holds a read secret of X (the walk
//! goes on), kept unread where it holds a sync secret alone (it stops), else followed as a stub; a
//! strong to X whose record is unknown makes X wanted. The node's role on X is its own things' and
//! the public's effective role (through holders) over the grants it counts: those on its own
//! things, on what it holds or follows, and on a locator's target. A secret is abstracted to the
//! role over grants with key access (`World::keyless`: a keyless grant is a role, but reads
//! nothing). Stubs: each thing a held strong reaches and is not held; the record chain of each
//! thing held, reached, followed by a locator or followed as a holder, up to and including its
//! first sharing point above it (its mint admin's record grant decides a role there); each holder
//! at sync or above on the roster of a thing held or followed.
use std::collections::{BTreeMap, BTreeSet};

pub type T = usize;
pub type Set = BTreeSet<T>;
pub type Edges = BTreeSet<(T, T)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Sync,
    Read,
    Write,
    Admin,
}

/// The public: a holder whose role counts as every node's (through holders), never a thing held.
pub const PUBLIC: T = 0;

/// What a node may hold of every thing: the facts its walk reads.
#[derive(Clone, Debug, Default)]
pub struct World {
    /// Per thing its mint admin (`None`: minted with a key). Thing 0 is the public.
    pub parent: Vec<Option<T>>,
    /// The role parts standing, record grants among them: (holder, target) -> role.
    pub grants: BTreeMap<(T, T), Role>,
    /// The keyless grants among `grants` (spec/keys.md §2 Key access).
    pub keyless: BTreeSet<(T, T)>,
    pub strongs: Edges,
    /// The things whose record is known.
    pub records: Set,
}

/// A node as its walk sees it.
#[derive(Clone, Debug, Default)]
pub struct At {
    /// Its own things (those its keys hold grants on).
    pub own: Vec<T>,
    pub root: T,
    /// The targets of the locators it redeems, each counted as reached.
    pub located: Set,
}

/// What a node holds by its view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub read: Set,
    pub kept: Set,
    pub stubs: Set,
    pub wanted: Set,
    /// The node's role per thing.
    pub roles: BTreeMap<T, Role>,
}

/// The effective role of `g` on each thing over `grants`: a chain gives its lowest role, the
/// best chain counts; `g` is admin of itself.
pub fn roles_from(grants: &BTreeMap<(T, T), Role>, g: T) -> BTreeMap<T, Role> {
    let mut best = BTreeMap::from([(g, Role::Admin)]);
    loop {
        let mut changed = false;
        for (&(a, b), &r) in grants {
            if let Some(&ra) = best.get(&a) {
                let v = ra.min(r);
                if best.get(&b).is_none_or(|&o| o < v) {
                    best.insert(b, v);
                    changed = true;
                }
            }
        }
        if !changed {
            return best;
        }
    }
}

/// `grants` less the keyless ones: those a secret travels through.
pub fn keyed(grants: &BTreeMap<(T, T), Role>, keyless: &BTreeSet<(T, T)>) -> BTreeMap<(T, T), Role> {
    grants.iter().filter(|(k, _)| !keyless.contains(k)).map(|(&k, &r)| (k, r)).collect()
}

/// The readable closure of `t` over `grants` and `strongs`: `t`, and what strongs reach from it
/// through things `t`'s keys open (`t`'s effective role there read or above by grants with key
/// access, the public's counting), that they open.
pub fn readable(grants: &BTreeMap<(T, T), Role>, keyless: &BTreeSet<(T, T)>, strongs: &Edges, t: T) -> Set {
    let grants = keyed(grants, keyless);
    let (keys, public) = (roles_from(&grants, t), roles_from(&grants, PUBLIC));
    let opens = |x: &T| [&keys, &public].iter().any(|m| m.get(x).is_some_and(|&r| r >= Role::Read));
    let mut seen = Set::from([t]);
    let mut todo = vec![t];
    while let Some(x) = todo.pop() {
        for &(_, y) in strongs.range((x, 0)..=(x, T::MAX)) {
            if opens(&y) && seen.insert(y) {
                todo.push(y);
            }
        }
    }
    seen
}

/// The record chain of `x` above it, nearest first.
pub fn chain(parent: &[Option<T>], x: T) -> Vec<T> {
    let mut out = vec![];
    let mut y = x;
    while let Some(p) = parent[y] {
        if out.contains(&p) {
            break;
        }
        out.push(p);
        y = p;
    }
    out
}

/// Whether `h` is a sharing point over `grants`: minted with a key, or holding a grant other than
/// its record grant (spec/sync-opens.md §4).
pub fn point(parent: &[Option<T>], grants: &BTreeMap<(T, T), Role>, h: T) -> bool {
    parent[h].is_none() || grants.keys().any(|&(g, t)| t == h && Some(g) != parent[h])
}

/// The node closure of the node `at` over `w` (spec/sync-set.md §2): the least state of the walk
/// (module doc).
pub fn closure(w: &World, at: &At) -> View {
    let known = |x: &T| w.records.contains(x);
    let own = &at.own;
    let strongs = |x: T| w.strongs.range((x, 0)..=(x, T::MAX)).map(|&(_, y)| y);
    let mut counted: Set = own.iter().copied().chain(at.located.iter().copied().filter(known)).collect();
    loop {
        let grants: BTreeMap<(T, T), Role> = w.grants.iter().filter(|((_, t), _)| counted.contains(t)).map(|(&k, &r)| (k, r)).collect();
        let keyless: BTreeSet<(T, T)> = w.keyless.iter().copied().filter(|k| grants.contains_key(k)).collect();
        let effective = |grants: &BTreeMap<(T, T), Role>| {
            let mut roles: BTreeMap<T, Role> = BTreeMap::new();
            let mut add = |m: BTreeMap<T, Role>| {
                for (t, r) in m {
                    let e = roles.entry(t).or_insert(r);
                    *e = (*e).max(r);
                }
            };
            for &o in own {
                add(roles_from(grants, o));
            }
            let mut p = roles_from(grants, PUBLIC);
            p.remove(&PUBLIC);
            add(p);
            roles
        };
        let roles = effective(&grants);
        let secrets = effective(&keyed(&grants, &keyless));
        // The walk.
        let (mut read, mut kept, mut wanted, mut reached) = (Set::new(), Set::new(), Set::new(), Set::new());
        let mut todo = vec![at.root];
        let mut seen = Set::from([at.root]);
        while let Some(x) = todo.pop() {
            for y in strongs(x) {
                if !known(&y) {
                    wanted.insert(y);
                    continue;
                }
                reached.insert(y);
                if !seen.insert(y) {
                    continue;
                }
                match secrets.get(&y) {
                    Some(&r) if r >= Role::Read => {
                        read.insert(y);
                        todo.push(y);
                    }
                    Some(Role::Sync) => drop(kept.insert(y)),
                    _ => {}
                }
            }
        }
        read.remove(&at.root);
        // Stubs: the things reached and located, their record chains and the holders on what is
        // held or followed, to a fixpoint.
        let held: Set = read.iter().chain(&kept).copied().collect();
        let mut stubs: Set = at.located.iter().copied().filter(known).chain(reached.iter().copied()).collect();
        let mut chained: Set = held.iter().chain(&stubs).copied().collect();
        let mut done = Set::new();
        loop {
            let todo: Vec<T> = held.iter().chain(&stubs).copied().filter(|x| !done.contains(x)).collect();
            if todo.is_empty() {
                break;
            }
            for x in todo {
                done.insert(x);
                if chained.contains(&x) {
                    // Up to and including the first sharing point above X: X's mint admin holds
                    // its record grant, so a role through it is found whether or not X is one.
                    for y in chain(&w.parent, x) {
                        stubs.insert(y);
                        if point(&w.parent, &grants, y) {
                            break;
                        }
                    }
                }
                for (&(h, t), &r) in &grants {
                    if t != x || r < Role::Sync || h == PUBLIC {
                        continue;
                    }
                    // A holder whose record the node lacks is wanted, as a strong's target is.
                    if known(&h) {
                        if stubs.insert(h) {
                            chained.insert(h);
                        }
                    } else {
                        wanted.insert(h);
                    }
                }
            }
        }
        stubs.retain(|y| known(y) && !held.contains(y) && !own.contains(y) && *y != at.root);
        let next: Set = own.iter().copied().chain(at.located.iter().copied().filter(known)).chain(reached).chain(stubs.iter().copied()).collect();
        if next == counted {
            return View { read, kept, stubs, wanted, roles };
        }
        counted = next;
    }
}
