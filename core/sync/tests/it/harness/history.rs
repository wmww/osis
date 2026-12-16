//! Histories played through the product's engine flows at one node each, which sync then carries: minting,
//! strongs added and removed, grants to accounts and to things (so chains occur), lowering, removing, pairing,
//! removing a node. At quiet (`check`) nodes that hold a thing alike read it alike, both ends of a connection
//! hold one shared set, and nothing of a thing a node does not hold stays in its store.

use super::{Step, World, grant};
use osis_base::{Actor, Ak, CommitId, Role, Tid, Value};
use osis_engine::flows::grants::Lowering;
use osis_engine::sync::{Holding, Unit};
use osis_engine::{Engine, Mutation};
use osis_schema::core_types as ct;
use std::collections::{BTreeMap, BTreeSet};

/// The role a history grants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Gives {
    /// Sync: the holder's nodes keep the thing in a blind store.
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

/// What a history made, carried with the world (copied with it).
#[derive(Clone, Default)]
pub struct Made {
    /// Things minted (`Step::New`, `Step::NewIn`), by index, with the node that minted them.
    pub things: Vec<(Tid, usize)>,
    /// Each value written, with the commit that wrote it (values are unique).
    pub values: BTreeMap<String, CommitId>,
    written: u64,
}

impl Made {
    fn value(&mut self) -> String {
        self.written += 1;
        format!("v{}", self.written)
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
        Step::Write(_, k) => write(w, i, *k),
        Step::Grant(_, k, j, g) => {
            // a rule test's shorthand: the role given, node j told of it (node i's locator,
            // redeemed), then node j holds the thing from its account
            let r = give(w, i, *k, Holder::Node(*j), *g);
            if r.is_ok() && w.online(*j) {
                if let Some(t) = thing(w, *k)
                    && let Some(l) = w.locator(i, t)
                {
                    w.redeem_any(*j, &l);
                }
                let _ = strong(w, *j, None, *k, true);
            }
            r
        }
        Step::Give(_, k, h, g) => give(w, i, *k, *h, *g),
        Step::Lower(_, k, h, g) => lower(w, i, *k, *h, Some(*g)),
        Step::Remove(_, k, h) => lower(w, i, *k, *h, None),
        Step::Rotate(_, k) => match thing(w, *k) {
            Some(t) => w.write(i, |e| e.set_actor(&t, true)).map(|_| String::new()).map_err(|e| e.to_string()),
            None => Ok("skipped: no such thing".into()),
        },
        Step::Strong(_, from, k) => strong(w, i, *from, *k, true),
        Step::Unstrong(_, from, k) => strong(w, i, *from, *k, false),
        Step::Pair(_) => Ok(format!("node {}", w.pair(i))),
        Step::Unpair(_, j) => unpair(w, i, *j),
        Step::Redeem(_, k) => redeem(w, i, *k),
        _ => return String::new(),
    };
    r.unwrap_or_else(|e| format!("refused: {e}"))
}

fn write(w: &mut World, i: usize, k: usize) -> Result<String, String> {
    let Some(t) = thing(w, k) else { return Ok("skipped: no such thing".into()) };
    let v = w.history.value();
    let r = w.write(i, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &Value::Str(v.clone()))?;
        e.commit(m)
    });
    w.history.values.extend(r.map_err(|e| e.to_string())?.map(|c| (v.clone(), c)));
    Ok(v)
}

/// Node `i` removes node `j` from its account, as the library's `remove_node` does: its grant goes. Node `j`
/// acts for no account from then on.
fn unpair(w: &mut World, i: usize, j: usize) -> Result<String, String> {
    let a = w.node(i).account.ok_or("no account")?;
    if j >= w.len() || j == i || w.node(j).account != Some(a) {
        return Ok("skipped: not another node of the account".into());
    }
    let node = w.nodes[j].node.engine().tid();
    // node j loses read on what the account reads
    w.expect_lost(j);
    w.expect_fallen(j);
    w.write(i, |e| e.lower(&a, &Lowering { actor: Actor::Thing(node), new: None, retain: None })).map_err(|e| e.to_string())?;
    w.nodes[j].account = None;
    Ok(String::new())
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
/// made at an online node where the public reads `k`, its minting node first.
fn redeem(w: &mut World, i: usize, k: usize) -> Result<String, String> {
    let Some(t) = thing(w, k) else { return Ok("skipped: no such thing".into()) };
    let minting = w.history.things[k].1;
    let at = std::iter::once(minting).chain(0..w.len()).find(|&m| m < w.len() && w.online(m) && w.engine(m).public_reads(&t));
    let Some(link) = at.and_then(|m| w.locator(m, t)) else { return Ok("skipped: the public reads it at no online node".into()) };
    Ok(format!("{:?}", w.redeem_any(i, &link)))
}

/// Node `i` mints a thing with its account (`None`) or thing `k` as admin, held there by a
/// strong in the same commit, a value written.
fn make(w: &mut World, i: usize, mint_admin: Option<usize>) -> Result<String, String> {
    let account = w.node(i).account.ok_or("no account")?;
    let admin = match mint_admin {
        Some(k) => match thing(w, k) {
            Some(t) => t,
            None => return Ok("skipped: no such thing".into()),
        },
        None => account,
    };
    let v = w.history.value();
    let (t, c) = w.write(i, |e| -> osis_engine::Result<_> {
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, admin);
        m.set(t, &value_ak(), &Value::Str(v.clone()))?;
        strong_in(&mut m, admin, t, true)?;
        Ok((t, e.commit(m)?))
    }).map_err(|e| e.to_string())?;
    let h = &mut w.history;
    h.things.push((t, i));
    h.values.extend(c.map(|c| (v, c)));
    Ok(format!("thing {}", h.things.len() - 1))
}

/// Node `i` gives holder `h` role `g` on thing `k`, telling nobody: the holder's nodes enter `k`
/// only by references they already follow.
fn give(w: &mut World, i: usize, k: usize, h: Holder, g: Gives) -> Result<String, String> {
    let (Some(t), Some(holder)) = (thing(w, k), holder_tid(w, h)) else { return Ok("skipped: no such thing or holder".into()) };
    w.grants(i, t, holder, &grant(g.role())).map(|_| String::new()).map_err(|e| e.to_string())
}

/// Node `i` lowers holder `h` on thing `k` to `g`, or removes it (`None`).
fn lower(w: &mut World, i: usize, k: usize, h: Holder, g: Option<Gives>) -> Result<String, String> {
    let (Some(t), Some(holder)) = (thing(w, k), holder_tid(w, h)) else { return Ok("skipped: no such thing or holder".into()) };
    // the lowered holder's nodes, and those reading through it, lose read on t (through a thing,
    // on what it holds roles on too) and writes the lowering left out fall
    let chain = matches!(h, Holder::Thing(_));
    w.expect(move |_, k| {
        use osis_schema::core_types::NotificationKind as N;
        let on = |x: &osis_base::Weak| chain || x.0 == t;
        matches!(k, N::LostAccess(x) if on(&x.thing)) || matches!(k, N::OwnWriteInvalid(x) if x.things.iter().any(on))
    });
    let new = g.map(|g| grant(g.role()));
    w.write(i, |e| e.lower(&t, &Lowering { actor: Actor::Thing(holder), new, retain: None })).map(|_| String::new()).map_err(|e| e.to_string())
}

/// Node `i` adds or removes a strong from its account (`None`) or from thing `from` to
/// thing `k`.
fn strong(w: &mut World, i: usize, from: Option<usize>, k: usize, on: bool) -> Result<String, String> {
    let Some(t) = thing(w, k) else { return Ok("skipped: no such thing".into()) };
    let account = w.node(i).account.ok_or("no account")?;
    let Some(from) = from.map_or(Some(account), |f| thing(w, f)) else { return Ok("skipped: no such thing".into()) };
    w.write(i, |e| -> osis_engine::Result<_> {
        let mut m = Mutation::new();
        strong_in(&mut m, from, t, on)?;
        e.commit(m)
    }).map(|_| String::new()).map_err(|e| e.to_string())
}

/// What a node reads of a thing: the history's value and the roster's roles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reads {
    pub value: Option<Value>,
    pub roles: Vec<(Actor, Role)>,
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
        super::play(&mut w, &steps);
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
        super::play(&mut w, &steps);
        w
    })
}

/// A world of `accounts` accounts over `nodes` nodes: one node each, each account every other's
/// contact (`introduce`), then a node paired to each account in turn (`World::pair`), quiet.
/// Nodes find each other only as the product does: whom each dials is `Engine::dial_peers` (contacts' dial
/// lists). Drawn per seed (IDs, keys and tie-breaks); built once per (seed, shape) per process and copied.
/// Its setup has its own delivery cap (`RULE_CAP` per node); a test's count starts after it.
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
            w
        },
        |w: &mut World| w.copy(),
    )
}

/// Every account becomes every other's contact (notes/accounts.md Contacts): of each pair of accounts,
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

/// The checks at quiet, every node caught up with those it is connected to.
pub fn check(w: &mut World) {
    let on: Vec<usize> = (0..w.len()).filter(|i| w.online(*i)).collect();
    for (i, c, j, d) in w.links_up() {
        let of = |n: usize, c| -> BTreeSet<Unit> { w.node(n).node.opens().members(c).keys().copied().collect() };
        assert_eq!(of(i, c), of(j, d), "node {i} and node {j} hold different shared sets on their connection");
    }
    for (k, (t, _)) in w.history.things.clone().iter().enumerate() {
        let mut read: BTreeMap<usize, Reads> = BTreeMap::new();
        for &i in &on {
            let syncs = w.store(i).syncs();
            let [thing, kept] = [Unit::thing(*t), Unit::kept(*t)];
            for u in [thing, kept] {
                let n = w.store(i).entries(&u).expect("entries").len();
                assert!(syncs.contains_key(&u) || n == 0, "node {i} keeps {n} store entries of {u:?} (thing {k}), which it does not sync");
            }
            let got = reads(w.engine(i), t);
            match syncs.get(&thing) == Some(&Holding::Read) {
                true => drop(read.insert(i, got)),
                false => assert!(got.value.is_none(), "node {i} reads thing {k}, which it does not hold: {got:?}"),
            }
        }
        // what one reads, each it is connected to reads
        for (i, _, j, _) in w.links_up() {
            if let (Some(a), Some(b)) = (read.get(&i), read.get(&j)) {
                assert_eq!(a, b, "nodes {i} and {j} read thing {k} unlike each other");
            }
        }
    }
}
