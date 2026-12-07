//! Every thing has an address (spec/sync-set.md §2, spec/sync.md §1, spec/sync-opens.md §4;
//! notes/carriage-design.md), a greenfield model: what each node holds by its own view (the node
//! closure, `closure`), and what syncing by thing units and kept units under opens brings it,
//! against an oracle holding every commit it could receive (`Net::check`).
//!
//! A thing's record names its mint admin (`parent`) or none (minted with a key: a node thing, an
//! account). Its record grant is an admin grant from its mint admin, standing until a grant write
//! on it names the mint admin. A node's view is the commits it holds and the records it knows (the
//! model hands a thing's record chain with any unit of it). A grantee learns of a grant only by
//! syncing or by being told (`Net::tell`: a locator naming the target).
//!
//! The node closure (`closure`, over a `World`: what a node holds of every thing): the least state
//! where a strong from the node root or a thing read reaches X whose record is known; X is read
//! where the node holds a read secret of X (the walk goes on), kept unread where it holds a sync
//! secret alone (it stops), else followed as a stub; a strong to X whose record is unknown makes X
//! wanted. The node's role on X is its own things' and the public's effective role (through
//! holders) over the grants it counts: those on its own things, on what it holds or follows, and
//! on a locator's target. A secret is abstracted to the role over grants with key access
//! (`World::keyless`: a keyless grant is a role, but reads nothing). Stubs: each thing a held
//! strong reaches and is not held; the record chain of each thing held, reached, followed by a
//! locator or followed as a holder, up to and including its first sharing point above it (its
//! mint admin's record grant decides a role there); each holder at sync or above on the roster of
//! a thing held or followed. A credential of H at a level is the node's role on H at that level, a
//! locator naming H, or a grant on H to a holder the node holds a role on (claim keys).
//!
//! Sync (`Net::exchange`): a node opens sharing point H (minted with a key, or holding a grant
//! other than its record grant, by its view) at read or sync while it holds a credential of H at
//! that level and holds a thing H covers at it. Two nodes share X's thing unit when an open both
//! hold covers X at both: at read for two readers, at any level where one side holds X as a stub
//! (the side holding X judges, the other cannot before it holds the role entries the unit
//! brings); a node keeping X unread follows X as a stub too. A reader shares T's kept unit with a node keeping T unread under any open covering T
//! (readers hold kept units only toward keepers; between readers it carries nothing a thing unit
//! does not, so it is not modelled). A wanted thing is shared by a peer holding it that judges an
//! open both hold covers it, as a stub. A stub gets role commits alone; a keeper stores what a
//! reader gives (commits on T's readable closure by the reader's view) unread, opening only T's
//! role commits. A node releases what left its closure once it passed with every other node since
//! its commits last changed, and until then shares it as judged before the change (the event that
//! ends sharing is still sent).
//!
//! `Rule::SPEC` is the spec; each other value of a field is a control the tests show failing.
//!
//! Abstracted: validity (any node holding a thing may write it), rotation (an open's credential is
//! the role), the wire, stamps and deposits, actors (any thing may hold a grant).
use std::collections::{BTreeMap, BTreeSet};

pub type T = usize;
pub type C = usize;
pub type Set = BTreeSet<T>;
pub type Edges = BTreeSet<(T, T)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Sync,
    Read,
    Write,
    Admin,
}

/// The public: an actor whose role counts as every node's (through holders), never a thing held.
pub const PUBLIC: T = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Sets a strong to this thing (`false`: removed); the latest commit per target wins.
    Strong(T, bool),
    /// Sets the holder's grant on the commit's thing (`None`: removed); the latest wins.
    Grant(T, Option<Role>),
    /// Content.
    Value,
}

#[derive(Clone, Copy, Debug)]
pub struct Commit {
    pub on: T,
    pub op: Op,
}

impl Commit {
    /// A role entry: what a stub and a keeper open.
    pub fn role(&self) -> bool {
        matches!(self.op, Op::Grant(..))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Node {
    /// The node thing: minted with a key, the node's own.
    pub thing: T,
    /// The node root: local, its strongs in `has`, never synced.
    pub root: T,
    /// Locators it redeems: (the thing named as covering, the target).
    pub locators: BTreeSet<(T, T)>,
    pub has: BTreeSet<C>,
    pub records: Set,
    /// Per thing kept unread, its kept unit's entries.
    pub kept: BTreeMap<T, BTreeSet<C>>,
    /// `has` before each own write since the last release: what left since is still synced,
    /// judged as then, until the next (spec/sync-set.md §3 Release; spec/sync-opens.md §6: the
    /// event that ends sharing is still sent).
    pub was: Vec<BTreeSet<C>>,
    /// It wrote a grant since the last release: a self-removal among them binds it only once out
    /// (spec/permissions.md §3 Own self-removal), which the model takes as a pass with every node.
    pub granted: bool,
    /// The peers it passed with since its commits last changed: it releases once that is every
    /// other node (all are connected).
    pub since: BTreeSet<usize>,
}

/// The rule and its controls (`Rule::SPEC` is the spec).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rule {
    /// Each thing a held strong reaches is a stub, and its record chain is followed (else the
    /// record chains of things held alone).
    pub reached_stubs: bool,
    /// A thing unit one side holds in the stub class is shared where the side holding the thing
    /// judges an open both hold covers it (else where both judge so).
    pub giver_judges_stubs: bool,
    /// Control off: the public's role counts by its own grant on a thing alone.
    pub public_through_holders: bool,
    /// Control off: no wanted things (a strong to a thing whose record is unknown brings nothing).
    pub wanted: bool,
    /// Which things a node opens (shows a credential of).
    pub opens: Opens,
    /// Each holder at sync or above on the roster of a thing the node holds or follows is a stub,
    /// so its grants count and a chain through it is found without a unit carrying them.
    pub holder_stubs: bool,
    /// For a thing unit in the stub class, an open of H also covers each thing on which a grant
    /// the giver holds ever gave a thing H covers at sync, sync or above, whatever followed (a
    /// peer behind on its lowering learns it so), and a giver reading X gives its role commits
    /// where it covers X so and not at read (control off: the giver judges by the grants
    /// standing alone).
    pub lowered_stubs: bool,
}

/// Which things a node opens: each it holds a credential of (role at the level), covering a held
/// thing, and of this kind by its view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Opens {
    /// Sharing points: minted with a key, or holding a grant other than its record grant, by the
    /// node's view.
    Shared,
    /// Control: things minted with a key alone.
    KeyMinted,
}

impl Rule {
    /// The spec.
    pub const SPEC: Rule = Rule { reached_stubs: true, giver_judges_stubs: true, public_through_holders: true, wanted: true, opens: Opens::Shared, holder_stubs: true, lowered_stubs: true };
}

/// What a node may hold of every thing: the facts its walk reads.
#[derive(Clone, Debug, Default)]
pub struct World {
    /// Per thing its mint admin (`None`: minted with a key). Thing 0 is the public.
    pub parent: Vec<Option<T>>,
    /// The role entries standing, record grants among them: (holder, target) -> role.
    pub grants: BTreeMap<(T, T), Role>,
    /// The keyless grants among `grants` (spec/crypto.md §4 Key access, `keyless_of`).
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

/// What a node holds by a view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub read: Set,
    pub kept: Set,
    pub stubs: Set,
    pub wanted: Set,
    /// The node's role per thing.
    pub roles: BTreeMap<T, Role>,
    /// Grants counted: (holder, target) -> role.
    pub grants: BTreeMap<(T, T), Role>,
    /// The keyless grants among `grants`.
    pub keyless: BTreeSet<(T, T)>,
    /// The strongs of the things read, and of the root.
    pub strongs: Edges,
    pub records: Set,
    /// Each holder's effective roles over `grants`, computed on first use.
    pub memo: RolesMemo,
}

/// A view's `roles_from` over its `grants` per holder, memoized; not part of the view's value
/// (any two compare equal).
#[derive(Clone, Default)]
pub struct RolesMemo(std::cell::RefCell<BTreeMap<T, BTreeMap<T, Role>>>);

impl PartialEq for RolesMemo {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for RolesMemo {}
impl std::fmt::Debug for RolesMemo {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("RolesMemo")
    }
}

impl View {
    /// `h`'s effective role on `x` over the grants counted.
    pub fn role_of(&self, h: T, x: T) -> Option<Role> {
        self.memo.0.borrow_mut().entry(h).or_insert_with(|| roles_from(&self.grants, h)).get(&x).copied()
    }

    pub fn holds(&self, x: T) -> bool {
        self.read.contains(&x) || self.kept.contains(&x) || self.stubs.contains(&x)
    }

    /// The readable closure of `t` by this view (spec/sync-set.md §2): `t`, and what strongs
    /// reach from it through things `t`'s keys open, that they open.
    pub fn readable(&self, t: T) -> Set {
        readable(&self.grants, &self.keyless, &self.strongs, t)
    }
}

/// The keyless grants among grants `(g, t)` (holder `g` on target `t`) taken in `order` (record
/// grants first, then by the write starting each standing; spec/crypto.md §4 Key access): a grant
/// is keyless when `t`'s key already yields `g`'s over the grants given key access before it (`t`
/// holds, through such grants, one on `g`), so it would close a cycle.
pub fn keyless_of(order: &[(T, T)]) -> BTreeSet<(T, T)> {
    let mut keyed: Vec<(T, T)> = Vec::new();
    let mut out = BTreeSet::new();
    for &(g, t) in order {
        let mut seen = BTreeSet::from([t]);
        let mut todo = vec![t];
        while let Some(x) = todo.pop() {
            for &(h, y) in &keyed {
                if h == x && seen.insert(y) {
                    todo.push(y);
                }
            }
        }
        match seen.contains(&g) {
            true => drop(out.insert((g, t))),
            false => keyed.push((g, t)),
        }
    }
    out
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

/// Whether `h` is a thing a node opens by `opens`, over the grants it counts.
pub fn point(parent: &[Option<T>], grants: &BTreeMap<(T, T), Role>, opens: Opens, h: T) -> bool {
    let keyed = parent[h].is_none();
    match opens {
        Opens::Shared => keyed || grants.keys().any(|&(g, t)| t == h && Some(g) != parent[h]),
        Opens::KeyMinted => keyed,
    }
}

/// The node closure of the node `at` over `w` (spec/sync-set.md §2): the least state of the walk
/// (module doc).
pub fn closure(w: &World, at: &At, rule: Rule) -> View {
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
            let mut p = if rule.public_through_holders {
                roles_from(grants, PUBLIC)
            } else {
                grants.iter().filter(|((g, _), _)| *g == PUBLIC).map(|(&(_, t), &r)| (t, r)).collect()
            };
            p.remove(&PUBLIC);
            add(p);
            roles
        };
        let roles = effective(&grants);
        let secrets = effective(&keyed(&grants, &keyless));
        // The walk.
        let (mut read, mut kept, mut wanted, mut reached) = (Set::new(), Set::new(), Set::new(), Set::new());
        let mut walked = Edges::new();
        let mut todo = vec![at.root];
        let mut seen = Set::from([at.root]);
        while let Some(x) = todo.pop() {
            for y in strongs(x) {
                walked.insert((x, y));
                if !known(&y) {
                    if rule.wanted {
                        wanted.insert(y);
                    }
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
        let mut stubs: Set = at.located.iter().copied().filter(known).collect();
        if rule.reached_stubs {
            stubs.extend(&reached);
        }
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
                        if point(&w.parent, &grants, rule.opens, y) {
                            break;
                        }
                    }
                }
                if rule.holder_stubs {
                    for (&(h, _), _) in grants.iter().filter(|(&(h, t), &r)| t == x && r >= Role::Sync && h != PUBLIC) {
                        // A holder whose record the node lacks is wanted, as a strong's target is.
                        if known(&h) {
                            if stubs.insert(h) {
                                chained.insert(h);
                            }
                        } else if rule.wanted {
                            wanted.insert(h);
                        }
                    }
                }
            }
        }
        stubs.retain(|y| known(y) && !held.contains(y) && !own.contains(y) && *y != at.root);
        let next: Set = own.iter().copied().chain(at.located.iter().copied().filter(known)).chain(reached).chain(stubs.iter().copied()).collect();
        if next == counted {
            let strongs = walked.into_iter().filter(|&(x, _)| x == at.root || read.contains(&x)).collect();
            return View { read, kept, stubs, wanted, roles, grants, keyless, strongs, records: w.records.clone(), memo: RolesMemo::default() };
        }
        counted = next;
    }
}

#[derive(Clone, Debug, Default)]
pub struct Net {
    /// Per thing its mint admin (`None`: minted with a key). Thing 0 is the public.
    pub parent: Vec<Option<T>>,
    pub commits: Vec<Commit>,
    pub nodes: Vec<Node>,
    pub rule: Option<Rule>,
    /// Each view computed, by everything it is a function of.
    pub views: std::cell::RefCell<std::collections::HashMap<ViewKey, View>>,
}

/// What a view is a function of: the rule, the things minted, then `Net::view`'s arguments.
pub type ViewKey = (Rule, usize, BTreeSet<C>, Set, Vec<T>, T, Set);

/// The latest value per key among `cs` (commit order is the index).
fn latest<K: Ord, V: Copy>(cs: impl Iterator<Item = (C, K, V)>) -> BTreeMap<K, V> {
    let mut out: BTreeMap<K, (C, V)> = BTreeMap::new();
    for (c, k, v) in cs {
        if out.get(&k).is_none_or(|&(d, _)| d < c) {
            out.insert(k, (c, v));
        }
    }
    out.into_iter().map(|(k, (_, v))| (k, v)).collect()
}

impl Net {
    pub fn rule(&self) -> Rule {
        self.rule.unwrap_or(Rule::SPEC)
    }

    /// A new thing minted with `parent` (none: with a key).
    pub fn mint(&mut self, parent: Option<T>) -> T {
        self.parent.push(parent);
        self.parent.len() - 1
    }

    /// A node with a new node thing and root, which strongly references the node thing.
    pub fn node(&mut self) -> usize {
        let thing = self.mint(None);
        let root = self.mint(Some(thing));
        self.nodes.push(Node { thing, root, records: Set::from([thing, root]), ..Node::default() });
        let n = self.nodes.len() - 1;
        // The root's strong to the node thing, written at its first start (spec/sync-set.md §1).
        self.write(n, root, Op::Strong(thing, true));
        n
    }

    /// Node `n` writes `op` on `on`, knowing `on`'s record.
    pub fn write(&mut self, n: usize, on: T, op: Op) -> C {
        self.commits.push(Commit { on, op });
        let c = self.commits.len() - 1;
        let node = &mut self.nodes[n];
        let before = node.has.clone();
        node.was.push(before);
        node.granted |= matches!(op, Op::Grant(..));
        node.has.insert(c);
        node.records.insert(on);
        node.since.clear();
        c
    }

    /// Node `n` is told commit `c` and its thing's record (a locator, out of band).
    pub fn tell(&mut self, n: usize, c: C) {
        let on = self.commits[c].on;
        let node = &mut self.nodes[n];
        node.has.insert(c);
        node.records.insert(on);
        node.locators.insert((on, on));
    }

    /// Mints a thing with `parent` at node `n`, strongly referenced from `from`.
    pub fn make(&mut self, n: usize, parent: Option<T>, from: T) -> T {
        let x = self.mint(parent);
        self.nodes[n].records.insert(x);
        self.write(n, from, Op::Strong(x, true));
        x
    }

    /// The record chain of `x` above it, nearest first.
    pub fn chain(&self, x: T) -> Vec<T> {
        chain(&self.parent, x)
    }

    /// Whether `h` is a thing the node opens by `rule.opens`, over the grants it counts.
    pub fn point(&self, grants: &BTreeMap<(T, T), Role>, h: T) -> bool {
        point(&self.parent, grants, self.rule().opens, h)
    }

    /// The world commits `has` and records `records` show.
    pub fn world(&self, has: &BTreeSet<C>, records: &Set) -> World {
        let strongs = latest(has.iter().filter_map(|&c| match self.commits[c] {
            Commit { on, op: Op::Strong(y, s) } => Some((c, (on, y), s)),
            _ => None,
        }))
        .into_iter()
        .filter(|&(_, s)| s)
        .map(|(e, _)| e)
        .collect();
        let mut grants = latest(has.iter().filter_map(|&c| match self.commits[c] {
            Commit { on, op: Op::Grant(h, r) } => Some((c, (h, on), r)),
            _ => None,
        }));
        for &x in records {
            if let Some(p) = self.parent[x] {
                grants.entry((p, x)).or_insert(Some(Role::Admin));
            }
        }
        let grants = grants.into_iter().filter_map(|(k, r)| r.map(|r| (k, r))).collect();
        World { parent: self.parent.clone(), grants, keyless: BTreeSet::new(), strongs, records: records.clone() }
    }

    /// What a node holds over commits `has` and records `records`, its own things `own`, its root
    /// `root` and the locators' targets `located`.
    pub fn view(&self, has: &BTreeSet<C>, records: &Set, own: &[T], root: T, located: &Set) -> View {
        let key = (self.rule(), self.parent.len(), has.clone(), records.clone(), own.to_vec(), root, located.clone());
        if let Some(v) = self.views.borrow().get(&key) {
            return v.clone();
        }
        let v = closure(&self.world(has, records), &At { own: own.to_vec(), root, located: located.clone() }, self.rule());
        self.views.borrow_mut().insert(key, v.clone());
        v
    }

    fn own(&self, n: usize) -> Vec<T> {
        vec![self.nodes[n].thing]
    }

    /// Node `n`'s view: its commits, and the role commits on each thing it keeps unread.
    pub fn view_of(&self, n: usize) -> View {
        self.view_over(n, &self.nodes[n].has)
    }

    fn view_over(&self, n: usize, has: &BTreeSet<C>) -> View {
        let node = &self.nodes[n];
        let mut has = has.clone();
        for (&t, bag) in &node.kept {
            has.extend(bag.iter().copied().filter(|&c| self.commits[c].on == t && self.commits[c].role()));
        }
        let located = node.locators.iter().map(|&(_, x)| x).collect();
        self.view(&has, &node.records, &self.own(n), node.root, &located)
    }

    /// Whether an open of `h` at `level` covers `x` by view `v`.
    /// (spec/sync-opens.md §4 Covers: through holders and record grants; the first sharing
    /// point up X's chain covers X for every holder of X, so coverage by the record chain alone
    /// gives the same).
    pub fn covers(&self, v: &View, h: T, x: T, level: Role) -> bool {
        v.role_of(h, x).is_some_and(|r| r >= level)
    }

    /// Whether an open of `h` covers `x` in the stub class for giver `a` by view `v` (spec/sync-opens.md
    /// §4 Covers): at sync, or (`lowered_stubs`) a grant on `x` among `a`'s commits, or `x`'s
    /// record grant, ever gave a thing `h` covers at sync, sync or above, whatever followed.
    fn covers_stub(&self, a: usize, v: &View, h: T, x: T) -> bool {
        if self.covers(v, h, x, Role::Sync) {
            return true;
        }
        if !self.rule().lowered_stubs {
            return false;
        }
        let node = &self.nodes[a];
        let mut ever: Set = self.parent[x].filter(|_| v.records.contains(&x)).into_iter().collect();
        let bag = node.kept.get(&x).into_iter().flatten();
        for &c in node.has.iter().chain(bag) {
            if let Commit { on, op: Op::Grant(g, Some(r)) } = self.commits[c] {
                if on == x && r >= Role::Sync {
                    ever.insert(g);
                }
            }
        }
        ever.iter().any(|&g| self.covers(v, h, g, Role::Sync))
    }

    /// The sharing points node `n` opens at `level` by view `v`: each it holds a credential of
    /// and covering a thing it holds at that level, or named by a locator it redeems.
    pub fn opens(&self, n: usize, v: &View, level: Role) -> Set {
        let held: Set = v.read.iter().chain(&v.kept).chain(&v.stubs).copied().collect();
        let mut out = Set::new();
        let candidates: Vec<T> = v.roles.keys().copied().filter(|&h| h != PUBLIC).collect();
        for &x in &held {
            for &h in &candidates {
                if self.point(&v.grants, h) && v.roles.get(&h).is_some_and(|&r| r >= level) && self.covers(v, h, x, level) {
                    out.insert(h);
                }
            }
        }
        // A locator opens the thing it names at sync by claim keys at the head a Head answer
        // names (spec/sync-set.md §4 Redeeming a locator), before the node holds any of its role entries; the model
        // takes the claim as accepted.
        for &(h, _) in &self.nodes[n].locators {
            if level == Role::Sync || v.roles.get(&h).is_some_and(|&r| r >= level) {
                out.insert(h);
            }
        }
        out
    }

    /// Whether some open both views hold at `level` covers `x` at each.
    fn shared(&self, (va, oa): (&View, &Set), (vb, ob): (&View, &Set), x: T, level: Role) -> bool {
        oa.intersection(ob).any(|&h| self.covers(va, h, x, level) && self.covers(vb, h, x, level))
    }

    /// What `a` gives `b` in one direction: true where `b` took anything.
    fn give(&mut self, a: usize, b: usize) -> bool {
        let mut moved = self.give_by(a, b, self.view_of(a));
        for was in self.nodes[a].was.clone() {
            let then = self.view_over(a, &was);
            moved |= self.give_by(a, b, then);
        }
        moved
    }

    /// `give`, `a` judging by view `va`.
    fn give_by(&mut self, a: usize, b: usize, va: View) -> bool {
        let vb = self.view_of(b);
        let ra = [Role::Sync, Role::Read].map(|l| self.opens(a, &va, l));
        let mut rb = [Role::Sync, Role::Read].map(|l| self.opens(b, &vb, l));
        // `b` also opens at sync each H whose grant to its node thing `a` holds, by that holder's
        // claim key at H's head, which `a` shows and `b` tests without H's role entries
        // (spec/sync-opens.md §4 Admissible).
        let bt = self.nodes[b].thing;
        // With holder stubs, also by the claim key of each holder `b` holds a role on, and the
        // public's (anyone's, spec/wire.md §8). At sync this is a claim key a holder's sync
        // secret derives, which the wire lacks: a claim key today derives from the holder's KEM
        // secret, which only its readers hold (notes/carriage-design.md, Why each part).
        let claims = |h: T| h == bt || (self.rule().holder_stubs && (h == PUBLIC || vb.roles.contains_key(&h)));
        rb[0].extend(va.grants.iter().filter(|&(&(h, _), &r)| claims(h) && r >= Role::Sync).map(|(&(_, t), _)| t).filter(|&t| self.point(&va.grants, t)));
        let commits = self.commits.clone();
        let on = |x: T, role_only: bool, has: &BTreeSet<C>| -> Vec<C> { has.iter().copied().filter(|&c| commits[c].on == x && (!role_only || commits[c].role())).collect() };
        let mut take: Vec<C> = vec![];
        let mut records: Set = Set::new();
        let mut kept: Vec<(T, C)> = vec![];
        // Thing units.
        // a node keeping X unread follows X as a stub too (spec/sync-set.md §2 Stubs)
        for &x in va.read.iter().chain(&va.stubs).chain(&va.kept) {
            let (a_read, b_read) = (va.read.contains(&x), vb.read.contains(&x));
            if !(vb.read.contains(&x) || vb.stubs.contains(&x) || vb.kept.contains(&x)) {
                continue;
            }
            let whole = a_read && b_read && self.shared((&va, &ra[1]), (&vb, &rb[1]), x, Role::Read);
            let stub = !whole
                && (!(a_read && b_read) || self.rule().lowered_stubs)
                && if self.rule().giver_judges_stubs {
                    ra[0].intersection(&rb[0]).any(|&h| self.covers_stub(a, &va, h, x))
                } else {
                    self.shared((&va, &ra[0]), (&vb, &rb[0]), x, Role::Sync) || self.shared((&va, &ra[1]), (&vb, &rb[1]), x, Role::Read)
                };
            if whole || stub {
                take.extend(on(x, !whole, &self.nodes[a].has));
                records.extend(std::iter::once(x).chain(self.chain(x)));
            }
        }
        // Wanted, judged by the giver alone.
        for &x in &vb.wanted {
            if va.holds(x) && ra[0].intersection(&rb[0]).any(|&h| self.covers(&va, h, x, Role::Sync)) {
                take.extend(on(x, true, &self.nodes[a].has));
                records.extend(std::iter::once(x).chain(self.chain(x)));
            }
        }
        // Kept units: reader to keeper, and keeper to reader or keeper.
        for &t in &vb.kept {
            if !self.shared((&va, &ra[0]), (&vb, &rb[0]), t, Role::Sync) {
                continue;
            }
            if va.read.contains(&t) {
                let has = self.nodes[a].has.clone();
                for x in va.readable(t) {
                    kept.extend(on(x, false, &has).into_iter().map(|c| (t, c)));
                }
                records.extend(std::iter::once(t).chain(self.chain(t)));
            } else if va.kept.contains(&t) {
                kept.extend(self.nodes[a].kept.get(&t).into_iter().flatten().map(|&c| (t, c)));
                records.extend(std::iter::once(t).chain(self.chain(t)));
            }
        }
        for &t in &va.kept {
            if vb.read.contains(&t) && self.shared((&va, &ra[0]), (&vb, &rb[0]), t, Role::Sync) {
                take.extend(self.nodes[a].kept.get(&t).into_iter().flatten().copied());
            }
        }
        let node = &mut self.nodes[b];
        let before = (node.has.len(), node.records.len(), node.kept.values().map(|k| k.len()).sum::<usize>());
        node.has.extend(take);
        node.records.extend(records);
        for (t, c) in kept {
            node.kept.entry(t).or_default().insert(c);
        }
        before != (node.has.len(), node.records.len(), node.kept.values().map(|k| k.len()).sum::<usize>())
    }

    /// Drops at node `n` what its view no longer holds: content of things not read, role commits
    /// of things not held, kept units of things not kept unread.
    pub fn prune(&mut self, n: usize) {
        loop {
            let v = self.view_of(n);
            let root = self.nodes[n].root;
            let own = self.own(n);
            let commits = &self.commits;
            let node = &mut self.nodes[n];
            let before = (node.has.clone(), node.kept.clone());
            // Lowered to kept unread: its kept unit starts from what the node held of it.
            for &t in &v.kept {
                let mine: Vec<C> = node.has.iter().copied().filter(|&c| commits[c].on == t).collect();
                node.kept.entry(t).or_default().extend(mine);
            }
            node.has.retain(|&c| {
                let x = commits[c].on;
                x == root || own.contains(&x) || v.read.contains(&x) || (commits[c].role() && (v.holds(x) || node.locators.iter().any(|&(_, t)| t == x)))
            });
            node.kept.retain(|t, _| v.kept.contains(t));
            if before == (node.has.clone(), node.kept.clone()) {
                node.was.clear();
                node.granted = false;
                return;
            }
        }
    }

    /// A pass between `a` and `b`: both ways until nothing moves.
    pub fn exchange(&mut self, a: usize, b: usize) {
        loop {
            let (x, y) = (self.give(a, b), self.give(b, a));
            if y {
                self.nodes[a].since.clear();
            }
            if x {
                self.nodes[b].since.clear();
            }
            if !(x || y) {
                break;
            }
        }
        for (m, p) in [(a, b), (b, a)] {
            self.nodes[m].since.insert(p);
            if self.nodes[m].since.len() + 1 == self.nodes.len() {
                self.prune(m);
            }
        }
    }

    /// Every pair exchanges until nothing moves, then every node releases what left (each pass
    /// in flight with every peer has ended); again until nothing moves.
    pub fn settle(&mut self) {
        loop {
            let before: Vec<_> = self.nodes.iter().map(|n| (n.has.clone(), n.records.clone(), n.kept.clone())).collect();
            loop {
                let mut moved = false;
                for a in 0..self.nodes.len() {
                    for b in 0..self.nodes.len() {
                        if a != b {
                            moved |= self.give(a, b);
                        }
                    }
                }
                if !moved {
                    break;
                }
            }
            for n in 0..self.nodes.len() {
                self.prune(n);
            }
            if before == self.nodes.iter().map(|n| (n.has.clone(), n.records.clone(), n.kept.clone())).collect::<Vec<_>>() {
                return;
            }
        }
    }

    /// The commits a node must get where it reads their thing: those a node holding the thing holds
    /// (read, as a stub or kept unread), or kept in a kept unit. A node redeeming a locator holds
    /// the role commits it was told and shares them with nobody.
    fn deliverable(&self) -> BTreeSet<C> {
        let mut out = BTreeSet::new();
        for (i, n) in self.nodes.iter().enumerate() {
            let v = self.view_of(i);
            out.extend(n.has.iter().copied().filter(|&c| {
                let x = self.commits[c].on;
                x == n.root || x == n.thing || v.holds(x)
            }));
            out.extend(n.kept.values().flatten().copied());
        }
        out
    }

    /// Node `n`'s view over every commit it could receive or holds, and every record a holder of
    /// its thing knows.
    pub fn oracle(&self, n: usize) -> View {
        let node = &self.nodes[n];
        // What it could receive (a commit only nodes not holding its thing hold reaches no one)
        // and what it holds.
        let all: BTreeSet<C> = self.deliverable().into_iter().chain(node.has.iter().copied()).filter(|&c| {
            let on = self.commits[c].on;
            on == node.root || !self.nodes.iter().any(|m| m.root == on)
        }).collect();
        // A record lives with its thing: known to the oracle where a node holding the thing knows
        // it; but a thing the node wants and holds no role on by its view: an asker with no role
        // there learns nothing (spec/sync-opens.md §4 Wanted).
        let v = self.view_of(n);
        let unfindable: Set = v.wanted.iter().copied().filter(|x| !v.roles.contains_key(x)).collect();
        let records: Set = (0..self.nodes.len())
            .flat_map(|m| {
                let v = self.view_of(m);
                let node = &self.nodes[m];
                node.records.iter().copied().filter(move |&x| v.holds(x) || x == node.thing || x == node.root).collect::<Vec<_>>()
            })
            .filter(|x| !unfindable.contains(x))
            .collect();
        let located = node.locators.iter().map(|&(_, x)| x).collect();
        self.view(&all, &records, &self.own(n), node.root, &located)
    }

    /// Where the settled net differs from the oracle: per node, a holding that differs, a commit
    /// on a thing it reads that it lacks, and a commit of a kept thing's readable closure (by a
    /// reader of it sharing an open with it) its kept unit lacks.
    pub fn check(&self) -> Vec<String> {
        let mut out = vec![];
        let all = self.deliverable();
        for n in 0..self.nodes.len() {
            let (v, o) = (self.view_of(n), self.oracle(n));
            // A stub the node holds no role on gets nothing: no open of it is the node's.
            let roled = |s: &Set| -> Set { s.iter().copied().filter(|y| o.roles.contains_key(y)).collect() };
            let (vs, os) = (roled(&v.stubs), roled(&o.stubs));
            for (what, a, b) in [("read", &v.read, &o.read), ("kept", &v.kept, &o.kept), ("stubs", &vs, &os)] {
                if a != b {
                    out.push(format!("node {n} {what} {a:?}, oracle {b:?}"));
                }
            }
            for &x in &o.read {
                let lacks: Vec<C> = all.iter().copied().filter(|&c| self.commits[c].on == x && !self.nodes[n].has.contains(&c)).collect();
                if !lacks.is_empty() {
                    out.push(format!("node {n} reads {x} lacking {lacks:?}"));
                }
            }
            for &t in &o.kept {
                let readers: Vec<usize> = (0..self.nodes.len()).filter(|&m| self.oracle(m).read.contains(&t)).collect();
                for m in readers {
                    let om = self.oracle(m);
                    let (on, omm) = (self.opens(n, &o, Role::Sync), self.opens(m, &om, Role::Sync));
                    if !self.shared((&o, &on), (&om, &omm), t, Role::Sync) {
                        continue;
                    }
                    let scope = om.readable(t);
                    let bag = self.nodes[n].kept.get(&t).cloned().unwrap_or_default();
                    let lacks: Vec<C> = all.iter().copied().filter(|&c| scope.contains(&self.commits[c].on) && !bag.contains(&c)).collect();
                    if !lacks.is_empty() {
                        out.push(format!("node {n} keeps {t} lacking {lacks:?} (reader {m})"));
                    }
                }
            }
            for &c in &self.nodes[n].has {
                let x = self.commits[c].on;
                if !self.commits[c].role() && x != self.nodes[n].root && x != self.nodes[n].thing && !o.read.contains(&x) {
                    out.push(format!("node {n} holds content {c} of {x} it does not read"));
                }
            }
        }
        out
    }
}

/// A small deterministic generator.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// A random history: `nodes` nodes and an account each two nodes share, things minted with an
/// account or another thing, grants (to node things, accounts, the public), strongs from roots
/// and things, values, written by nodes holding what they write and interleaved with
/// passes between random pairs and passes ending with some nodes away; then every pair settles.
pub fn history(seed: u64, nodes: usize, steps: usize, rule: Rule) -> Net {
    history_told(seed, nodes, steps, rule, true)
}

/// `history`, telling grantees their grants only where `tell`.
pub fn history_told(seed: u64, nodes: usize, steps: usize, rule: Rule, tell: bool) -> Net {
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut net = Net { parent: vec![None], rule: Some(rule), ..Net::default() };
    for _ in 0..nodes {
        net.node();
    }
    let accounts: Vec<T> = (0..nodes.div_ceil(2)).map(|_| net.mint(None)).collect();
    for n in 0..nodes {
        let a = accounts[n / 2];
        let (thing, root) = (net.nodes[n].thing, net.nodes[n].root);
        net.nodes[n].records.insert(a);
        net.write(n, a, Op::Grant(thing, Some(Role::Admin)));
        net.write(n, root, Op::Strong(a, true));
    }
    let roles = [Role::Sync, Role::Read, Role::Write, Role::Admin];
    for _ in 0..steps {
        let n = r.below(nodes);
        let v = net.view_of(n);
        let read: Vec<T> = v.read.iter().copied().collect();
        if read.is_empty() {
            continue;
        }
        let x = read[r.below(read.len())];
        match r.below(9) {
            0 | 1 => {
                let parent = if r.below(3) == 0 { accounts[r.below(accounts.len())] } else { x };
                if v.read.contains(&parent) {
                    net.make(n, Some(parent), x);
                }
            }
            2 => {
                // A strong to a thing the writer learned of (its record): a node finds a tid only
                // by what it syncs or is told.
                let known: Vec<T> = v.records.iter().copied().collect();
                let y = known[r.below(known.len())];
                if y != PUBLIC && !net.nodes.iter().any(|m| m.root == y) {
                    net.write(n, x, Op::Strong(y, r.below(4) != 0));
                }
            }
            3 => {
                let holders: Vec<T> = net.nodes.iter().map(|m| m.thing).chain(accounts.iter().copied()).chain([PUBLIC]).collect();
                let h = holders[r.below(holders.len())];
                let role = if r.below(5) == 0 { None } else { Some(roles[r.below(if h == PUBLIC { 2 } else { 4 })]) };
                if h != x && v.roles.get(&x).is_some_and(|&rr| rr == Role::Admin) {
                    // The grantee is told (a locator): it learns a grant only so or by syncing.
                    // Told to every node whose node thing holds sync or above on the holder,
                    // through any holders: a grantee through holders it holds no role entries of
                    // is told by nothing in the design (as on main), and the oracle cannot see that.
                    let c = net.write(n, x, Op::Grant(h, role));
                    let mut grants: BTreeMap<(T, T), Option<Role>> = latest(net.commits.iter().enumerate().filter_map(|(c, k)| match k.op {
                        Op::Grant(g, r) => Some((c, (g, k.on), r)),
                        _ => None,
                    }));
                    for t in 0..net.parent.len() {
                        if let Some(p) = net.parent[t] {
                            grants.entry((p, t)).or_insert(Some(Role::Admin));
                        }
                    }
                    let grants: BTreeMap<(T, T), Role> = grants.into_iter().filter_map(|(k, r)| r.map(|r| (k, r))).collect();
                    for m in 0..nodes {
                        let reach = roles_from(&grants, net.nodes[m].thing);
                        if tell && (h == PUBLIC || reach.get(&h).is_some_and(|&r| r >= Role::Sync)) {
                            net.tell(m, c);
                        }
                    }
                }
            }
            5 => {
                let (root, thing) = (net.nodes[n].root, net.nodes[n].thing);
                net.write(n, root, Op::Strong(x, x == thing || r.below(3) != 0));
            }
            _ => {
                net.write(n, x, Op::Value);
            }
        }
        if r.below(3) == 0 {
            let (a, b) = (r.below(nodes), r.below(nodes));
            if a != b {
                net.exchange(a, b);
            }
        }
        // a node's pass ends with the nodes connected now, the rest away: it releases what left
        // and judges by its view alone (spec/sync-set.md §3 Release: no absent peer is waited
        // for), but for a grant of its own, which waits for every node (`Node::granted`)
        let m = r.below(nodes);
        if r.below(6) == 0 && !net.nodes[m].granted {
            net.prune(m);
        }
    }
    net.settle();
    net
}
