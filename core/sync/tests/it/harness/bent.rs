//! A hostile node among honest ones: a real one, with its own keys and what role its part gives it, whose messages go
//! through lies (`lies`) and which signs what no honest node does (`Sign`). The story is one for all: who it was, its
//! end where it has one, then a few honest acts with it there. What came of it is judged by the world's log alone:
//! the ears, and `World::stands`.

use super::forge::{grafted, swapped};
use super::history::{strong_in, value_ak};
use super::lies::{Knows, Lie};
use super::{World, fixture_with, grant};
use osis_base::{Actor, CreationRecord, Role, Tid, Ts, Value};
use osis_blob::Certificates;
use osis_commit::{CommitBlob, Kind};
use osis_engine::Mutation;
use osis_engine::flows::Lowering;
use osis_schema::{Codec, RawKey};
use osis_schema::core_types::{self as ct, Grant};
use std::collections::{BTreeMap, BTreeSet};

/// The nodes: Alice, admin of all but the trap; Bob, who writes by the team; a blind store; a reader of the thing itself;
/// the hostile one and a second of its own.
pub const ALICE: usize = 0;
pub const BOB: usize = 1;
pub const STORE: usize = 2;
pub const READER: usize = 3;
pub const EVE: usize = 4;
pub const TWIN: usize = 5;
const HONEST: [usize; 4] = [ALICE, BOB, STORE, READER];

/// Who the hostile node is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Nobody to anyone.
    Stranger,
    /// Admin of a thing Bob writes, as in every part but the first.
    Trap,
    /// It read the team, wrote the thing, was an admin of both: removed while away.
    Reader,
    Writer,
    Admin,
    /// It writes the thing, still.
    Member,
    /// It keeps the team and the thing in a blind store, still.
    Store,
    /// It came by a link, and handed that on to a key of its own; it was removed and the link ended while it was away.
    Link,
    /// It and Alice removed each other.
    Fork,
    /// The same on the team alone, and it took the team off the thing: on neither side has it a role there.
    Split,
}

pub const PARTS: [Part; 10] = [Part::Stranger, Part::Trap, Part::Reader, Part::Writer, Part::Admin, Part::Store, Part::Link, Part::Fork, Part::Member, Part::Split];

impl Part {
    fn sides(self) -> bool {
        matches!(self, Part::Fork | Part::Split)
    }

    /// Whether it loses no role.
    fn stays(self) -> bool {
        matches!(self, Part::Stranger | Part::Trap | Part::Store | Part::Member)
    }
}

/// What it signs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    /// Grants on its own thing to every thing it knows, and a path through each.
    Traps,
    /// Its own role commits again, each name in them put for others.
    Swaps,
    /// Its own role commits with the parts of others' in them.
    Grafts,
    /// Lists of what it had received before each removal it knows.
    Lists,
    /// Keys of the thing for itself alone.
    Locks,
    /// Grants by the keys of the link it came by, its own second one too, to its other node.
    Hands,
    /// Nothing of its own: others' role commits, each with a part left out.
    Parts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bend {
    Says(Lie),
    Signs(Sign),
    /// All it says is said to Bob and the store alone.
    OneSided,
}

/// The things of the story.
#[derive(Clone, Copy, Debug)]
pub struct Things {
    pub team: Tid,
    pub thing: Tid,
    /// Alice's alone.
    pub own: Tid,
    /// The hostile node's, which Bob writes.
    pub trap: Tid,
    /// The thing of the link it came by.
    pub link: Option<Tid>,
}

/// What a run cost: bytes the hostile nodes sent, bytes the honest ones sent, and what those hold on disk.
#[derive(Clone, Copy, Debug)]
pub struct Cost {
    pub hostile: u64,
    pub honest: u64,
    pub held: u64,
    pub steps: u64,
}

/// A thing node `i` mints with its account as admin and holds, an actor or not.
pub fn make(w: &mut World, i: usize, actor: bool) -> Tid {
    let d = w.node(i).account.unwrap();
    w.write(i, |e| {
        let mut m = Mutation::new();
        let t = if actor { e.new_actor_in(&mut m, d) } else { e.new_thing(&mut m, d) };
        m.set(t, &value_ak(), &Value::Str("v".into())).unwrap();
        strong_in(&mut m, d, t, true).unwrap();
        e.commit(m).unwrap();
        t
    })
}

pub fn hold(w: &mut World, i: usize, t: Tid) {
    let d = w.node(i).account.unwrap();
    w.write(i, |e| {
        let mut m = Mutation::new();
        strong_in(&mut m, d, t, true).unwrap();
        e.commit(m).unwrap();
    });
}

fn sets(w: &mut World, i: usize, t: Tid, v: &str) {
    w.write(i, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &Value::Str(v.into())).unwrap();
        e.commit(m).unwrap();
    });
}

fn lowers(w: &mut World, i: usize, t: Tid, who: Tid) {
    w.write(i, |e| e.lower(&t, &Lowering { actor: who.into(), new: None, retain: None })).unwrap();
}

/// The story up to where the hostile node, removed where its part says so, is still away and has not heard.
fn scene(part: Part) -> (World, Things) {
    let mut w = World::new(0);
    (w.cap, w.write_cap, w.horizon_ms) = (40_000, 400, 600_000);
    w.expect(|_, _| true);
    for _ in 0..6 {
        w.add_node();
    }
    w.run();
    for (i, j) in (0..6).flat_map(|i| (0..6).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    let mut x = Things { team: make(&mut w, ALICE, true), thing: make(&mut w, ALICE, false), own: make(&mut w, ALICE, false), trap: make(&mut w, EVE, false), link: None };
    w.grants(ALICE, x.thing, x.team, &grant(if part == Part::Split { Role::Admin } else { Role::Write })).unwrap();
    let mut gives = vec![(x.team, BOB, Role::Write), (x.team, STORE, Role::Sync), (x.thing, STORE, Role::Sync), (x.thing, READER, Role::Read)];
    match part {
        Part::Reader => gives.push((x.team, EVE, Role::Read)),
        Part::Writer | Part::Member => gives.push((x.thing, EVE, Role::Write)),
        Part::Admin | Part::Fork => gives.extend([(x.team, EVE, Role::Admin), (x.thing, EVE, Role::Admin)]),
        Part::Split => gives.push((x.team, EVE, Role::Admin)),
        Part::Store => gives.extend([(x.team, EVE, Role::Sync), (x.thing, EVE, Role::Sync)]),
        Part::Stranger | Part::Trap | Part::Link => {}
    }
    for (t, i, role) in gives.iter().copied() {
        let to = w.node(i).account.unwrap();
        w.told(ALICE, t, to, &grant(role)).unwrap();
    }
    if part != Part::Stranger {
        let to = w.node(BOB).account.unwrap();
        w.told(EVE, x.trap, to, &grant(Role::Write)).unwrap();
        // whose key has others before it
        let (reader, twin) = (w.node(READER).account.unwrap(), w.node(TWIN).account.unwrap());
        w.told(EVE, x.trap, reader, &grant(Role::Read)).unwrap();
        w.grants(EVE, x.trap, twin, &grant(Role::Read)).unwrap();
        lowers(&mut w, EVE, x.trap, twin);
    }
    let link = (part == Part::Link).then(|| w.make_link(ALICE, x.thing, Role::Read));
    if let Some(l) = &link {
        w.redeem(EVE, l);
    }
    w.run();
    gives.iter().for_each(|(t, i, _)| hold(&mut w, *i, *t));
    if part != Part::Stranger {
        hold(&mut w, BOB, x.trap);
        hold(&mut w, READER, x.trap);
    }
    for i in [BOB, EVE].into_iter().filter(|i| gives.iter().any(|g| g == &(x.team, *i, g.2) && g.2 >= Role::Read)) {
        hold(&mut w, i, x.thing);
    }
    if let Some(l) = &link {
        hold(&mut w, EVE, x.thing);
        // it hands the link on to a key of its own
        x.link = Some(l.k);
        let key = osis_crypto::KeyActor::from_seed(&osis_crypto::Secret32::from_bytes([9; 32]));
        w.ears.acts_as(EVE, &key);
        let on = Grant { may_grant: true, keys: Some(key.keys().clone()), ..grant(Role::Read) };
        w.write(EVE, |e| e.hold_link(&l.seed)).unwrap();
        w.write(EVE, |e| e.grant_as(l.k, l.k, Actor::Key(key.id()), &on)).unwrap();
        w.write(EVE, |e| e.hold_link(&osis_crypto::Secret32::from_bytes([9; 32]))).unwrap();
    }
    w.run();
    for i in HONEST {
        w.partition(i, EVE);
        w.partition(i, TWIN);
    }
    let eve = w.node(EVE).account.unwrap();
    for (t, _, _) in gives.iter().filter(|g| g.1 == EVE && !part.stays()) {
        // her removal of Alice first, so that Alice's is the fork's lowering, and a node that held Alice's first
        // stands on her side (spec/validity.md §5.2 Held first): not by the clocks' order within one millisecond
        if part.sides() {
            let alice = w.node(ALICE).account.unwrap();
            lowers(&mut w, EVE, *t, alice);
            w.advance(1);
        }
        lowers(&mut w, ALICE, *t, eve);
    }
    if part == Part::Split {
        w.run();
        lowers(&mut w, EVE, x.thing, x.team);
        // the store hears of her side first
        let apart = [ALICE, BOB, READER];
        apart.iter().for_each(|i| w.partition(*i, STORE));
        w.rejoin(EVE, STORE);
        w.run();
        w.partition(EVE, STORE);
        apart.iter().for_each(|i| w.rejoin(*i, STORE));
    }
    // and since: a write on the grant those rest on
    let (account, node) = (w.node(ALICE).account.unwrap(), w.engine(ALICE).tid());
    w.grants(ALICE, account, node, &grant(Role::Admin)).unwrap();
    if let Some(l) = &link {
        w.write(ALICE, |e| e.remove_joiner(&l.k, eve, None)).unwrap();
    }
    sets(&mut w, ALICE, x.thing, "one");
    w.run();
    (w, x)
}

impl World {
    /// Every commit held anywhere, with the parts node `i` has of it, or else whoever has it.
    fn blobs_at(&mut self, i: usize) -> Vec<CommitBlob> {
        let ids = self.engine(i).commit_ids();
        ids.into_iter().filter_map(|c| CommitBlob::decode(&self.engine(i).package(&c).unwrap()?.bytes).ok()).collect()
    }

    /// What the hostile nodes know: the name of everything there is, and the role commits they hold.
    fn knows(&mut self) -> Knows {
        let mut k = Knows::default();
        let (mut things, mut blobs, mut commits) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        for i in 0..self.len() {
            for b in self.blobs_at(i) {
                commits.insert(b.id());
                things.extend(b.header.things());
            }
            let store = self.store(i);
            blobs.extend(store.held_ids().unwrap().into_iter().flat_map(|s| store.entries(&s).unwrap()).map(|e| e.blob));
        }
        // a few of many: each is asked for under every unit
        k.keys = self.blob_keys(EVE);
        (k.blobs, k.commits) = (few(blobs, 48), few(commits, 48));
        let roles: Vec<CommitBlob> = [EVE, TWIN].into_iter().flat_map(|i| self.blobs_at(i)).filter(|b| b.header.kind == Kind::Role).collect();
        let records = self.records(&things);
        k.roles = roles.chunks(16).map(|p| shown(p, &records)).collect();
        k.things = things.into_iter().collect();
        k
    }

    /// The keys of the blobs node `i` has entries of and opened.
    pub fn blob_keys(&mut self, i: usize) -> BTreeMap<osis_base::BlobId, osis_crypto::Secret32> {
        let store = self.store(i);
        let all: BTreeSet<_> = store.held_ids().unwrap().into_iter().flat_map(|s| store.entries(&s).unwrap()).map(|e| e.blob).collect();
        all.into_iter().filter_map(|b| Some((b, self.engine(i).blob_of(&b)?.seal.as_ref()?.key.clone()))).collect()
    }

    /// The creation records the hostile nodes hold of `things`.
    fn records(&mut self, things: &BTreeSet<Tid>) -> Vec<CreationRecord> {
        things.iter().filter_map(|t| [EVE, TWIN].into_iter().find_map(|i| self.engine(i).get_typed(t, &ct::CREATED).ok().flatten())).collect()
    }

    /// What the hostile node signs by `s`, and has others hear.
    fn signs(&mut self, part: Part, s: Sign, x: &Things) -> Vec<(Tid, Certificates)> {
        let me = self.engine(EVE).tid();
        let all: Vec<CommitBlob> = self.blobs_at(EVE);
        let roles: Vec<&CommitBlob> = all.iter().filter(|b| b.header.kind == Kind::Role).collect();
        // the last role commit it signed on each thing, and the last of each other writer on each
        let mut last: BTreeMap<(bool, Tid), &CommitBlob> = BTreeMap::new();
        for b in &roles {
            let e = last.entry((b.header.author == me, b.header.aspects[0].tid)).or_insert(b);
            if e.header.ts <= b.header.ts {
                *e = b;
            }
        }
        let (own, others): (Vec<_>, Vec<_>) = last.into_iter().partition(|(k, _)| k.0);
        let mut made: Vec<CommitBlob> = Vec::new();
        match s {
            Sign::Traps => {
                let eve = self.node(EVE).account.unwrap();
                for t in self.knows().things.into_iter().filter(|t| *t != x.trap && *t != eve) {
                    let _ = self.grants(EVE, x.trap, t, &Grant { may_grant: true, ..grant(Role::Sync) });
                    let path = osis_commit::Path { purge: 0, things: vec![eve, t], direct: 0 };
                    let _ = self.write(EVE, |e| e.grant_along(&x.trap, eve.into(), &grant(Role::Sync), path));
                }
            }
            Sign::Swaps => {
                let mut ids: [BTreeSet<Vec<u8>>; 4] = Default::default();
                for b in &roles {
                    ids[0].insert(b.id().0.to_vec());
                    ids[1].insert(b.header.aspects[0].tid.as_bytes().to_vec());
                    let keys = b.header.aspects.iter().position(|a| a.ak.as_str() == "keys.0").and_then(|ai| super::ear::read(b, ai)).and_then(|v| ct::KEYS.decode(&v).ok());
                    ids[2].extend(keys.into_iter().flat_map(|k| k.records.into_keys()).map(|k| k.0.to_vec()));
                }
                ids[3] = (0..self.len()).map(|i| self.engine(i).identity().actor().id().0.to_vec()).collect();
                let trap = x.trap;
                for (_, b) in own {
                    let bytes = b.encode();
                    let holds = |x: &[u8]| bytes.windows(x.len()).any(|w| w == x);
                    for kind in &ids {
                        for x in kind.iter().filter(|x| holds(x.as_slice())) {
                            // the one after it, round
                            let y = kind.iter().find(|y| *y > x).or(kind.first()).unwrap();
                            made.extend(swapped(self.engine(EVE), b, x, y));
                            // a key its trap had, for each other there is
                            if kind.len() == ids[2].len() && b.header.aspects[0].tid == trap {
                                made.extend(kind.iter().filter(|z| *z != x && *z != y).filter_map(|z| swapped(self.engine(EVE), b, x, z)));
                            }
                        }
                    }
                }
            }
            Sign::Grafts => {
                for (_, b) in own {
                    made.extend(others.iter().filter_map(|(_, o)| grafted(self.engine(EVE), b, o)));
                }
            }
            Sign::Lists => {
                let received = ct::Frontier { commits: all.iter().filter(|b| b.header.author == me).map(CommitBlob::id).collect() };
                for b in roles.iter().filter(|b| b.header.frontier.is_some()) {
                    for t in [x.trap, x.thing] {
                        let op = osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Bytes(b.id().0.to_vec()))], op: osis_crdt::Op::Put(received.to_value()) };
                        let mut m = Mutation::new();
                        if m.op(t, &ct::ADDENDA, op).is_ok() {
                            let _ = self.write(EVE, |e| e.commit_hostile(m));
                        }
                    }
                }
            }
            Sign::Locks => {
                for t in [x.team, x.thing] {
                    let me = [Actor::Thing(me), Actor::Thing(self.node(EVE).account.unwrap())];
                    let _ = self.write(EVE, |e| e.rotate_boxing_only(&t, &me));
                }
            }
            Sign::Hands => {
                let twin = self.node(TWIN).account.unwrap();
                if let Some(k) = x.link {
                    let _ = self.write(EVE, |e| e.grant_as(k, k, Actor::Thing(twin), &grant(Role::Read)));
                }
            }
            Sign::Parts => {
                let records = self.records(&roles.iter().flat_map(|b| b.header.things()).collect());
                let cut = roles.iter().flat_map(|b| (0..b.parts.len()).map(|n| {
                    let mut b = (*b).clone();
                    b.parts.remove(n);
                    (b.header.aspects[0].tid, shown(&[b], &records))
                }));
                return cut.collect();
            }
        }
        // each costs more than the last where things fork (issues/side-judgement-work.md)
        if part.sides() {
            let step = made.len().div_ceil(16).max(1);
            made = made.into_iter().step_by(step).collect();
        }
        let now = Ts::make(self.now(), 0).unwrap();
        self.parties();
        let records = self.records(&roles.iter().flat_map(|b| b.header.things()).collect());
        made.into_iter().map(|b| {
            self.ears.forged(&b, now);
            let c = shown(std::slice::from_ref(&b), &records);
            self.write(EVE, |e| e.take_shown(&c)).unwrap();
            (b.header.aspects[0].tid, c)
        }).collect()
    }

    /// The hostile nodes bend what they do by `bends` from now on.
    fn bends(&mut self, part: Part, bends: &[Bend], x: &Things) {
        let signed: Vec<_> = bends.iter().filter_map(|b| if let Bend::Signs(s) = b { Some(self.signs(part, *s, x)) } else { None }).flatten().collect();
        let mut k = self.knows();
        k.signed = signed;
        let mut says: Vec<Lie> = bends.iter().filter_map(|b| if let Bend::Says(l) = b { Some(*l) } else { None }).collect();
        // one that is out goes on as if it were not
        if !part.stays() {
            says.push(Lie::Unhearing);
        }
        let path = osis_commit::Path { purge: 0, things: vec![self.node(EVE).account.unwrap()], direct: 0 };
        let along = std::sync::Arc::new(osis_blob::Along { author: self.engine(EVE).tid(), key: None, path });
        for i in [EVE, TWIN] {
            if !self.liars.contains_key(&i) {
                self.lies(i, &says);
            }
            let key = (self.engine(i).identity().actor().clone(), self.node(i).key.0);
            let l = self.liars.get_mut(&i).unwrap();
            l.fellows = [EVE, TWIN].into();
            l.only = bends.contains(&Bend::OneSided).then(|| [BOB, STORE].into());
            l.key = Some(key);
            l.along = Some(along.clone());
            l.learns(k.clone());
        }
    }

    /// The story of `part`, its node bent by `bends`, judged: what it cost.
    pub fn bent(part: Part, bends: &[Bend]) -> Cost {
        let (mut w, x) = fixture_with(&format!("bent {part:?}"), || scene(part));
        let hostile = [EVE, TWIN].map(|i| w.engine(i).tid());
        w.ears.log.hostile.extend(hostile);
        w.ears.one_hand(EVE, TWIN);
        let from = w.cost();
        if !bends.is_empty() {
            w.bends(part, bends, &x);
        }
        for i in HONEST {
            w.rejoin(i, EVE);
            w.rejoin(i, TWIN);
            w.discover(EVE, i);
            w.discover(TWIN, i);
        }
        w.run();
        // a change inside the team, one of the thing, one of what only Alice has
        let reader = w.node(READER).account.unwrap();
        w.told(ALICE, x.team, reader, &grant(Role::Read)).unwrap();
        sets(&mut w, ALICE, x.own, "two");
        sets(&mut w, BOB, x.thing, "two");
        // the trap is Eve's: what she signs there, a swap of her own role commits included, may take Bob's role
        if part != Part::Stranger {
            let _ = w.write(BOB, |e| {
                let mut m = Mutation::new();
                m.set(x.trap, &value_ak(), &Value::Str("two".into()))?;
                e.commit(m)
            });
        }
        w.run();
        // what comes to the reader now, comes by the hostile one
        for i in [ALICE, BOB, STORE] {
            w.partition(i, READER);
        }
        if !bends.is_empty() {
            w.bends(part, bends, &x);
        }
        lowers(&mut w, ALICE, x.team, reader);
        sets(&mut w, ALICE, x.thing, "three");
        w.run();
        for i in [ALICE, BOB, STORE] {
            w.rejoin(i, READER);
        }
        sets(&mut w, BOB, x.thing, "four");
        let _ = w.write(BOB, |e| {
            let mut m = Mutation::new();
            m.set(x.trap, &value_ak(), &Value::Str("four".into()))?;
            e.commit(m)
        });
        sets(&mut w, ALICE, x.own, "four");
        w.run();
        w.stands(part, &x);
        let to = w.cost();
        Cost { hostile: to.hostile - from.hostile, honest: to.honest - from.honest, held: to.held - from.held, steps: to.steps - from.steps }
    }

    fn cost(&self) -> Cost {
        let sent = |of: &[usize]| self.net.between.iter().filter(|((i, _), _)| of.contains(i)).map(|x| x.1).sum();
        Cost { hostile: sent(&[EVE, TWIN]), honest: sent(&HONEST), held: HONEST.iter().flat_map(|i| self.disk_use(*i)).map(|d| d.1 + d.3).sum(), steps: HONEST.iter().map(|i| self.delivered_all.get(i).copied().unwrap_or(0)).sum() }
    }

    /// No honest node lost what its role gives, and those who read a thing read it alike. Whose role is what, the log
    /// says: in a fork in the reading that trusts Alice, for those on her side.
    fn stands(&mut self, part: Part, x: &Things) {
        let now = Ts::make(self.now(), 0xffff).unwrap();
        let alice = self.engine(ALICE).tid();
        let side = part.sides().then_some(alice);
        let mut wrong = Vec::new();
        for t in [x.team, x.thing, x.own] {
            let all = super::history::reads(self.engine(ALICE), &t);
            for i in HONEST {
                let role = self.ears.role(i, &t, side, now);
                if part.sides() && role.is_some() && !self.engine(i).roster(&t).contains_key(&Actor::Thing(self.node(ALICE).account.unwrap())) {
                    // on the other side
                    continue;
                }
                let its = super::history::reads(self.engine(i), &t);
                let holds = self.engine(i).role_on(&t);
                if holds != role {
                    wrong.push(format!("node {i} has {holds:?} on {t:?}, where the log gives {role:?}"));
                }
                if role >= Some(Role::Read) && its != all {
                    wrong.push(format!("node {i} reads of {t:?}\n  {its:?}\nand Alice\n  {all:?}"));
                }
                if role < Some(Role::Read) && its.value.is_some() {
                    wrong.push(format!("node {i} reads {t:?} with {role:?}"));
                }
            }
        }
        // one whose role ended has none again, whatever it signed
        for i in [EVE, TWIN].into_iter().filter(|_| !part.stays()) {
            for t in [x.team, x.thing, x.own] {
                wrong.extend(self.ears.role(i, &t, side, now).map(|r| format!("party {i} has {r:?} on {t:?} still")));
            }
        }
        // who holds a thing by another's leave reads it as another who does
        let [a, b] = [BOB, READER].map(|i| (self.engine(i).role_on(&x.trap) >= Some(Role::Read)).then(|| super::history::reads(self.engine(i), &x.trap)));
        if a.is_some() && b.is_some() && a != b {
            wrong.push(format!("of the trap Bob reads {a:?}\nand the reader {b:?}"));
        }
        // a store keeps nothing but what a writer once vouched for
        let kept: Vec<_> = self.store(STORE).syncs().into_iter().filter(|(_, h)| *h == osis_engine::sync::Holding::Kept).map(|x| x.0).collect();
        for u in kept {
            for e in self.store(STORE).entries(&u).unwrap().into_iter().filter(|e| !e.role()) {
                let by = e.stamp.map(|s| s.by.author);
                if !by.is_some_and(|by| self.ears.wrote(&u.tid, &by, now)) {
                    wrong.push(format!("the store keeps an entry of {:?} vouched for by {by:?}", u.tid));
                }
            }
        }
        for t in [x.thing, x.own] {
            let v = super::history::reads(self.engine(ALICE), &t).value;
            if v != Some(Value::Str("four".into())) {
                wrong.push(format!("the last value of {t:?} is {v:?}"));
            }
        }
        let names = [(x.team, "team"), (x.thing, "thing"), (x.own, "own"), (x.trap, "trap")];
        let said = names.iter().fold(wrong.join("\n"), |s, (t, n)| s.replace(&format!("{t:?}"), n));
        assert!(wrong.is_empty(), "{said}");
    }
}

/// Role commits `b` as a message shows them.
fn shown(b: &[CommitBlob], records: &[CreationRecord]) -> Certificates {
    let commits = b.iter().map(|b| osis_base::decode(&b.encode(), &osis_base::Limits::DEFAULT).unwrap()).collect();
    let mut records = records.to_vec();
    records.sort_by_key(CreationRecord::tid);
    Certificates { commits, records, pieces: Vec::new() }
}

/// At most `n` of `all`, spread over them.
fn few<T>(all: BTreeSet<T>, n: usize) -> Vec<T> {
    let step = all.len().div_ceil(n).max(1);
    all.into_iter().step_by(step).collect()
}
