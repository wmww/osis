//! What an operation costs as what it is done beside grows (notes/test-scale.md): its work counted at n and
//! at 10n, never its time. A change costs what it changes, so `Flat`; what reads its data once is `Linear`.
//! Every phase the engine counts is compared, the store's among them: a new one is held to it unasked.

use crate::common::*;
use osis_base::{ActorId, Tid, CommitId, Role, Strong, Time, Value};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_engine::flows::Lowering;
use osis_engine::flows::grants::History;
use osis_engine::Mutation;
use osis_schema::Aspect;
use osis_schema::core_types as ct;
use std::collections::{BTreeMap, BTreeSet};

/// How an operation's work may grow.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grows {
    /// At 10n at most twice that at n, a log's growth: O(change).
    Flat,
    /// At most about ten times: not quadratic.
    Linear,
    /// It reads its data once and writes only what it changes.
    Rereads,
}

/// What an operation did: the engine's counts by name, the rows and bytes it gave the store.
type Work = BTreeMap<&'static str, u64>;

/// Counts that grow and should not, each with its issue: one that no longer does is taken out.
const KNOWN: &[(&str, &str, &str)] = &[];

/// One row a page split or a state's first paging may move at either size.
const ONE_PAGE: u64 = 8 * 1024;

fn measured<T>(p: &mut Peer, f: impl FnOnce(&mut Peer) -> T) -> (T, Work) {
    osis_base::costs::take();
    let (io, handed) = (p.backend.io().writes, osis_store::bytes_handed());
    let r = f(p);
    let mut w: Work = osis_base::costs::take().into_iter().map(|(k, _, c)| (k, c)).collect();
    w.insert("store bytes handed", osis_store::bytes_handed() - handed);
    w.insert("store units written", p.backend.io().writes - io);
    (r, w)
}

/// `ops` at n and 10n: each operation's name, how it may grow, and its work.
fn compare(what: &str, n: usize, ops: impl Fn(usize) -> Vec<(&'static str, Grows, Work)>) {
    let (small, big) = (ops(n), ops(10 * n));
    let (mut wrong, mut known) = (Vec::new(), BTreeSet::new());
    for ((op, grows, a), (_, _, b)) in small.iter().zip(&big) {
        assert!(a.values().any(|x| *x > 0), "{what}, {op}: nothing counted");
        // (what a judgement was made again for is counted beside it: the judgements are the work)
        for k in a.keys().chain(b.keys()).copied().filter(|k| !k.contains(" <- ")).collect::<BTreeSet<_>>() {
            let (x, y) = (a.get(k).copied().unwrap_or(0), b.get(k).copied().unwrap_or(0));
            let writes = k.starts_with("store ") && !k.contains("read") || k.contains("write");
            let grows = if *grows != Grows::Rereads { *grows } else if writes { Grows::Flat } else { Grows::Linear };
            // small enough at n to lie in rows read anyway, at 10n in blobs and pages
            if grows == Grows::Linear && x == 0 && ["store blob bytes read", "state page load", "state page write", "state asked again"].contains(&k) {
                continue;
            }
            // which pages of the store a write splits is chance: up to six more either way, whatever the size; and a
            // small store keeps on one page rows that a larger one has on a page each
            let slack = if k.contains("bytes") || k.contains("held") { ONE_PAGE } else if k == "store units written" { 16 } else { 4 };
            // a row written writes a page for each level of the store's tree, which has more in a larger store
            let levels = if ["store units written", "store: staged rows walked"].contains(&k) { 2 } else { 1 };
            let most = match grows {
                Grows::Flat => 2 * levels * x + slack,
                _ => 15 * levels * x + 8 * slack,
            };
            if y > most && KNOWN.iter().any(|x| (x.0, x.1) == (*op, k)) {
                known.insert((*op, k));
            } else if y > most {
                wrong.push(format!("{op}: {k}: {x} at n, {y} at 10n ({grows:?})"));
            }
        }
    }
    for (op, k, issue) in KNOWN.iter().filter(|x| what == "many actors" && !known.contains(&(x.0, x.1))) {
        wrong.push(format!("{op}: {k} grows no more, so {issue} may be solved"));
    }
    assert!(wrong.is_empty(), "{what}:\n{}", wrong.join("\n"));
}

use Grows::*;

/// A node that made a thing (with an actor if `actor`), `writers` who write it, and last one who holds no role on
/// it; as `keep` says, its history is kept.
fn sharing(writers: usize, actor: bool, keep: bool) -> (Vec<Peer>, Tid) {
    let mut nodes = Nodes::new(writers + 2, 5).peers;
    let who: Vec<ActorId> = nodes.iter().map(|p| p.engine.node_actor()).collect();
    let t = minted(&mut nodes[0], who[0], actor);
    if keep {
        let mut m = Mutation::new();
        let entry = ct::RetentionEntry { history: Some(osis_schema::History::Forever), ..Default::default() };
        m.set(t, &ct::RETENTION, &ct::RetentionSetting { default: Some(entry), ..Default::default() }).unwrap();
        nodes[0].commit(m).unwrap();
    }
    for w in &who[1..=writers] {
        nodes[0].engine.grant(&t, *w, &grant(Role::Write)).unwrap();
    }
    nodes[1..=writers].iter_mut().for_each(|p| p.engine.hold(Strong(t)).unwrap());
    tell(&mut nodes[..=writers]);
    (nodes, t)
}

/// The actor of `a`.
fn actor_of(p: &Peer, a: Tid) -> ActorId {
    *p.engine.actors_of(&a).first().unwrap()
}

/// A thing minted with `admin`, given an actor where `actor`.
fn minted(p: &mut Peer, admin: ActorId, actor: bool) -> Tid {
    let mut m = Mutation::new();
    let t = p.engine.new_thing(&mut m, admin);
    p.commit(m).unwrap();
    if actor {
        p.engine.make_actor(&t).unwrap();
    }
    t
}

/// What `to` lacks of what `from` holds, oldest first.
fn lacks(from: &mut Peer, to: &Peer) -> Vec<Package> {
    let has: BTreeSet<CommitId> = to.engine.commit_ids().into_iter().collect();
    let mut ids: Vec<_> = from.engine.commit_ids().into_iter().filter(|c| !has.contains(c)).map(|c| (from.engine.header(&c).unwrap().ts, c)).collect();
    ids.sort();
    ids.iter().map(|(_, c)| from.engine.package(c).unwrap().unwrap()).collect()
}

/// Every node has what the others wrote, and no pass is under way.
fn tell(nodes: &mut [Peer]) {
    for _ in 0..2 {
        for i in 0..nodes.len() {
            for j in (0..nodes.len()).filter(|j| *j != i) {
                let [a, b] = nodes.get_disjoint_mut([i, j]).unwrap();
                for pk in lacks(a, b) {
                    b.receive(&pk).unwrap();
                }
            }
        }
        nodes.iter_mut().for_each(|p| p.engine.passes_in_flight(&BTreeSet::new()).unwrap());
    }
    nodes.iter().for_each(|p| p.clock.advance(1_000));
}

fn op(p: &mut Peer, t: Tid, a: &Aspect<Value>, path: Vec<PathSeg>, op: Op) -> CommitId {
    let mut m = Mutation::new();
    m.op(t, a, PathOp { path, op }).unwrap();
    p.clock.advance(1);
    p.commit(m).unwrap().unwrap()
}

fn add(p: &mut Peer, t: Tid, v: &str) -> CommitId {
    op(p, t, &TAGS, vec![], Op::Add(s(v)))
}

/// Long enough that a few make pages.
fn long(i: usize) -> String {
    format!("{i:08}{}", "v".repeat(192))
}

fn entry(i: usize) -> PathSeg {
    PathSeg::Key(s(&format!("k{i:06}")))
}

// spec/crdt.md §8, §5.5, §5.6: a change inside a huge value costs the change, whatever is loaded; what writes
// the value whole holds a page of it at a time.
#[test]
fn inside_a_huge_value() {
    let big = BIG.name();
    compare("a huge value", 100, |n| {
        let (mut nodes, t) = sharing(0, false, false);
        let p = &mut nodes[0];
        let all: osis_base::ValueMap = (0..n).map(|i| (s(&format!("k{i:06}")), s(&long(i)))).collect();
        let mut m = Mutation::new();
        m.set(t, &BIG, &Value::Map(all)).unwrap();
        m.set(t, &TAGS, &Value::Set((0..n).map(|i| s(&long(i))).collect())).unwrap();
        p.commit(m).unwrap();
        // the first write to replace another dates what is held, once for the aspect
        op(p, t, &BIG, vec![entry(0)], Op::Set(s("first")));
        let brief = |p: &mut Peer, i: usize| {
            let mut m = Mutation::new();
            m.op(t, &BIG, PathOp { path: vec![entry(n + i)], op: Op::Set(s("brief")) }).unwrap();
            m.expires(t, &BIG, Time(p.engine.wall().0 + 60_000 + i as u64)).unwrap();
            p.commit(m).unwrap();
        };
        brief(p, 2);
        let mut out = Vec::new();
        let mut cold = |what, grows, f: &mut dyn FnMut(&mut Peer)| {
            [&big, &TAGS.name()].iter().for_each(|a| p.engine.forget_cached(&t, a));
            out.push((what, grows, measured(p, f).1));
        };
        cold("a key read", Flat, &mut |p| assert_eq!(p.engine.get_at(&t, &big, &[entry(n / 3)]).unwrap(), Some(s(&long(n / 3)))));
        let mut last = None;
        cold("an entry set", Flat, &mut |p| last = Some(op(p, t, &BIG, vec![entry(n / 2)], Op::Set(s("x")))));
        cold("an entry removed", Flat, &mut |p| _ = op(p, t, &BIG, vec![], Op::Remove(s(&format!("k{:06}", n / 4)))));
        cold("a member added", Flat, &mut |p| _ = add(p, t, "new"));
        cold("a member removed", Flat, &mut |p| _ = op(p, t, &TAGS, vec![], Op::Remove(s(&long(n / 3)))));
        cold("an entry that ends", Flat, &mut |p| brief(p, 1));
        cold("its end", Flat, &mut |p| {
            p.clock.advance(120_000);
            p.tick().unwrap();
            assert_eq!(p.engine.get_at(&t, &big, &[entry(n + 1)]).unwrap(), None);
        });
        cold("a snapshot", Linear, &mut |p| _ = p.engine.snapshot(&t, &big).unwrap().unwrap());
        cold("a covered body dropped", Rereads, &mut |p| p.engine.drop_body(&last.unwrap(), &t, &big).unwrap());
        cold("the whole replaced", Linear, &mut |p| _ = op(p, t, &BIG, vec![], Op::Replace(Value::Map(Default::default()))));
        for (what, _, w) in &out {
            assert_eq!(w.get("paged state loaded whole").copied().unwrap_or(0), 0, "{what}: the state loaded whole");
        }
        out
    });
}

// No operation costs the history of what it acts on, but what judges it all: a writer's revoke, an open.
#[test]
fn beside_a_long_history() {
    compare("a long history", 40, |n| {
        let (mut nodes, t) = sharing(2, false, true);
        let late = add(&mut nodes[2], t, "late");
        let late = nodes[2].engine.package(&late).unwrap().unwrap();
        let mut made = Vec::new();
        for i in 0..n {
            let mut m = Mutation::new();
            m.set(t, &REG, &s(&long(i))).unwrap();
            m.op(t, &TAGS, PathOp { path: vec![], op: Op::Add(s(&long(i))) }).unwrap();
            let p = &mut nodes[i % 2];
            p.clock.advance(1_000);
            made.push(p.commit(m).unwrap().unwrap());
        }
        tell(&mut nodes[..2]);
        let who = [1, 2].map(|i| nodes[i].engine.node_actor());
        let (c, write) = measured(&mut nodes[1], |p| add(p, t, "new"));
        let pk = nodes[1].engine.package(&c).unwrap().unwrap();
        let p = &mut nodes[0];
        let mut out = vec![("a write", Flat, write)];
        let mut go = |what, grows, f: &mut dyn FnMut(&mut Peer)| out.push((what, grows, measured(p, f).1));
        go("its arrival", Flat, &mut |p| _ = p.receive(&pk).unwrap());
        go("one older than all arriving", Flat, &mut |p| _ = p.receive(&late).unwrap());
        go("a register overwritten", Flat, &mut |p| {
            let mut m = Mutation::new();
            m.set(t, &REG, &s("last")).unwrap();
            p.commit(m).unwrap();
        });
        go("a grant", Flat, &mut |p| drop(p.engine.grant(&t, who[1], &grant(Role::Admin)).unwrap()));
        // a writer writes the aspect whole again for it
        go("a purge", Linear, &mut |p| {
            let mut m = Mutation::new();
            m.purge_commit(made[n / 2], t, TAGS.name());
            p.commit(m).unwrap();
        });
        go("a writer revoked", Linear, &mut |p| drop(p.engine.lower(&t, &Lowering { actor: who[0], new: None, retain: None }).unwrap()));
        go("an open", Linear, &mut |p| p.restart(1).unwrap());
        out
    });
}

// spec/crdt.md §2.2 Next stamp: a write on one aspect, its stamp too, costs nothing of the others on the thing.
#[test]
fn beside_many_aspects() {
    compare("many aspects", 20, |n| {
        let (mut nodes, t) = sharing(1, false, true);
        for i in 0..n {
            let mut m = Mutation::new();
            m.set(t, &ak(&format!("x:k{i}.0")), &s("beside")).unwrap();
            nodes[0].commit(m).unwrap();
        }
        tell(&mut nodes);
        add(&mut nodes[0], t, "first");
        let (c, write) = measured(&mut nodes[0], |p| add(p, t, "new"));
        let pk = nodes[0].engine.package(&c).unwrap().unwrap();
        let (_, arrives) = measured(&mut nodes[1], |p| _ = p.receive(&pk).unwrap());
        let (_, undone) = measured(&mut nodes[0], |p| _ = p.engine.revert(&c).unwrap().unwrap());
        let (_, fired) = measured(&mut nodes[0], |p| {
            let mut m = Mutation::new();
            m.set(t, &ak("t:ring+~0"), &Value::Int(1)).unwrap();
            p.engine.write(m).unwrap().unwrap();
        });
        vec![("a write", Flat, write), ("its arrival", Flat, arrives), ("its undo", Flat, undone), ("a signal", Flat, fired)]
    });
}

// spec/commits.md §4 Pending storage: each commit that waits is judged again as what it waits for comes, not
// after every arrival.
#[test]
fn a_first_sync_and_what_waits() {
    compare("a first sync", 40, |n| {
        let mut nodes = Nodes::new(3, 5).peers;
        let who: Vec<ActorId> = nodes.iter().map(|p| p.engine.node_actor()).collect();
        let t = minted(&mut nodes[0], who[0], false);
        let other = minted(&mut nodes[0], who[0], false);
        for on in [t, other] {
            nodes[0].engine.grant(&on, who[1], &grant(Role::Read)).unwrap();
            nodes[1].engine.hold(Strong(on)).unwrap();
        }
        (0..n).for_each(|i| _ = add(&mut nodes[0], t, &long(i)));
        let beside = add(&mut nodes[0], other, "beside");
        let [a, b] = nodes.get_disjoint_mut([0, 1]).unwrap();
        let on = |x: &Package| osis_commit::CommitBlob::decode(&x.bytes).unwrap().header.aspects[0].clone();
        let all: Vec<Package> = lacks(a, b).into_iter().filter(|x| [t, other].contains(&on(x).tid)).collect();
        let (others, all): (Vec<_>, Vec<_>) = all.into_iter().partition(|x| on(x).tid == other);
        let (content, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|x| on(x).ak == TAGS.name());
        assert_eq!(content.len(), n);
        let (_, waiting) = measured(b, |p| content.iter().for_each(|x| _ = p.receive(x).unwrap()));
        assert!(b.engine.pending().len() >= n, "they wait");
        others.iter().filter(|x| x.id != beside).for_each(|x| _ = b.receive(x).unwrap());
        let x = others.iter().find(|x| x.id == beside).unwrap();
        let (_, unrelated) = measured(b, |p| _ = p.receive(x).unwrap());
        let (_, come) = measured(b, |p| rest.iter().for_each(|x| _ = p.receive(x).unwrap()));
        assert!(b.engine.pending().is_empty(), "{:?}", b.engine.pending());
        vec![("commits arriving to wait", Linear, waiting), ("one beside them", Flat, unrelated), ("what they wait for", Linear, come)]
    });
}

// Hundreds of role changes on one thing (notes/test-scale.md, Scale): the next costs what it changes, and so
// does a write; who hears them all does work in proportion.
#[test]
fn beside_a_long_role_history() {
    compare("a long role history", 14, |n| {
        let (mut nodes, t) = sharing(1, true, false);
        let (who, rec) = (nodes[2].engine.node_actor(), nodes[2].engine.identity().record().clone());
        knowing(&mut nodes[0], &rec, |p| drop(p.engine.grant(&t, who, &grant(Role::Read)).unwrap()));
        for i in 1..=n {
            nodes[0].clock.advance(1_000);
            match i % 2 {
                0 => drop(nodes[0].engine.grant(&t, who, &grant(Role::Read)).unwrap()),
                _ => drop(nodes[0].engine.lower(&t, &Lowering { actor: who, new: None, retain: None }).unwrap()),
            }
        }
        let [a, b] = nodes.get_disjoint_mut([0, 1]).unwrap();
        let all = lacks(a, b);
        let (_, heard) = measured(b, |p| all.iter().for_each(|x| _ = p.receive(x).unwrap()));
        a.clock.advance(1_000);
        let (_, next) = measured(a, |p| drop(p.engine.grant(&t, who, &grant(Role::Write)).unwrap()));
        let pk = lacks(a, b).pop().unwrap();
        let (_, arrives) = measured(b, |p| _ = p.receive(&pk).unwrap());
        let (_, write) = measured(a, |p| _ = add(p, t, "new"));
        let (_, revoke) = measured(a, |p| drop(p.engine.lower(&t, &Lowering { actor: who, new: None, retain: None }).unwrap()));
        let (_, open) = measured(a, |p| p.restart(1).unwrap());
        vec![("all of them heard", Linear, heard), ("one more", Flat, next), ("its arrival", Flat, arrives), ("a write", Flat, write), ("a revoke", Rereads, revoke), ("an open", Linear, open)]
    });
}

// spec/keys.md §5: a rotation seals to every actor on the thing; nothing else done there costs them.
#[test]
fn many_actors_on_one_thing() {
    compare("many actors", 8, |n| {
        let (mut nodes, t) = sharing(1, false, false);
        let [me, who] = [0, 1].map(|i| nodes[i].engine.node_actor());
        let p = &mut nodes[0];
        for _ in 0..n {
            let a = minted(p, me, true);
            let a = actor_of(p, a);
            p.engine.grant(&t, a, &grant(Role::Read)).unwrap();
        }
        let a = minted(p, me, true);
        let a = actor_of(p, a);
        // a role change reads the thing's role commits
        let (_, granted) = measured(p, |p| drop(p.engine.grant(&t, a, &grant(Role::Read)).unwrap()));
        add(p, t, "first");
        let (_, write) = measured(p, |p| _ = add(p, t, "new"));
        let (_, revoke) = measured(p, |p| drop(p.engine.lower(&t, &Lowering { actor: who, new: None, retain: None }).unwrap()));
        let (_, after) = measured(p, |p| _ = add(p, t, "after"));
        let (_, again) = measured(p, |p| _ = add(p, t, "again"));
        vec![("a grant", Rereads, granted), ("a write", Flat, write), ("a revoke", Linear, revoke), ("the write after it, which rotates", Linear, after), ("the next", Flat, again)]
    });
}

// spec/history.md §9: writes on many aspects that end at once are taken out in one step, each at its own cost.
#[test]
fn many_that_end_at_once() {
    compare("ending at once", 12, |n| {
        let (mut nodes, t) = sharing(1, false, false);
        let p = &mut nodes[0];
        let at = Time(p.engine.wall().0 + 60_000);
        let on: Vec<_> = (0..n).map(|i| ak(&format!("x:k{i}.0"))).collect();
        for k in &on {
            let mut m = Mutation::new();
            m.set(t, k, &s("brief")).unwrap();
            m.expires(t, k, at).unwrap();
            p.commit(m).unwrap().unwrap();
        }
        p.clock.advance(61_000);
        let w = measured(p, |p| p.tick().unwrap()).1;
        assert!(on.iter().all(|k| p.engine.get(&t, k).unwrap().is_none()));
        vec![("the end", Linear, w)]
    });
}

// An account with many things gains a device, and loses it: what it writes does not grow with the things, which
// nobody else reads; nor does anything done to one of them.
#[test]
fn an_account_of_many_things() {
    compare("an account", 10, |n| {
        let (mut nodes, a) = sharing(1, true, false);
        let (who, rec) = (nodes[2].engine.node_actor(), nodes[2].engine.identity().record().clone());
        let p = &mut nodes[0];
        let f = actor_of(p, a);
        for i in 0..n {
            let t = minted(p, f, false);
            op(p, t, &REG, vec![], Op::Set(s(&long(i))));
        }
        let mut out = Vec::new();
        let mut go = |what, grows, f: &mut dyn FnMut(&mut Peer)| out.push((what, grows, measured(p, f).1));
        let mut t = None;
        go("a thing more", Flat, &mut |p| t = Some(minted(p, f, false)));
        let t = t.unwrap();
        go("a write in it", Flat, &mut |p| _ = op(p, t, &REG, vec![], Op::Set(s("new"))));
        // how each thing is held is judged again (issues/plain-class-per-thing.md), nothing written
        go("a device gained", Rereads, &mut |p| knowing(p, &rec, |p| drop(p.engine.grant_with(&a, who, &grant(Role::Admin), History::All).unwrap())));
        go("a thing let go", Flat, &mut |p| {
            p.engine.unhold(Strong(t)).unwrap();
            let left = p.engine.left_closure();
            p.engine.released(&left).unwrap();
        });
        // each thing written as the account is vouched for against the succession (spec/actors.md §5.5)
        go("the device revoked", Linear, &mut |p| drop(p.engine.lower(&a, &Lowering { actor: who, new: None, retain: None }).unwrap()));
        go("an open", Linear, &mut |p| p.restart(1).unwrap());
        out
    });
}

#[test]
#[ignore = "by hand: prints"]
fn joins_cost_probe() {
    let big = ak("t:any.0");
    for n in [3usize, 100, 1000, 10_000] {
        let (mut nodes, t) = sharing(1, false, false);
        let all = |n: usize| Value::Map((0..n).map(|i| (s(&format!("k{i:06}")), s(&long(i)))).collect());
        let mut m = Mutation::new();
        m.op(t, &big, PathOp { path: vec![], op: Op::Set(Value::Map([(s("in"), all(n)), (s("x"), Value::Int(0))].into())) }).unwrap();
        nodes[0].commit(m).unwrap();
        tell(&mut nodes[..2]);
        let inside = |i: usize| vec![PathSeg::Key(s("in")), entry(i)];
        let ops: Vec<(&str, PathOp)> = vec![
            ("set", PathOp { path: inside(n / 2), op: Op::Set(s("x")) }),
            ("set again", PathOp { path: inside(n / 2), op: Op::Set(s("y")) }),
            ("put", PathOp { path: inside(n / 3), op: Op::Put(s("x")) }),
            ("remove", PathOp { path: inside(n / 3)[..1].to_vec(), op: Op::Remove(s(&format!("k{:06}", n / 4))) }),
            ("replace", PathOp { path: inside(0)[..1].to_vec(), op: Op::Replace(all(2)) }),
        ];
        for (name, o) in ops {
            let (_, made) = measured(&mut nodes[1], |p| {
                let mut m = Mutation::new();
                m.op(t, &big, o.clone()).unwrap();
                p.clock.advance(1);
                p.commit(m).unwrap().unwrap()
            });
            let pk = lacks_one(&mut nodes);
            nodes[0].engine.forget_cached(&t, &big);
            let (_, got) = measured(&mut nodes[0], |p| _ = p.receive(&pk).unwrap());
            for (who, w) in [("write", made), ("receive", got)] {
                let of = |k: &str| w.get(k).copied().unwrap_or(0);
                println!("n {n:5} {name:9} {who:7}: pages read {} written {}, whole {}, refs read {}, runs {}, bytes {}, entries copied {}", of("state page load"), of("state page write"), of("paged state loaded whole"), of("refs: value read"), of("state asked again"), of("store bytes handed"), of("reach: records copied"));
            }
        }
    }
}

fn lacks_one(nodes: &mut [Peer]) -> Package {
    let [a, b] = nodes.get_disjoint_mut([1, 0]).unwrap();
    lacks(a, b).pop().unwrap()
}
