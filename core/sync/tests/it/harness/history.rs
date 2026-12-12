//! The reference check (notes/test-properties.md, The reference check and sims): scripted
//! histories of minting, strongs added and removed, grants to accounts and to things (so chains
//! occur), lowering, removing, rotating, pairing, removing a node and faults over a few nodes of
//! fewer accounts; at quiet (`check`) a node reads a thing only as its account's twin, handed every
//! commit, reads it (`reads_clauses`), no needed body is deleted everywhere, no node keeps an entry
//! of a body it judges invalid, and both ends of a connection hold one shared set.
//!
//! A history's writes are `Step`s played through the product's engine flows at one node, which
//! sync then carries. Each commit a step writes is handed to the reference as it is written;
//! what sync itself writes (rotations it makes due, addenda, the fires it sends) is handed
//! at the check, from every node. The one excuse (a holder overlooked by an epoch, spec/keys.md
//! §14 Overlooked) is computed from the history's own record of what each node surely received,
//! never from a node under test.

use super::{Step, World};
use osis_base::{Ak, CommitId, Role, Tid, Value};
use osis_engine::flows::Done;
use osis_engine::flows::grants::Lowering;
use osis_engine::local_peer::{Package, Peer};
use osis_engine::sync::{Holding, Unit};
use osis_engine::{Engine, Ingested, Mutation};
use osis_schema::core_types::{self as ct, Grant};
use std::collections::{BTreeMap, BTreeSet};

/// The role a history grants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Gives {
    /// Sync: the holder's nodes keep the thing's unit in a blind store.
    Syncs,
    Reads,
    Writes,
}

impl Gives {
    pub fn role(self) -> Role {
        match self {
            Gives::Syncs => Role::Sync,
            Gives::Reads => Role::Read,
            Gives::Writes => Role::Write,
        }
    }

    /// The next role down (shrinking).
    pub fn lesser(self) -> Option<Gives> {
        match self {
            Gives::Writes => Some(Gives::Reads),
            Gives::Reads => Some(Gives::Syncs),
            Gives::Syncs => None,
        }
    }
}

/// Who a grant names: node j's account, thing k (thing k's readers hold the role through it),
/// or the public (spec/permissions.md §1.2: every party reads by it, at most read).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Holder {
    Node(usize),
    Thing(usize),
    Public,
}

/// Printed as a script names it (`Holder::Node(1)`), so a printed step pastes into a test.
impl std::fmt::Debug for Holder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Holder::Node(j) => write!(f, "Holder::Node({j})"),
            Holder::Thing(k) => write!(f, "Holder::Thing({k})"),
            Holder::Public => write!(f, "Holder::Public"),
        }
    }
}

/// The one aspect a history writes.
pub fn value_ak() -> Ak {
    Ak::new("u:v.0").expect("aspect key")
}

/// A history thing's mint admin: the account of the node that minted it, or thing k.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MintAdmin {
    Root(Tid),
    Thing(usize),
}

/// A grant, a change of keys or a value write, for the excuse and lost writes: the node that
/// made it and what that node had surely received then (`Made::know`).
#[derive(Clone, Debug)]
struct Event {
    thing: usize,
    /// The holder's account for a grant to an account, a lowering included; `None` for any
    /// other.
    granted: Option<Tid>,
    /// The commit of a value write; `None` for a grant or a rotation.
    wrote: Option<CommitId>,
    /// A change of the thing's read keys, for the excuse: a rotation, a removal below read, a
    /// grant to the public or a thing.
    rekeys: bool,
    /// Every commit the write made (the value write's, a grant's or rotation's), each lost when a
    /// release takes it unreceived (`lost_writes`).
    commits: Vec<CommitId>,
    node: usize,
    known: BTreeSet<usize>,
}

/// What a history made, carried with the world (copied with it).
#[derive(Clone, Default)]
pub struct Made {
    /// Things minted (`Step::New`, `Step::NewIn`), by index, with the node that minted them.
    pub things: Vec<(Tid, usize)>,
    /// What each thing was minted with.
    pub minted_with: Vec<MintAdmin>,
    /// Each value written, with the commit that wrote it (values are unique).
    pub values: BTreeMap<String, CommitId>,
    /// Commits handed to the reference, in the order seen.
    pub handed: Vec<Package>,
    handed_ids: BTreeSet<CommitId>,
    /// The commits that minted the things (each writes its thing's first value).
    mintings: BTreeSet<CommitId>,
    written: u64,
    /// Things whose record grant a removal took (the roster then shows no mint admin either).
    record_gone: BTreeSet<usize>,
    /// Grants to accounts and changes of keys, in the order made.
    events: Vec<Event>,
    /// Per node, the events it surely received: its own, and each held by a node it shared a run
    /// with on a clean network (no partition between them, both on, no loss); a value write only
    /// where the node's account's node closure held the write's thing at that run, by the model
    /// of what was handed then (`ran`).
    know: Vec<BTreeSet<usize>>,
    /// Per write (by event), the nodes that surely received it when a node of its writer's
    /// account next took a strong away or lowered a role (a step that may release its thing):
    /// what a release after it could still lose (`lost_writes`).
    froze: BTreeMap<usize, BTreeSet<usize>>,
    /// Hand commits to the reference; off, a step only writes.
    pub harvest: bool,
    /// Things held by no node at some quiet run (`ran`): gone for everyone, a strong to one
    /// holds nothing from then on (spec/sync-set.md §3 A thing goes when its last reference goes).
    gone: BTreeSet<usize>,
    /// The locators redeemed and followed, by (account, target), each until a quiet run finds
    /// its account's twin holding the target (`quiet_held`); the twins follow them too.
    pub(crate) told: BTreeMap<(Tid, Tid), osis_blob::Locator>,
    /// The reference `quiet_held` reads, fed what was handed since its last quiet run (made at
    /// the first; a copy of the world copies it).
    quiet: Option<QuietRef>,
    /// Per account, its first node as it stood at the world's setup (`world_of`): the reference's
    /// twins (`Refs`).
    twins: Option<Twins>,
}

/// Per account, a node of it as an exact copy (`Engine::test_copy`), behind a lock (a world is
/// `Send`); cloned, each an exact copy sharing nothing.
struct Twins(std::sync::Mutex<Vec<(Tid, Peer)>>);

impl Clone for Twins {
    fn clone(&self) -> Twins {
        Twins(std::sync::Mutex::new(self.copies()))
    }
}

impl Twins {
    fn copies(&self) -> Vec<(Tid, Peer)> {
        self.0.lock().unwrap().iter_mut().map(|(a, p)| (*a, p.copy().expect("twin copy"))).collect()
    }
}

/// An exact copy of node `i` (`Engine::test_copy`) as a `Peer` on a clock of its own: it never
/// writes into the world (no restart: its disks are not the engine's).
fn twin(w: &mut World, i: usize) -> Peer {
    let clock = std::sync::Arc::new(osis_base::ManualClock::new(w.now()));
    let c: std::sync::Arc<dyn osis_base::Clock> = clock.clone();
    let mut engine = w.engine(i).test_copy(c).expect("twin");
    let events = engine.subscribe();
    let mem = || (osis_store::MemoryBackend::new(), osis_store::MemoryRoot::new());
    let (backend, root) = mem();
    Peer { engine, clock, backend, root, blob_disk: mem(), events, restarts: 0, discarded: Vec::new(), discards: 0, redelivered: 0, pulled_anew: BTreeSet::new(), given: BTreeSet::new(), entries: Default::default() }
}

/// The reference (spec: a node of each account handed every commit directly; sync's property is
/// perfect delivery to whoever holds a thing): per account, its twin (`Made::twins`) handed
/// every commit any node wrote. Each reads what a node of its account reads with nothing
/// missing: a thing enters it only as the account's node closure enters it (spec/sync-set.md
/// §2 First entry), so no one engine could read every account's things.
pub struct Refs {
    /// The world's number (`World::id`), naming each twin handed out (`Refs::accounts`).
    world: u32,
    twins: Vec<(Tid, Peer)>,
}

impl Refs {
    /// Account `a`'s twin.
    pub fn of(&mut self, a: &Tid) -> &mut Peer {
        self.accounts().find(|(x, _)| *x == a).expect("a twin of every account").1
    }

    /// Whether account `a`'s twin's node closure holds `t` (`false`: no twin of `a`).
    fn holds(&mut self, a: &Tid, t: &Tid) -> bool {
        self.twins.iter_mut().find(|(x, _)| x == a).is_some_and(|(_, p)| p.engine.closure_holds(t))
    }

    /// Whether account `a`'s twin holds write or above on `t` (`false`: no twin of `a`).
    fn writes(&mut self, a: &Tid, t: &Tid) -> bool {
        self.twins.iter_mut().find(|(x, _)| x == a).is_some_and(|(_, p)| p.engine.role_on(t).ok().flatten() >= Some(Role::Write))
    }

    fn all(&mut self) -> impl Iterator<Item = &mut Peer> {
        self.accounts().map(|(_, p)| p)
    }

    /// Every twin with its account, each named as the engine copy this thread runs as it is
    /// handed out (debug builds, `osis_base::trace::copy`: `w<world>.r<k>`, the k-th account's).
    fn accounts(&mut self) -> impl Iterator<Item = (&Tid, &mut Peer)> {
        let world = self.world;
        self.twins.iter_mut().enumerate().map(move |(k, (a, p))| {
            #[cfg(debug_assertions)]
            osis_base::trace::set_copy(osis_base::trace::Copy { world, kind: 'r', index: k as u32 });
            let _ = (world, k);
            (&*a, p)
        })
    }
}

/// The reference behind a lock (a world is `Send`); cloned, an exact copy sharing nothing, so
/// copies of one world never feed one reference.
struct QuietRef(std::sync::Mutex<Quiet>);

impl Clone for QuietRef {
    fn clone(&self) -> QuietRef {
        let mut q = self.0.lock().unwrap();
        let refs = Refs { world: q.refs.world, twins: q.refs.twins.iter_mut().map(|(a, p)| (*a, p.copy().expect("reference copy"))).collect() };
        QuietRef(std::sync::Mutex::new(Quiet { refs, fed: q.fed, waiting: q.waiting.clone() }))
    }
}

/// An incremental reference: the packages handed so far fed, those that did not take yet kept.
struct Quiet {
    refs: Refs,
    fed: usize,
    waiting: Vec<Package>,
}

impl Made {
    fn value(&mut self) -> String {
        self.written += 1;
        format!("v{}", self.written)
    }

    /// A change of `thing`'s keys or roles by `node`, writing `done`'s commits.
    fn event(&mut self, thing: usize, granted: Option<Tid>, rekeys: bool, done: Done, node: usize) {
        self.push(Event { thing, granted, wrote: None, rekeys, commits: done.commits, node, known: BTreeSet::new() });
    }

    /// A value write of `thing` by `node` in commit `c`.
    fn wrote(&mut self, thing: usize, c: CommitId, node: usize) {
        self.push(Event { thing, granted: None, wrote: Some(c), rekeys: false, commits: vec![c], node, known: BTreeSet::new() });
    }

    fn push(&mut self, mut e: Event) {
        let n = self.events.len();
        if self.know.len() <= e.node {
            self.know.resize(e.node + 1, BTreeSet::new());
        }
        e.known = self.know[e.node].clone();
        self.know[e.node].insert(n);
        self.events.push(e);
    }
}

/// After a run: every set of nodes connected on a clean network shares what each surely received.
/// A node fetches a thing's values only while it syncs the thing, so a value write is shared with
/// the nodes whose account's twin holds its thing at this run (`quiet_held`: a run with every node on and connected; at any other run a value
/// write is surely received by no further node, which can only count a write lost that no node
/// holds at the check, `lost_writes`).
pub fn ran(w: &mut World) {
    if !w.net.loss.none() || !w.liars.is_empty() {
        return;
    }
    let held = quiet_held(w).unwrap_or_default();
    // per node, the history things its account's twin holds now
    let synced: Vec<BTreeSet<usize>> = (0..w.len()).map(|i| w.node(i).account.and_then(|a| held.get(&a).cloned()).unwrap_or_default()).collect();
    let n = w.len();
    w.history.know.resize(n.max(w.history.know.len()), BTreeSet::new());
    let on: Vec<usize> = (0..n).filter(|i| w.online(*i)).collect();
    let mut seen = BTreeSet::new();
    for &a in &on {
        if !seen.insert(a) {
            continue;
        }
        let mut comp = vec![a];
        let mut k = 0;
        while k < comp.len() {
            let x = comp[k];
            for &y in &on {
                if !w.net.cut_off.contains(&(x.min(y), x.max(y))) && seen.insert(y) {
                    comp.push(y);
                }
            }
            k += 1;
        }
        let all: BTreeSet<usize> = comp.iter().flat_map(|i| w.history.know[*i].clone()).collect();
        for i in comp {
            let h = &w.history;
            let takes = |n: &usize| h.know[i].contains(n) || h.events[*n].wrote.is_none() || synced[i].contains(&h.events[*n].thing);
            w.history.know[i] = all.iter().copied().filter(takes).collect();
        }
    }
}

/// At a quiet run (every node on and connected on a clean network), per account the history
/// things its twin's node closure holds, the reference fed what was handed since it was last read
/// (`Made::quiet`); `None` at any other run. A thing no twin holds or follows (as a stub, or
/// kept in a blind store) is held by no node: gone (`Made::gone`). A followed locator whose target its
/// account's twin holds is followed no more (spec/links.md §5 Redeeming a locator).
fn quiet_held(w: &mut World) -> Option<BTreeMap<Tid, BTreeSet<usize>>> {
    if !w.net.cut_off.is_empty() || (0..w.len()).any(|i| !w.online(i)) || !w.history.harvest || w.history.things.is_empty() {
        return None;
    }
    for i in 0..w.len() {
        harvest(w, i);
    }
    let now = w.now();
    let mut qr = w.history.quiet.take().unwrap_or_else(|| QuietRef(std::sync::Mutex::new(Quiet { refs: twins(w), fed: 0, waiting: Vec::new() })));
    let q = qr.0.get_mut().unwrap();
    // a copied world's reference is its own
    q.refs.world = w.id;
    let new: Vec<Package> = w.history.handed[q.fed..].to_vec();
    q.fed = w.history.handed.len();
    for pk in new {
        let id = pk.id;
        q.waiting.push(pk);
        for i in 0..w.len() {
            q.waiting.extend(w.engine(i).package(&id).ok().flatten());
        }
    }
    let Quiet { refs, waiting, .. } = q;
    follow_told(refs, &w.history.told);
    // kept while any twin refuses it (one whose account does not hold its thing may never take it)
    let mut refused = BTreeSet::new();
    for p in refs.all() {
        refused.extend(hand(p, waiting, now));
    }
    waiting.retain(|pk| refused.contains(&pk.id));
    let things: Vec<Tid> = w.history.things.iter().map(|x| x.0).collect();
    let mut held = BTreeMap::new();
    let mut followed = BTreeSet::new();
    for (a, p) in refs.accounts() {
        let set = p.engine.sync_set().expect("twin sync set");
        let mut mine = BTreeSet::new();
        for (k, t) in things.iter().enumerate() {
            if p.engine.closure_holds(t) {
                mine.insert(k);
            }
            if p.engine.closure_holds(t) || set.ids.contains_key(&Unit::thing(*t)) || set.ids.contains_key(&Unit::kept(*t)) {
                followed.insert(k);
            }
        }
        held.insert(*a, mine);
    }
    for k in 0..things.len() {
        if !followed.contains(&k) {
            w.history.gone.insert(k);
        }
    }
    w.history.told.retain(|(a, t), _| !held.get(a).is_some_and(|h| things.iter().position(|x| x == t).is_some_and(|k| h.contains(&k))));
    w.history.quiet = Some(qr);
    Some(held)
}

/// Each twin follows the locators its account follows (`Made::told`).
fn follow_told(refs: &mut Refs, told: &BTreeMap<(Tid, Tid), osis_blob::Locator>) {
    for (a, p) in refs.twins.iter_mut() {
        for ((acct, _), l) in told {
            if acct == a {
                p.engine.follow_locator(l).expect("a twin follows a locator");
            }
        }
    }
}

/// Hands the reference every commit node `i` holds that it has not been handed: none of a node
/// acting for no account (removed), whose twin is none and whose erasing takes what it alone held.
pub fn harvest(w: &mut World, i: usize) {
    if !w.history.harvest || !w.online(i) || w.node(i).account.is_none() {
        return;
    }
    let e = w.engine(i);
    let ids = e.commit_ids();
    let mut new = Vec::new();
    for id in ids {
        if !w.history.handed_ids.contains(&id) {
            new.extend(w.engine(i).package(&id).ok().flatten());
        }
    }
    for pk in new {
        w.history.handed_ids.insert(pk.id);
        w.history.handed.push(pk);
    }
}

/// Adds (`on`) or removes a strong from `from`'s `holds.0` to `to` in `m`.
pub(crate) fn strong_in(m: &mut Mutation, from: Tid, to: Tid, on: bool) -> osis_engine::Result<()> {
    let v = Value::Strong(to);
    m.op(from, &ct::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: if on { osis_crdt::Op::Add(v) } else { osis_crdt::Op::Remove(v) } })?;
    Ok(())
}



/// The node a history write is made by.
fn writer(s: &Step) -> Option<usize> {
    match s {
        Step::New(i) | Step::NewIn(i, _) | Step::Write(i, _) | Step::Grant(i, ..) | Step::Give(i, ..) | Step::Lower(i, ..) | Step::Remove(i, ..) | Step::Rotate(i, _) | Step::Strong(i, ..) | Step::Unstrong(i, ..) | Step::Pair(i) | Step::Unpair(i, _) | Step::Redeem(i, _) => Some(*i),
        _ => None,
    }
}

/// Plays one history write; a note of what came of it.
pub fn step(w: &mut World, s: &Step) -> String {
    let Some(i) = writer(s) else { return String::new() };
    if i >= w.len() || !w.online(i) {
        return "skipped: no such node, or off".into();
    }
    if w.node(i).account.is_none() {
        return "skipped: no account".into();
    }
    let r: Result<String, String> = match s {
        Step::New(_) => make(w, i, None),
        Step::NewIn(_, k) => make(w, i, Some(*k)),
        Step::Write(_, k) => {
            let Some(t) = thing(w, *k) else { return "skipped: no such thing".into() };
            let v = w.history.value();
            match w.write(i, |e| {
                let mut m = Mutation::new();
                m.set(t, &value_ak(), &Value::Str(v.clone()))?;
                e.commit(m)
            }) {
                Ok(c) => {
                    w.history.values.extend(c.map(|c| (v.clone(), c)));
                    if let Some(c) = c {
                        w.history.wrote(*k, c, i);
                    }
                    Ok(v)
                }
                Err(e) => Err(e.to_string()),
            }
        }
        Step::Grant(_, k, j, g) => {
            // a rule test's shorthand: the role given, node j told of it (node i's locator,
            // redeemed), then node j holds the thing from its account
            let r = give(w, i, *k, Holder::Node(*j), *g);
            if r.is_ok() && w.online(*j) {
                if let Some(t) = thing(w, *k)
                    && let Some(l) = w.locator(i, t)
                {
                    redeem_locator(w, *j, t, &l);
                }
                let _ = strong(w, *j, None, *k, true);
            }
            r
        }
        Step::Give(_, k, h, g) => give(w, i, *k, *h, *g),
        Step::Lower(_, k, h, g) => lower(w, i, *k, *h, Some(*g)),
        Step::Remove(_, k, h) => lower(w, i, *k, *h, None),
        Step::Rotate(_, k) => {
            let Some(t) = thing(w, *k) else { return "skipped: no such thing".into() };
            match w.write(i, |e| e.set_actor(&t, true)) {
                Ok(done) => {
                    w.history.event(*k, None, true, done, i);
                    Ok(String::new())
                }
                Err(e) => Err(e.to_string()),
            }
        }
        Step::Strong(_, from, k) => strong(w, i, *from, *k, true),
        Step::Unstrong(_, from, k) => {
            // its own writes fall with what it releases (issues/honest-runs-notify.md)
            w.expect_fallen(i);
            strong(w, i, *from, *k, false)
        }
        Step::Pair(_) => {
            let n = w.pair(i);
            w.history.know.resize(n + 1, BTreeSet::new());
            Ok(format!("node {n}"))
        }
        Step::Unpair(_, j) => unpair(w, i, *j),
        Step::Redeem(_, k) => redeem(w, i, *k),
        _ => return String::new(),
    };
    if r.is_ok() && matches!(s, Step::Unstrong(..) | Step::Lower(..) | Step::Remove(..)) {
        freeze(w, i);
    }
    match r {
        Ok(note) => {
            harvest(w, i);
            note
        }
        Err(e) => format!("refused: {e}"),
    }
}

/// Node `i` may have released a thing: each write by its account not frozen yet keeps the
/// nodes that surely received it now (`Made::froze`).
fn freeze(w: &mut World, i: usize) {
    let account = w.node(i).account;
    let h = &w.history;
    let due: Vec<usize> = h.events.iter().enumerate().filter(|(n, e)| !e.commits.is_empty() && !h.froze.contains_key(n) && w.node(e.node).account == account).map(|(n, _)| n).collect();
    let knew: Vec<(usize, BTreeSet<usize>)> = due.into_iter().map(|n| (n, (0..h.know.len()).filter(|j| h.know[*j].contains(&n)).collect())).collect();
    w.history.froze.extend(knew);
}

/// Node `i` removes node `j` from its account (`Engine::remove_node`, erasing, as the product's
/// `remove_node`); node `j` acts for no account from then on. Never an account's first node: its
/// copy is the account's twin in the reference (`Refs`). The history removes only a node that
/// wrote nothing (`history`): what a removed node wrote and no other node received goes with its
/// erasing, strongs and grants too; the oracle tracks values, grants and rotations as lost.
fn unpair(w: &mut World, i: usize, j: usize) -> Result<String, String> {
    let a = w.node(i).account.ok_or("no account")?;
    if j >= w.len() || j == i || j < w.history.twins.as_ref().map_or(0, |t| t.0.lock().unwrap().len()) || w.node(j).account != Some(a) {
        return Ok("skipped: not another removable node of the account".into());
    }
    let node = w.nodes[j].node.engine().tid();
    // node j loses read on what the account reads; Interim (issues/removed-node-told-stranded.md)
    w.expect_lost(j);
    let also: Vec<Tid> = w.node(i).profile.into_iter().collect();
    let r = w.write(i, |e| e.remove_node(&a, &node, false, &also));
    let unknown = r.as_ref().is_err_and(osis_engine::Error::is_store);
    let r = r.map(|_| String::new()).map_err(|e| e.to_string());
    // a removal failing with its outcome unknown may have applied (`stands`)
    if r.is_ok() || (unknown && w.online(i) && !w.engine(i).roster(&a).contains_key(&node)) {
        // node j erases what it holds: the account's writes not surely received elsewhere may go
        freeze(w, i);
        w.nodes[j].account = None;
    }
    r
}

fn thing(w: &World, k: usize) -> Option<Tid> {
    w.history.things.get(k).map(|x| x.0)
}

fn holder_tid(w: &World, h: Holder) -> Option<Tid> {
    match h {
        Holder::Node(j) => (j < w.len()).then(|| w.node(j).account).flatten(),
        Holder::Thing(k) => thing(w, k),
        Holder::Public => Some(Tid::PUBLIC),
    }
}

/// Node `i` redeems a locator of thing `k` for its account (spec/links.md §5 Redeeming a locator): the link
/// made at an online node where the public reads `k`, its minting node first. It writes the strong once
/// the public's grant is held here, else gives up after its follow time (`Node::redeem`).
fn redeem(w: &mut World, i: usize, k: usize) -> Result<String, String> {
    let Some(t) = thing(w, k) else { return Ok("skipped: no such thing".into()) };
    let minting = w.history.things[k].1;
    let at = std::iter::once(minting).chain(0..w.len()).find(|&m| m < w.len() && w.online(m) && w.engine(m).public_reads(&t));
    let Some(link) = at.and_then(|m| w.locator(m, t)) else { return Ok("skipped: the public reads it at no online node".into()) };
    let done = redeem_locator(w, i, t, &link);
    Ok(format!("{done:?}"))
}

/// Node `i` redeems `link`, a locator of `t`, for its account; the history keeps it as followed
/// (`Made::told`) unless it is done at once: it reached `t`, held, and is followed no more
/// (spec/links.md §5 Redeeming a locator), whatever later lets go of `t`.
fn redeem_locator(w: &mut World, i: usize, t: Tid, link: &osis_blob::Link) -> osis_sync::types::Waiting {
    let done = w.redeem_any(i, link);
    if let Some(a) = w.node(i).account
        && done != osis_sync::types::Waiting::Done
        && let osis_blob::Link::Locator(l) = link
    {
        w.history.told.insert((a, t), l.clone());
    }
    done
}

/// Node `i` mints a thing with its account (`None`) or thing `k` as admin, held there by a
/// strong in the same commit, a value written.
fn make(w: &mut World, i: usize, mint_admin: Option<usize>) -> Result<String, String> {
    let admin = match mint_admin {
        Some(k) => match thing(w, k) {
            Some(t) => Some(t),
            None => return Ok("skipped: no such thing".into()),
        },
        None => None,
    };
    let v = w.history.value();
    let d = w.node(i).account.ok_or("no account")?;
    match w.write(i, |e| -> osis_engine::Result<_> {
        // minted with the account, held from it, or from the thing it is minted with
        let mut m = Mutation::new();
        let t = m.create(e.thing_record(admin.unwrap_or(d), None));
        m.set(t, &value_ak(), &Value::Str(v.clone()))?;
        strong_in(&mut m, admin.unwrap_or(d), t, true)?;
        Ok((t, d, e.commit(m)?))
    }) {
        Ok((t, d, c)) => {
            let h = &mut w.history;
            h.things.push((t, i));
            h.minted_with.push(mint_admin.map_or(MintAdmin::Root(d), MintAdmin::Thing));
            h.values.extend(c.map(|c| (v, c)));
            if let Some(c) = c {
                h.mintings.insert(c);
                h.wrote(h.things.len() - 1, c, i);
            }
            Ok(format!("thing {}", h.things.len() - 1))
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Node `i` gives holder `h` role `g` on thing `k`, telling nobody: the holder's nodes enter `k`
/// only by references they already follow.
fn give(w: &mut World, i: usize, k: usize, h: Holder, g: Gives) -> Result<String, String> {
    let (Some(t), Some(holder)) = (thing(w, k), holder_tid(w, h)) else { return Ok("skipped: no such thing or holder".into()) };
    let grant = Grant { role: g.role(), until: None, may_grant: false, retain: false, floor: None };
    let r = w.write(i, |e| e.grant(&t, &holder, &grant));
    let unknown = r.as_ref().is_err_and(osis_engine::Error::is_store);
    let r = r.map_err(|e| e.to_string());
    if r.is_ok() || (unknown && stands(w, i, &t, &holder, Some(g.role()))) {
        let account = matches!(h, Holder::Node(_)).then_some(holder);
        let hist = &mut w.history;
        // a refused grant that stands made its commits unseen: none to lose
        let done = r.as_ref().cloned().unwrap_or_default();
        hist.event(k, account, account.is_none(), done, i);
    }
    r.map(|_| String::new())
}

/// Node `i` lowers holder `h` on thing `k` to `g`, or removes it (`None`).
fn lower(w: &mut World, i: usize, k: usize, h: Holder, g: Option<Gives>) -> Result<String, String> {
    let (Some(t), Some(holder)) = (thing(w, k), holder_tid(w, h)) else { return Ok("skipped: no such thing or holder".into()) };
    let new = g.map(|g| Grant { role: g.role(), until: None, may_grant: false, retain: false, floor: None });
    // the lowered holder's nodes, and those reading through it, lose read on t (through a thing,
    // on what it holds roles on too) and writes the lowering left out fall; Interim
    // (issues/removed-node-told-stranded.md): stranded there first
    let chain = matches!(h, Holder::Thing(_));
    w.expect(move |_, k| {
        use osis_schema::core_types::NotificationKind as N;
        let on = |x: &osis_base::Weak| chain || x.0 == t;
        matches!(k, N::LostAccess(x) if on(&x.thing)) || matches!(k, N::Stranded(x) if on(&x.thing)) || matches!(k, N::OwnWriteInvalid(x) if x.things.iter().any(on))
    });
    let r = w.write(i, |e| e.lower(&t, &Lowering { holder, new, retain: None }));
    let unknown = r.as_ref().is_err_and(osis_engine::Error::is_store);
    let r = r.map_err(|e| e.to_string());
    let applied = r.is_ok() || (unknown && stands(w, i, &t, &holder, g.map(Gives::role)));
    if r.is_ok() && g.is_none() && matches!(h, Holder::Thing(p) if w.history.minted_with[k] == MintAdmin::Thing(p)) {
        w.history.record_gone.insert(k);
    }
    // a change taking the holder below read rotates the read role; either way its commits may go
    // with a release (`lost_writes`)
    if applied {
        let rekeys = g.is_none_or(|g| g < Gives::Reads);
        // a lowering the holder still reads after is a grant to it (the excuse's last grant)
        let account = matches!(h, Holder::Node(_)).then_some(holder).filter(|_| !rekeys);
        let done = r.as_ref().cloned().unwrap_or_default();
        w.history.event(k, account, rekeys, done, i);
    }
    r.map(|_| String::new())
}

/// Node `i` adds or removes a strong from its account (`None`) or from thing `from` to
/// thing `k`.
fn strong(w: &mut World, i: usize, from: Option<usize>, k: usize, on: bool) -> Result<String, String> {
    let Some(t) = thing(w, k) else { return Ok("skipped: no such thing".into()) };
    let from = match from {
        Some(f) => match thing(w, f) {
            Some(x) => Some(x),
            None => return Ok("skipped: no such thing".into()),
        },
        None => None,
    };
    let account = w.node(i).account.ok_or("no account")?;
    let from = from.unwrap_or(account);
    let r = w.write(i, |e| -> osis_engine::Result<_> {
        let mut m = Mutation::new();
        strong_in(&mut m, from, t, on)?;
        e.commit(m)
    });
    r.map(|_| String::new()).map_err(|e| e.to_string())
}

/// Whether node `i` reads `holder` at `role` on `t` (`None`: no entry): a write failing by a
/// store failure (`Error::is_store`: its outcome unknown) may have applied, and its user reads
/// before repeating it (as the API's `OutcomeUnknown` says); a refusal applied nothing.
fn stands(w: &mut World, i: usize, t: &Tid, holder: &Tid, role: Option<Role>) -> bool {
    w.online(i) && w.engine(i).roster(t).get(holder).map(|e| e.role) == role
}

/// What a node reads of a thing: the history's value and the roster's roles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reads {
    pub value: Option<Value>,
    pub roles: Vec<(Tid, Role)>,
}

pub fn reads(e: &mut Engine, t: &Tid) -> Reads {
    let value = e.get(t, &value_ak()).ok().flatten();
    let roles = e.roster(t).into_iter().map(|(h, grant)| (h, grant.role)).collect();
    Reads { value, roles }
}

/// `world_of(0, 3, 3)` where node 0 makes thing 0 and grants node 1's account sync (it keeps the thing
/// unread) and node 2's `gives`, then runs `runs` times; built once per process (`fixture_with`).
/// The world, the thing and its unit.
pub fn three(gives: Gives, runs: usize) -> (World, Tid, osis_base::Tid) {
    let (w, (t, s)) = super::fixture_with(&format!("three {gives:?} {runs}"), || {
        let mut w = world_of(0, 3, 3);
        let mut steps = vec![Step::New(0), Step::Grant(0, 0, 1, Gives::Syncs), Step::Grant(0, 0, 2, gives)];
        steps.extend(std::iter::repeat_n(Step::Run, runs));
        let _ = super::play(&mut w, &steps, String::new());
        let t = w.history.things[0].0;
        let s = t;
        (w, (t, s))
    });
    (w, t, s)
}

/// `three(Gives::Reads, 1)` with `n` things, each kept in a blind store by node 1 and read by node 2, quiet,
/// each pair reconnected once since (those past the first made on the world of one, after its
/// reconnects); built once per process per `n` (`fixture`). The first reconnect after first contact
/// proves other things than the record names (the contact links' keys), so it tests every credential
/// again (spec/sync-opens.md §3): an idle reconnect comes after it.
pub fn shared(n: usize) -> World {
    super::fixture(&format!("shared {n}"), || {
        let mut w = if n == 1 { three(Gives::Reads, 1).0 } else { shared(1) };
        let mut steps: Vec<Step> = (w.history.things.len()..n).flat_map(|k| [Step::New(0), Step::Grant(0, k, 1, Gives::Syncs), Step::Grant(0, k, 2, Gives::Reads)]).collect();
        if n > 1 {
            steps.push(Step::Run);
        }
        steps.extend([Step::Cut(0, 1), Step::Run, Step::Cut(0, 2), Step::Run, Step::Cut(1, 2), Step::Run]);
        let _ = super::play(&mut w, &steps, String::new());
        w
    })
}

/// A world of `accounts` accounts over `nodes` nodes: one node each, each account every other's
/// contact (`introduce`), then a node paired to each account in turn (`World::pair`), quiet.
/// It hands nothing to the reference: a test checking against it builds its world with
/// `oracle_world`. Nodes find each other only as the product
/// does: whom each dials is `Engine::dial_peers` (contacts' dial lists). Drawn per seed (IDs,
/// keys and tie-breaks); built once per (seed, shape) per process and copied
/// (`osis_base::copying::cached`: a history plays twice, and several tests share seeds). Its
/// setup has its own delivery cap (`RULE_CAP` per node); a test's count starts after it. A random
/// history counts no work: its thread runs the memo effects' debug comparison
/// (`osis_base::memo::check_effects`).
pub fn world_of(seed: u64, accounts: usize, nodes: usize) -> World {
    osis_base::memo::check_effects(true);
    osis_base::copying::cached(
        &format!("history world {seed} {accounts} {nodes}"),
        || {
            let mut w = World::new(seed);
            w.cap = super::RULE_CAP * nodes as u64;
            for _ in 0..accounts {
                w.add_node();
            }
            introduce(&mut w);
            w.run();
            for j in accounts..nodes {
                w.pair(j % accounts.max(1));
            }
            w.run();
            w.cap = super::RULE_CAP;
            let firsts: Vec<(Tid, usize)> = (0..accounts.min(nodes)).filter_map(|i| Some((w.node(i).account?, i))).collect();
            let twins = firsts.into_iter().map(|(a, i)| (a, twin(&mut w, i))).collect();
            w.history.twins = Some(Twins(std::sync::Mutex::new(twins)));
            w.history.know = vec![BTreeSet::new(); nodes];
            w
        },
        |w: &mut World| w.copy(),
    )
}

/// `world_of`, handing every commit a step writes to the reference (`harvest`), which `check`,
/// `reference` and `lost` read: only a test reading them pays for the twins' ingest.
pub fn oracle_world(seed: u64, accounts: usize, nodes: usize) -> World {
    let mut w = world_of(seed, accounts, nodes);
    w.history.harvest = true;
    w
}

/// Every account becomes every other's contact (notes/keys-holders.md): of each pair of accounts,
/// the later one's first node (by node order) makes a read link to its profile and the earlier
/// one's redeems it, so each holds the other's keys (the joiner reads the profile, the sharer
/// administers the link's thing the joiner holds). Only the joiner reads the other's `dial.0`, so
/// an earlier node dials a later one and not back (tests of redials rely on node 0 dialing
/// node 1). Before any history only; nothing is handed by hand.
pub fn introduce(w: &mut World) {
    assert!(w.history.things.is_empty(), "introduce before any history only");
    let n = w.len();
    // by node order, never by account tid (random, so who dials whom would be)
    let mut seen = BTreeSet::new();
    let mut ones: Vec<usize> = (0..n).filter(|&i| w.node(i).account.is_some_and(|a| seen.insert(a))).collect();
    ones.reverse();
    let pairs: Vec<(usize, usize)> = ones.iter().enumerate().flat_map(|(x, &i)| ones.iter().skip(x + 1).map(move |&j| (i, j))).collect();
    let links: Vec<(usize, osis_blob::ShareLink)> = pairs.iter().filter_map(|&(i, j)| Some((j, w.make_link(i, w.node(i).profile?, osis_base::Role::Read)))).collect();
    for (j, l) in &links {
        w.redeem(*j, l);
    }
    w.run();
    for (j, l) in &links {
        assert_eq!(w.redeem(*j, l), osis_sync::types::Waiting::Done, "{j} redeems a contact link");
    }
}

/// The reference (`Refs`): each twin handed every commit any node wrote, again while one
/// applies. Every commit any node holds now is handed too (what sync wrote), each node's copy of
/// it: `harvest` keeps one copy per commit, perhaps a certificate copy (its header and some
/// parts), and the engine joins the parts a later copy carries (spec/commits.md §4). It is
/// handed no commit in `lost`.
pub fn reference(w: &mut World, lost: &BTreeSet<CommitId>) -> Refs {
    assert!(w.history.harvest || w.history.events.is_empty(), "a reference of a world not built by `oracle_world`");
    for i in 0..w.len() {
        harvest(w, i);
    }
    let mut refs = twins(w);
    let on: Vec<usize> = (0..w.len()).filter(|i| w.online(*i)).collect();
    let mut handed = Vec::new();
    for pk in w.history.handed.clone().into_iter().filter(|pk| !lost.contains(&pk.id)) {
        let id = pk.id;
        handed.push(pk);
        for &i in &on {
            handed.extend(w.engine(i).package(&id).ok().flatten());
        }
    }
    let now = w.now();
    follow_told(&mut refs, &w.history.told);
    for r in refs.all() {
        hand(r, &handed, now);
    }
    refs
}

/// Hands twin `r` `packages` at the world's time `now`, again while a round applies anything or
/// moves what pends (a commit kept pending is handed again each round and comes back pending: that
/// alone moves nothing), then ticks (`Peer::tick` fetches again what turned valid,
/// spec/history.md §10 Invalid deltas); the commits it refused in the last round.
fn hand(r: &mut Peer, packages: &[Package], now: osis_base::Time) -> BTreeSet<CommitId> {
    r.clock.set(now);
    // one delivery by hand: what it brings is judged together as it ends (spec/history.md §12
    // Judged at the end of the pass)
    let pass = r.engine.open_pass();
    let mut refused = BTreeSet::new();
    for _ in 0..=packages.len() {
        let was = r.engine.pending();
        let mut applied = false;
        refused.clear();
        for pk in packages {
            match r.receive(&pk.bytes, pk.blobs.clone()) {
                Ok(Ingested::Applied(_)) => applied = true,
                Ok(_) => {}
                Err(_) => drop(refused.insert(pk.id)),
            }
        }
        if !applied && r.engine.pending() == was {
            break;
        }
    }
    let _ = r.engine.close_pass(pass);
    let _ = r.tick();
    refused
}

/// Fresh copies of the world's twins (`Made::twins`).
fn twins(w: &World) -> Refs {
    Refs { world: w.id, twins: w.history.twins.as_ref().expect("a history world's twins").copies() }
}

/// The one excuse (spec/keys.md §14 Overlooked): account `a` may fail to read thing `k` at
/// quiet exactly when its last grant on `k` and a change of `k`'s read keys were made each by a
/// node that had not surely received the other (`Made::know`), and no account that change boxed
/// (that of the node that made it, the thing's minting node's, and those whose grants that node had surely received)
/// holds write or above on `k` at the end (every node is on at the check: such a node re-seals).
/// A grant or change whose commits a release lost all of (`lost_writes`) was never made. It
/// permits a failure, never requires one.
fn excused(w: &World, refs: &mut Refs, lost: &BTreeSet<CommitId>, a: Tid, k: usize) -> bool {
    let h = &w.history;
    // a refused grant that stands made no commits of its own: it stands
    let made = |e: &Event| e.commits.is_empty() || !e.commits.iter().all(|c| lost.contains(c));
    let Some(g) = h.events.iter().rposition(|e| e.thing == k && e.granted == Some(a) && made(e)) else { return false };
    let account_of = |i: usize| w.node(i).account;
    let rekeys: Vec<(usize, &Event)> = h.events.iter().enumerate().filter(|(_, e)| e.thing == k && e.rekeys && made(e)).collect();
    rekeys.into_iter().any(|(r, e)| {
        let concurrent = if r > g { !e.known.contains(&g) } else { !h.events[g].known.contains(&r) };
        let mut boxed: BTreeSet<Tid> = [account_of(e.node), account_of(h.things[k].1)].into_iter().flatten().collect();
        boxed.extend(e.known.iter().filter_map(|x| h.events[*x].granted.filter(|_| h.events[*x].thing == k)));
        concurrent && !boxed.iter().any(|b| refs.writes(b, &h.things[k].0))
    })
}

/// The writes a release lost (spec/sync-set.md §3 Nothing of R stays: a node's own writes on a
/// thing it releases not yet held elsewhere go, and a release waits for no peer not connected):
/// each commit of node i's write on thing k (a value, a grant, a lowering, a rotation), after
/// which i's account took a strong away, lowered a role or removed a node (a step that may
/// release k: a removed node erases), that no other node surely received by then (`Made::froze`)
/// whose account's node closure holds k at the end, and that no node whose account's node closure
/// holds k holds at the check (its value part, for a value write: i, holding k again, fetches what
/// others hold; a node holding the commit only as evidence of another thing serves none of k). A thing's minting
/// is such a write: released before another node received it, its value is gone. The reference
/// and the model are built without the lost commits (a lost grant changes the roster, and a
/// later commit on it stands without it where a node took it as a piece); a lost making the
/// reference is handed whole, for the thing's record, and its value is read as none
/// (`reads_clauses`).
fn lost_writes(w: &mut World, refs: &mut Refs) -> BTreeSet<CommitId> {
    let things: Vec<Tid> = w.history.things.iter().map(|x| x.0).collect();
    let mut holds = |a: Option<Tid>, k: usize| a.is_some_and(|a| refs.holds(&a, &things[k]));
    let mut lost = BTreeSet::new();
    for (n, e) in w.history.events.iter().enumerate() {
        // a write its writer's account may have released since: who had surely received it then
        let Some(knew) = w.history.froze.get(&n) else { continue };
        let shared = knew.iter().any(|&j| j != e.node && j < w.len() && holds(w.node(j).account, e.thing));
        if !shared {
            lost.extend(e.commits.iter().map(|c| (*c, e.wrote.is_some(), e.thing)));
        }
    }
    let on: Vec<usize> = (0..w.len()).filter(|i| w.online(*i)).collect();
    lost.retain(|(c, value, k)| !on.iter().any(|&i| holds(w.node(i).account, *k) && if *value { holds_value(w, i, c) } else { w.engine(i).holds_commit(c) }));
    lost.into_iter().map(|(c, ..)| c).collect()
}

/// Whether node `i` holds a value part (`value_ak`) of commit `c`.
fn holds_value(w: &mut World, i: usize, c: &CommitId) -> bool {
    let Some(h) = w.engine(i).header(c) else { return false };
    let missing = w.engine(i).commit_parts_missing().remove(c).unwrap_or_default();
    h.aspects.iter().enumerate().any(|(ai, a)| a.ak == value_ak() && !missing.contains(&ai))
}

/// The compaction snapshots a release lost with the value writes `lost` (`lost_writes`): on the
/// value of a thing a lost write is on, signed by the node that wrote it (a node signs as its node
/// thing), held by no node at the check. A writer's snapshot carries its own writes, so one no
/// node holds goes with them (spec/sync-set.md §3 Nothing of R stays); a later reader holding none
/// of it has nothing to fetch.
fn snapshots_lost(w: &mut World, refs: &mut Refs, lost: &BTreeSet<CommitId>) -> BTreeMap<CommitId, usize> {
    let on: Vec<usize> = (0..w.len()).filter(|i| w.online(*i)).collect();
    let h = &w.history;
    let by: BTreeSet<(usize, Tid, Tid)> = h.events.iter().filter(|e| e.wrote.is_some_and(|c| lost.contains(&c))).map(|e| (e.thing, h.things[e.thing].0, w.nodes[e.node].node.engine().tid())).collect();
    let mut out = BTreeMap::new();
    for (k, t, author) in by {
        for r in refs.all() {
            for b in r.engine.body_page(&t, &value_ak(), true, 0, usize::MAX).unwrap_or_default() {
                let snapshot = r.engine.header(&b.id).is_some_and(|h| h.kind.is_compaction() && h.author == author);
                if snapshot {
                    out.insert(b.id, k);
                }
            }
        }
    }
    out.retain(|c, _| !on.iter().any(|&i| w.engine(i).holds_commit(c)));
    out
}

/// What `check` judges by: the reference and the model built without the commits releases lost
/// (`lost_writes`, `snapshots_lost`), and the lost mintings, kept from `lost` (a lost making the
/// reference is handed whole, for the thing's record).
struct Losses {
    r: Refs,
    lost: BTreeSet<CommitId>,
    unminted: BTreeSet<CommitId>,
    /// The snapshots in `lost`, by history thing.
    snapshots: BTreeMap<CommitId, usize>,
}

fn losses(w: &mut World) -> Losses {
    let mut r = reference(w, &BTreeSet::new());
    let mut lost = lost_writes(w, &mut r);
    let unminted: BTreeSet<CommitId> = lost.intersection(&w.history.mintings).copied().collect();
    lost.retain(|c| !unminted.contains(c));
    let mut snapshots = BTreeMap::new();
    if !lost.is_empty() || !unminted.is_empty() {
        snapshots = snapshots_lost(w, &mut r, &lost);
        lost.extend(snapshots.keys());
        r = reference(w, &lost);
    }
    Losses { r, lost, unminted, snapshots }
}

/// A write the oracle counts lost to a release, by what it was and the history thing it was on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lost {
    /// The thing's minting (and its first value).
    Minting(usize),
    /// A later value write.
    Value(usize),
    /// A grant, a lowering or a rotation.
    Change(usize),
    /// A compaction snapshot of the thing's value (`snapshots_lost`).
    Snapshot(usize),
}

/// What the oracle counts lost at quiet (`check`'s `losses`), for a test of the oracle itself.
pub fn lost(w: &mut World) -> BTreeSet<Lost> {
    let Losses { lost, unminted, snapshots, .. } = losses(w);
    let h = &w.history;
    let kind = |c: &CommitId| match (snapshots.get(c), h.events.iter().find(|e| e.commits.contains(c))) {
        (Some(k), _) => Lost::Snapshot(*k),
        (None, Some(e)) if unminted.contains(c) => Lost::Minting(e.thing),
        (None, Some(e)) if e.wrote.is_some() => Lost::Value(e.thing),
        (None, Some(e)) => Lost::Change(e.thing),
        (None, None) => panic!("a lost commit {c:?} no history write made"),
    };
    lost.iter().chain(&unminted).map(kind).collect()
}

/// The checks at quiet; a failing one first prints what each node reads against the reference
/// (`at_check`).
pub fn check(w: &mut World) {
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    // a by-hand replay inspecting the world it returns (notes/test-harnesses.md, Env vars)
    if !osis_base::testenv::end_checks() {
        osis_base::testenv::visible(true, "history::check skipped (OSIS_NO_END_CHECKS=1)");
        return;
    }
    let Losses { mut r, lost, unminted, .. } = losses(w);
    let checked = catch_unwind(AssertUnwindSafe(|| {
        // the values of the lost mintings (`lost_writes`): gone, the reference's as none
        let gone: BTreeSet<String> = w.history.values.iter().filter(|(_, c)| unminted.contains(*c)).map(|(v, _)| v.clone()).collect();
        reads_clauses(w, &mut r, &gone, &lost);
        body_clauses(w, &mut r, &gone);
        invalid_clauses(w);
        agreement_clause(w);
    }));
    if let Err(e) = checked {
        if !osis_base::testenv::quiet() {
            eprintln!("{}", at_check(w, &mut r));
        }
        resume_unwind(e)
    }
}

/// Per thing, the value and roster size the reference and each online node read; per node, how
/// many of the commits handed to the reference it lacks; the frame census (`Net::census`).
fn at_check(w: &mut World, refs: &mut Refs) -> String {
    let brief = |x: &Reads| format!("{} ({} roles)", x.value.as_ref().map_or("none".to_string(), |v| format!("{v:?}")), x.roles.len());
    let mut out = format!("at the check of world {} (probes: `osis_base::trace::copy`, `w{}.n<i>`):", w.id, w.id);
    let on: Vec<usize> = (0..w.len()).filter(|i| w.online(*i)).collect();
    for (k, (t, minting)) in w.history.things.clone().iter().enumerate() {
        out.push_str(&format!("\n  thing {k} (minted by node {minting}): reference"));
        for (a, r) in refs.accounts() {
            out.push_str(&format!(" {a:?} {}", brief(&reads(&mut r.engine, t))));
        }
        for &i in &on {
            out.push_str(&format!("; node {i} {}", brief(&reads(w.engine(i), t))));
        }
    }
    let handed = w.history.handed_ids.clone();
    for &i in &on {
        let held: BTreeSet<CommitId> = w.engine(i).commit_ids().into_iter().collect();
        out.push_str(&format!("\n  node {i} lacks {} of {} handed commits", handed.difference(&held).count(), handed.len()));
    }
    out.push_str(&format!("\n  {}", w.net.census().replace('\n', "\n  ")));
    out
}

/// `check`'s read clauses, per online node and history thing (the twins are the reference: each
/// is handed every commit, so it reads at least what any node of its account may read). A node of
/// an account reads a thing only as its account's twin reads it (no value where the thing's
/// minting was lost and no later value stands, `lost_writes`; the one excuse, `excused`, permits
/// a failure to read); a node keeping a thing in a blind store its twin keeps in a blind store stands at the head an
/// online reader records; no node keeps a store entry under a thing's units it does not sync
/// (spec/sync-set.md §3: nothing of a thing stays past its release). A node removed from its
/// account reads and keeps nothing of the history.
fn reads_clauses(w: &mut World, refs: &mut Refs, gone: &BTreeSet<String>, lost: &BTreeSet<CommitId>) {
    let things = w.history.things.clone();
    let entries = |w: &mut World, i: usize, t: &Tid| -> usize { [Unit::thing(*t), Unit::kept(*t)].iter().map(|u| w.store(i).entries(u).expect("entries").len()).sum() };
    let on: Vec<usize> = (0..w.len()).filter(|i| w.online(*i)).collect();
    for i in on {
        let Some(acct) = w.node(i).account else {
            for (k, (t, _)) in things.iter().enumerate() {
                let got = reads(w.engine(i), t);
                assert!(got.value.is_none(), "node {i}, removed from its account, reads thing {k}: {:?}\n{}", got.value, why_role(w, i, t));
                let n = entries(w, i, t);
                assert!(n == 0, "node {i}, removed from its account, keeps {n} store entries under thing {k}'s unit");
            }
            continue;
        };
        let set = w.engine(i).sync_set().expect("sync set");
        for (k, (t, _)) in things.iter().enumerate() {
            if !set.ids.contains_key(&Unit::thing(*t)) && !set.ids.contains_key(&Unit::kept(*t)) {
                let n = entries(w, i, t);
                if n != 0 {
                    panic!("node {i} keeps {n} store entries under thing {k}'s unit, which it does not sync\n{}", why_role(w, i, t));
                }
            }
            if excused(w, refs, lost, acct, k) {
                continue;
            }
            let got = reads(w.engine(i), t);
            let twin = &mut refs.of(&acct).engine;
            let mut want = reads(twin, t);
            want.value = want.value.filter(|v| !matches!(v, Value::Str(x) if gone.contains(x)));
            if got.value.is_some() && got != want {
                panic!("node {i} reads thing {k} unlike the reference\n  left: {got:?}\n right: {want:?}\n{}", why_role(w, i, t));
            }
            // a node keeping it in a blind store stands where its readers do: moved along their recorded
            // path to its head, or to a recorded sibling as deep (siblings stand: spec/sync-store.md
            // §3 Steps), it takes what they log. Not a node that lied in its own log:
            // its readers never saw it hold the rotation commits a step needs, so none
            // registers the step there (notes/representation.md; interim; spec/sync.md §2, a peer's
            // word changes only what that peer holds)
            let kept = twin.sync_set().expect("twin sync set").ids.get(&Unit::kept(*t)) == Some(&Holding::Unread) && set.ids.get(&Unit::kept(*t)) == Some(&Holding::Unread);
            if kept
                && !w.lied_log.contains(&i)
                && let Some(heads) = readers_heads(w, t, t)
            {
                let head = w.store(i).head(&Unit::kept(*t)).expect("head").map(|h| h.id());
                if !head.is_some_and(|h| heads.contains(&h)) {
                    panic!("node {i} keeps thing {k} in a blind store at head {head:?}, its readers' heads are {heads:?}\n{}", why_role(w, i, t));
                }
            }
        }
    }
}

/// The heads the online nodes reading `t` judge for its unit `s`, when one does.
fn readers_heads(w: &mut World, t: &Tid, s: &osis_base::Tid) -> Option<BTreeSet<osis_blob::HeadId>> {
    let on: Vec<usize> = (0..w.len()).filter(|i| w.online(*i)).collect();
    let mut out = BTreeSet::new();
    for i in on {
        let reads = w.engine(i).sync_set().expect("sync set").ids.get(&Unit::thing(*s)) == Some(&Holding::Read);
        if reads && let Some(o) = w.engine(i).unit_head(t).expect("units").iter().find(|o| o.established) {
            out.insert(o.head.id());
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Debug builds: node `i`'s role on `t` and its secrets (`World::why_role`) and every node's open
/// members of `t`'s units (`World::members_of`), for a role or read clause that fails.
fn why_role(w: &mut World, i: usize, t: &Tid) -> String {
    #[cfg(debug_assertions)]
    {
        format!("why role (node {i}):\n{}\nopen members:\n{}", w.why_role(i, t), w.members_of(t))
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = (w, i, t);
        String::new()
    }
}

/// The commits whose bodies the reference holds valid on thing `t`'s value reading `v`: the
/// commit that wrote it and each valid snapshot carrying it (spec/history.md §5 Covered), so the
/// value survives that commit being forgotten everywhere (Forgetting). Taken from the generated
/// history, never from the nodes under test.
pub fn bodies_reading(r: &mut Peer, t: &Tid, v: &str) -> BTreeSet<CommitId> {
    let page = r.engine.body_page(t, &value_ak(), true, 0, usize::MAX).expect("reference bodies");
    page.into_iter().filter(|b| b.valid && b.value == Some(Value::Str(v.into()))).map(|b| b.id).collect()
}

/// Whether some node holds the body of one of `ids` on thing `t`'s value, reading `v`.
pub fn held_somewhere(w: &mut World, t: &Tid, v: &str, ids: &BTreeSet<CommitId>) -> bool {
    (0..w.len()).any(|i| w.engine(i).body_page(t, &value_ak(), true, 0, usize::MAX).unwrap_or_default().iter().any(|b| ids.contains(&b.id) && b.value == Some(Value::Str(v.into()))))
}

/// `check`'s body clause: some node holds a body the reference reads each thing's value from,
/// but a lost minting's (`gone`)
/// (a thing nobody holds any more is gone for everyone, spec/sync-set.md §3: no node must), for
/// each thing some account's node closure reads by the model (one read nowhere is held at most
/// as ciphertext kept in a blind store, which shows no value: a later reader fetches it there).
fn body_clauses(w: &mut World, refs: &mut Refs, gone: &BTreeSet<String>) {
    let things = w.history.things.clone();
    for (k, (t, _)) in things.iter().enumerate() {
        if w.history.gone.contains(&k) || !(0..w.len()).any(|i| w.online(i) && reads(w.engine(i), t).value.is_some()) {
            continue;
        }
        let mut reader = None;
        for r in refs.all() {
            if let Some(v) = reads(&mut r.engine, t).value {
                reader = Some((r, v));
                break;
            }
        }
        let Some((r, value)) = reader else { continue };
        if let Some(Value::Str(v)) = Some(value).filter(|v| !matches!(v, Value::Str(x) if gone.contains(x))) {
            let ids = bodies_reading(r, t, &v);
            assert!(held_somewhere(w, t, &v, &ids), "thing {k}: every body of its value {v} is deleted everywhere");
        }
    }
}

/// `check`'s agreement clause (spec/sync-opens.md §4 The shared set: both sides compute one set
/// once every statement is told; NetMember `Agree`): at quiet, both ends of each connection up
/// hold the same members. Nothing repairs a divergence (no digest), so a bug shows here.
fn agreement_clause(w: &mut World) {
    for (i, c, j, d) in w.links_up() {
        let here: BTreeSet<osis_blob::Unit> = w.node(i).node.opens().members(c).keys().copied().collect();
        let there: BTreeSet<osis_blob::Unit> = w.node(j).node.opens().members(d).keys().copied().collect();
        assert_eq!(here, there, "node {i} and node {j} hold different shared sets on their connection");
    }
}

/// `check`'s invalid clauses (spec/sync-judgement.md §3 Judged invalid, spec/history.md §12
/// Forgetting): no online node keeps an own-store entry of a body it judges invalid, so none is a
/// refetch source of one and each such commit is forgotten once no source shows an entry.
fn invalid_clauses(w: &mut World) {
    let on: Vec<usize> = (0..w.len()).filter(|i| w.online(*i)).collect();
    let things = w.history.things.clone();
    for i in on {
        for s in w.store(i).held_ids().expect("units") {
            let thing = things.iter().position(|(t, _)| w.engine(i).unit_head(t).ok().flatten().is_some() && *t == s.tid);
            for e in w.store(i).entries(&s).expect("entries") {
                let Some(c) = w.engine(i).blob_body(&s, &e.blob).expect("body") else { continue };
                if w.engine(i).holds_commit(&c.commit) {
                    assert!(!w.engine(i).body_facts(&s, &c).expect("facts").invalid, "node {i} keeps an entry of {c:?}, a body it judges invalid, under {s:?} (history thing {thing:?})");
                }
            }
        }
    }
}
