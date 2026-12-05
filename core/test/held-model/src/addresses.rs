//! Every thing has an address (notes/carriage-design.md; the spec of branch `cleat-addresses`,
//! not main's), a greenfield model: what each node holds by its own view, and what syncing by
//! thing units and kept units under opens brings it, against an oracle holding every commit it
//! could receive.
//!
//! A thing's record names its mint admin (`parent`) or none (minted with a key: a node thing, an
//! account); it is independent once a `Promote` of it is held, or with no mint admin. Its record
//! grant is an admin grant from its mint admin, standing until a grant write on it names the mint
//! admin. A node's view is the commits it holds and the records it knows (the model hands a
//! thing's record chain with any unit of it). A grantee learns of a grant only by syncing or by
//! being told (`Net::tell`: a locator naming the target).
//!
//! The node closure (`Net::view`): the least state where a strong from the node root or a thing
//! read reaches X whose record is known; X is read at the node's role read or above (the walk goes
//! on), kept unread at sync (it stops), else not held; a strong to X whose record is unknown makes
//! X wanted. The node's role on X is its own things' and the public's effective role (through
//! holders) over the grants it counts: those on its own things, on what it holds, reaches by a
//! held strong or redeems a locator to. A read secret is abstracted to the role; a credential of H
//! at a level is the node's role on H at that level, a locator naming H, or a grant on H to its
//! node thing that the peer holds (claim keys at sync, tested without H's role entries).
//! Stubs: each holder on a chain of grants giving sync or above on a held thing, and the record
//! chain of each held thing up to its independent.
//!
//! Sync (`Net::exchange`): a node opens independent H at read or sync while it holds a credential
//! of H at that level and holds a thing H covers at it. Two nodes share X's thing unit when an
//! open both hold covers X at both: at read for two readers, any level where one side holds X as
//! a stub. A reader shares T's kept unit with a node keeping T unread under any open covering T
//! (readers hold kept units only toward keepers; between readers it carries nothing a thing unit
//! does not, so it is not modelled). A wanted thing is shared by a peer holding it that judges an
//! open both hold covers it, as a stub. A stub gets role commits alone; a keeper stores what a
//! reader gives (commits on T's readable closure by the reader's view) unread, opening only T's
//! role commits. A node releases what left its closure once it passed with every other node since
//! its commits last changed, and until then shares it as judged before the change (the event that
//! ends sharing is still sent).
//!
//! `Rule::SPEC` is the spec as written: an open of H covers X where H is X or on X's record chain;
//! stubs of held things alone; a stub-class unit shared where both sides judge an open covers it.
//! `Rule::FIX` is what the model found the design needs (tests/it/spec_addresses.rs: split units
//! fail every other):
//! - an open of H covers X where H's effective role on X is the level, through any holders: a
//!   referrer's readers open nothing on X's record chain when the referrer reaches X through a
//!   holder, so they could never find X (`Cover::Holders`);
//! - a thing a held strong reaches, and its record chain up to the first independent thing above
//!   it, are stubs: the node's role there is judged from those role entries, which it would
//!   otherwise follow only once it held the thing; a role given there later is learned so
//!   (`reached_stubs`);
//! - a stub-class unit is shared on the judgement of the side holding the thing: the other cannot
//!   judge coverage before it holds the role entries the unit brings (`giver_judges_stubs`).
//!
//! `Rule::CRED` is `FIX` under the epoch direction: nothing is promoted, a node opens each sharing
//! point (minted with a key, or holding a grant other than its record grant, by its view), and
//! each holder with sync or above on a thing held or reached is a stub, opened by the claim keys of
//! any holder the node holds a role on (`Opens::Shared`, `holder_stubs`).
//!
//! Abstracted: validity (any node holding a thing may write it), rotation and steps (an open's
//! credential is the role), the wire, stamps and deposits, holders always independent (a grant to
//! a dependent promotes it first, spec/permissions.md §3; a grant on a thing promotes it).
use std::collections::{BTreeMap, BTreeSet};

pub use crate::closure::Role;

pub type T = usize;
pub type C = usize;
pub type Set = BTreeSet<T>;

/// The public: an actor whose role counts as every node's (through holders), never a thing held.
pub const PUBLIC: T = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Sets a strong to this thing (`false`: removed); the latest commit per target wins.
    Strong(T, bool),
    /// Sets the holder's grant on the commit's thing (`None`: removed); the latest wins.
    Grant(T, Option<Role>),
    /// Gives the thing role secrets of its own.
    Promote,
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
        matches!(self.op, Op::Grant(..) | Op::Promote)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Node {
    /// The node thing: independent, the node's own.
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
    /// The peers it passed with since its commits last changed: it releases once that is every
    /// other node (all are connected).
    pub since: BTreeSet<usize>,
}

/// The rule and its controls (`Rule::SPEC` is the design).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    /// What an open of H covers.
    pub cover: Cover,
    /// Stubs of the derivation chain of each thing a held strong reaches (else of each thing held
    /// alone, as spec/sync-set.md §2 Stubs says).
    pub reached_stubs: bool,
    /// A thing unit one side holds in the stub class is shared where the side holding the thing
    /// judges an open both hold covers it (else where both judge so).
    pub giver_judges_stubs: bool,
    /// Control off: the public's role counts by its own grant on a thing's independent alone.
    pub public_through_holders: bool,
    /// Control off: no wanted things (a strong to a thing whose record is unknown brings nothing).
    pub wanted: bool,
    /// Which things a node opens (shows a credential of).
    pub opens: Opens,
    /// Each holder with sync or above on a thing the node holds or reaches is a stub, so its
    /// grants count and a chain through it is found without a unit carrying them (main: the
    /// holder's unit carries them; notes/carriage-design.md, Why each part).
    pub holder_stubs: bool,
}

/// Which things a node opens: each it holds a credential of (role at the level), covering a held
/// thing, and of this kind by its view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    /// Independent things: minted with a key, or promoted (`Op::Promote` held).
    Independent,
    /// Sharing points: minted with a key, or holding a grant other than its record grant, by the
    /// node's view (no promotion: notes/carriage-design.md, Why each part).
    Shared,
    /// Control: things minted with a key alone.
    KeyMinted,
}

/// What an open of H at a level covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    /// Control: the things whose independent is H.
    Independent,
    /// X where H is X or on X's record chain and H's effective role on X is the level
    /// (the branch's spec, sync-opens §4: Covers).
    RecordChain,
    /// X where H's effective role on X is the level, through any holders.
    Holders,
}

impl Rule {
    /// The spec as written.
    pub const SPEC: Rule = Rule { cover: Cover::RecordChain, reached_stubs: false, giver_judges_stubs: false, public_through_holders: true, wanted: true, opens: Opens::Independent, holder_stubs: false };
    /// The design with what the model found it needs.
    pub const FIX: Rule = Rule { cover: Cover::Holders, reached_stubs: true, giver_judges_stubs: true, ..Rule::SPEC };
    /// `FIX` under the epoch direction (notes/carriage-design.md): nothing is promoted, opens are
    /// per sharing point, and the holders on a held or reached thing's roster are stubs.
    pub const CRED: Rule = Rule { opens: Opens::Shared, holder_stubs: true, ..Rule::FIX };
}

#[derive(Clone, Debug, Default)]
pub struct Net {
    /// Per thing its mint admin (`None`: minted with a key). Thing 0 is the public.
    pub parent: Vec<Option<T>>,
    pub commits: Vec<Commit>,
    pub nodes: Vec<Node>,
    pub rule: Option<Rule>,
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
    pub promoted: Set,
    pub records: Set,
}

impl View {
    pub fn holds(&self, x: T) -> bool {
        self.read.contains(&x) || self.kept.contains(&x) || self.stubs.contains(&x)
    }
}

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
        let mut out = vec![];
        let mut y = x;
        while let Some(p) = self.parent[y] {
            if out.contains(&p) {
                break;
            }
            out.push(p);
            y = p;
        }
        out
    }

    /// `x`'s independent by `promoted`: the first thing from `x` up its record chain promoted or
    /// minted with a key.
    pub fn independent(&self, promoted: &Set, x: T) -> T {
        std::iter::once(x).chain(self.chain(x)).find(|&y| self.parent[y].is_none() || promoted.contains(&y)).unwrap_or(x)
    }

    /// Whether `h` is a thing the node opens by `rule.opens`, over the grants it counts and the
    /// promotions it holds.
    pub fn point(&self, grants: &BTreeMap<(T, T), Role>, promoted: &Set, h: T) -> bool {
        let keyed = self.parent[h].is_none();
        match self.rule().opens {
            Opens::Independent => keyed || promoted.contains(&h),
            Opens::Shared => keyed || grants.keys().any(|&(g, t)| t == h && Some(g) != self.parent[h]),
            Opens::KeyMinted => keyed,
        }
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

    /// What a node holds over commits `has` and records `records`, its own things `own`, its root
    /// `root` and the locators' targets `located` (each counted as reached): the least state of
    /// the walk (module doc).
    pub fn view(&self, has: &BTreeSet<C>, records: &Set, own: &[T], root: T, located: &Set) -> View {
        let rule = self.rule();
        let known = |x: &T| records.contains(x);
        let promoted: Set = has.iter().filter(|&&c| self.commits[c].op == Op::Promote).map(|&c| self.commits[c].on).collect();
        let strongs = |from: T| -> Vec<T> {
            latest(has.iter().filter_map(|&c| match self.commits[c] {
                Commit { on, op: Op::Strong(y, s) } if on == from => Some((c, y, s)),
                _ => None,
            }))
            .into_iter()
            .filter(|&(_, s)| s)
            .map(|(y, _)| y)
            .collect()
        };
        let mut counted: Set = own.iter().copied().chain(located.iter().copied().filter(known)).collect();
        loop {
            let mut grants = latest(has.iter().filter_map(|&c| match self.commits[c] {
                Commit { on, op: Op::Grant(h, r) } if counted.contains(&on) => Some((c, (h, on), r)),
                _ => None,
            }));
            for &x in &counted {
                if let (Some(p), true) = (self.parent[x], known(&x)) {
                    grants.entry((p, x)).or_insert(Some(Role::Admin));
                }
            }
            let grants: BTreeMap<(T, T), Role> = grants.into_iter().filter_map(|(k, r)| r.map(|r| (k, r))).collect();
            let mut roles: BTreeMap<T, Role> = BTreeMap::new();
            let mut add = |m: BTreeMap<T, Role>| {
                for (t, r) in m {
                    let e = roles.entry(t).or_insert(r);
                    *e = (*e).max(r);
                }
            };
            for &o in own {
                add(Net::roles_from(&grants, o));
            }
            if rule.public_through_holders {
                let mut p = Net::roles_from(&grants, PUBLIC);
                p.remove(&PUBLIC);
                add(p);
            } else {
                let direct: BTreeMap<T, Role> = (0..self.parent.len())
                    .filter_map(|x| grants.get(&(PUBLIC, self.independent(&promoted, x))).map(|&r| (x, r)))
                    .collect();
                add(direct);
            }
            let role = |x: &T| roles.get(x).copied();
            // The walk.
            let (mut read, mut kept, mut wanted, mut reached) = (Set::new(), Set::new(), Set::new(), Set::new());
            let mut todo = vec![root];
            let mut seen = Set::from([root]);
            while let Some(x) = todo.pop() {
                for y in strongs(x) {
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
                    match role(&y) {
                        Some(r) if r >= Role::Read => {
                            read.insert(y);
                            todo.push(y);
                        }
                        Some(Role::Sync) => {
                            kept.insert(y);
                        }
                        _ => {}
                    }
                }
            }
            read.remove(&root);
            // Stubs: derivation chains and chain holders.
            let mut stubs = Set::new();
            let derived: Vec<T> = if rule.reached_stubs { reached.iter().copied().collect() } else { read.iter().chain(&kept).copied().collect() };
            // The derivation chain; with `reached_stubs`, the record chain up to the first
            // independent thing above X: X's mint admin holds its record grant, so the walk up
            // finds a role through it whether or not X was promoted.
            // A locator's target is followed while the locator stands (spec/sync-set.md §5).
            stubs.extend(located.iter().copied().filter(known));
            let promoted_now = promoted.clone();
            let stop = |y: T| self.point(&grants, &promoted_now, y);
            for x in derived {
                if rule.reached_stubs {
                    // X itself, so a role there given later is learned.
                    stubs.insert(x);
                }
                for y in self.chain(x) {
                    if !rule.reached_stubs && stop(x) {
                        break;
                    }
                    stubs.insert(y);
                    if stop(y) {
                        break;
                    }
                }
            }
            for &x in read.iter().chain(&kept) {
                // Every holder on a chain giving sync or above, not only the best chain's: a
                // second chain's holder is found only by its own role entries.
                let _ = role(&x);
                for (&h, _) in roles.iter().filter(|&(h, &rh)| rh >= Role::Sync && !own.contains(h) && *h != PUBLIC && *h != x) {
                    if Net::roles_from(&grants, h).get(&x).is_some_and(|&rx| rx >= Role::Sync) {
                        stubs.insert(h);
                    }
                }
            }
            if rule.holder_stubs {
                let held: Set = read.iter().chain(&kept).chain(&reached).copied().collect();
                for (&(h, x), &r) in &grants {
                    if r >= Role::Sync && h != PUBLIC && held.contains(&x) {
                        // A holder whose record the node lacks is wanted, as a strong's target is.
                        if known(&h) {
                            stubs.insert(h);
                        } else if rule.wanted {
                            wanted.insert(h);
                        }
                    }
                }
            }
            stubs.retain(|y| known(y) && !read.contains(y) && !kept.contains(y) && !own.contains(y) && *y != root);
            let next: Set = own.iter().copied().chain(located.iter().copied().filter(known)).chain(reached).chain(stubs.iter().copied()).collect();
            if next == counted {
                return View { read, kept, stubs, wanted, roles, grants, promoted, records: records.clone() };
            }
            counted = next;
        }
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
    pub fn covers(&self, v: &View, h: T, x: T, level: Role) -> bool {
        let on_chain = match self.rule().cover {
            Cover::Independent => self.independent(&v.promoted, x) == h,
            Cover::RecordChain => h == x || self.chain(x).contains(&h),
            Cover::Holders => true,
        };
        on_chain && Net::roles_from(&v.grants, h).get(&x).is_some_and(|&r| r >= level)
    }

    /// The independent things node `n` opens at `level` by view `v`: each it holds a credential of
    /// and covering a thing it holds at that level, or named by a locator it redeems.
    pub fn opens(&self, n: usize, v: &View, level: Role) -> Set {
        let held: Set = v.read.iter().chain(&v.kept).chain(&v.stubs).copied().collect();
        let mut out = Set::new();
        let candidates: Vec<T> = v.roles.keys().copied().filter(|&h| h != PUBLIC).collect();
        for &x in &held {
            for &h in &candidates {
                if self.point(&v.grants, &v.promoted, h) && v.roles.get(&h).is_some_and(|&r| r >= level) && self.covers(v, h, x, level) {
                    out.insert(h);
                }
            }
        }
        // A locator opens the thing it names at sync by claim keys at the head a Head answer
        // names (spec/sync-set.md §4), before the node holds any of its role entries; the model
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

    /// The readable closure of `t` by view `v`: `t`, and what strongs reach from it through
    /// things `t`'s keys open, that they open.
    pub fn readable(&self, v: &View, has: &BTreeSet<C>, t: T) -> Set {
        let keys = Net::roles_from(&v.grants, t);
        let opens = |x: &T| keys.get(x).is_some_and(|&r| r >= Role::Read);
        let mut seen = Set::from([t]);
        let mut todo = vec![t];
        while let Some(x) = todo.pop() {
            let ys: Vec<T> = latest(has.iter().filter_map(|&c| match self.commits[c] {
                Commit { on, op: Op::Strong(y, s) } if on == x => Some((c, y, s)),
                _ => None,
            }))
            .into_iter()
            .filter(|&(y, s)| s && opens(&y))
            .map(|(y, _)| y)
            .collect();
            for y in ys {
                if seen.insert(y) {
                    todo.push(y);
                }
            }
        }
        seen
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
        rb[0].extend(va.grants.iter().filter(|&(&(h, _), &r)| claims(h) && r >= Role::Sync).map(|(&(_, t), _)| t).filter(|&t| self.point(&va.grants, &va.promoted, t)));
        let commits = self.commits.clone();
        let on = |x: T, role_only: bool, has: &BTreeSet<C>| -> Vec<C> { has.iter().copied().filter(|&c| commits[c].on == x && (!role_only || commits[c].role())).collect() };
        let mut take: Vec<C> = vec![];
        let mut records: Set = Set::new();
        let mut kept: Vec<(T, C)> = vec![];
        // Thing units.
        for &x in va.read.iter().chain(&va.stubs) {
            let (a_read, b_read) = (va.read.contains(&x), vb.read.contains(&x));
            if !(vb.read.contains(&x) || vb.stubs.contains(&x)) {
                continue;
            }
            let ok = if a_read && b_read {
                self.shared((&va, &ra[1]), (&vb, &rb[1]), x, Role::Read)
            } else if self.rule().giver_judges_stubs {
                ra[0].intersection(&rb[0]).any(|&h| self.covers(&va, h, x, Role::Sync))
            } else {
                self.shared((&va, &ra[0]), (&vb, &rb[0]), x, Role::Sync) || self.shared((&va, &ra[1]), (&vb, &rb[1]), x, Role::Read)
            };
            if ok {
                take.extend(on(x, !b_read || !a_read, &self.nodes[a].has));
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
                for x in self.readable(&va, &has, t) {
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
        // A record lives with its thing: known to the oracle where a node holding the thing knows it.
        let records: Set = (0..self.nodes.len())
            .flat_map(|m| {
                let v = self.view_of(m);
                let node = &self.nodes[m];
                node.records.iter().copied().filter(move |&x| v.holds(x) || x == node.thing || x == node.root).collect::<Vec<_>>()
            })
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
                    let scope = self.readable(&om, &all, t);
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
/// account or another thing, grants (to node things, accounts, the public), strongs from roots and
/// things, promotions, values, written by nodes holding what they write and interleaved with
/// passes between random pairs; then every pair settles.
pub fn history(seed: u64, nodes: usize, steps: usize, rule: Rule) -> Net {
    history_told(seed, nodes, steps, rule, true)
}

/// `history`, telling grantees their grants only where `tell`. Under a rule whose opens are not
/// per independent thing nothing is promoted (the epoch direction has no promotion).
pub fn history_told(seed: u64, nodes: usize, steps: usize, rule: Rule, tell: bool) -> Net {
    let promote = rule.opens == Opens::Independent;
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
                    // A grant other than the record grant gives the thing secrets of its own
                    // (spec/crypto.md §4 Holders); the grantee is told (a locator): it learns a
                    // grant only so or by syncing.
                    if promote && net.parent[x] != Some(h) && !v.promoted.contains(&x) {
                        net.write(n, x, Op::Promote);
                    }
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
                        let reach = Net::roles_from(&grants, net.nodes[m].thing);
                        if tell && (h == PUBLIC || reach.get(&h).is_some_and(|&r| r >= Role::Sync)) {
                            net.tell(m, c);
                        }
                    }
                }
            }
            4 => {
                if promote && v.roles.get(&x).is_some_and(|&rr| rr == Role::Admin) {
                    net.write(n, x, Op::Promote);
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
    }
    net.settle();
    net
}
