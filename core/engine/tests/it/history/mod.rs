//! Histories written in the model's acts, and what must hold of every node given one
//! (notes/test-design.md, History tests). Three writers act on one thing: `A`, who made it,
//! and `B` and `C`, who may write it.
//!
//! - `play` makes the history's commits on the writers' own nodes. Each writer has the others'
//!   commits as soon as they are made, unless `apart` holds it away until `meet`. A step that is
//!   refused, or writes nothing, fails the test.
//! - `check` gives the commits to a reader in each way a node may come by them (`Way`), compares
//!   what each shows with a node that keeps every body, and runs the test's claim on every one.
//!
//! Nothing here names a unit, a key or an engine's inside. A written value is the name of its
//! write: `A.purges("one")` purges the write of "one".
#![allow(dead_code)] // the acts are the model's, whether or not a test plays each yet

mod ephemeral;
mod erased;
mod hostile;
mod holding;
mod kept;
mod needed;
mod nested;
mod node;
mod paged;
mod paths;
mod pairs;
mod parts;
mod revokes;
mod rules;
mod signals;
mod vouches;

use crate::common::*;
use osis_base::{ActorId, Ak, CommitId, PurgeBy, Role, Strong, Tid, Time, Value};
use osis_commit::PurgeItem;
use osis_crdt::{Op, PathOp, PathSeg};
use osis_engine::flows::Lowering;
use osis_engine::{Error, Mutation};
use osis_schema::{Aspect, History};
use osis_schema::core_types::{self as ct, RetentionEntry, RetentionSetting};
use std::collections::{BTreeMap, BTreeSet};

pub use Who::*;
pub use node::{Node, check, check_leaving, check_in_pages, check_reordered};

pub const MINUTE: u64 = 60_000;
pub const HOUR: u64 = 60 * MINUTE;
pub const DAY: u64 = 24 * HOUR;

/// The thing every history starts with.
pub const THING: &str = "the thing";

const REGISTER: &str = "t:reg.0";
const TAG_SET: &str = "t:tags.0";
const ITEMS: &str = "t:map.0";
const LINES: &str = "t:list.0";
/// Its value is of several blobs once filled.
const BOOK: &str = "t:big.0";
const WORDS: &str = "t:text.0";
/// Its value is one large one, in chunks.
const FILE: &str = "t:blob.0";
const SIGNAL: &str = "t:sig~0";

/// Ephemeral: each value replaces the one before, held in memory by the nodes that are up.
const STATUS: &str = "t:status+.0";
const STREAM: &str = "t:log+.0";

/// An aspect only an admin may write.
const NOTICE: &str = "t:notice^.0";

/// A map of any values: strongs, and maps holding them.
const LINKS: &str = "t:links.0";

/// The aspects written by their schema, as an app does.
const TYPED: [&Aspect<Value>; 12] = [&REG, &TAGS, &MAP, &TEXT, &BIG, &LOG, &LIST, &Aspect::new("t:docs.0", &TEST), &Aspect::new("t:listtext.0", &TEST), &Aspect::new("t:note.0", &TEST), &Aspect::new("t:notes.0", &TEST), &Aspect::new("t:mentions.0", &TEST)];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Who {
    A,
    B,
    C,
}

/// Whom a role is given or taken from: a writer, or the actor of the thing so named.
#[derive(Clone, Debug)]
pub enum Grantee {
    Writer(Who),
    Thing(String),
}

impl From<Who> for Grantee {
    fn from(w: Who) -> Grantee {
        Grantee::Writer(w)
    }
}

impl From<&str> for Grantee {
    fn from(t: &str) -> Grantee {
        Grantee::Thing(t.into())
    }
}

/// One act, with what it says of itself. Plain unless a method below adds to it.
#[derive(Clone, Debug)]
pub struct Step {
    by: Who,
    what: What,
    on: String,
    /// The thing's setting, written in the same commit.
    setting: Option<RetentionEntry>,
    /// That setting, or the one it writes, has history hold what it references.
    holds_targets: bool,
    /// Signed whatever its writer may do.
    anyway: bool,
    /// In the same millisecond as the step before.
    at_once: bool,
    /// Its dots are the commit's own, not its writer's.
    unlinked: bool,
}

#[derive(Clone, Debug)]
enum What {
    /// One commit of these writes, each with the thing it is on (`None`: the step's) and the value that names it.
    Write(Vec<Part>),
    /// The thing named holds a new one, so named, by a strong.
    Mint(Mint),
    /// Writes a strong to the thing so named, or removes it; when that write ends, ms after it.
    Strong(String, bool, Option<u64>),
    /// A role, ending so many ms after, with or without may-grant.
    Grant(Grantee, Role, bool),
    Revoke(Grantee),
    Lower(Grantee, Role),
    Keep(RetentionEntry),
    Purge(String),
    PurgeAspect,
    /// In one request, the write so named and the register whole of the thing so named.
    PurgeBoth(String, String),
    Destroy,
    /// Undoes the write so named, itself called so.
    Undo(String, Option<String>),
    Snapshot,
    /// Signs a snapshot of one copy that is no one's write: of this writer, or of the write so
    /// named, doing what `part` does; `among`: with all else its writer holds.
    FalseCopy { of: Of, part: Part, among: bool },
    /// Signs a second commit on the counters of the write so named, doing what `part` does.
    Repeat(String, Part),
    /// Signs a vouch against the last revoke, or against the write so named, for the write so named.
    Vouch(String, Option<String>),
    /// Its node is opened again.
    Restart,
    /// Its lists hold at most so many bytes.
    Room(usize),
    Wait(u64),
    Ahead(u64),
    Apart,
    Meet,
}

#[derive(Clone, Debug)]
struct Mint {
    name: String,
    /// The thing whose actor is its mint admin; `None`: the node root of the node minting it.
    admin: Option<String>,
    actor: bool,
}

/// Whose write a false copy claims to be.
#[derive(Clone, Debug)]
enum Of {
    Writer(Who),
    Write(String),
}

#[derive(Clone, Debug)]
struct Part {
    on: Option<String>,
    aspect: &'static str,
    name: Option<String>,
    /// A strong in it is to the thing `to`.
    op: PathOp,
    to: Option<String>,
    /// What it says of itself; `None`: as the thing's setting does.
    expires: Option<Option<u64>>,
    on_replace: Option<bool>,
    purge_by: Option<PurgeBy>,
    /// The fire it is a version of.
    replaces: Option<String>,
    bytes: Bytes,
    /// A copy of it is made as its aspect's schema has it (`copy_of`), else as the value alone says.
    typed: bool,
}

/// How a part's bytes read here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bytes {
    Good,
    /// Of a later build: it waits until a build that reads it opens the node.
    Unread,
    /// Of no build: bad input.
    Bad,
}

/// Stands in a written value for the thing its part names (`Part::to`).
const NOBODY: Tid = Tid::from_bytes([0xff; 24]);

/// `v` with its strongs to `NOBODY` to `t`.
fn linked(v: Value, t: Tid) -> Value {
    let on = |v| linked(v, t);
    match v {
        Value::Strong(x) if x == NOBODY => Value::Strong(t),
        Value::List(x) => Value::List(x.into_iter().map(on).collect()),
        Value::Set(x) => Value::Set(x.into_iter().map(on).collect()),
        Value::Map(x) => Value::Map(x.into_iter().map(|(k, v)| (on(k), on(v))).collect()),
        Value::Enum(c, x) => Value::Enum(c, x.map(|x| Box::new(on(*x)))),
        v => v,
    }
}

/// Time passes.
pub fn wait(ms: u64) -> Step {
    A.step(What::Wait(ms))
}

/// `who` is offline: it gives nothing and takes nothing until `meet`.
pub fn apart(who: Who) -> Step {
    who.step(What::Apart)
}

/// Everyone is online again, and has every commit.
pub fn meet() -> Step {
    A.step(What::Meet)
}

/// The write `part` makes of nothing, under dots of `src` from counter `lo` stamped `ts`, and the counter
/// after its last.
fn copy_of(part: &Part, src: osis_crdt::Source, ts: osis_base::Ts, lo: u64) -> (osis_crdt::Fragment, u64) {
    let empty = osis_crdt::Fragment::default();
    let mut b = osis_crdt::DeltaBuilder::new(&empty, osis_crdt::Writer::new(ts, src, lo));
    match TEST.get().view(part.aspect).filter(|_| part.typed) {
        Some(v) => b.apply(&part.op, &v).unwrap(),
        None => b.apply(&part.op, &osis_crdt::AnyView).unwrap(),
    }
    let (f, range) = b.finish().unwrap();
    (f, range.hi)
}

const PAGES: usize = 48;

/// Page `i` of a book filled with `v`: long, and like no other, so that the book is cut in pieces.
fn page(v: &str, i: usize) -> String {
    let mut x = i as u64 + 1;
    let fill = (0..4096).map(|_| {
        x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        // of few letters: the search for erased bytes tries what looks random as a key
        char::from(b'a' + (x >> 61) as u8)
    });
    format!("{v} ").chars().chain(fill).collect()
}

/// What fills an aspect of its own accord, told from what a step writes.
const FILLER: char = '~';

fn filler(i: usize) -> String {
    format!("{FILLER}{i:03}{}", "f".repeat(240))
}

fn key(k: &str) -> PathSeg {
    PathSeg::Key(s(k))
}

impl Who {
    fn step(self, what: What) -> Step {
        Step { by: self, what, on: THING.into(), setting: None, holds_targets: false, anyway: false, at_once: false, unlinked: false }
    }

    fn write(self, aspect: &'static str, name: Option<&str>, path: Vec<PathSeg>, op: Op) -> Step {
        self.step(What::Write(vec![Part { on: None, aspect, name: name.map(Into::into), op: PathOp { path, op }, to: None, expires: None, on_replace: None, purge_by: None, replaces: None, bytes: Bytes::Good, typed: false }]))
    }

    /// Sets the register: each value replaces the one before.
    pub fn sets(self, v: &str) -> Step {
        self.write(REGISTER, Some(v), vec![], Op::Set(s(v)))
    }

    /// Sets the ephemeral register.
    pub fn shows(self, v: &str) -> Step {
        self.write(STATUS, Some(v), vec![], Op::Set(s(v)))
    }

    /// Adds `v` to the ephemeral list.
    pub fn logs(self, v: &str) -> Step {
        self.write(STREAM, Some(v), vec![], Op::Insert { at: 0, items: vec![s(v)] })
    }

    /// Sets the aspect only an admin may write.
    pub fn posts(self, v: &str) -> Step {
        self.write(NOTICE, Some(v), vec![], Op::Set(s(v)))
    }

    /// Adds `v` to the set.
    pub fn adds(self, v: &str) -> Step {
        self.write(TAG_SET, Some(v), vec![], Op::Add(s(v)))
    }

    /// Removes `v` from the set.
    pub fn drops(self, v: &str) -> Step {
        self.write(TAG_SET, None, vec![], Op::Remove(s(v)))
    }

    /// Puts an entry `k`, named `v`, in the map of items.
    pub fn puts(self, k: &str, v: &str) -> Step {
        self.write(ITEMS, Some(v), vec![key(k)], Op::Set(item(v, 1)))
    }

    /// Writes inside entry `k` of the map of items, whoever put it.
    pub fn counts(self, k: &str, n: i64) -> Step {
        self.write(ITEMS, None, vec![key(k), PathSeg::Field(1)], Op::Set(Value::Int(n)))
    }

    /// Removes entry `k` of the map of items.
    pub fn takes_out(self, k: &str) -> Step {
        self.write(ITEMS, None, vec![], Op::Remove(s(k)))
    }

    /// Puts `v` in the list at `at`.
    pub fn inserts(self, at: usize, v: &str) -> Step {
        self.write(LINES, Some(v), vec![], Op::Insert { at, items: vec![s(v)] })
    }

    /// Writes `v` in place of what element `at` of the list says, whoever put it there.
    pub fn rewrites(self, at: usize, v: &str) -> Step {
        self.write(LINES, Some(v), vec![PathSeg::Index(at)], Op::Set(s(v)))
    }

    /// Takes element `at` out of the list.
    pub fn strikes(self, at: usize) -> Step {
        self.write(LINES, None, vec![], Op::Delete { at, len: 1 })
    }

    /// Sets the book, replacing it whole: entries enough for several blobs, `v` in each.
    pub fn fills(self, v: &str) -> Step {
        let entries = (0..PAGES).map(|i| (s(&format!("page {i}")), s(&page(v, i))));
        self.write(BOOK, Some(v), vec![], Op::Set(Value::Map(entries.collect())))
    }

    /// Sets the file: a value of many chunks, `v` in each.
    pub fn attaches(self, v: &str) -> Step {
        let bytes = (0..PAGES).flat_map(|i| page(v, i).into_bytes()).collect();
        self.write(FILE, Some(v), vec![], Op::Set(Value::Bytes(bytes)))
    }

    /// Puts entries enough in the map of items, the set and the list for each to be held in pages.
    pub fn stuffs(self) -> Step {
        let all = 0..14;
        let items = all.clone().map(|i| self.write(ITEMS, None, vec![key(&format!("{FILLER}{i}"))], Op::Set(item(&filler(i), 1))));
        let tags = all.clone().map(|i| self.write(TAG_SET, None, vec![], Op::Add(s(&filler(i)))));
        let lines = self.write(LINES, None, vec![], Op::Insert { at: 0, items: all.clone().map(|i| s(&filler(i))).collect() });
        items.chain(tags).chain([lines]).reduce(Step::with).unwrap()
    }

    /// Writes page `i` of the book.
    pub fn writes_page(self, i: usize, v: &str) -> Step {
        self.write(BOOK, Some(v), vec![key(&format!("page {i}"))], Op::Set(s(&format!("{v} "))))
    }

    /// Types `v` into the text at `at`.
    pub fn types(self, at: usize, v: &str) -> Step {
        self.write(WORDS, Some(v), vec![], Op::Insert { at, items: vec![s(v)] })
    }

    /// Deletes `len` characters of the text at `at`.
    pub fn deletes(self, at: usize, len: usize) -> Step {
        self.write(WORDS, None, vec![], Op::Delete { at, len })
    }

    /// Puts a strong to thing `t` under `k` in the map of links.
    pub fn links(self, k: &str, t: &str) -> Step {
        self.linking(LINKS, vec![key(k)], Value::Strong(NOBODY), t)
    }

    /// The same inside the map at `k` there (`maps`).
    pub fn links_inside(self, k: &str, t: &str) -> Step {
        self.linking(LINKS, vec![key(k), key("to")], Value::Strong(NOBODY), t)
    }

    /// The same in a large value: a member, which goes in chunks whole.
    pub fn links_in_a_large_value(self, k: &str, t: &str) -> Step {
        self.linking(LINKS, vec![key(k)], Value::Set([Value::List(vec![Value::Bytes(page("", 1).into_bytes().repeat(40)), Value::Strong(NOBODY)])].into()), t)
    }

    /// Sets the ephemeral register to a strong to thing `t`.
    pub fn shows_link(self, t: &str) -> Step {
        self.linking(STATUS, vec![], Value::Strong(NOBODY), t)
    }

    /// Fires the signal with a strong to thing `t`.
    pub fn calls(self, t: &str) -> Step {
        self.linking(SIGNAL, vec![], Value::Strong(NOBODY), t)
    }

    /// Puts a map under `k` in the map of links.
    pub fn maps(self, k: &str) -> Step {
        self.write(LINKS, None, vec![key(k)], Op::Set(Value::Map([(s("as"), s("a map"))].into())))
    }

    /// Takes out what `k` has in the map of links.
    pub fn unlinks(self, k: &str) -> Step {
        self.write(LINKS, None, vec![], Op::Remove(s(k)))
    }

    fn linking(self, aspect: &'static str, path: Vec<PathSeg>, v: Value, t: &str) -> Step {
        let mut x = self.write(aspect, None, path, Op::Set(v));
        x.says_each(|p| p.to = Some(t.into()));
        x
    }

    /// This writer's clock runs `ms` ahead of the others' from now on.
    pub fn ahead(self, ms: u64) -> Step {
        self.step(What::Ahead(ms))
    }

    /// Fires the signal.
    pub fn fires(self, v: &str) -> Step {
        self.write(SIGNAL, Some(v), vec![], Op::Set(s(v)))
    }

    /// Makes a thing named `t` with `THING` as its admin, held by it (`on`: by another) by a strong.
    pub fn mints(self, t: &str) -> Step {
        self.step(What::Mint(Mint { name: t.into(), admin: Some(THING.into()), actor: false }))
    }

    /// The same, granting each writer there itself, so that one commit of one actor may write on both.
    pub fn mints_shared(self, t: &str) -> Vec<Step> {
        let on = |x: Step| x.on(t);
        vec![self.mints(t).its_writers_alone(), on(self.grants(THING, Role::Read)), on(self.grants(B, Role::Write)), on(self.grants(C, Role::Write))]
    }

    /// Holds `t` by a strong from `THING` (`on`: from another).
    pub fn holds(self, t: &str) -> Step {
        self.step(What::Strong(t.into(), true, None))
    }

    /// Takes that strong away.
    pub fn lets_go_of(self, t: &str) -> Step {
        self.step(What::Strong(t.into(), false, None))
    }

    pub fn grants(self, to: impl Into<Grantee>, role: Role) -> Step {
        self.step(What::Grant(to.into(), role, false))
    }

    /// Takes `who`'s role away, keeping what this writer has seen of its writes.
    pub fn revokes(self, who: impl Into<Grantee>) -> Step {
        self.step(What::Revoke(who.into()))
    }

    /// Lowers `who` to `role`, as `revokes`.
    pub fn lowers(self, who: impl Into<Grantee>, role: Role) -> Step {
        self.step(What::Lower(who.into(), role))
    }

    /// Sets the thing's history: every aspect's replaced writes are kept for `ms` (`u64::MAX`: for good,
    /// 0: not at all).
    pub fn keeps(self, ms: u64) -> Step {
        let history = match ms {
            0 => None,
            u64::MAX => Some(History::Forever),
            _ => Some(History::AfterReplaced(ms)),
        };
        self.step(What::Keep(RetentionEntry { history, ..Default::default() }))
    }

    /// Sets the thing to have each write expire `ms` after it is made.
    pub fn ends_writes_after(self, ms: u64) -> Step {
        self.step(What::Keep(RetentionEntry { history: Some(History::Forever), expires: Some(ms), ..Default::default() }))
    }

    /// Sets the thing to purge what is replaced.
    pub fn keeps_nothing_replaced(self) -> Step {
        self.step(What::Keep(RetentionEntry::PURGE_ON_REPLACE))
    }

    /// Purges the write of `v`, the request on `THING` (`on`: on another).
    pub fn purges(self, v: &str) -> Step {
        self.step(What::Purge(v.into()))
    }

    /// Purges the register whole.
    pub fn purges_the_register(self) -> Step {
        self.step(What::PurgeAspect)
    }

    /// Purges the write of `v`, and thing `t`'s register whole, in one request.
    pub fn purges_with_the_register_of(self, v: &str, t: &str) -> Step {
        self.step(What::PurgeBoth(v.into(), t.into()))
    }

    /// Destroys thing `t`.
    pub fn destroys(self, t: &str) -> Step {
        let mut x = self.step(What::Destroy);
        x.on = t.into();
        x
    }

    /// Undoes the commit that wrote `v`.
    pub fn undoes(self, v: &str) -> Step {
        self.step(What::Undo(v.into(), None))
    }

    /// Compacts: a snapshot of each aspect of the thing holding content, and an admin of its setting.
    pub fn snapshots(self) -> Step {
        self.step(What::Snapshot)
    }

    /// Signs a snapshot whose copy of the write of `v` does what `what` does instead.
    pub fn misquotes(self, v: &str, what: Step) -> Step {
        self.step(What::FalseCopy { of: Of::Write(v.into()), part: what.only(), among: false })
    }

    /// The same in a snapshot true of all else.
    pub fn misquotes_among(self, v: &str, what: Step) -> Step {
        self.step(What::FalseCopy { of: Of::Write(v.into()), part: what.only(), among: true })
    }

    /// Signs a snapshot carrying `what` as a write of its writer, who never made it.
    pub fn invents(self, what: Step) -> Step {
        self.step(What::FalseCopy { of: Of::Writer(what.by), part: what.only(), among: false })
    }

    /// Signs a vouch saying this writer had the write of `v` before the last revoke.
    pub fn vouches_for(self, v: &str) -> Step {
        self.step(What::Vouch(v.into(), None))
    }

    /// The same against the commit that wrote `of`, no revoke.
    pub fn vouches_for_beside(self, v: &str, of: &str) -> Step {
        self.step(What::Vouch(v.into(), Some(of.into())))
    }

    /// This writer's node is opened again.
    pub fn restarts(self) -> Step {
        self.step(What::Restart)
    }

    /// What this writer's revokes list is at most `bytes` long.
    pub fn lists_at_most(self, bytes: usize) -> Step {
        self.step(What::Room(bytes))
    }

    /// Signs `what` on the counters its own write of `v` took.
    pub fn repeats(self, v: &str, what: Step) -> Step {
        self.step(What::Repeat(v.into(), what.only()))
    }
}

impl Step {
    /// The one write of this step.
    fn only(self) -> Part {
        let What::Write(mut parts) = self.what else { panic!("only a write is forged") };
        assert_eq!(parts.len(), 1, "a forged commit holds one write");
        parts.remove(0)
    }

    /// Its first write is in a form only a later build reads.
    pub fn unread(self) -> Step {
        self.in_bytes(Bytes::Unread)
    }

    /// Its first write is bytes that no build reads.
    pub fn garbled(self) -> Step {
        self.in_bytes(Bytes::Bad)
    }

    fn in_bytes(mut self, b: Bytes) -> Step {
        let What::Write(parts) = &mut self.what else { panic!("only a write has bytes") };
        parts[0].bytes = b;
        self
    }

    /// Signed and sent by a hostile node, whatever its writer may do.
    pub fn anyway(mut self) -> Step {
        self.anyway = true;
        self
    }

    /// In the same millisecond as the step before.
    pub fn at_once(mut self) -> Step {
        self.at_once = true;
        self
    }

    /// Not told to be the same writer's as its other writes (spec/commits.md §3 Commit form).
    pub fn unlinked(mut self) -> Step {
        self.unlinked = true;
        self
    }

    /// Other steps undo or purge it by this name: one that writes no value, or an undo.
    pub fn named(mut self, name: &str) -> Step {
        match &mut self.what {
            What::Write(parts) if parts[0].name.is_none() => parts[0].name = Some(name.into()),
            What::Undo(_, called) => *called = Some(name.into()),
            x => panic!("{x:?} has a name"),
        }
        self
    }

    /// On thing `t`, not `THING`.
    pub fn on(mut self, t: &str) -> Step {
        self.on = t.into();
        self
    }

    /// The writes of `other` in the same commit, or its setting; what each says of itself stays its own.
    pub fn with(mut self, other: Step) -> Step {
        if let What::Keep(entry) = other.what {
            self.setting = Some(entry);
            return self;
        }
        let (What::Write(mine), What::Write(more)) = (&mut self.what, other.what) else { panic!("only writes share a commit") };
        mine.extend(more.into_iter().map(|p| Part { on: p.on.or(Some(other.on.clone())), ..p }));
        self
    }

    /// Every write of it so far says `f` of itself.
    fn says(mut self, f: impl Fn(&mut Part)) -> Step {
        self.says_each(f);
        self
    }

    fn says_each(&mut self, f: impl Fn(&mut Part)) {
        let What::Write(parts) = &mut self.what else { panic!("only a write says so of itself") };
        parts.iter_mut().for_each(f);
    }

    fn minted(mut self, f: impl Fn(&mut Mint)) -> Step {
        let What::Mint(m) = &mut self.what else { panic!("only a minting says so of itself") };
        f(m);
        self
    }

    /// Minted as an actor.
    pub fn an_actor(self) -> Step {
        self.minted(|m| m.actor = true)
    }

    /// Minted with thing `t` as its admin.
    pub fn under(self, t: &str) -> Step {
        self.minted(|m| m.admin = Some(t.into()))
    }

    /// Minted with its writer alone as its admin.
    pub fn its_writers_alone(self) -> Step {
        self.minted(|m| m.admin = None)
    }

    /// Whom it grants may grant.
    pub fn who_may_grant(mut self) -> Step {
        let What::Grant(.., may) = &mut self.what else { panic!("only a grant says so") };
        *may = true;
        self
    }

    /// The setting has history hold what it references.
    pub fn holding_targets(mut self) -> Step {
        self.holds_targets = true;
        self
    }

    /// Expires `ms` after it is made.
    pub fn expiring(mut self, ms: u64) -> Step {
        if let What::Strong(.., ends) = &mut self.what {
            *ends = Some(ms);
            return self;
        }
        self.says(|p| p.expires = Some(Some(ms)))
    }

    /// Never expires, whatever the setting says.
    pub fn lasting(self) -> Step {
        self.says(|p| p.expires = Some(None))
    }

    /// Purged once it is replaced, whatever the setting says.
    pub fn purged_on_replace(self) -> Step {
        self.says(|p| p.on_replace = Some(true))
    }

    /// A version of the fire of `v`, read in its place.
    pub fn in_place_of(self, v: &str) -> Step {
        self.says(|p| p.replaces = Some(v.into()))
    }

    pub fn purgeable_by(self, who: PurgeBy) -> Step {
        self.says(|p| p.purge_by = Some(who))
    }
}

/// A commit as its writer made it.
#[derive(Clone)]
struct Made {
    pack: Package,
    /// What came to be held of actors beside it.
    records: Vec<osis_commit::Record>,
    by: Who,
    at: Time,
}

/// The header of `p`, its lists in it.
fn header(p: &Package) -> std::sync::Arc<osis_commit::Header> {
    osis_commit::CommitBlob::decode(&p.bytes).unwrap().header.into()
}

/// A written value: the commit and the aspect.
#[derive(Clone)]
struct Named {
    commit: CommitId,
    on: (Tid, Ak),
    /// When it is gone by its own expiry.
    expires: Option<Time>,
    /// Purged once it is replaced.
    on_replace: bool,
    /// The commits purging it.
    purges: Vec<CommitId>,
}

impl Named {
    /// The value's bytes as a store holds them.
    fn bytes(&self, v: &str) -> Vec<u8> {
        if [BOOK, FILE].contains(&self.on.1.as_str()) { format!("{v} ").into_bytes() } else { osis_base::encode(&s(v)) }
    }
}

/// A history played: its commits in the order made, and what the harness knows of them.
pub struct Played {
    made: Vec<Made>,
    things: BTreeMap<String, Tid>,
    /// The actor of each thing that has one.
    actors: BTreeMap<String, ActorId>,
    people: BTreeMap<Who, ActorId>,
    values: BTreeMap<String, Named>,
    /// The commits undoing another: what one writes back is a write of its own.
    undos: BTreeSet<CommitId>,
    /// The last revoke's commit.
    revoke: Option<CommitId>,
    now: Time,
    /// The commits with a part no build reads.
    garbled: BTreeSet<CommitId>,
    /// A reader of the thing, holding what it held before the history.
    reader: std::cell::RefCell<Peer>,
    /// `A`'s own node at the end.
    writer: std::cell::RefCell<Option<Peer>>,
    /// The steps refused where the history allowed it (`play_allowing`).
    pub refused: Vec<String>,
}

impl Played {
    fn grantee(&self, h: &Grantee) -> ActorId {
        match h {
            Grantee::Writer(w) => self.people[w],
            Grantee::Thing(t) => self.actors[t],
        }
    }

    /// What its writer came to hold of actors beside commit `c`.
    fn records_beside(&self, c: &CommitId) -> &[osis_commit::Record] {
        self.made.iter().find(|x| x.pack.id == *c).map_or(&[], |x| &x.records)
    }

    /// How many of its commits write aspect `a`, and who made each.
    pub fn writers_of(&self, a: &str) -> Vec<Who> {
        let on = |x: &&Made| osis_commit::CommitBlob::decode(&x.pack.bytes).unwrap().header.aspects.iter().any(|w| w.ak == ak(a));
        self.made.iter().filter(on).map(|x| x.by).collect()
    }

    /// Whether some value of it is of several blobs.
    pub fn paged(&self) -> bool {
        self.made.iter().any(|x| !x.pack.blobs.is_empty())
    }
}

struct Stage {
    lp: Nodes,
    /// The thing and its actor.
    thing: (Tid, ActorId),
}

/// The three writers and the reader before any history.
fn stage() -> (Stage, Peer) {
    let (mut lp, thing) = osis_base::copying::cached("history's stage", staged, |(lp, t)| (lp.copy(), *t));
    let reader = lp.peers.pop().unwrap();
    (Stage { lp, thing }, reader)
}

fn staged() -> (Nodes, (Tid, ActorId)) {
    let mut lp = Nodes::with(4, 1, small_leaves());
    let people: Vec<ActorId> = lp.peers.iter().map(|p| p.engine.node_actor()).collect();
    let a = &mut lp.peers[0].engine;
    let mut m = Mutation::new();
    let t = a.new_thing(&mut m, people[0]);
    a.commit(m).unwrap();
    for (w, role) in [(1, Role::Write), (2, Role::Write), (3, Role::Read)] {
        a.grant(&t, people[w], &grant(role)).unwrap();
    }
    let (f, _) = a.make_actor(&t).unwrap();
    let link = a.locator(&t, Vec::new()).unwrap();
    let record = osis_commit::Record::Actor(a.core.actor(&f).unwrap().clone());
    let before = on(&mut lp.peers[0], &t);
    for p in &mut lp.peers[1..] {
        p.engine.hold(Strong(t)).unwrap();
        let n = p.engine.root();
        p.engine.follow_locator(&link, n).unwrap();
        for pack in &before {
            p.receive(pack).unwrap();
        }
        take(p, &record);
        assert!(p.engine.closure_holds(&t), "everyone holds the thing");
    }
    for p in &mut lp.peers {
        // no pass is under way: what each owes of keys it writes at once
        p.engine.passes_in_flight(&BTreeSet::new()).unwrap();
    }
    lp.advance(1_000);
    (lp, (t, f))
}

/// Plays a history; a step refused or writing nothing fails the test.
pub fn play(steps: &[Step]) -> Played {
    let p = play_allowing(steps);
    assert!(p.refused.is_empty(), "refused: {:#?}", p.refused);
    p
}

/// `play`, naming the steps refused (`Played::refused`) instead of failing.
pub fn play_allowing(steps: &[Step]) -> Played {
    let mut run = Run::new();
    for (i, x) in steps.iter().enumerate() {
        // a step on a write that was refused is refused with it
        if let What::Purge(v) | What::Undo(v, _) = &x.what
            && !run.p.values.contains_key(v)
        {
            assert!(!run.p.refused.is_empty(), "nothing wrote {v:?}");
            run.p.refused.push(format!("{x:?}: its write was refused"));
            continue;
        }
        match run.act(x) {
            Ok(wrote) => assert!(wrote, "{x:?}: wrote nothing"),
            Err(e) => run.p.refused.push(format!("{x:?}: {e}")),
        }
        run.spread();
        if steps.get(i + 1).is_none_or(|x| !x.at_once) {
            run.lp.advance(1_000);
        }
    }
    assert!(run.apart.is_empty(), "the history ends with {:?} apart", run.apart);
    run.p.now = run.lp.peers[0].engine.wall();
    *run.p.writer.borrow_mut() = Some(run.lp.peers.swap_remove(0));
    run.p
}

struct Run {
    lp: Nodes,
    p: Played,
    /// Every commit noted, or held before the history.
    seen: BTreeSet<CommitId>,
    /// The same of actors' records, and those no commit was made beside yet.
    seen_records: BTreeSet<osis_commit::RecordId>,
    records: Vec<Vec<osis_commit::Record>>,
    /// The commits of `Played::made` each writer was given, by index.
    given: Vec<BTreeSet<usize>>,
    /// What each writer follows of what fell (`node::missing`).
    fell: Vec<node::Fell>,
    apart: BTreeSet<Who>,
    /// Whoever lacks several commits is given the latest first.
    latest_first: bool,
    /// The commits signed past the writer's rules and not spread yet, as sent, with who signed each: its own node may hold none
    /// of it.
    forged: BTreeMap<CommitId, (usize, Package)>,
}

impl Run {
    /// The three writers before any step.
    fn new() -> Run {
        let (Stage { lp, thing }, reader) = stage();
        // what `check` looks through at `A`'s node
        node::record(&lp.peers[0]);
        let people = [A, B, C].into_iter().zip(&lp.peers).map(|(w, p)| (w, p.engine.node_actor())).collect();
        let seen = lp.peers.iter().flat_map(|p| p.engine.commit_ids()).collect();
        Run {
            seen,
            seen_records: lp.peers.iter().flat_map(|p| p.engine.actor_records()).collect(),
            records: vec![Vec::new(); lp.peers.len()],
            given: vec![BTreeSet::new(); lp.peers.len()],
            fell: lp.peers.iter().map(|p| p.engine.fell_feed()).collect(),
            apart: BTreeSet::new(),
            latest_first: false,
            forged: BTreeMap::new(),
            lp,
            p: Played { made: Vec::new(), things: [(THING.to_string(), thing.0)].into(), actors: [(THING.to_string(), thing.1)].into(), people, values: BTreeMap::new(), undos: BTreeSet::new(), revoke: None, now: T0, garbled: BTreeSet::new(), reader: reader.into(), writer: None.into(), refused: Vec::new() },
        }
    }

    /// Does one step; whether it did anything.
    fn act(&mut self, x: &Step) -> Result<bool, Error> {
        let i = x.by as usize;
        let t = *self.p.things.get(&x.on).unwrap_or_else(|| panic!("no thing {:?}", x.on));
        let e = &mut self.lp.peers[i].engine;
        let now = e.wall();
        Ok(match &x.what {
            What::Mint(Mint { name, admin, actor }) => {
                let rec = e.thing_record(admin.as_ref().map_or(e.node_actor(), |a| self.p.actors[a]), None);
                let made = rec.tid();
                // held first: whoever may write there need not be whom it is made as
                let mut m = Mutation::new();
                m.op(t, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(made)) })?;
                self.p.things.insert(name.clone(), made);
                e.commit(m)?;
                let mut m = Mutation::new();
                m.create(rec);
                let wrote = e.commit(m)?.is_some();
                if *actor {
                    self.p.actors.insert(name.clone(), e.make_actor(&made)?.0);
                }
                wrote
            }
            What::Strong(to, on, ends) => {
                let to = Value::Strong(self.p.things[to]);
                let mut m = Mutation::new();
                m.op(t, &ct::HOLDS, PathOp { path: vec![], op: if *on { Op::Add(to) } else { Op::Remove(to) } })?;
                if let Some(ms) = ends {
                    m.expires(t, &ct::HOLDS, Time(now.0 + ms))?;
                }
                e.commit(m)?.is_some()
            }
            What::Write(parts) if parts.iter().any(|p| p.bytes != Bytes::Good) => {
                // no build here writes it: built by hand, in a session of its own, apart from the engine's
                let ts = self.stamp(i);
                let form = osis_commit::Form::Session([self.p.made.len() as u8; 16]);
                let mut cb = osis_commit::CommitBuilder::new(osis_commit::Kind::Content, ts, form);
                for p in parts {
                    let mut w = self.hand_write(&cb, x.by, t, p, form.own_source(self.p.people[&x.by], CommitId([0; 32])), 1);
                    w.expires = p.expires.flatten().map(|ms| now.0 + ms);
                    w.purge_by = p.purge_by.unwrap_or(PurgeBy::Writer);
                    let mark = s(p.name.as_deref().unwrap_or_default());
                    match p.bytes {
                        Bytes::Good => {}
                        // the encoding of a later build (99)
                        Bytes::Unread => w.delta = osis_base::encode(&Value::List(vec![Value::Bytes(vec![0; 16]), Value::List(vec![]), Value::List(vec![]), Value::List(vec![Value::Int(99), mark])])),
                        Bytes::Bad => w.delta = osis_base::encode(&Value::List(vec![mark])),
                    }
                    cb.aspects.push(w);
                }
                let pack = alone(&sign(&mut self.lp.peers[i], cb));
                let commit = pack.id;
                for p in parts {
                    let named = Named { commit, on: (t, ak(p.aspect)), expires: p.expires.flatten().map(|ms| Time(now.0 + ms)), on_replace: false, purges: Vec::new() };
                    self.p.values.extend(p.name.clone().map(|n| (n, named)));
                }
                self.p.garbled.extend(parts.iter().any(|p| p.bytes == Bytes::Bad).then_some(commit));
                self.send(i, pack)?
            }
            What::Write(parts) => {
                let mut m = Mutation::new();
                let mut names = Vec::new();
                for p in parts {
                    let (t, a) = (p.on.as_ref().map_or(t, |n| self.p.things[n]), ak(p.aspect));
                    let mut op = p.op.clone();
                    if let Some(to) = p.to.as_ref().map(|to| self.p.things[to]) {
                        op.path.iter_mut().for_each(|s| if let PathSeg::Key(k) = s { *k = linked(k.clone(), to) });
                        op.op = match op.op {
                            Op::Set(v) => Op::Set(linked(v, to)),
                            Op::Replace(v) => Op::Replace(linked(v, to)),
                            Op::Remove(v) => Op::Remove(linked(v, to)),
                            Op::Put(v) => Op::Put(linked(v, to)),
                            op => op,
                        };
                    }
                    match TYPED.into_iter().find(|k| k.name() == a) {
                        Some(k) => m.op(t, k, op)?,
                        None => m.op(t, &a, op)?,
                    };
                    if let Some(ms) = p.expires {
                        m.expires(t, &a, ms.map(|ms| Time(now.0 + ms)))?;
                    }
                    if let Some(on) = p.on_replace {
                        m.purge_on_replace(t, &a, on)?;
                    }
                    if let Some(by) = p.purge_by {
                        m.purge_by(t, &a, by)?;
                    }
                    if let Some(of) = &p.replaces {
                        m.replaces(t, &a, self.p.values[of].commit)?;
                    }
                    names.extend(p.name.clone().map(|n| (n, (t, a))));
                }
                if let Some(entry) = x.setting {
                    m.set(t, &ct::RETENTION, &RetentionSetting { default: Some(entry), history_holds_targets: x.holds_targets, ..Default::default() })?;
                }
                if x.unlinked {
                    m.commit_form();
                }
                let made = if x.anyway {
                    e.commit_hostile(m)?
                } else {
                    e.write(m)?.map(|w| w.id)
                };
                let Some(commit) = made else { return Ok(false) };
                let forged = e.take_forged(&commit);
                let h = e.header(&commit).unwrap_or_else(|| header(forged.as_ref().unwrap()));
                assert!(h.ephemeral.is_none() || e.holds_memory(&commit), "its own node takes it as from a peer");
                self.forged.extend(forged.map(|p| (commit, (i, p))));
                for (n, on) in names {
                    // (a part that changes nothing is not written)
                    let Some(a) = h.aspect_index(&on.0, on.1.as_str()).map(|ai| &h.aspects[ai]) else { continue };
                    let was = self.p.values.insert(n.clone(), Named { commit, on, expires: a.expires.map(Time), on_replace: a.purge_on_replace, purges: Vec::new() });
                    assert!(was.is_none(), "{n:?} names two writes");
                }
                true
            }
            What::Grant(to, role, may_grant) => {
                let g = ct::Grant { may_grant: *may_grant, ..grant(*role) };
                !e.grant(&t, self.p.grantee(to), &g)?.commits.is_empty()
            }
            What::Revoke(who) => {
                let done = e.lower(&t, &Lowering { actor: self.p.grantee(who), new: None, retain: None })?.commits;
                self.p.revoke = done.iter().copied().find(|c| e.header(c).is_some_and(|h| h.list.is_some())).or(self.p.revoke);
                !done.is_empty()
            }
            What::Lower(who, role) => !e.lower(&t, &Lowering { actor: self.p.grantee(who), new: Some(grant(*role)), retain: None })?.commits.is_empty(),
            What::Keep(entry) => {
                let mut m = Mutation::new();
                m.set(t, &ct::RETENTION, &RetentionSetting { default: Some(*entry), history_holds_targets: x.holds_targets, ..Default::default() })?;
                if x.anyway {
                    let made = e.commit_hostile(m)?;
                    self.forged.extend(made.and_then(|c| Some((c, (i, e.take_forged(&c)?)))));
                    return Ok(made.is_some());
                }
                e.commit(m)?.is_some()
            }
            What::Purge(v) => {
                let n = self.p.values[v].clone();
                let mut m = Mutation::new();
                m.purge_commit(n.commit, n.on.0, n.on.1);
                self.purge(i, m, x.anyway, true, |name, _| name == v)?
            }
            What::PurgeAspect => {
                let mut m = Mutation::new();
                m.purge(PurgeItem::Aspect { tid: t, ak: ak(REGISTER) });
                self.purge(i, m, x.anyway, false, |_, n| n.on == (t, ak(REGISTER)))?
            }
            What::PurgeBoth(v, on) => {
                let (n, whole) = (self.p.values[v].clone(), (self.p.things[on], ak(REGISTER)));
                let mut m = Mutation::new();
                m.purge_commit(n.commit, n.on.0, n.on.1);
                m.purge(PurgeItem::Aspect { tid: whole.0, ak: whole.1.clone() });
                self.purge(i, m, x.anyway, false, |name, x| name == v || x.on == whole)?
            }
            What::Destroy => {
                let mut m = Mutation::new();
                m.purge(PurgeItem::Aspect { tid: t, ak: ct::CREATED.name() });
                self.purge(i, m, x.anyway, false, |_, n| n.on.0 == t)?
            }
            What::Undo(v, called) => {
                let of = self.p.values[v].clone();
                let undo = e.revert(&of.commit)?;
                if let (Some(n), Some(commit)) = (called, undo) {
                    self.p.values.insert(n.clone(), Named { commit, on: of.on, expires: None, on_replace: false, purges: Vec::new() });
                }
                self.p.undos.extend(undo);
                undo.is_some()
            }
            What::Snapshot => {
                let admin = e.grants(&t).get(&self.p.people[&x.by]).is_some_and(|g| g.role == Role::Admin);
                let on: Vec<Ak> = e.all_aspects()?.into_iter().filter(|(x, a)| *x == t && (a.as_str().starts_with("t:") && !a.signal() || admin && *a == ct::RETENTION.name())).map(|x| x.1).collect();
                let mut any = false;
                for a in on {
                    any |= e.snapshot(&t, &a)?.is_some();
                }
                any
            }
            What::FalseCopy { of, part, among } => {
                let a = ak(part.aspect);
                let (src, ts, lo) = match of {
                    Of::Write(v) => self.write_of(v, &a),
                    Of::Writer(w) => (session_of(&self.lp.peers[*w as usize]).own_source(self.p.people[w], CommitId([0; 32])), self.stamp(i), 1 << 40),
                };
                let (copy, hi) = copy_of(part, src.clone(), ts, lo);
                let mut reaches = osis_crdt::Frontiers::default();
                reaches.insert(&src, hi - 1);
                let now = self.stamp(i);
                let honest = among.then(|| {
                    let mut p = self.lp.peers[i].copy().unwrap();
                    let c = p.engine.snapshot(&t, &a).unwrap().unwrap();
                    snapshot_in(&p.engine.package(&c).unwrap().unwrap())
                });
                let snap = match honest {
                    Some(mut x) => {
                        let own: Vec<_> = x.fragment.writes().into_iter().filter(|(d, at)| d.src == src && *at == Some(ts)).map(|x| x.0).collect();
                        x.fragment.remove_writes(&|d| own.contains(d));
                        x.fragment.join(copy);
                        x.frontiers.insert(&src, hi - 1);
                        x
                    }
                    None => osis_crdt::Snapshot { absorbed: Default::default(), facts: Default::default(), nonce: [7; 16], fragment: copy, frontiers: reaches },
                };
                let pack = forge_snapshot(&mut self.lp.peers[i], t, &a, now, &snap);
                self.send(i, pack)?
            }
            What::Repeat(v, part) => {
                let (src, _, lo) = self.write_of(v, &ak(part.aspect));
                let h = self.lp.peers[i].engine.header(&self.p.values[v].commit).unwrap();
                let mut cb = osis_commit::CommitBuilder::new(osis_commit::Kind::Content, self.stamp(i), h.form);
                let w = self.hand_write(&cb, x.by, t, part, src, lo);
                cb.aspects.push(w);
                let pack = alone(&sign(&mut self.lp.peers[i], cb));
                self.send(i, pack)?
            }
            What::Vouch(v, of) => {
                let against = of.as_ref().map_or_else(|| self.p.revoke.expect("a revoke"), |v| self.p.values[v].commit);
                let made = e.sign_words(&t, &[self.p.values[v].commit], &[against])?;
                self.forged.extend(made.and_then(|c| Some((c, (i, e.take_forged(&c)?)))));
                made.is_some()
            }
            What::Restart => {
                self.lp.peers[i].restart(self.p.made.len() as u64)?;
                self.fell[i] = self.lp.peers[i].engine.fell_feed();
                true
            }
            What::Room(bytes) => {
                e.core.faults.list_bound = Some(*bytes);
                true
            }
            What::Wait(ms) => {
                self.lp.advance(*ms);
                for p in &mut self.lp.peers {
                    p.tick()?;
                }
                true
            }
            What::Ahead(ms) => {
                self.lp.peers[i].clock.advance(*ms);
                true
            }
            What::Apart => self.apart.insert(x.by),
            What::Meet => {
                let any = !self.apart.is_empty();
                self.apart.clear();
                any
            }
        })
    }

    /// `part` on `t` as a delta of `by`'s hand-built commit `cb`, under dots of `src` from counter `lo`.
    fn hand_write(&self, cb: &osis_commit::CommitBuilder, by: Who, t: Tid, part: &Part, src: osis_crdt::Source, lo: u64) -> osis_commit::AspectWrite {
        let (fragment, hi) = copy_of(part, src, cb.ts, lo);
        let delta = osis_crdt::encode_delta(&osis_crdt::Delta { nonce: [7; 16], fragment }, &osis_commit::writer_ctx(cb.form, cb.kind, cb.ts, self.p.people[&by], lo, hi), None).unwrap();
        let mut w = osis_commit::AspectWrite::new(t, ak(part.aspect), lo, hi, delta);
        w.purge_by = PurgeBy::Writer;
        w
    }

    /// Whose dots the write of `v` on `a` took, when, and from which counter.
    fn write_of(&self, v: &str, a: &Ak) -> (osis_crdt::Source, osis_base::Ts, u64) {
        let n = &self.p.values[v];
        let h = self.lp.peers.iter().find_map(|p| p.engine.header(&n.commit)).unwrap();
        let x = h.aspects.iter().find(|x| x.ak == *a).expect("a false copy is on the aspect of the write");
        (h.form.own_source(h.author(), n.commit), h.ts, x.lo)
    }

    /// The stamp of a commit writer `i` hand-builds now.
    fn stamp(&self, i: usize) -> osis_base::Ts {
        osis_base::Ts::make(self.lp.peers[i].engine.wall(), 0).unwrap()
    }

    /// Writer `i` takes the commit it hand-built as if it had made it.
    fn send(&mut self, i: usize, pack: Package) -> Result<bool, Error> {
        self.lp.peers[i].receive(&pack)?;
        self.forged.insert(pack.id, (i, pack));
        Ok(true)
    }

    /// Writer `i` commits purge `m`; the values that `named` picks are noted as purged by it: those held there, or the
    /// `one` it names by its commit.
    fn purge(&mut self, i: usize, m: Mutation, anyway: bool, one: bool, named: impl Fn(&str, &Named) -> bool) -> Result<bool, Error> {
        let p = &mut self.lp.peers[i];
        let Some(c) = (if anyway { p.engine.commit_hostile(m)? } else { p.engine.commit(m)? }) else { return Ok(false) };
        // one it had no role to make asks for nothing
        for (name, n) in self.p.values.iter_mut().filter(|_| !anyway) {
            // a write named by its commit is known though that is forgotten, or the request is refused
            if named(name, n) && (p.engine.header(&n.commit).is_some() || one) {
                n.purges.push(c);
            }
        }
        Ok(true)
    }

    /// Notes what was just written, and gives every writer not apart what the others not apart
    /// have, what came to be missing again, until nothing new is written on the way.
    fn spread(&mut self) {
        loop {
            for (i, who) in [A, B, C].into_iter().enumerate() {
                let p = &mut self.lp.peers[i];
                let forged: Vec<CommitId> = self.forged.iter().filter(|x| x.1.0 == i).map(|x| *x.0).collect();
                let on = |p: &Peer, c: &CommitId| p.engine.header(c).unwrap_or_else(|| header(&self.forged[c].1));
                let mut new: Vec<_> = node::held(p).into_iter().chain(forged).filter(|c| self.seen.insert(*c)).map(|c| (on(p, &c).ts, c)).collect();
                new.sort();
                for r in p.engine.actor_records().into_iter().filter(|r| self.seen_records.insert(*r)) {
                    self.records[i].extend(p.engine.record(&r).unwrap());
                }
                for (_, c) in new {
                    let h = on(p, &c);
                    // what a node writes to itself alone reaches no one
                    if h.aspects.iter().all(|a| a.tid == p.engine.root() && !ct::is_role_aspect(a.ak.as_str())) {
                        continue;
                    }
                    self.given[i].insert(self.p.made.len());
                    let pack = self.forged.get(&c).map(|x| x.1.clone()).unwrap_or_else(|| node::package(p, &c).unwrap());
                    self.p.made.push(Made { pack, records: std::mem::take(&mut self.records[i]), by: who, at: p.engine.wall() });
                }
            }
            let mut moved = false;
            for (i, _) in [A, B, C].into_iter().enumerate().filter(|(_, w)| !self.apart.contains(w)) {
                let mut all: Vec<(usize, &Made)> = self.p.made.iter().enumerate().filter(|(_, x)| !self.apart.contains(&x.by)).collect();
                if self.latest_first {
                    all.reverse();
                }
                for (n, x) in all {
                    if self.given[i].insert(n) {
                        node::take(&mut self.lp.peers[i], &x.pack).unwrap();
                        x.records.iter().for_each(|r| _ = take(&mut self.lp.peers[i], r));
                        moved = true;
                    }
                }
                let have: Vec<Package> = self.p.made.iter().filter(|x| !self.apart.contains(&x.by)).map(|x| x.pack.clone()).collect();
                let lacks = node::missing(&mut self.lp.peers[i], &have, &mut self.fell[i]);
                for x in have.iter().filter(|x| lacks.contains(&x.id)) {
                    node::take(&mut self.lp.peers[i], x).unwrap();
                }
            }
            if !moved {
                self.lp.peers.iter_mut().for_each(node::compact);
                return;
            }
        }
    }
}
