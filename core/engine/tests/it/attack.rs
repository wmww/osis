//! Attacks on actors (spec/actors.md) by who was once let in: node 1, Mallory, was behind the account A, whose actor is F, and is
//! revoked. It signs by hand (`Forger`) with every key it ever came to, dated as it likes, and shows it to whom it likes. Each test
//! says what should hold.

use crate::common::world::World;
use crate::common::*;
use osis_base::{ActorId, ActorKeyId, ActorRecord, CommitId, CreationRecord, Gives, LevelKeys, Role, SuccessionId, Tid, Ts, Value};
use osis_commit::{AspectWrite, CommitBlob, CommitBuilder, Form, Kind, Record, RecordId, SignedSuccession, writer_ctx};
use osis_crdt::{Delta, Op, PathOp, Writer, encode_delta};
use osis_engine::Mutation;
use osis_crypto::{ActorSecret, SeededRng, Secret32, ActingKeys};
use osis_engine::peer::{Package, Peer};
use osis_engine::sync::Unit;
use osis_schema::core_types as ct;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use Role::*;

/// Who signs by hand: the key pairs it has.
pub struct Forger {
    pub secrets: Vec<ActorSecret>,
    rng: SeededRng,
    n: u8,
    records: BTreeMap<Tid, CreationRecord>,
    pub actors: BTreeMap<ActorId, ActorRecord>,
    /// The sets of keys it knows of actors, by name: a succession it makes replaces each that has a key it signs with.
    pub sets: BTreeMap<ActorId, Vec<(SuccessionId, osis_perm::Keys)>>,
}

impl Forger {
    /// All that node `i` comes to by its own key alone.
    pub fn of(w: &World, i: usize) -> Forger {
        let mut f = Forger { secrets: w.ear.secrets(w.nodes[i].engine.identity().key()), rng: SeededRng::from_u64(77), n: 0, records: BTreeMap::new(), actors: BTreeMap::new(), sets: BTreeMap::new() };
        for a in w.everybody() {
            f.actors.extend(w.nodes.iter().find_map(|p| p.engine.core.actor(&a)).map(|r| (a, r.clone())));
        }
        for t in w.things.values().copied().chain(w.nodes.iter().map(|p| p.engine.root())) {
            if let Some(r) = w.nodes.iter().find_map(|p| p.engine.core.created(&t).cloned()) {
                f.records.insert(t, r);
            }
        }
        f.hear(w, i);
        f
    }

    /// Learns the sets that node `i` holds.
    pub fn hear(&mut self, w: &World, i: usize) {
        for t in self.actors.keys() {
            let known = self.sets.entry(*t).or_default();
            let of = w.nodes[i].engine.core.perm().keys(t).actors().stands(t).into_iter().map(|x| (x.0, x.1));
            of.for_each(|x| if !known.contains(&x) { known.push(x) });
        }
    }

    pub fn fresh(&mut self) -> ActorSecret {
        let s = ActorSecret::from_seed(&Secret32::random(&mut self.rng));
        self.secrets.push(s.clone());
        s
    }

    /// It as `f`, by the key `k`; none where it has it not.
    pub fn by_key(&self, f: ActorId, k: ActorKeyId) -> Option<ActingKeys> {
        ActingKeys::new(f, self.secrets.iter().filter(|s| s.id() == k).cloned())
    }

    /// It as `f`, by `f`'s first key of level `l`.
    pub fn first(&self, f: ActorId, l: Role) -> Option<ActingKeys> {
        self.by_key(f, self.actors[&f].keys.at(l).id())
    }

    /// Role commit of parts `parts` dated `at` (wall ms), with `more` set on it.
    pub fn role(&mut self, by: &ActingKeys, at: u64, parts: &[(Tid, &str, Value)], more: impl FnOnce(&mut CommitBuilder)) -> Package {
        let ts = Ts::make(osis_base::Time(at), 0).unwrap();
        let mut cb = CommitBuilder::new(Kind::Role, ts, Form::Commit);
        for (t, a, v) in parts {
            self.n = self.n.wrapping_add(1);
            let author = by.by().actor;
            let mut wr = Writer::new(ts, Form::Commit.own_source(author, CommitId([0; 32])), 1);
            let fragment = osis_crdt::create(&mut wr, &osis_schema::core_schema().view(a).unwrap(), v).unwrap();
            let bytes = encode_delta(&Delta { nonce: [self.n; 16], fragment }, &writer_ctx(Form::Commit, Kind::Role, ts, author, 1, 2), None).unwrap();
            let mut x = AspectWrite::new(*t, ak(a), 1, 2, bytes);
            x.purge_by = osis_commit::retention::ROLE_PURGE_BY;
            cb.aspects.push(x);
        }
        more(&mut cb);
        pack(self.build(cb, by))
    }

    pub fn build(&mut self, cb: CommitBuilder, by: &ActingKeys) -> CommitBlob {
        let records = &self.records;
        let dedup = |t: &Tid| records.get(t).map(|r| osis_crypto::dedup_secret(&r.nonce));
        cb.build(by, &[], &dedup, &mut osis_commit::MemoryBlobs::default(), &mut self.rng).unwrap().commit
    }

    pub fn succession(&mut self, by: &ActingKeys, at: u64, gives: Gives) -> Arc<SignedSuccession> {
        let f = by.by().actor;
        let keys = if let osis_perm::Gives::Keys(k) = (&gives).into() { Some(k) } else { None };
        let lower = keys.is_some_and(|k| k.admin.is_none());
        let has = |k: &osis_perm::Keys| if lower { Some(k.write) } else { k.admin }.is_some_and(|k| by.by().keys().contains(&k));
        let names: Vec<SuccessionId> = self.sets.get(&f).into_iter().flatten().filter(|x| has(&x.1)).map(|x| x.0).collect();
        let ts = Ts::make(osis_base::Time(at), 0).unwrap();
        let s = Arc::new(SignedSuccession::make(by, names, [], gives, ts, None, &mut self.rng).unwrap().0);
        self.sets.entry(f).or_default().extend(keys.map(|k| (s.id(), k)));
        s
    }

    /// A lower one of `by`'s actor, to keys of its own.
    pub fn lower(&mut self, by: &ActingKeys, at: u64) -> (Arc<SignedSuccession>, ActingKeys) {
        let k = self.fresh();
        (self.succession(by, at, Gives::Lower { write: k.key().clone(), read: None }), ActingKeys::new(by.by().actor, [k]).unwrap())
    }

    pub fn whole(&mut self, by: &ActingKeys, at: u64) -> (Arc<SignedSuccession>, ActingKeys) {
        let k = self.fresh();
        (self.succession(by, at, Gives::Whole(LevelKeys { admin: k.key().clone(), write: None, read: None })), ActingKeys::new(by.by().actor, [k]).unwrap())
    }
}

pub fn pack(b: CommitBlob) -> Package {
    Package { id: b.id(), bytes: b.encode(), blobs: vec![], under: Default::default() }
}

/// A of nodes 0, 1 at `mallory`, 3 and 4, with actor F, at `role` on T, minted by node 2.
pub fn account(mallory: Role, role: Role) -> World {
    let mut w = World::new(6);
    w.make(0, "A", "#0", &[1, 3, 4]);
    w.grants(0, "A", "#1", mallory);
    w.grants(0, "A", "#3", Admin);
    w.grants(0, "A", "#4", Write);
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1, 3, 4, 5]);
    w.grants(2, "T", "F", role);
    w.tell();
    w
}

/// What one signs by hand and shows a node.
pub trait Shown {
    fn to(&self, p: &mut Peer);
}

impl Shown for Package {
    fn to(&self, p: &mut Peer) {
        _ = p.receive(self);
    }
}

impl Shown for Arc<SignedSuccession> {
    fn to(&self, p: &mut Peer) {
        take(p, &Record::Succession(self.clone()));
    }
}

/// Shows `p` to nodes `to`.
pub fn show(w: &mut World, to: &[usize], p: &(impl Shown + ?Sized)) {
    for i in to {
        p.to(&mut w.nodes[*i]);
        w.nodes[*i].engine.tick().unwrap();
    }
}

pub fn now(w: &World) -> u64 {
    use osis_base::Clock as _;
    w.nodes[0].clock.now_wall_ms().0
}

/// How many commits and successions node `i` holds.
pub fn commits(w: &World, i: usize) -> usize {
    let e = &w.nodes[i].engine;
    e.commit_ids().len() + e.actor_records().iter().filter(|r| matches!(r, RecordId::Succession(_))).count()
}

// spec/actors.md Properties, Replaced keys give nothing, Had in time stays: node 3 wrote as F and has left the account in peace; Mallory,
// a mere writer, was revoked and everybody has heard of the whole succession. With the first write key Mallory makes a lower one,
// dated back before node 3's text
#[test]
fn a_revoked_writer_hides_what_everybody_had() {
    let mut w = account(Write, Write);
    let start = now(&w);
    w.writes(3, "T", "by who left in peace").unwrap();
    w.tell();
    w.revokes(0, "A", "#3").unwrap();
    w.tell();
    w.away = [3].into();
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    w.away = [1, 3].into();
    w.tell();
    for i in [0, 2, 4] {
        assert_eq!(w.reads(i, "T").as_deref(), Some("by who left in peace"), "node {i} before");
    }
    let mut m = Forger::of(&w, 1);
    let by = m.first(w.who("F"), Write).unwrap();
    let (p, _) = m.lower(&by, start - 1);
    show(&mut w, &[0, 2, 4], &p);
    w.tell();
    w.tell();
    for i in [0, 2, 4] {
        assert_eq!(w.reads(i, "T").as_deref(), Some("by who left in peace"), "node {i} after");
    }
}

// spec/actors.md Properties, Replaced keys give nothing: once everybody has heard of its revoke Mallory shows one succession after
// another, each made with keys long replaced. Those left write nothing for it, or no more than once
#[test]
fn lower_successions_by_replaced_keys_make_nobody_write() {
    make_nobody_write(Write, false);
}

#[test]
#[ignore = "fault: each whole succession by a revoked admin makes a vouch on every thing the actor wrote (spec/actors.md §5.4)"]
fn whole_successions_by_replaced_keys_make_nobody_write() {
    make_nobody_write(Admin, true);
}

fn make_nobody_write(level: Role, whole: bool) {
    let mut out = vec![];
    {
        let mut w = account(level, Write);
        for v in ["one", "two", "three"] {
            w.writes(0, "T", v).unwrap();
        }
        w.tell();
        w.revokes(0, "A", "#1").unwrap();
        w.tell();
        w.away = [1].into();
        w.tell();
        let mut m = Forger::of(&w, 1);
        let by = m.first(w.who("F"), level).unwrap();
        for _ in 0..5 {
            let before = commits(&w, 0);
            let at = now(&w);
            let p = if whole { m.whole(&by, at).0 } else { m.lower(&by, at).0 };
            show(&mut w, &[0, 2, 4], &p);
            w.tell();
            // (one a thing that F ever wrote)
            out.push((whole, commits(&w, 0) - before, w.reads(2, "T"), w.nodes[2].engine.forks_held().len()));
        }
    }
    assert!(out.iter().all(|x| x.1 <= 1), "commits more at node 0 after each succession, itself among them: {out:?}");
}

// spec/actors.md §5.3: F writes T and is no admin there. Mallory, once an admin of A, has F leave T by an old key and shows it to one
// who joins T later. That one reads T all the same
#[test]
fn a_made_up_leave_keeps_nobody_from_reading() {
    for admin_speaks in [false, true] {
        let mut w = account(Admin, Write);
        let (f, t) = (w.who("F"), w.is("T"));
        w.writes(0, "T", "text").unwrap();
        w.tell();
        w.away = [1, 5].into();
        w.revokes(0, "A", "#1").unwrap();
        if admin_speaks {
            // (node 2 hears of the succession before node 0's words)
            w.serve(0, 2, &Unit::Keys(f));
            w.nodes[2].engine.tick().unwrap();
        }
        w.tell();
        let c = w.nodes[1].engine.leave(&t, f, None).unwrap().commits[0];
        let p = w.nodes[1].engine.package(&c).unwrap().unwrap();
        w.tick();
        // (signed with keys nobody replaced it would count)
        assert!(w.role(1, "T").is_none(), "the leave says nothing");
        show(&mut w, &[0, 2, 4], &p);
        w.tell();
        for i in [0, 2, 4] {
            assert!(w.reads(i, "T").is_some() && !w.nodes[i].engine.pending_on_a_fork(&t), "node {i}");
        }
        w.away = [1].into();
        w.grants(2, "T", "#5", Read);
        w.nodes[5].engine.hold(osis_base::Strong(t)).unwrap();
        w.serve(2, 5, &Unit::Keys(f));
        w.nodes[5].receive(&p).unwrap();
        w.tell();
        assert!(w.nodes[5].engine.header(&c).is_some(), "node 5 holds the leave");
        assert!(!w.nodes[5].engine.pending_on_a_fork(&t), "T pends at who joins, an admin of T having spoken against the succession: {admin_speaks}");
        assert_eq!(w.reads(5, "T").as_deref(), Some("text"));
    }
}

// spec/actors.md §4.3: F writes T and may add others there, no more. Everybody has heard of the succession that Mallory's revoke from A
// made due. Then Mallory lets a friend in on T as F. The friend has no role, at who had heard and at who comes after
#[test]
fn one_revoked_lets_nobody_in_where_the_succession_is_known() {
    let mut w = World::new(6);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Admin);
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1, 3, 4]);
    w.grants_with(2, "T", "F", &ct::Grant { may_grant: true, ..grant(Write) }, osis_engine::flows::grants::History::All);
    w.grants(2, "T", "#4", Admin);
    w.tell();
    let (t, friend) = (w.is("T"), w.who("#3"));
    let has = |w: &World, i: usize| w.nodes[i].engine.core.perm().grant(&friend, &t, osis_perm::Side::Own).map(|g| g.role);
    w.away = [1].into();
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    let c = w.made_by(1, |w| w.grants(1, "T", "#3", Write));
    assert_eq!((c.len(), has(&w, 1)), (1, Some(Write)), "control: by its own reading it may");
    show(&mut w, &[0, 2, 3, 4], &c[0]);
    w.tell();
    w.grants(4, "T", "#5", Read);
    w.nodes[5].engine.hold(osis_base::Strong(t)).unwrap();
    w.tell();
    show(&mut w, &[5], &c[0]);
    w.tell();
    for i in [0, 2, 4, 5] {
        assert_eq!((has(&w, i), w.nodes[i].engine.pending_on_a_fork(&t)), (None, false), "node {i}");
    }
}

// spec/actors.md §4.2, What a date takes: Mallory, just revoked from A, whose actor F administers T, lets a friend in on T as F and shows
// that to an admin of T who has not heard. It falls once the succession comes, and still falls once F is out of T: by one who names the
// succession, or by one who had heard of neither, and the other says so. (Who had heard of the grant alone and keeps it by its list
// lets the friend in itself.)
#[test]
fn what_a_revoked_admin_made_up_stays_down_once_its_actor_is_out() {
    for heard in [true, false] {
        let mut w = World::new(5);
        w.make(0, "A", "#0", &[1]);
        w.grants(0, "A", "#1", Admin);
        w.tell();
        w.actor(0, "F", "A");
        w.tell();
        w.make(2, "T", "#2", &[0, 1, 3, 4]);
        w.grants(2, "T", "F", Admin);
        w.grants(2, "T", "#4", Admin);
        w.tell();
        w.away = [1, 4].into();
        w.revokes(0, "A", "#1").unwrap();
        w.grants(1, "T", "#3", Write);
        w.serve(1, 2, &Unit::Keys(w.who("F")));
        let t = w.is("T");
        let friend = w.nodes[1].engine.commit_ids().into_iter().filter(|c| !w.nodes[2].engine.commit_ids().contains(c)).filter(|c| w.nodes[1].engine.header(c).unwrap().aspects.iter().all(|a| a.tid == t)).collect::<Vec<_>>();
        for c in friend {
            let p = w.nodes[1].engine.package(&c).unwrap().unwrap();
            show(&mut w, if heard { &[2, 4] } else { &[2] }, &p);
        }
        let has = |w: &World, i: usize| w.nodes[i].engine.core.perm().grant(&w.who("#3"), &t, osis_perm::Side::Own).map(|g| g.role);
        assert_eq!([2, 4].map(|i| has(&w, i)), [Some(Write), heard.then_some(Write)], "before anybody heard");
        w.tick();
        w.tell();
        assert_eq!(has(&w, 2), None, "once the succession came");
        if heard {
            w.away = [1].into();
            w.tell();
        }
        w.revokes(4, "T", "F").unwrap();
        w.away = [1].into();
        w.tell();
        w.tell();
        for i in [2, 4] {
            assert_eq!((has(&w, i), w.nodes[i].engine.forks_held().len()), (None, 0), "node {i}, F out by one who had heard: {heard}");
        }
    }
}

// spec/actors.md §4.2, spec/validity.md §5.2: the friend has revoked F before the succession comes. What that takes by its date is a
// party of a fork: the node stays where it was, until its user chooses the succession
#[test]
fn what_a_succession_takes_by_its_date_is_listed_and_chosen() {
    let mut w = World::new(4);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Admin);
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(2, "T", "#2", &[0, 1, 3]);
    w.grants(2, "T", "F", Admin);
    w.tell();
    w.away = [0].into();
    w.revokes(0, "A", "#1").unwrap();
    w.grants(1, "T", "#3", Admin);
    w.tell();
    w.revokes(3, "T", "F").unwrap();
    w.tell();
    let (t, f, friend) = (w.is("T"), w.who("F"), w.who("#3"));
    let has = |w: &World| [f, friend].map(|a| w.nodes[2].engine.core.perm().grant(&a, &t, osis_perm::Side::Own).map(|g| g.role));
    assert_eq!(has(&w), [None, Some(Admin)]);
    w.away = [1, 3].into();
    w.tell();
    assert_eq!(has(&w), [None, Some(Admin)], "where it was");
    let forks = w.nodes[2].engine.forks_held();
    let s = forks.iter().flatten().find(|x| x.actor.is_none()).expect("the succession is a party").clone();
    assert_eq!((forks.len(), s.thing, s.author, s.stands, s.roles.get(&f), s.roles.get(&friend)), (1, Some(t), f, false, Some(&Admin), None));
    w.nodes[2].engine.choose(s.commit, None).unwrap();
    assert_eq!(has(&w), [Some(Admin), None]);
}

/// Two accounts of one person: node 0 behind A (actor F) and B (actor G), T shared with F and G by node 2.
fn two_actors() -> World {
    let mut w = World::new(4);
    for (a, f) in [("A", "F"), ("B", "G")] {
        w.make(0, a, "#0", &[1]);
        w.grants(0, a, "#1", Admin);
        w.tell();
        w.actor(0, f, a);
        w.tell();
    }
    for (t, f) in [("T", "F"), ("U", "G")] {
        w.make(2, t, "#2", &[0, 1]);
        w.grants(2, t, f, Write);
        w.tell();
    }
    w
}

// What is wanted 1: an outsider cannot tell that two actors are of one person. Node 0 writes T as F and U as G in one run
#[test]
fn an_outsider_does_not_link_two_actors_by_a_session() {
    let mut w = two_actors();
    let [a, b] = ["T", "U"].map(|t| {
        let mut m = Mutation::new();
        m.op(w.is(t), &TAGS, PathOp { path: vec![], op: Op::Add(s("x")) }).unwrap();
        w.nodes[0].engine.commit(m).unwrap().unwrap()
    });
    w.tell();
    let form = |c| w.nodes[2].engine.header(&c).unwrap().form;
    assert_ne!(w.nodes[2].engine.header(&a).unwrap().author(), w.nodes[2].engine.header(&b).unwrap().author());
    assert!(form(a) == Form::Commit || form(a) != form(b), "one session nonce on both");
}

// What is wanted 1: an outsider cannot tell which commits as F are by a node of the account and which by one that comes through another
// thing with a role there. By the size of the second signature
#[test]
#[ignore = "left open on purpose, as hiding it costs 16 KB a commit: the size of the second signature shows how many steps in a writer is (spec/actors.md §1)"]
fn an_outsider_does_not_see_how_deep_a_writer_is() {
    let mut w = World::new(4);
    w.make(0, "A", "#0", &[1]);
    w.make(0, "B", "#0", &[1]);
    w.grants(0, "B", "#1", Admin);
    w.tell();
    w.actor(0, "F", "A");
    w.actor(0, "G", "B");
    w.tell();
    w.grants(0, "A", "G", Write);
    w.tell();
    w.make(2, "T", "#2", &[0, 1]);
    w.grants(2, "T", "F", Write);
    w.tell();
    let sizes = [0, 1].map(|i| {
        let c = w.writes(i, "T", ["one", "two"][i]).unwrap();
        w.tell();
        let p = w.nodes[2].engine.package(&c).unwrap().unwrap();
        CommitBlob::decode(&p.bytes).unwrap().sigs.inner_author.map(|m| m.len())
    });
    assert_eq!(sizes[0], sizes[1], "bytes of the second signature, by one direct and one through B");
}

// What is wanted 1: F and G both have a role on T and are of one person, node 0. Node 3, behind G alone, writes T as G while away; G's
// keys are replaced, and its text comes late. Only who is behind G can say that it is by one still in: F must not say so
#[test]
fn one_actor_does_not_speak_for_anothers_late_text() {
    let mut w = World::new(5);
    for (a, f, others) in [("A", "F", ["#1"].as_slice()), ("B", "G", &["#1", "#3"])] {
        w.make(0, a, "#0", &[1, 3]);
        for o in others {
            w.grants(0, a, o, Admin);
        }
        w.tell();
        w.actor(0, f, a);
        w.tell();
    }
    w.make(2, "T", "#2", &[0, 1, 3]);
    w.grants(2, "T", "F", Admin);
    w.grants(2, "T", "G", Write);
    w.tell();
    w.away = [3].into();
    let late = w.writes(3, "T", "late").unwrap();
    w.revokes(0, "B", "#1").unwrap();
    w.away = [1, 3].into();
    w.tell();
    w.tick();
    w.away = [1].into();
    w.tell();
    assert_eq!(w.reads(2, "T").as_deref(), Some("late"), "control: somebody spoke for it");
    let (t, g) = (w.is("T"), w.who("G"));
    let e = &w.nodes[2].engine;
    let by: Vec<ActorId> = e.commit_ids().into_iter().filter_map(|c| e.header(&c)).filter(|h| h.things().contains(&t) && h.list.as_ref().is_some_and(|l| l.contains(&late))).map(|h| h.author()).collect();
    assert!(by.iter().all(|a| *a == g), "who spoke, F being {:?} and G {g:?}: {by:?}", w.who("F"));
}

/// G, with read alone on A, replaces its own keys again and again, `n` things being F's to write, each with a text. What each time
/// makes node 0 write, by kind, and the bytes; and the bytes of what G made.
fn churn(n: usize) -> Vec<(BTreeMap<String, usize>, usize, usize)> {
    const T: [&str; 8] = ["T0", "T1", "T2", "T3", "T4", "T5", "T6", "T7"];
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[4]);
    w.make(3, "B", "#3", &[]);
    w.tell();
    w.actor(0, "F", "A");
    w.actor(3, "G", "B");
    w.tell();
    w.grants(0, "A", "G", Read);
    let a = w.is("A");
    w.nodes[3].engine.hold(osis_base::Strong(a)).unwrap();
    for t in &T[..n] {
        w.make(2, t, "#2", &[0, 3]);
        w.grants(2, t, "F", Write);
    }
    w.tell();
    for t in &T[..n] {
        w.writes(0, t, "x").unwrap();
    }
    w.tell();
    let mut m = Forger::of(&w, 3);
    let mut by = m.first(w.who("G"), Admin).unwrap();
    let mut out = vec![];
    for _ in 0..3 {
        let before: BTreeSet<CommitId> = w.nodes.iter().flat_map(|p| p.engine.commit_ids()).collect();
        let at = now(&w);
        let (p, next) = m.whole(&by, at);
        by = next;
        show(&mut w, &[0, 2, 3, 4], &p);
        w.tell();
        let e = &mut w.nodes[0].engine;
        let (mut kinds, mut bytes) = (BTreeMap::new(), 0);
        for c in e.commit_ids().into_iter().filter(|c| !before.contains(c)) {
            let h = e.header(&c).unwrap();
            *kinds.entry(h.aspects.iter().map(|a| a.ak.to_string()).collect::<Vec<_>>().join("+")).or_default() += 1;
            bytes += e.package(&c).unwrap().unwrap().bytes.len();
        }
        out.push((kinds, bytes, Record::Succession(p).encode().len()));
    }
    out
}

// Who only reads A makes everybody else write no more for it the more things A's actor writes
#[test]
#[ignore = "issues/readers-keys-cost-words.md"]
fn a_readers_new_keys_cost_the_others_little() {
    let [few, many] = [2, 8].map(churn);
    let count = |x: &[(BTreeMap<String, usize>, usize, usize)]| x.last().unwrap().0.values().sum::<usize>();
    assert!(count(&many) <= count(&few) + 2, "with 2 things: {few:#?}\nwith 8: {many:#?}");
}

// Who only reads A splits those who write it: G, with read on A and T, gives itself two rival sets of keys, and shows one to node 0 and the
// other to nodes 2 and 4. They come to rest, write no more for it than once, and go on reading each other
#[test]
fn a_reader_with_two_sets_of_keys_splits_nobody() {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[4]);
    w.grants(0, "A", "#4", Admin);
    w.make(3, "B", "#3", &[]);
    w.tell();
    w.actor(0, "F", "A");
    w.actor(3, "G", "B");
    w.tell();
    w.grants(0, "A", "G", Read);
    w.make(2, "T", "#2", &[0, 3, 4]);
    w.grants(2, "T", "F", Write);
    w.grants(2, "T", "G", Read);
    w.tell();
    let mut m = Forger::of(&w, 3);
    let by = m.first(w.who("G"), Admin).unwrap();
    let at = now(&w);
    let [one, two] = [m.whole(&by, at).0, m.whole(&by, at).0];
    show(&mut w, &[0], &one);
    show(&mut w, &[2, 4], &two);
    // (it says nothing more)
    w.away = [3].into();
    w.tell();
    for round in 0..3 {
        for i in [0, 2, 4] {
            let v = format!("{round} by {i}");
            w.writes(i, "T", &v).unwrap();
            w.tell();
            for j in [0, 2, 4] {
                assert_eq!(w.reads(j, "T").as_ref(), Some(&v), "node {j}");
            }
        }
        let before: Vec<usize> = [0, 2, 4].map(|i| commits(&w, i)).into();
        for _ in 0..3 {
            w.nodes.iter_mut().for_each(|p| p.tick().unwrap());
            w.tell();
        }
        assert_eq!(before, [0, 2, 4].map(|i| commits(&w, i)), "work that goes on with nobody writing");
    }
    // each of the nine texts one commit, beside what the rival keys cost once
    assert!(commits(&w, 0) < 80, "{}", commits(&w, 0));
}

// What is wanted 2 and 3, by two together: nodes 3 and 4 are revoked from A apart, each by an admin who does not know of the other's
// revoke, and share all they have. A's actor F is behind a second one, G, through B; T is read by G, and U by F. Once everybody left
// has heard, they open nothing that is written
#[test]
fn two_revoked_apart_who_share_their_keys_read_nothing_new() {
    let mut w = World::new(5);
    w.make(0, "A", "#0", &[1, 3, 4]);
    for n in ["#1", "#3", "#4"] {
        w.grants(0, "A", n, Admin);
    }
    w.tell();
    w.actor(0, "F", "A");
    w.tell();
    w.make(0, "B", "#0", &[1, 3, 4]);
    w.grants(0, "B", "F", Admin);
    w.tell();
    w.actor(1, "G", "B");
    w.tell();
    for (t, f) in [("T", "G"), ("U", "F")] {
        w.make(2, t, "#2", &[0, 1, 3, 4]);
        w.grants(2, t, f, Write);
        w.tell();
    }
    let before = w.writes(2, "T", "before").unwrap();
    w.tell();
    w.revokes(0, "A", "#3").unwrap();
    w.revokes(1, "A", "#4").unwrap();
    w.away = [3, 4].into();
    let key = |w: &World, i: usize| w.nodes[i].engine.identity().key().clone();
    let pool = |w: &World| [key(w, 3), key(w, 4)];
    w.tell();
    assert!(w.ear.open_together(pool(&w), &before), "control");
    for i in [0, 1, 2] {
        for t in ["T", "U"] {
            let c = w.writes(i, t, &format!("after, by {i}")).unwrap();
            w.tell();
            assert!(!w.ear.open_together(pool(&w), &c), "they read {t}, by node {i}");
            assert_eq!(w.reads(1, t), Some(format!("after, by {i}")));
        }
    }
    w.shut();
}

// The same with an outsider that wrote before it heard of anything, and one who joins B in the meantime
#[test]
fn a_revoked_reader_below_two_actors_reads_nothing_new() {
    for role in [Read, Write, Admin] {
        let mut w = World::new(6);
        w.make(0, "A", "#0", &[1, 3]);
        w.grants(0, "A", "#1", role);
        w.grants(0, "A", "#3", Admin);
        w.tell();
        w.actor(0, "F", "A");
        w.tell();
        // B is not node 0's: node 4 alone administers it
        w.make(4, "B", "#4", &[0, 1, 3]);
        w.grants(4, "B", "F", Read);
        w.tell();
        w.actor(4, "G", "B");
        w.tell();
        w.make(2, "T", "#2", &[0, 1, 3, 4]);
        w.grants(2, "T", "G", Read);
        w.tell();
        w.away = [1, 4].into();
        w.revokes(0, "A", "#1").unwrap();
        w.tell();
        w.away = [1].into();
        w.grants(4, "B", "#5", Read);
        let b = w.is("B");
        w.nodes[5].engine.hold(osis_base::Strong(b)).unwrap();
        w.tell();
        let c = w.writes(2, "T", "after").unwrap();
        w.tell();
        let k = w.nodes[1].engine.identity().key().clone();
        assert!(!w.ear.opens(std::slice::from_ref(&k), &c), "once in at {role:?}");
        w.shut();
    }
}

// spec/actors.md §7: who is granted on A without history reads nothing that F read before
#[test]
#[ignore = "issues/history-less-grant.md"]
fn a_grant_without_history_gives_none_of_the_actors() {
    let mut w = account(Read, Write);
    let old = w.writes(0, "T", "before node 5 came").unwrap();
    w.tell();
    let (a, five) = (w.is("A"), w.who("#5"));
    let pass = w.nodes[0].engine.open_pass();
    w.show(0, five);
    w.nodes[0].engine.grant_with(&a, five, &grant(Read), osis_engine::flows::grants::History::None).unwrap();
    w.nodes[0].engine.close_pass(pass).unwrap();
    w.did(0, crate::common::ear::Act::Role(a, five, Some(Read)));
    w.nodes[5].engine.hold(osis_base::Strong(a)).unwrap();
    w.tell();
    let new = w.writes(0, "T", "after").unwrap();
    w.tell();
    let k = w.nodes[5].engine.identity().key().clone();
    assert!(w.ear.opens(std::slice::from_ref(&k), &new));
    assert!(!w.ear.opens(std::slice::from_ref(&k), &old));
}

// spec/sync-store.md §5 Sides, at node 2, which only knows F: what all came of is on none, honest successions go on in the place the
// first of them had, and whatever Mallory makes comes after that, but for the one line that was there before; ending a line takes
// nothing off its side. Without a rival nothing is on one.
#[test]
fn sides_of_a_fork_stand_in_the_order_they_came() {
    for first in [true, false] {
        let mut w = account(Admin, Admin);
        let (f, t) = (w.who("F"), w.is("T"));
        let mut m = Forger::of(&w, 1);
        let old = m.first(f, Admin).unwrap();
        let trunk = (f, m.actors[&f].keys.at(Write).id());
        let sides = |w: &World, of: &[(ActorId, ActorKeyId)]| w.nodes[2].engine.sides_of(&t, of);
        let honest = |w: &World| (f, w.nodes[0].engine.signs_on(&t, None).unwrap().by().keys()[0]);
        let of = |k: &ActingKeys| (f, k.by().keys()[0]);
        w.away = [1].into();
        let at = now(&w);
        let (s1, m1) = m.whole(&old, at);
        if !first {
            show(&mut w, &[2], &s1);
        }
        w.tick();
        w.revokes(0, "A", "#1").unwrap();
        w.tell();
        let h1 = honest(&w);
        w.tick();
        if first {
            assert_eq!(sides(&w, &[trunk, h1]), [None, None], "no fork, no side");
            show(&mut w, &[2], &s1);
        }
        w.tick();
        w.revokes(0, "A", "#3").unwrap();
        w.tell();
        let h2 = honest(&w);
        assert_ne!(h1, h2, "control: new keys");
        // more of the old keys, and rivals within its own line
        let mut after = vec![];
        for by in [&old, &old, &m1, &m1, &m1] {
            w.tick();
            let (s, k) = m.whole(by, at);
            show(&mut w, &[2], &s);
            after.push(k);
        }
        let check = |w: &World, when: &str| {
            let got = sides(w, &[trunk, h1, h2, of(&m1), of(&after[2])]);
            assert_eq!(got[0], None, "{when}: the trunk");
            assert!(got[1].is_some() && got[1] == got[2], "{when}: honest keys go on in one place: {got:?}");
            assert!(got[3].is_some() && got[3] == got[4], "{when}: so do Mallory's: {got:?}");
            assert_eq!(got[1] < got[3], first, "{when}: who came first is first");
            let rest = sides(w, &[0, 1, 3, 4].map(|i| of(&after[i])));
            assert!(rest.iter().all(|x| *x > got[1] && *x > got[3]), "{when}: what came later comes after: {rest:?} after {got:?}");
            assert_eq!(rest.iter().collect::<BTreeSet<_>>().len(), 4, "{when}: each its own");
        };
        check(&w, "forked");
        w.tick();
        let end = m.succession(&after[2], at, Gives::Nothing);
        show(&mut w, &[2], &end);
        check(&w, "a line ended");
    }
}

// spec/commits.md §4 Records: a succession dated further ahead than clocks may differ is as never received, and asked for again as the
// clock comes to it, whatever else came meanwhile.
#[test]
fn a_succession_dated_ahead_is_asked_for_again() {
    use osis_engine::{Lack, sync::Opened};
    let mut w = account(Admin, Admin);
    let f = w.who("F");
    let mut m = Forger::of(&w, 1);
    let old = m.first(f, Admin).unwrap();
    let ahead = osis_base::format::MAX_DRIFT_MS;
    let [near, far] = [2, 3].map(|n| Record::Succession(m.whole(&old, now(&w) + n * ahead).0));
    let mut p = w.nodes[2].copy().unwrap();
    let mut wanted = p.engine.could_feed();
    for r in [&far, &near] {
        assert!(matches!(take(&mut p, r), Opened::Refused(l) if l == Lack::Key(f)));
    }
    p.clock.advance(ahead / 2);
    p.engine.tick().unwrap();
    assert!(!wanted.added().contains(&Lack::Key(f)), "not yet");
    p.clock.advance(ahead);
    p.engine.tick().unwrap();
    assert!(wanted.added().contains(&Lack::Key(f)), "the clock came to the first");
    assert!(matches!(take(&mut p, &near), Opened::Record(true)));
    assert!(matches!(take(&mut p, &far), Opened::Refused(_)));
    wanted.added();
    p.clock.advance(ahead);
    p.engine.tick().unwrap();
    assert!(wanted.added().contains(&Lack::Key(f)) && matches!(take(&mut p, &far), Opened::Record(true)));
}
