//! The reader given a history, and `check`.

use super::*;
use osis_base::Classified;
use osis_engine::engine::listing::{CommitFrom, PartBody};
use osis_engine::Reason;
use osis_base::memo::Effects;

/// How a node came by a history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// There all along: each commit as it was made, what is due done in between.
    Live,
    /// `Live`, opened again after every commit, what it held in memory given again.
    Restarted,
    /// Everything at the end, last made first.
    Reversed,
    /// Everything at the end, as a first sync fetches it: what judging needs, then newest first.
    Fetched,
    /// Each commit of several parts with one part first (`last`: its last), the whole of it after
    /// everything else.
    Split { last: bool },
    /// As made, a copy of each come first by a peer that had emptied its parts.
    Junk,
    /// As made, every blob but the commits' own after everything else, one at a time.
    PagesLate,
    /// Everything at the end, as blind stores still hold it: without the deltas that had expired.
    Stored,
    /// From a node that was `Live`, the writers gone: what it dropped is nowhere.
    SecondHand,
    /// `A`'s own node, which made its commits and received the others', while it has a role.
    Writer,
}

const WAYS: [Way; 11] = [Way::Live, Way::Restarted, Way::Reversed, Way::Fetched, Way::Junk, Way::Split { last: false }, Way::Split { last: true }, Way::PagesLate, Way::Stored, Way::SecondHand, Way::Writer];

/// The ways that reorder what arrives alone.
const REORDERED: [Way; 2] = [Way::Reversed, Way::Fetched];

/// Past every bound a history sets.
const LATER: u64 = 1_000 * DAY;

/// A node given a history, as a claim sees it.
pub struct Node<'a> {
    peer: Peer,
    of: &'a Played,
    /// What those it syncs with hold: where it fetches what it misses.
    source: Vec<Package>,
    keeps_every_body: bool,
    /// The pass under way (`upkeep`).
    pass: Option<u64>,
    fell: Fell,
    /// An app that reads it all and follows that (`listens`).
    app: Option<App>,
}

/// What an app reads of a node: a value, what an aspect's history shows, who refers to a thing.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Asks {
    Value(Tid, Ak),
    History(Tid, Ak),
    Links(Tid),
}

/// An app as the API's watches serve one (osis `Dispatch`): each read followed by what it was made from, each fire heard.
struct App {
    follows: Effects<Asks, String>,
    answers: BTreeMap<Asks, String>,
    fires: BTreeMap<(Tid, Ak, CommitId), String>,
}

/// The things an ephemeral part fell on at a node, as sync follows them.
pub type Fell = osis_base::memo::Feed<Tid>;

/// What a node gives on: its commits, and the records it holds (spec/wire.md §3 Record blob).
#[derive(Default)]
struct Relayed {
    commits: Vec<Package>,
    records: Vec<osis_commit::Record>,
}

/// What a node shows: the reads and errors by aspect, the listed history, the grants, and what
/// waits.
pub type Shown = BTreeMap<String, String>;

/// Gives the history to a node in each `Way`. Each shows what a node keeping every body shows,
/// now and long after, holds no value that is purged or expired, and satisfies `claim`.
pub fn check(h: &Played, claim: impl FnMut(&mut Node)) {
    checked(h, &[], &WAYS, claim);
}

/// `check` by the ways that reorder what arrives alone (`Way::Reversed`, `Way::Fetched`): what tests rules meeting
/// in many histories runs on. Planted faults the other ways caught there, other tests caught too.
pub fn check_reordered(h: &Played, claim: impl FnMut(&mut Node)) {
    checked(h, &[], &REORDERED, claim);
}

/// `check`, but that the values `left` are gone and left in stores, as an issue says: fails once they are not.
pub fn check_leaving(h: &Played, left: &[&str], claim: impl FnMut(&mut Node)) {
    checked(h, left, &WAYS, claim);
}

// The control of `Node::holds_none_of`: a node the purge never reached, or whose purge did nothing, fails it.
#[test]
fn the_search_finds_what_a_purge_left() {
    let h = play(&[B.sets("secret"), wait(HOUR), A.purges("secret")]);
    let given = |n: usize| {
        let mut node = Node::new(&h, h.made[..n].iter().map(|x| x.pack.clone()).collect());
        node.peer.clock.set(h.now);
        node.give(&(0..n).collect::<Vec<_>>());
        node.settle();
        node
    };
    let mut whole = given(h.made.len());
    let gone = h.gone(&mut whole, h.now);
    assert_eq!(gone.len(), 1);
    whole.holds_none_of(&gone, Way::Live);
    let mut unpurged = given(h.made.len() - 1);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unpurged.holds_none_of(&gone, Way::Live))).is_err());
}

/// `check`, and what the node keeping every body shows.
fn checked(h: &Played, left: &[&str], ways: &[Way], mut claim: impl FnMut(&mut Node)) -> Shown {
    let mut whole = Node::new(h, h.made.iter().map(|x| x.pack.clone()).collect());
    whole.peer.engine.keep_bodies();
    whole.keeps_every_body = true;
    whole.peer.clock.set(h.now);
    let all: Vec<usize> = (0..h.made.len()).collect();
    whole.give(&all);
    whole.settle();
    let want = whole.shown();
    assert!(!want.iter().any(|(k, why)| k.ends_with(" waits") && why != "Parked"), "given everything, a commit waits: {want:#?}");
    let (mut gone, mut still) = (h.gone(&mut whole, h.now), left.iter().copied().collect::<BTreeSet<_>>());
    let leave = |gone: &mut Vec<(String, Vec<u8>)>| gone.retain(|x| !left.contains(&x.0.as_str()));
    assert!(left.iter().all(|v| gone.iter().any(|x| x.0 == *v)), "{left:?} is not gone");
    let left_bytes: Vec<_> = gone.iter().filter(|x| left.contains(&x.0.as_str())).cloned().collect();
    leave(&mut gone);
    // what reads is found in the store: the search for what is gone finds what is there
    let held = plaintexts(&mut whole.peer);
    for (v, n) in h.values.iter().filter(|(v, n)| !n.on.1.ephemeral() && want.iter().any(|(k, x)| k.ends_with(" read") && x.contains(&format!("{v:?}")))) {
        assert!(held.iter().any(|x| contains(x, &n.bytes(v))), "{v:?} reads, and is not found in the store");
    }
    claim(&mut whole);
    whole.pass(LATER);
    let later = whole.shown();
    let mut gone_later = h.gone(&mut whole, Time(h.now.0 + LATER));
    leave(&mut gone_later);
    let mut live = Relayed::default();
    for &way in ways {
        let Some(mut n) = Node::given(h, way, &live, &gone) else { continue };
        let same = |want: &Shown, got: Shown, when: &str| {
            for k in want.keys().chain(got.keys()) {
                assert_eq!(got.get(k), want.get(k), "{way:?}, {when}: {k} (left: this node, right: the node keeping every body)");
            }
        };
        same(&want, n.shown(), "now");
        if way == Way::Live {
            live = n.relays();
        }
        n.holds_none_of(&gone, way);
        if !still.is_empty() {
            let held = plaintexts(&mut n.peer);
            still.retain(|v| !left_bytes.iter().any(|x| x.0 == *v && held.iter().any(|p| contains(p, &x.1))));
        }
        claim(&mut n);
        n.pass(LATER);
        same(&later, n.shown(), "later");
        n.holds_none_of(&gone_later, way);
    }
    assert!(still.is_empty(), "{still:?} leaves every store: the issue is solved");
    want
}

/// `check` of `steps` as they are and with every collection of a few entries in pages: both read alike.
pub fn check_in_pages(steps: &[Step], mut claim: impl FnMut(&mut Node)) {
    let plain = checked(&play(steps), &[], &WAYS, &mut claim);
    let params = osis_crdt::PageParams { target: 2_000, cut: osis_base::ChunkParams { min: 32, max: 512, mask_bits: 6 }, fanout: 3, kept: Some(100), ..osis_crdt::PageParams::FORMAT };
    // made before: an actor's record is larger than such a page
    drop(stage());
    let _small = osis_crdt::PageParams::set_test(Some(params));
    let h = play(steps);
    assert!(h.paged(), "no pages");
    let paged = checked(&h, &[], &WAYS, claim);
    for k in plain.keys().chain(paged.keys()) {
        assert_eq!(paged.get(k), plain.get(k), "{k} (left: in pages, right: without)");
    }
}

impl Played {
    /// The values purged or expired by `at`, or on a thing not held then, but those an undo wrote back: a
    /// write of its own.
    fn gone(&self, whole: &mut Node, at: Time) -> Vec<(String, Vec<u8>)> {
        let shown = whole.shown();
        let replaced = |n: &Named| !shown.get(&format!("{} {} read", self.name(&n.on.0), n.on.1.as_str())).is_some_and(|x| self.values.iter().any(|(v, m)| m.commit == n.commit && x.contains(&format!("{v:?}"))));
        // a write that ends sooner replaces nothing (spec/crdt.md §4.8 When)
        let end = |n: &Named| n.expires.map_or(u64::MAX, |t| t.0);
        let place = |n: &Named| self.made.iter().position(|x| x.pack.id == n.commit);
        let outlasted = |n: &Named| {
            let mut later = self.values.values().filter(|m| m.on == n.on && place(m) > place(n)).peekable();
            later.peek().is_none() || later.any(|m| end(m) >= end(n))
        };
        let undone = |v: &str| self.made.iter().any(|x| self.undos.contains(&x.pack.id) && contains(&x.pack.bytes, &osis_base::encode(&s(v))));
        let stands = |whole: &Node, c: &CommitId| {
            let e = &whole.peer.engine;
            e.header(c).is_some_and(|h| h.aspects.iter().all(|a| e.body_valid(c, &a.tid, &a.ak) == Some(true)))
        };
        let ended = self.values.iter().filter(|(_, n)| !whole.peer.engine.closure_holds(&n.on.0) || n.expires.is_some_and(|t| t <= at) || n.purges.iter().any(|c| stands(whole, c)) || n.on_replace && !n.on.1.signal() && replaced(n) && outlasted(n));
        ended.filter(|(v, _)| !undone(v)).map(|(v, n)| (v.clone(), n.bytes(v))).collect()
    }

    /// The history's things commit `c` writes on.
    fn touches(&self, c: &CommitId) -> Vec<Tid> {
        let b = self.made.iter().find(|x| x.pack.id == *c).map(|x| osis_commit::CommitBlob::decode(&x.pack.bytes).unwrap());
        b.iter().flat_map(|b| b.header.aspects.iter().map(|a| a.tid)).collect()
    }

    fn actor(&self, a: &osis_base::ActorId) -> String {
        let people = self.people.iter().map(|(w, t)| (format!("{w:?}"), t));
        self.actors.iter().map(|(n, t)| (n.clone(), t)).chain(people).find(|x| x.1 == a).map_or_else(|| format!("{a:?}"), |x| x.0)
    }

    pub fn name(&self, t: &Tid) -> String {
        self.things.iter().find(|x| x.1 == t).map_or_else(|| format!("{t:?}"), |x| x.0.clone())
    }
}

/// Chooses the same taking of each fork at every node holding the same, one of `with`'s where there is one: a node's own side is of what it
/// received first, so orders differ until the sides agree. A choice may show another fork, which is then the same at all.
fn one_side(p: &mut Peer, with: osis_base::ActorId) {
    let mut was = None;
    loop {
        let forks = p.engine.forks_held();
        if forks.is_empty() || was.as_ref() == Some(&forks) {
            return;
        }
        for f in &forks {
            let least = f.iter().map(|t| (t.author != with, t.commit, t.actor)).min().unwrap();
            let _ = p.engine.choose(least.1, least.2);
        }
        was = Some(forks);
    }
}

/// Lets go of what `p` need not keep: the bodies a snapshot covers and, once no node knows of them
/// (spec/history.md §12 Forgetting), the commits nothing is left of.
pub fn compact(p: &mut Peer) {
    crate::covered::drop_all_covered(&mut p.engine).unwrap();
    let before = p.engine.wall().0.saturating_sub(osis_base::format::TOMBSTONE_LIFETIME_MS);
    let old = |p: &mut Peer, c: &CommitId| p.engine.header(c).is_some_and(|h| h.ts.wall_ms().0 < before) && p.engine.forgettable(c).unwrap();
    let done: Vec<CommitId> = p.engine.commit_ids().into_iter().filter(|c| old(p, c)).collect();
    p.engine.forget_commits(&done).unwrap();
}

/// The commits `p` holds, ephemeral ones too.
pub fn held(p: &Peer) -> Vec<CommitId> {
    p.engine.commit_ids().into_iter().chain(p.engine.memory_commits()).collect()
}

/// Commit `c` as `p` gives it on.
pub fn package(p: &mut Peer, c: &CommitId) -> Option<Package> {
    p.engine.package(c).unwrap()
}

fn is_ephemeral(pack: &Package) -> bool {
    osis_commit::CommitBlob::decode(&pack.bytes).is_ok_and(|b| b.header.ephemeral.is_some())
}

/// `p` receives a commit, ephemeral or not. One with a bad part is told as refused though the rest of it
/// is taken (spec/commits.md §4 Judged alone).
pub fn take(p: &mut Peer, pack: &Package) -> Result<(), Error> {
    if is_ephemeral(pack) {
        return p.engine.take_package(pack).map(|_| ());
    }
    match p.receive(pack) {
        Err(e) if e.class() != osis_base::ErrorClass::BadInput || p.engine.header(&pack.id).is_none() => Err(e),
        _ => Ok(()),
    }
}

/// The commits of `source` that `p` does not hold, forgotten ones among them, or counts a part of
/// as missing: a sync brings them again, and every ephemeral one again once a part of one fell.
pub fn missing(p: &mut Peer, source: &[Package], fell: &mut Fell) -> BTreeSet<CommitId> {
    let e = &mut p.engine;
    let mut out: BTreeSet<CommitId> = e.commit_parts_missing().into_iter().filter(|x| !x.1.is_empty()).map(|x| x.0).collect();
    let fell = !fell.added().is_empty();
    out.retain(|c| source.iter().any(|x| x.id == *c));
    let pending: BTreeSet<CommitId> = e.pending().into_iter().map(|x| x.0).collect();
    for (c, x) in source.iter().map(|x| (x.id, x)) {
        let forgotten = !fell && is_ephemeral(x);
        if e.header(&c).is_none() && !pending.contains(&c) && !forgotten {
            out.insert(c);
        }
        let n = e.header(&c).map_or(0, |h| h.aspects.len());
        if (0..n).any(|ai| e.part_short(&c, ai).unwrap()) {
            out.insert(c);
        }
    }
    out
}

/// Keeps what `p`'s device is written from now on: what `Node::holds_none_of` looks through.
pub fn record(p: &Peer) {
    p.backend.record_history();
}

/// What the history of `(t, a)` shows, oldest first.
fn listed(v: &osis_engine::View, t: &Tid, a: &Ak) -> Vec<(CommitId, String)> {
    let rows = v.places(&[(*t, a.clone())], CommitFrom::Oldest, usize::MAX).into_iter().filter_map(|p| v.commit_row(&p.id, &|_| true, usize::MAX).unwrap());
    rows.flat_map(|r| r.parts.into_iter().filter(|p| p.tid == *t && p.ak == *a).map(move |p| (r.id, format!("{:?} {:?}", p.body, p.version)))).collect()
}

impl<'a> Node<'a> {
    fn new(of: &'a Played, source: Vec<Package>) -> Node<'a> {
        let peer = of.reader.borrow_mut().copy().unwrap();
        record(&peer);
        Node { fell: peer.engine.fell_feed(), peer, of, source, keeps_every_body: false, pass: None, app: None }
    }

    /// A node that came by the history `way`; `None` where that is no different from another.
    /// `live`: what the `Way::Live` node relays; `gone`: what no store may hold, though it waits.
    fn given(h: &'a Played, way: Way, live: &Relayed, gone: &[(String, Vec<u8>)]) -> Option<Node<'a>> {
        let packs: Vec<Package> = h.made.iter().map(|x| x.pack.clone()).collect();
        let mut n = Node::new(h, packs);
        let mut order: Vec<usize> = (0..h.made.len()).collect();
        let h_now = h.now;
        match way {
            Way::Live | Way::Restarted => {
                if way == Way::Live {
                    n.listen();
                }
                for &i in &order {
                    n.peer.clock.set(h.made[i].at);
                    n.due();
                    n.give(&[i]);
                    n.settle();
                    if way == Way::Restarted {
                        // what it holds in memory alone goes
                        match h.made[..=i].iter().any(|x| is_ephemeral(&x.pack)) {
                            false => reopened(&mut n.peer, 0),
                            true => n.peer.restart(0).unwrap(),
                        }
                        n.fell = n.peer.engine.fell_feed();
                        // what it held in memory alone, from those still up
                        (0..=i).filter(|j| is_ephemeral(&h.made[*j].pack)).for_each(|j| n.give(&[j]));
                    }
                    n.settle();
                    n.listens();
                }
                n.peer.clock.set(h.now);
                n.settle();
                n.listens();
                return Some(n);
            }
            Way::Writer => {
                n.peer = h.writer.borrow_mut().take().unwrap();
                n.fell = n.peer.engine.fell_feed();
                n.peer.engine.grants(&h.things[THING]).get(&h.people[&A])?;
                // what it reads by itself alone is no reader's to compare
                let reads = |t: &Tid, who: osis_base::ActorId| n.peer.engine.grants(t).get(&who).is_some_and(|g| g.role >= Role::Read);
                if h.things.values().any(|t| *t != h.things[THING] && reads(t, h.people[&A]) && !reads(t, h.actors[THING])) {
                    return None;
                }
                n.settle();
                return Some(n);
            }
            Way::Reversed => order.reverse(),
            Way::Fetched => order.sort_by_cached_key(|&i| {
                let first = osis_commit::CommitBlob::decode(&n.source[i].bytes).map_or(0, |b| osis_engine::per_unit::fetch_order(&b.header));
                (first != 0, std::cmp::Reverse(first))
            }),
            Way::Split { last } => {
                let mut late = Vec::new();
                for pk in &mut n.source {
                    let mut b = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
                    let Some(keep) = (if last { b.parts.iter().map(|p| p.ai).max() } else { b.parts.iter().map(|p| p.ai).min() }) else { continue };
                    // a role commit comes with its grant parts or not at all (spec/commits.md §2 Held whole)
                    let whole: Vec<usize> = b.header.aspects.iter().enumerate().filter(|(_, a)| matches!(a.ak.as_str(), "roles.0" | "actor.0")).map(|x| x.0).collect();
                    let stays = |p: &osis_commit::Part| p.ai == keep || whole.contains(&p.ai);
                    if !b.parts.iter().all(stays) {
                        late.push(pk.clone());
                        b.parts.retain(stays);
                        pk.bytes = b.encode();
                    }
                }
                if late.is_empty() {
                    return None;
                }
                n.source.extend(late);
                n.peer.clock.set(h.now);
                n.listen();
                for i in 0..n.source.len() {
                    n.give(&[i]);
                    n.listens();
                }
                order.clear();
            }
            Way::Junk => {
                n.peer.clock.set(h.now);
                for &i in &order {
                    let mut junk = n.source[i].clone();
                    let mut b = osis_commit::CommitBlob::decode(&junk.bytes).unwrap();
                    b.parts.iter_mut().for_each(|p| p.delta = osis_base::encode(&Value::List(Vec::new())));
                    junk.bytes = b.encode();
                    let _ = take(&mut n.peer, &junk).inspect_err(|e| assert_eq!(e.class(), osis_base::ErrorClass::BadInput, "{e}"));
                    n.give(&[i]);
                }
                order.clear();
            }
            Way::PagesLate => {
                let late: Vec<_> = n.source.iter_mut().flat_map(|x| std::mem::take(&mut x.blobs)).collect();
                if late.is_empty() {
                    return None;
                }
                n.peer.clock.set(h.now);
                n.give(&order);
                n.due();
                // what is purged or past its expiry goes though its pages are away; what is replaced is seen so
                // once they are here
                let asked: Vec<_> = gone.iter().filter(|(v, _)| !h.values[v].purges.is_empty() || h.values[v].expires.is_some()).cloned().collect();
                n.holds_none_of(&asked, way);
                late.into_iter().rev().for_each(|b| n.peer.engine.put_blobs(vec![b]).unwrap());
                n.source.clone_from_slice(&h.made.iter().map(|x| x.pack.clone()).collect::<Vec<_>>());
                order.clear();
            }
            Way::Stored => {
                let mut any = false;
                n.source.retain_mut(|pk| {
                    let mut b = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
                    let (h, held) = (b.header.clone(), b.parts.len());
                    b.parts.retain(|p| h.ends(p.ai).is_none_or(|t| t > h_now.0));
                    any |= b.parts.len() < held;
                    pk.bytes = b.encode();
                    !b.parts.is_empty()
                });
                if !any {
                    return None;
                }
                order = (0..n.source.len()).collect();
            }
            Way::SecondHand => {
                n.source = live.commits.clone();
                n.peer.clock.set(h.now);
                n.give(&(0..n.source.len()).collect::<Vec<_>>());
                live.records.iter().for_each(|r| _ = crate::common::take(&mut n.peer, r));
                order.clear();
            }
        }
        n.peer.clock.set(h.now);
        n.give(&order);
        n.settle();
        Some(n)
    }

    /// Everything the history writes on, as an app asks about it.
    fn asks(&self) -> Vec<Asks> {
        let on = self.of.things.values().flat_map(|t| [REGISTER, TAG_SET, ITEMS, LINES, BOOK, WORDS, SIGNAL, STATUS, STREAM, NOTICE, LINKS, "holds.0"].map(|a| (*t, ak(a))));
        on.flat_map(|(t, a)| [Asks::Value(t, a.clone()), Asks::History(t, a)]).chain(self.of.things.values().map(|t| Asks::Links(*t))).collect()
    }

    /// What the signals' history shows, a fire at a time.
    fn fires(&mut self) -> BTreeMap<(Tid, Ak, CommitId), String> {
        let v = self.peer.engine.view().unwrap();
        let mut out = BTreeMap::new();
        for x in self.asks() {
            let Asks::History(t, a) = x else { continue };
            for (c, body) in if a.signal() { listed(&v, &t, &a) } else { Vec::new() } {
                out.insert((t, a.clone(), c), body);
            }
        }
        out
    }

    fn listen(&mut self) {
        self.peer.engine.hear_fires();
        self.peer.drain_events();
        let mut follows = Effects::new("test: an app's reads");
        self.asks().into_iter().for_each(|x| follows.want(x));
        self.app = Some(App { follows, answers: BTreeMap::new(), fires: self.fires() });
        self.listens();
    }

    /// The app learns of all that reads otherwise since the last time: each read by what it was made from, each fire (one
    /// that came, went, or turned) by being told. Learning of more is allowed.
    fn listens(&mut self) {
        let Some(mut app) = self.app.take() else { return };
        let (v, fires) = (self.peer.engine.view().unwrap(), self.fires());
        let due: BTreeSet<Asks> = app.follows.due().into_iter().collect();
        for x in self.asks() {
            let (now, read) = v.clone().recorded(|| match &x {
                Asks::Value(t, a) => format!("{:?}", v.get_within(t, a, None).unwrap()),
                Asks::History(t, a) => format!("{:?}", listed(&v, t, a)),
                Asks::Links(t) => format!("{:?}", v.references_to(t).unwrap()),
            });
            let was = app.answers.insert(x.clone(), now.clone());
            if due.contains(&x) {
                app.follows.put(&x, now, read, v.stamp());
            } else {
                assert_eq!(was.as_ref(), Some(&now), "a read made from nothing that moved answers otherwise: {x:?}");
            }
        }
        let told: BTreeSet<_> = self.peer.drain_events().iter().flat_map(|f| f.iter().map(|c| (c.tid, c.ak.clone(), c.id)).collect::<Vec<_>>()).collect();
        for k in app.fires.keys().chain(fires.keys()).filter(|k| !told.contains(k)) {
            assert_eq!(app.fires.get(k), fires.get(k), "nobody is told of a fire on {} {}", self.of.name(&k.0), k.1.as_str());
        }
        app.fires = fires;
        self.app = Some(app);
    }

    /// The history's commits as this node gives them on: without what it dropped, one that waits as
    /// it came.
    fn relays(&mut self) -> Relayed {
        let e = &mut self.peer.engine;
        let mut held: Vec<_> = self.of.made.iter().map(|x| x.pack.id).filter_map(|c| e.header(&c).map(|h| (h.ts, c))).collect();
        held.sort();
        let waits: BTreeSet<CommitId> = e.pending().into_iter().map(|x| x.0).collect();
        let came = |c: &CommitId| waits.contains(c).then(|| self.of.made.iter().find(|x| x.pack.id == *c).unwrap().pack.clone());
        let commits = held.into_iter().filter_map(|(_, c)| came(&c).or_else(|| package(&mut self.peer, &c))).collect();
        let e = &mut self.peer.engine;
        let all: Vec<_> = self.of.things.values().map(|t| osis_commit::RecordId::Thing(*t)).chain(e.actor_records()).collect();
        let records = all.iter().filter_map(|r| e.record(r).unwrap()).collect();
        Relayed { commits, records }
    }

    /// Hands over `source`'s commits in this order. A thing that comes to be held is fetched from
    /// the start: what came of it before was let go.
    fn give(&mut self, order: &[usize]) {
        // `costs::take` is read for what it names here, not for work
        osis_base::memo::check_effects(true);
        for &i in order {
            let mut held = self.holds();
            osis_base::costs::take();
            self.hand(i);
            // a strong asks for the record of what it names, which a thing is held from
            let mut anew = osis_commit::CommitBlob::decode(&self.source[i].bytes).is_ok_and(|b| b.header.aspects.iter().any(|a| a.ak == ct::HOLDS.name()));
            let mut rounds = 0;
            loop {
                let now = self.holds();
                anew |= osis_base::costs::take().iter().any(|x| x.0 == "units pulled anew") || !now.is_subset(&held);
                held = now;
                if !std::mem::take(&mut anew) {
                    break;
                }
                rounds += 1;
                assert!(rounds <= self.source.len() + 1, "still fetching things from the start");
                for j in 0..self.source.len() {
                    if self.peer.given.contains(&self.source[j].id) {
                        self.hand(j);
                    }
                }
            }
        }
    }

    /// The history's things this node holds.
    fn holds(&self) -> BTreeSet<Tid> {
        self.of.things.values().filter(|t| self.peer.engine.closure_holds(t)).copied().collect()
    }

    fn hand(&mut self, i: usize) {
        let pk = &self.source[i];
        match take(&mut self.peer, pk) {
            // a copy of bad parts alone
            Err(e) if self.of.garbled.contains(&pk.id) && e.class() == osis_base::ErrorClass::BadInput => {}
            r => r.unwrap_or_else(|e| panic!("commit {i} of the history is refused: {e}")),
        }
        let id = pk.id;
        // (one that waited comes in with the next step)
        self.of.records_beside(&id).iter().for_each(|r| _ = crate::common::take(&mut self.peer, r));
    }

    /// Does what is due, takes the same side in a fork as every other node here, and drops what a
    /// snapshot covers.
    fn due(&mut self) {
        self.peer.tick().unwrap();
        one_side(&mut self.peer, self.of.people[&A]);
        if !self.keeps_every_body {
            compact(&mut self.peer);
        }
    }

    /// Ends a sync: what is missing is fetched again from those that hold it, what left is let go.
    fn settle(&mut self) {
        self.due();
        self.upkeep();
        let mut was = missing(&mut self.peer, &self.source, &mut self.fell);
        while !was.is_empty() {
            for i in 0..self.source.len() {
                if was.contains(&self.source[i].id) {
                    self.give(&[i]);
                }
            }
            self.due();
            let now = missing(&mut self.peer, &self.source, &mut self.fell);
            if now == was {
                break;
            }
            was = now;
        }
        self.upkeep();
    }

    fn upkeep(&mut self) {
        let e = &mut self.peer.engine;
        e.role_duties().unwrap();
        let left = e.left_closure();
        e.released(&left).unwrap();
        // what it is given between two of these comes in one pass
        e.passes_in_flight(&BTreeSet::new()).unwrap();
        self.pass.take().into_iter().for_each(|p| e.close_pass(p).unwrap());
        self.pass = Some(e.open_pass());
        // what came of a destroyed thing waits while its entry is there, and no peer keeps one
        // (spec/commits.md §4 Pending storage)
        for (c, why) in e.pending() {
            if matches!(why, Reason::UnknownCreated(t) if e.destroyed(&t)) {
                e.release_entry(&c).unwrap();
            }
        }
    }

    fn pass(&mut self, ms: u64) {
        self.peer.clock.advance(ms);
        self.settle();
    }

    fn shown(&mut self) -> Shown {
        let mut out = Shown::new();
        let named = |c: &CommitId| self.of.made.iter().position(|x| x.pack.id == *c).map_or_else(|| format!("{c:?}"), |i| format!("#{i} by {:?}", self.of.made[i].by));
        let e = &mut self.peer.engine;
        // a node's own thing is its own; a signal has no state to find it by
        let mut on: Vec<(Tid, Ak)> = e.all_aspects().unwrap().into_iter().filter(|x| self.of.things.values().any(|t| *t == x.0)).collect();
        on.extend(self.of.things.values().map(|t| (*t, ak(SIGNAL))));
        for (t, a) in on {
            let at = format!("{} {}", self.of.name(&t), a.as_str());
            let read = match a.as_str() {
                // the file by the name in it
                FILE => e.get_full(&t, &a).map(|v| v.map(|v| if let Value::Bytes(b) = v { s(String::from_utf8(b).unwrap().split(' ').next().unwrap()) } else { panic!("{v:?}") })),
                _ => e.get(&t, &a),
            };
            if !matches!(read, Ok(None)) {
                out.insert(format!("{at} read"), format!("{read:?}"));
            }
            // an ephemeral aspect's history goes with what superseded it
            // (issues/ephemeral-history-setting-late.md)
            if !a.as_str().starts_with("t:") || a.ephemeral() {
                continue;
            }
            let mut listed = Vec::new();
            for p in e.places(&[(t, a.clone())], CommitFrom::Oldest, usize::MAX) {
                let Some(row) = e.commit_row(&p.id, &|_| true, usize::MAX).unwrap() else { continue };
                for r in row.parts.iter().filter(|r| r.tid == t && r.ak == a) {
                    let body = match &r.body {
                        PartBody::Held(v) => format!("{v:?}"),
                        PartBody::Purged(by) => format!("purged by {}", named(by)),
                        x => format!("{x:?}"),
                    };
                    let version = r.version.map_or_else(String::new, |v| format!(" as {}", named(&v.id)));
                    listed.push(format!("{}{version}: {body}", named(&p.id)));
                }
            }
            if !listed.is_empty() {
                out.insert(format!("{at} history"), listed.join(", "));
            }
        }
        // what sync reads of each: nothing to compare, but debug builds check each answer kept against one
        // worked out anew
        e.sync_held_added(&mut None).unwrap();
        for t in self.of.things.values() {
            for u in [osis_engine::sync::Unit::Thing(*t), osis_engine::sync::Unit::Kept(*t)] {
                e.sync_held(&u).unwrap();
                e.scope(&u).unwrap();
            }
            e.sync_unit(t).unwrap();
        }
        for f in self.of.actors.values() {
            assert_eq!(e.sync_held(&osis_engine::sync::Unit::Keys(*f)).unwrap().is_some(), e.syncs_keys(f));
        }
        e.wanted();
        e.check_closure();
        for (n, t) in &self.of.things {
            out.insert(format!("{n} held"), (e.closure_holds(t) && !e.destroyed(t)).to_string());
            out.insert(format!("{n} referenced"), backlinks(e, self.of, t).join(", "));
            let grants = e.grants(t);
            if !grants.is_empty() {
                out.insert(format!("{n} grants"), grants.iter().map(|(h, g)| format!("{}: {g:?}", self.of.actor(h))).collect::<Vec<_>>().join(", "));
            }
        }
        // whether each write can be undone here, and would change anything
        for (i, x) in self.of.made.iter().enumerate().filter(|(_, x)| !is_ephemeral(&x.pack)) {
            if e.header(&x.pack.id).is_some_and(|h| h.kind == osis_commit::Kind::Content)
                && matches!(e.check_revertible(&x.pack.id), Ok(true))
            {
                out.insert(format!("undo of #{i} by {:?}", x.by), "goes through".into());
            }
        }
        for (c, why) in e.pending() {
            // a commit on a thing this node does not hold, or that is destroyed, waits for nothing it would show
            if !self.of.touches(&c).iter().any(|t| e.closure_holds(t) && !e.destroyed(t)) {
                continue;
            }
            out.insert(format!("{} waits", named(&c)), format!("{why:?}"));
        }
        out
    }

    fn holds_none_of(&mut self, gone: &[(String, Vec<u8>)], way: Way) {
        if gone.is_empty() {
            return;
        }
        let held = plaintexts(&mut self.peer);
        for (v, bytes) in gone {
            assert!(!held.iter().any(|x| contains(x, bytes)), "{way:?}: {v:?} is gone, and its bytes are in the store");
        }
    }

    fn thing(&self, t: &str) -> Tid {
        self.of.things[t]
    }

    /// The register of `THING`.
    pub fn read(&mut self) -> Option<String> {
        self.read_on(THING)
    }

    /// The register of thing `t`.
    pub fn read_on(&mut self, t: &str) -> Option<String> {
        match self.value(t, REGISTER) {
            Some(Value::Str(v)) => Some(v.to_string()),
            None => None,
            x => panic!("{x:?}"),
        }
    }

    /// What aspect `a` of `t` reads.
    pub fn value(&mut self, t: &str, a: &str) -> Option<Value> {
        let t = self.thing(t);
        self.peer.engine.get(&t, &ak(a)).unwrap()
    }

    /// What the set of `THING` holds.
    pub fn tags(&mut self) -> Vec<String> {
        self.tags_on(THING)
    }

    /// The same of thing `t`.
    pub fn tags_on(&mut self, t: &str) -> Vec<String> {
        match self.value(t, TAG_SET) {
            Some(Value::Set(x)) => x.iter().map(|v| if let Value::Str(v) = v { v.to_string() } else { panic!("{v:?}") }).filter(|v| !v.starts_with(FILLER)).collect::<BTreeSet<_>>().into_iter().collect(),
            None => Vec::new(),
            x => panic!("{x:?}"),
        }
    }

    /// The list of `THING`.
    pub fn lines(&mut self) -> Vec<String> {
        match self.value(THING, LINES) {
            Some(Value::List(x)) => x.iter().map(|v| if let Value::Str(v) = v { v.to_string() } else { panic!("{v:?}") }).filter(|v| !v.starts_with(FILLER)).collect(),
            None => Vec::new(),
            x => panic!("{x:?}"),
        }
    }

    /// The text of `THING`.
    pub fn text(&mut self) -> String {
        match self.value(THING, WORDS) {
            Some(Value::Str(v)) => v.replace(FILLER, ""),
            None => String::new(),
            x => panic!("{x:?}"),
        }
    }

    /// What fills page `i` of the book, by the write's name.
    pub fn page(&mut self, i: usize) -> Option<String> {
        match self.value(THING, BOOK) {
            Some(Value::Map(m)) => m.get(&s(&format!("page {i}"))).map(|v| if let Value::Str(v) = v { v.split(' ').next().unwrap().into() } else { panic!("{v:?}") }),
            None => None,
            x => panic!("{x:?}"),
        }
    }

    /// Whether an attacker holding this node's device finds `x`; never asked of the node keeping every body.
    pub fn finds(&mut self, x: &str) -> bool {
        !self.keeps_every_body && plaintexts(&mut self.peer).iter().any(|p| contains(p, x.as_bytes()))
    }

    /// How many commits wait, whole or in part.
    pub fn waits(&self) -> usize {
        self.peer.engine.pending().len()
    }

    /// The references to thing `t` from things of the history.
    pub fn backlinks(&self, t: &str) -> Vec<String> {
        backlinks(&self.peer.engine, self.of, &self.thing(t))
    }

    /// Whether this node holds thing `t`.
    pub fn has(&self, t: &str) -> bool {
        self.peer.engine.closure_holds(&self.thing(t))
    }

    /// Whether the history of the aspect `v` was written to lists it.
    pub fn lists(&mut self, v: &str) -> bool {
        let shown = self.shown();
        shown.iter().any(|(k, x)| k.ends_with(" history") && x.contains(&format!("{v:?}")))
    }

    /// What the signal of `THING` lists, oldest first, by the values it reads.
    pub fn signals(&mut self) -> Vec<String> {
        let on = [(self.thing(THING), ak(SIGNAL))];
        let e = &mut self.peer.engine;
        let rows = e.places(&on, CommitFrom::Oldest, usize::MAX).into_iter().filter_map(|p| e.commit_row(&p.id, &|_| true, usize::MAX).unwrap()).collect::<Vec<_>>();
        rows.iter().flat_map(|r| &r.parts).filter_map(|p| if let PartBody::Held(Some(Value::Str(v))) = &p.body { Some(v.to_string()) } else { None }).collect()
    }

    pub fn role(&self, who: Who) -> Option<Role> {
        self.role_on(THING, who)
    }

    /// The same on thing `t`.
    pub fn role_on(&self, t: &str, who: impl Into<Grantee>) -> Option<Role> {
        self.peer.engine.grants(&self.thing(t)).get(&self.of.grantee(&who.into())).map(|g| g.role)
    }
}

fn backlinks(e: &osis_engine::Engine, of: &Played, t: &Tid) -> Vec<String> {
    let refs: BTreeSet<String> = e.references_to(t).unwrap().iter().filter(|r| !r.ak.ephemeral() && of.things.values().any(|t| *t == r.source)).map(|r| format!("{} {} {:?} x{}", of.name(&r.source), r.ak.as_str(), r.kind, r.count)).collect();
    refs.into_iter().collect()
}
