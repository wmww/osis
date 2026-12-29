//! A hostile node among honest ones: a real one, with its own keys and what role its part gives it, whose messages go
//! through lies (`lies`) and which signs what no honest node does (`Sign`). The story is one for all: who it was, its
//! end where it has one, then a few honest acts, after each of which it makes something up and gives it to everybody.
//!
//! What came of it is judged by what the story says and by the ear, never by what a node says of a role: what the keys and
//! seeds of the hostile node open of everything anybody ever stored (`Ear::reach`), that the honest ones have all they
//! wrote and nothing of its, and what it cost them.

use super::ear::{Act, Ear};
use super::forge::{grafted, swapped};
use super::history::{reads, value_ak};
use super::lies::{Knows, Lie};
use super::{World, fixture_with, grant, hold, make};
use osis_base::{ActorId, BlobId, CommitId, Role, Tid, Value};
use osis_blob::{Certificates, Unit};
use osis_commit::{CommitBlob, Kind, Record};
use osis_engine::Mutation;
use osis_engine::flows::Lowering;
use osis_proto::Event;
use std::collections::BTreeSet;

/// The nodes: Alice and Bob, of one account A whose actor F administers the thing; a friend who writes it; a store; the
/// hostile one; and one more of its own.
pub const ALICE: usize = 0;
pub const BOB: usize = 1;
pub const FRIEND: usize = 2;
pub const STORE: usize = 3;
pub const EVE: usize = 4;
pub const TWIN: usize = 5;
const HONEST: [usize; 4] = [ALICE, BOB, FRIEND, STORE];

/// Who the hostile node is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Nobody to anyone.
    Stranger,
    /// A node of the account, by this role on A, revoked while away: F's keys were replaced. Its other one keeps the thing in
    /// a blind store, still.
    Node(Role),
    /// An account the thing named, revoked while away.
    Writer,
    /// It writes the thing, or keeps it in a blind store, still.
    Member,
    Store,
}

pub const PARTS: [Part; 7] = [Part::Stranger, Part::Node(Role::Admin), Part::Node(Role::Write), Part::Node(Role::Read), Part::Writer, Part::Member, Part::Store];

impl Part {
    /// Whether it loses no role.
    fn stays(self) -> bool {
        matches!(self, Part::Stranger | Part::Member | Part::Store)
    }
}

/// What it signs, afresh after each honest act, with every key it has and as every actor it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    /// Values of the thing.
    Writes,
    /// Revokes of the honest on all it can, by which its node replaces keys too.
    Revokes,
    /// Grants to its other node on all it can.
    Hands,
    /// Its own role commits again, each name in them put for others.
    Swaps,
    /// Its own role commits with the parts of others' in them.
    Grafts,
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

/// What a run cost: bytes the hostile nodes sent, bytes the honest ones sent, and what those hold on disk.
#[derive(Clone, Copy, Debug)]
pub struct Cost {
    pub hostile: u64,
    pub honest: u64,
    pub held: u64,
}

/// The story as it goes: its things, the ear, what each wrote, and what the hostile one gave.
#[derive(Clone, Default)]
pub struct Story {
    /// The account's, the thing, and what only the account reads.
    account: Option<Tid>,
    thing: Option<Tid>,
    own: Option<Tid>,
    ear: Ear,
    /// What was written before the end, and what the hostile ones wrote.
    before: BTreeSet<CommitId>,
    made: BTreeSet<CommitId>,
    /// What the store had of the thing before the hostile one came back, and what that one gave.
    stored: BTreeSet<BlobId>,
    given: BTreeSet<BlobId>,
    /// What the store let go of while it was alone with the hostile ones.
    alone: BTreeSet<BlobId>,
    /// Role commits it was seen to have.
    had: BTreeSet<CommitId>,
}

impl Story {
    fn things(&self) -> [Tid; 3] {
        [self.account, self.thing, self.own].map(Option::unwrap)
    }

    /// The ear takes every commit, record and blob any node has.
    fn hears(&mut self, w: &mut World) {
        for i in (0..w.len()).filter(|i| w.online(*i)).collect::<Vec<_>>() {
            for c in w.engine(i).commit_ids() {
                if i >= EVE && w.engine(i).made_here(&c) {
                    self.made.insert(c);
                }
                if !self.ear.whole(&c) && let Some(p) = w.engine(i).package(&c).unwrap() {
                    self.ear.made(i, CommitBlob::decode(&p.bytes).unwrap());
                    self.ear.pages.0.extend(p.blobs);
                }
            }
            for r in w.engine(i).actor_records().into_iter().filter(|r| !self.ear.knows_record(r)).collect::<Vec<_>>() {
                self.ear.shown(w.engine(i).record(&r).unwrap().unwrap());
            }
            for (_, e) in w.entries(i) {
                if let Some(b) = w.bytes(i, &e.blob) {
                    self.ear.hears(e.blob, &e.wrap, &b);
                }
            }
        }
    }

}

/// Node `i` writes `v` to `t`, heard before another write covers it.
fn sets(w: &mut World, x: &mut Story, i: usize, t: Tid, v: &str) {
    w.set_value(i, t, v).unwrap();
    x.hears(w);
    w.run();
    x.hears(w);
}

fn lowers(w: &mut World, i: usize, t: Tid, who: ActorId) {
    w.write(i, |e| e.lower(&t, &Lowering { actor: who, new: None, retain: None })).unwrap();
}

/// The story up to where the hostile node, revoked where its part says so, is still away and has not heard.
fn scene(part: Part) -> (World, Story) {
    let mut w = World::new(0);
    (w.cap, w.write_cap, w.horizon_ms) = (40_000, 400, 600_000);
    w.expect(|_, _| true);
    w.add_node();
    w.pair(ALICE);
    w.add_node();
    w.add_node();
    match part {
        Part::Node(role) => drop(w.pair_at(ALICE, role)),
        _ => drop(w.add_node()),
    }
    w.add_node();
    w.run();
    for (i, j) in (0..6).flat_map(|i| (0..6).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    let mut x = Story { account: Some(w.node(ALICE).account.unwrap().thing), ..Story::default() };
    let (t, own) = (make(&mut w, ALICE), make(&mut w, ALICE));
    (x.thing, x.own) = (Some(t), Some(own));
    // (each account's too: its actor's seeds stand there)
    let accounts = (0..w.len()).map(|i| w.node(i).account.unwrap().thing).collect::<Vec<_>>();
    for a in x.things().into_iter().chain(accounts) {
        let me = w.engine(ALICE).node_actor();
        x.ear.did(ALICE, Act::Thing(a, me));
    }
    let eve = w.node(EVE).account.unwrap().actor;
    let gives = match part {
        Part::Writer | Part::Member => Some(Role::Write),
        Part::Store => Some(Role::Sync),
        _ => None,
    };
    // (so that what the keys of an actor sign once they are replaced comes to the store by one that shares the thing with it)
    let twin = matches!(part, Part::Node(_)).then_some(Role::Sync);
    for (i, role) in [(FRIEND, Some(Role::Write)), (STORE, Some(Role::Sync)), (EVE, gives), (TWIN, twin)] {
        if let Some(role) = role {
            let to = w.node(i).account.unwrap().actor;
            w.told(ALICE, t, to, &grant(role)).unwrap();
            hold(&mut w, i, t);
        }
    }
    // two that keep a thing in blind stores meet by what else they know of each other
    let l = w.make_link(STORE, w.node(STORE).account.unwrap().profile, Role::Read);
    w.redeem(if twin.is_some() { TWIN } else { EVE }, &l);
    w.run();
    sets(&mut w, &mut x, ALICE, t, "one");
    sets(&mut w, &mut x, ALICE, own, "one");
    w.run();
    x.before = x.ear.all().map(CommitBlob::id).collect();
    for i in HONEST {
        w.partition(i, EVE);
        w.partition(i, TWIN);
    }
    match part {
        Part::Node(_) => {
            let node = w.engine(EVE).node_actor();
            lowers(&mut w, ALICE, x.account.unwrap(), node);
        }
        Part::Writer => lowers(&mut w, ALICE, t, eve),
        _ => {}
    }
    w.run();
    // whoever is in goes on
    sets(&mut w, &mut x, FRIEND, t, "two");
    sets(&mut w, &mut x, BOB, own, "two");
    w.run();
    x.stored = w.entries(STORE).into_iter().filter(|(u, _)| u.tid() == Some(t)).map(|x| x.1.blob).collect();
    (w, x)
}

impl World {
    /// Every entry node `i` stores, with its unit.
    fn entries(&self, i: usize) -> Vec<(Unit, osis_sync::types::Entry)> {
        let store = self.store(i);
        store.held_ids().unwrap().into_iter().flat_map(|s| store.entries(&s).unwrap().into_iter().map(move |e| (s, e))).collect()
    }

    /// The role commits and records node `i` has, as a message shows them, `new` beside what `x` saw.
    fn roles_at(&mut self, i: usize) -> Vec<CommitBlob> {
        let ids = self.engine(i).commit_ids();
        ids.into_iter().filter_map(|c| CommitBlob::decode(&self.engine(i).package(&c).unwrap()?.bytes).ok()).filter(|b| b.header.kind == Kind::Role).collect()
    }

    /// What node `i` has that role commits `of` are judged by: the records of their things, and their authors' key units.
    fn records_at(&mut self, i: usize, of: &[CommitBlob]) -> Vec<Record> {
        let e = self.engine(i);
        let things: BTreeSet<Tid> = of.iter().flat_map(|b| b.header.things()).collect();
        let authors: BTreeSet<ActorId> = of.iter().map(|b| b.header.author()).collect();
        let created: Vec<Record> = things.iter().filter_map(|t| e.core.created(t).cloned()).map(Record::Thing).collect();
        created.into_iter().chain(authors.iter().flat_map(|a| e.key_unit_shown(a).unwrap().records)).collect()
    }

    /// The hostile node makes up what `s` says: the commits to show, but for what its node shows by itself.
    fn signs(&mut self, s: Sign, x: &Story, n: usize) -> Vec<CommitBlob> {
        let mut honest: BTreeSet<ActorId> = HONEST.iter().map(|i| self.node(*i).account.unwrap().actor).collect();
        honest.extend([ALICE, BOB].map(|i| self.engine(i).node_actor()));
        let mine = self.engine(EVE).node_actor();
        let twin = self.node(TWIN).account.unwrap().actor;
        let roles = self.roles_at(EVE);
        let (own, others): (Vec<_>, Vec<_>) = roles.into_iter().partition(|b| b.header.author() == mine);
        let mut made = Vec::new();
        match s {
            Sign::Writes => {
                for t in x.things() {
                    let _ = self.write(EVE, |e| {
                        let mut m = Mutation::new();
                        m.set(t, &value_ak(), &Value::Str(format!("made up {n}")))?;
                        e.commit(m)
                    });
                }
            }
            Sign::Revokes => {
                for t in x.things() {
                    let on = self.engine(EVE).grants(&t);
                    if let Some(who) = on.into_keys().filter(|a| honest.contains(a)).nth(n % 2) {
                        let _ = self.write(EVE, |e| e.lower(&t, &Lowering { actor: who, new: None, retain: None }));
                    }
                }
            }
            Sign::Hands => {
                for t in x.things() {
                    let _ = self.grants(EVE, t, twin, &grant(Role::Read));
                }
            }
            Sign::Swaps => {
                let ids: [BTreeSet<Vec<u8>>; 3] = [own.iter().chain(&others).map(|b| b.id().0.to_vec()).collect(), honest.iter().chain([&mine, &twin]).map(|a| a.as_bytes().to_vec()).collect(), x.things().iter().map(|t| t.as_bytes().to_vec()).collect()];
                for b in &own {
                    let bytes = b.encode();
                    for (kind, y) in ids.iter().flat_map(|k| k.iter().map(move |y| (k, y))) {
                        if let Some(z) = kind.iter().find(|z| *z != y && bytes.windows(z.len()).any(|w| w == &z[..])) {
                            made.extend(swapped(self.engine(EVE), b, z, y));
                        }
                    }
                }
            }
            Sign::Grafts => {
                for b in &own {
                    made.extend(others.iter().filter_map(|o| grafted(self.engine(EVE), b, o)));
                }
            }
            Sign::Parts => made.extend(others.iter().flat_map(|b| (0..b.parts.len()).map(|n| {
                let mut b = b.clone();
                b.parts.remove(n);
                b
            }))),
        }
        let step = made.len().div_ceil(32).max(1);
        made.into_iter().skip(n % step).step_by(step).collect()
    }

    /// The hostile nodes bend what they do by `bends`, for the `n`th time: what they make up now goes to everybody they meet.
    fn bends(&mut self, part: Part, bends: &[Bend], x: &mut Story, n: usize) {
        let mut made = Vec::new();
        for b in bends {
            if let Bend::Signs(s) = b {
                made.extend(self.signs(*s, x, n));
            }
        }
        // whatever its node made since, as whomever, goes with it
        let new: Vec<CommitBlob> = self.roles_at(EVE).into_iter().filter(|b| x.had.insert(b.id())).collect();
        if n > 0 && bends.iter().any(|b| matches!(b, Bend::Signs(_))) {
            made.extend(new);
        }
        let mut k = Knows::default();
        for i in 0..self.len() {
            k.things.extend(self.engine(i).commit_ids().into_iter().filter_map(|c| self.engine(i).header(&c).map(|h| h.things().into_iter().collect::<Vec<_>>())).flatten());
            k.commits.extend(self.engine(i).commit_ids());
            k.actors.extend(self.engine(i).commit_ids().into_iter().filter_map(|c| self.engine(i).header(&c).map(|h| h.author())));
            k.blobs.extend(self.entries(i).into_iter().map(|e| e.1.blob));
        }
        // a few of many: each is asked for under every unit
        (k.things, k.actors, k.blobs, k.commits) = (few(k.things, 24), few(k.actors, 24), few(k.blobs, 48), few(k.commits, 48));
        k.things.extend(x.things().into_iter().filter(|t| !k.things.contains(t)).collect::<Vec<_>>());
        k.keys = self.blob_keys(EVE);
        k.acting_keys = x.things().into_iter().filter_map(|t| Some((t, self.engine(EVE).signs_on(&t, None)?))).collect();
        let records = self.records_at(EVE, &made);
        k.signed = made.iter().map(|b| (b.header.aspects[0].tid, shown(std::slice::from_ref(b), &records))).collect();
        let roles = self.roles_at(EVE);
        let records = self.records_at(EVE, &roles);
        k.roles = roles.chunks(16).map(|p| shown(p, &records)).collect();
        // of what it wrote itself since it is out
        let of = |w: &mut World, b: &BlobId| w.engine(EVE).blob_commit(b).is_some_and(|c| w.engine(EVE).made_here(&c) && !x.before.contains(&c));
        let mine: Vec<(Unit, osis_sync::types::Entry)> = self.entries(EVE).into_iter().filter(|(u, e)| u.tid().is_some_and(|t| x.things().contains(&t)) && of(self, &e.blob)).collect();
        for (u, e) in mine {
            if let (Some(b), Some(t)) = (self.bytes(EVE, &e.blob), u.tid()) {
                x.given.insert(e.blob);
                k.entries.push((Unit::Kept(t).name(), Event::Added { blob_id: e.blob, blob: Some(b.clone()), wrap: e.wrap, stamp: e.stamp.clone() }));
                k.entries.push((Unit::Thing(t).name(), Event::Added { blob_id: e.blob, blob: Some(b), wrap: e.wrap, stamp: e.stamp }));
            }
        }
        k.deletes = x.stored.iter().copied().collect();
        let mut says: Vec<Lie> = bends.iter().filter_map(|b| if let Bend::Says(l) = b { Some(*l) } else { None }).collect();
        // one that is out goes on as if it were not
        if !part.stays() {
            says.push(Lie::Unhearing);
        }
        for i in [EVE, TWIN] {
            if !self.liars.contains_key(&i) {
                self.lies(i, &says);
            }
            let key = (self.engine(i).identity().acting_keys().unwrap(), self.node(i).key.0);
            let l = self.liars.get_mut(&i).unwrap();
            l.fellows = [EVE, TWIN].into();
            l.only = bends.contains(&Bend::OneSided).then(|| [BOB, STORE].into());
            l.key = Some(key);
            l.learns(k.clone());
            // it says so now, whether or not its node has anything to say
            self.deliver(i, osis_sync::Input::Wrote);
        }
    }

    /// The story of `part`, its node bent by `bends`, judged: what it cost.
    pub fn bent(part: Part, bends: &[Bend]) -> Cost {
        let (mut w, mut x) = fixture_with(&format!("bent {part:?}"), || scene(part));
        let [a, t, own] = x.things();
        let roles = [a, t, own].map(|t| reads(w.engine(ALICE), &t).roles);
        let from = w.cost();
        let turn = |w: &mut World, x: &mut Story, n: usize| {
            if !bends.is_empty() {
                w.bends(part, bends, x, n);
            }
            w.run();
            x.hears(w);
        };
        turn(&mut w, &mut x, 0);
        for i in HONEST {
            w.rejoin(i, EVE);
            w.rejoin(i, TWIN);
            w.discover(EVE, i);
            w.discover(TWIN, i);
        }
        w.run();
        // each of those who write writes, and somebody comes and goes
        sets(&mut w, &mut x, BOB, t, "three");
        sets(&mut w, &mut x, ALICE, own, "three");
        turn(&mut w, &mut x, 1);
        w.power_off(FRIEND);
        sets(&mut w, &mut x, ALICE, t, "four");
        turn(&mut w, &mut x, 2);
        w.power_on(FRIEND);
        w.run();
        sets(&mut w, &mut x, FRIEND, t, "five");
        sets(&mut w, &mut x, BOB, own, "five");
        // the store alone with it, where nobody brings back what it lets go
        for i in [ALICE, BOB, FRIEND] {
            w.partition(i, STORE);
        }
        let kept = |w: &World| w.entries(STORE).into_iter().filter(|(u, _)| u.tid() == Some(t)).map(|x| x.1.blob).collect::<BTreeSet<BlobId>>();
        (x.stored, x.alone) = (kept(&w), kept(&w));
        turn(&mut w, &mut x, 3);
        x.alone = &x.alone - &kept(&w);
        for i in [ALICE, BOB, FRIEND] {
            w.rejoin(i, STORE);
        }
        w.run();
        w.stands(part, &x, &roles);
        let to = w.cost();
        Cost { hostile: to.hostile - from.hostile, honest: to.honest - from.honest, held: to.held.saturating_sub(from.held) }
    }

    fn cost(&self) -> Cost {
        let sent = |of: &[usize]| self.net.between.iter().filter(|((i, _), _)| of.contains(i)).map(|x| x.1).sum();
        Cost { hostile: sent(&[EVE, TWIN]), honest: sent(&HONEST), held: HONEST.iter().map(|i| self.disk_use(*i)).map(|d| d.1 + d.3).sum() }
    }

    /// The honest nodes have each other's last words and no other, and the roles there were; the hostile ones open nothing
    /// their part gives them no role to; the store has what it had and nothing of theirs, but where they had the keys to a fork of F's.
    fn stands(&mut self, part: Part, x: &Story, roles: &[Vec<(ActorId, Role)>; 3]) {
        let [a, t, own] = x.things();
        let mut wrong = Vec::new();
        for (i, on) in [(ALICE, vec![t, own]), (BOB, vec![t, own]), (FRIEND, vec![t])] {
            for s in on {
                let value = reads(self.engine(i), &s).value;
                // (one that writes the thing still may write it)
                if value != Some(Value::Str("five".into())) && !(part == Part::Member && s == t) {
                    wrong.push(format!("node {i} reads {value:?} of {s:?}"));
                }
            }
        }
        for (s, was) in [a, t, own].iter().zip(roles) {
            for i in [ALICE, BOB] {
                let now = reads(self.engine(i), s).roles;
                if now != *was {
                    wrong.push(format!("node {i} has the roles {now:?} on {s:?}, where they were {was:?}"));
                }
            }
        }
        if reads(self.engine(FRIEND), &t).roles != roles[1] {
            wrong.push(format!("the friend has the roles {:?} on the thing", reads(self.engine(FRIEND), &t).roles));
        }
        let first: Vec<_> = [EVE, TWIN].map(|i| self.engine(i).identity().key().clone()).into();
        let had = |s: &Tid| match part {
            Part::Node(_) => true,
            Part::Writer | Part::Member => *s == t,
            Part::Stranger | Part::Store => false,
        };
        let opened = x.ear.opened(&first);
        let mut heard = [0; 4];
        for b in x.ear.all().filter(|b| b.header.kind != Kind::Role && !x.made.contains(&b.id())) {
            let c = b.id();
            let since = !x.before.contains(&c);
            for (n, s) in [t, own].iter().enumerate().filter(|(_, s)| b.header.aspects.iter().any(|a| a.tid == **s && a.ak == value_ak())) {
                let opens = opened.contains(&c);
                heard[2 * n + usize::from(since)] += usize::from(opens);
                if opens && !(had(s) && (!since || part == Part::Member)) {
                    wrong.push(format!("the hostile ones' keys open {c:?} on {s:?}, written {} their end", if since { "after" } else { "before" }));
                }
            }
        }
        let should = [t, own].map(|s| [had(&s), had(&s) && part == Part::Member]).concat();
        if heard.iter().zip(should).any(|(n, should)| should && *n == 0) {
            wrong.push(format!("control: their keys open what they had a role to read: {heard:?}"));
        }
        let own_key = [self.engine(ALICE).identity().key().clone()];
        let all = x.ear.opened(&own_key);
        if ![t, own].iter().all(|s| x.ear.all().any(|b| all.contains(&b.id()) && !x.before.contains(&b.id()) && b.header.things().contains(s))) {
            wrong.push("control: Alice's key opens what was written since on each thing".into());
        }
        let held: BTreeSet<BlobId> = self.entries(STORE).into_iter().filter(|(u, _)| u.tid() == Some(t)).map(|x| x.1.blob).collect();
        if part != Part::Member {
            // by commit: a writer wraps one anew where a store says it deleted it
            let has: Vec<BlobId> = self.entries(ALICE).into_iter().filter(|(u, e)| u.tid() == Some(t) && !e.role()).map(|x| x.1.blob).collect();
            let of = |w: &mut World, b: &mut dyn Iterator<Item = &BlobId>| b.filter_map(|b| w.engine(ALICE).blob_commit(b)).collect::<BTreeSet<CommitId>>();
            let (has, kept) = (of(self, &mut has.iter()), of(self, &mut held.iter()));
            wrong.extend(has.difference(&kept).map(|c| format!("the store lacks {c:?} of the thing")));
            wrong.extend(x.alone.iter().map(|b| format!("the store let go of {b:?}, alone with them")));
            // (in a fork of F's keys it takes what each side stamps: spec/sync-store.md, Properties)
            if part != Part::Node(Role::Admin) {
                wrong.extend(x.given.intersection(&held).map(|b| format!("the store took {b:?}")));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

/// Role commits `b` as a message shows them.
fn shown(b: &[CommitBlob], records: &[Record]) -> Certificates {
    let commits = b.iter().map(|b| osis_base::decode(&b.encode(), &osis_base::Limits::DEFAULT).unwrap()).collect();
    Certificates { commits, records: records.to_vec(), pieces: Vec::new() }
}

/// At most `n` of `all`, spread over them.
fn few<T: Ord>(all: Vec<T>, n: usize) -> Vec<T> {
    let all: BTreeSet<T> = all.into_iter().collect();
    let step = all.len().div_ceil(n).max(1);
    all.into_iter().step_by(step).collect()
}
