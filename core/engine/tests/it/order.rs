#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! `held_set_decides` (spec/overview.md Determinism: what a node shows is a function of
//! the commits it holds, never of the order they came in). One generator (`generate`) plays
//! random histories over three writers: content writes on every encoding (typed and untyped,
//! inside map entries, struct fields and nested texts), grants, lowerings with frontiers before,
//! inside and after the lowered writes (some linked), self-removals, compactions, things minted
//! with other things as admin or by their record alone, flow grants and removals, undo, expiry, history settings
//! of every option set, late and fallen, messages, signals, purges by name, wide and by author,
//! commits on several things, hostile commits and bad parts, partial syncs. Each feature draws
//! from its own stream; the seed picks an emphasis (`Emphasis`). Each held set goes to fresh
//! nodes in the orders of one config (`ORDERS`: as made, reversed, as fetched, shuffles, late
//! parts, part at an earlier clock; `Size` scales the counts, the exhaustive size tries every
//! order of short histories), some multi-part commits given in part for good by seed (`withhold`). Each node is judged by
//! `node_checks` against the node holding the same commits and keeping every body, and against
//! held-model (`held.rs`), the engine-independent reference; also reopened after every ingest
//! (`reopens_alike`) and, for parts away, given only what its snapshots leave uncovered
//! (`covered_away`). Every node takes the walk's side in each admin dispute it detected before
//! every judgment, after every ingest included (`disputes::walk_sides`): a default side is first
//! received, so it may rightly differ by arrival order (spec/validity.md §1: alike under the
//! same trust set). Seeds run on a
//! thread per core. The scripted tests below are minimal reproducers, checked in named orders.

use crate::common;
use common::*;
use osis_base::testenv::{Permit, caught, par_map, pooled_map, threads};
use osis_base::{Ak, CommitId, Role, Tid, Value, Time};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_engine::Mutation;
use osis_engine::local_peer::{LocalPeer, Package, Peer};
use osis_engine::LoweringScope;
use osis_schema::{History, Codec, PurgeBy};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

const HOUR: u64 = 3_600_000;

#[derive(Clone)]
pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n.max(1)
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize]
    }
}

/// One step of a history. Thing indexes are taken modulo the things made so far (0 is G, owned
/// by peer 0), so any subsequence of a history is a history (shrinking drops steps).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    /// A content write (`op` picks the aspect and shape) by `by` on thing `t`.
    Write { by: usize, t: usize, op: u8, k: u8, v: u8 },
    /// `Write` plus a write of `t:rec.0` under default purge-by in the same commit: two bodies
    /// when `op` has a keep bound (`generate`'s parts group draws it under purge on replace).
    Mixed { by: usize, t: usize, op: u8, k: u8, v: u8 },
    /// `holder`'s grant on `t` set to `role` (a grant, re-grant or lowering without frontier).
    SetGrant { by: usize, t: usize, holder: usize, role: Option<Role> },
    /// `by` grants `holder` `role` on `t` with an `until` (`ms` after the author's clock) and an
    /// the may-grant flag: a bare grant write like `SetGrant`, or with `flow` through `Engine::grant` (its
    /// authority checks, secrets, boxes, rotations). Scripted only (`random_step` never draws
    /// it): a refusal panics. A may-grant grant needs the flow, which first gives G (derived epochs
    /// in the setup) random epochs, about 12 KB.
    Grant { by: usize, t: usize, holder: usize, role: Role, until: Option<u64>, may_grant: bool, flow: bool },
    /// An explicit lowering (removal, or to read) with a frontier as of one of the holder's
    /// writes (`at`: 0 before all of them, backdated; the last: now).
    Lower { by: usize, t: usize, holder: usize, at: u8, to_read: bool },
    /// `by` removes its own grant on `t`.
    Leave { by: usize, t: usize },
    /// A compaction snapshot of one aspect (`op` as in `Write`).
    Compact { by: usize, t: usize, op: u8 },
    /// A compaction snapshot of `holds.0` (`settled`): the strongs bringing things into the node
    /// closure, which no op writes.
    CompactHolds { by: usize, t: usize },
    /// A new thing whose mint admin is thing `admin`, with a write in its creation commit or not.
    New { by: usize, admin: usize, write: bool },
    /// `by` puts entry `k` (a struct, or a text when `text`) on `t`, sends that commit to
    /// `other` alone, `other` writes inside the entry and, when `compact`, compacts the aspect:
    /// another's write nested under a creation that may be invalid; `also`: the put's commit
    /// writes the register too (two parts, one may arrive late).
    Nested { by: usize, other: usize, t: usize, k: u8, text: bool, compact: bool, also: bool },
    /// `by` undoes one of its last commits.
    Undo { by: usize, back: u8 },
    /// A permanent delta (spec/history.md §8) of `by` on `t`'s register.
    Message { by: usize, t: usize, v: u8 },
    /// A write of the signal `t:sig~0` (spec/history.md §7 Signals): kept for good, or half an
    /// hour after it is written, by `v`.
    Signal { by: usize, t: usize, v: u8 },
    /// `Purge`, by name only: none when `of` has no such commit.
    PurgeNamed { by: usize, t: usize, of: usize, back: u8, v: u8 },
    /// `by` purges `t`'s register, with a write there: one of `of`'s last commits by name, or (no
    /// such commit) the whole aspect.
    Purge { by: usize, t: usize, of: usize, back: u8, v: u8 },
    /// `by` purges `t`'s register by author: `of`'s deltas (spec/history.md §8 Purge), as the API does:
    /// no write on the register, a `purge.0` one.
    PurgeAuthor { by: usize, t: usize, of: usize },
    /// Every commit `from` holds to `to`.
    Sync { from: usize, to: usize },
    /// One of `from`'s last commits to `to`.
    Send { from: usize, to: usize, back: u8 },
    /// Time passes (`who`: one peer's clock, else every one).
    Advance { who: Option<usize>, ms: u64 },
    /// Every peer takes the walk's side in each admin dispute it detected (`disputes::walk_sides`),
    /// as every judged node does: `settled`'s compactions are then made under the judged nodes'
    /// trust set (spec/overview.md Determinism: reads are a function of the data and the
    /// trust set).
    WalkSides,
    /// No commit: the commits made so far are a held set of their own (`held_sets`), a node that
    /// synced here and heard nothing after. `generate` puts one after an emphasis's start, so
    /// what the start reaches is judged whatever later steps do to it.
    HeldHere,
    /// The step, its author and thing first pointed at what it can write at play time (`aim`),
    /// so that most drawn steps make a commit.
    Aim(Box<Step>),
    /// The step by a writer predating the undo expiry rule (spec/history.md §14: an undo writing
    /// back an expiring value expires no later): played with `skip_writer_rules`.
    Old(Box<Step>),
    /// `Write` with the aspect's schema, its sequence offsets fitted to the writer's view
    /// (`fit`). `Write` is untyped: it cannot write sequences or counters and its puts hold a
    /// map encoding beside a field write's struct encoding (a `Slots` position).
    Typed { by: usize, t: usize, op: u8, k: u8, v: u8 },
    /// `Nested` with the schema's struct encoding (`Nested { text: true }` is typed too: an
    /// untyped sequence op is refused).
    NestedItem { by: usize, other: usize, t: usize, k: u8, compact: bool, also: bool },
    /// A commit past the writer's rules (`Engine::commit_hostile`), `how` % 4: a content write on
    /// `a` (for odd `v` acting for `b`); one on each of `a` and `b`; one role commit setting another
    /// peer's grant on both; `by` raising its own grant on `a`. The author is told of a thing it does
    /// not know first, so it may hold no path to it.
    Forged { by: usize, a: usize, b: usize, how: u8, op: u8, k: u8, v: u8 },
    /// A commit past the writer's rules with a part that hashes right and is bad by itself, `how` % 2:
    /// a content write on `a` and `b`, `b`'s part not decoding; a grant write on both, `b`'s not
    /// decoding.
    BadPart { by: usize, a: usize, b: usize, how: u8 },
    /// `Lower` to no role with a frontier padded past `CHUNK_THRESHOLD`, linked.
    BigLower { by: usize, t: usize, holder: usize },
    // for the judgment vectors and scripted examples (`generate` draws `NewTop`, `Setting`,
    // `PurgeSet`, `Two` and `TwoGrants` too):
    /// A new thing whose mint admin is peer `by` itself: no grant of G reaches it.
    NewTop { by: usize },
    /// A bare grant write past the writer's rules (`Engine::commit_hostile`):
    /// `holder`'s grant on `t` set to `role` with the may-grant flag or not, or removed.
    Hostile { by: usize, t: usize, holder: usize, role: Option<Role>, may_grant: bool },
    /// A `keys.0` keyset field of `t` (1 `write`, 2 `admin`) written to none, unchecked.
    HostileKeys { by: usize, t: usize, field: u64 },
    /// A register write on `t`, unchecked.
    HostileWrite { by: usize, t: usize, v: u8 },
    /// A `retention^.0` setting on `t` (spec/history.md §3 The setting): by `rule % 4`, nothing
    /// kept, `op`'s aspect keeping `keep_of(op)`'s history, no history by default, or every aspect
    /// keeping `keep_of(op)`'s; `rule & 4`: past the writer's check, so a non-admin's when not aimed.
    Setting { by: usize, t: usize, op: u8, rule: u8 },
    /// `op`'s write past the writer's check, purgeable by any writer (or the default, `fits`).
    PurgeSet { by: usize, t: usize, op: u8, v: u8, fits: bool },
    /// One content commit of a register write on each of things `a` and `b`, unchecked.
    Two { by: usize, a: usize, b: usize, v: u8 },
    /// `Two` on three things.
    Three { by: usize, a: usize, b: usize, c: usize, v: u8 },
    /// One role commit setting `holder`'s grant on both things `a` and `b`, unchecked.
    TwoGrants { by: usize, a: usize, b: usize, holder: usize, role: Role },
    /// `by` puts `item("v1", 1)` at key `k` of `t:map.0`, sends that commit to `other` alone,
    /// which sets the entry's field 1 to 7 and compacts. `Nested` writes untyped, so its entries
    /// hold a map encoding where a field write holds a struct's.
    NestedTyped { by: usize, other: usize, t: usize, k: u8 },
    /// `by` sets field 1 of entry `k` of `t:map.0` to `v`.
    TypedField { by: usize, t: usize, k: u8, v: u8 },
    /// Removals on a new thing of `by`'s own, `other` writing there (`generate` ends every history
    /// with it): `by` adds tags, inserts list elements and text and delivers that to `other`;
    /// `by` deletes the first list element and chars; `other`, later and without the delete,
    /// writes into that element (a write above its reset, hidden) and removes a present tag; `by`
    /// undoes its delete (the chars undeleted, the element's value inserted again).
    Removals { by: usize, other: usize, v: u8 },
    /// A write with a paged delta (spec/crdt.md §8).
    Paged { by: usize, t: usize },
    /// A write of a large atomic value (spec/data-model.md §6).
    Large { by: usize, t: usize },
    /// A removal of `holder` on `t` with its frontier as of now, padded past `CHUNK_THRESHOLD`
    /// with things nobody holds, so it goes by link.
    LinkedLower { by: usize, t: usize, holder: usize },
    // record-only things and the flows (`random_step` never draws these):
    /// `by` makes a thing by its record alone, whose mint admin is itself, or thing `admin` (needing
    /// write on it), with a write on it: a thing whose epochs derive from its mint admin, whose
    /// record grant no entry holds.
    RecordOnly { by: usize, admin: Option<usize> },
    /// `by` grants `holder` (a peer, or 3: G) `role` on `t` through `Engine::grant`: a target
    /// with derived epochs is given random ones first.
    GrantFlow { by: usize, t: usize, holder: usize, role: Role },
    /// `by` removes `holder`'s grant (a peer, or 3: G) on `t`, or lowers it to write, through
    /// `Engine::lower`: a mint admin's record grant included (a removal of no entry,
    /// spec/permissions.md §2.1).
    RemoveFlow { by: usize, t: usize, holder: usize, lower: bool },
}

const OPS: u8 = 37;
/// The ops random histories draw; the rest only hand-written histories use.
const DRAWN: u8 = 32;

fn aspect_of(op: u8) -> Ak {
    ak(match op % OPS {
        0 => "t:reg.0",
        1 | 2 => "t:tags.0",
        3..=5 => "t:map.0",
        6 | 7 => "t:book.0",
        8 | 9 => "t:docs.0",
        10 | 11 => "t:text.0",
        12 => "t:brief.0",
        13 => "t:count.0",
        14 => "t:list.0",
        15 => "t:rec.0",
        // with a keep bound (when replaced counts only there): registers, a map under purge on replace
        // (bodies drop as they die), a kept set, kept writes into a map (nested, removals), a
        // kept text, a kept text in a map entry
        16 => "t:kept.0",
        17 | 18 => "t:gone.0",
        19 | 20 => "t:gonemap.0",
        21 => "t:keptset.0",
        22 | 25 => "t:map.0",
        23 | 24 => "t:text.0",
        // expiring twins (`expiry_of`) of a register set, a map put and a text insert
        27 => "t:reg.0",
        28 => "t:map.0",
        29 => "t:text.0",
        // a list insert with history kept until an absolute time (`base_setting`), a register
        // purged on replace
        30 => "t:list.0",
        31 => "t:gone.0",
        // an expiring list element, another's write in it, its removal
        32..=34 => "t:listtext.0",
        // a kept map of strings (an entry's creation and value under one stamp), put and removed
        35 | 36 => "t:keptmap.0",
        _ => "t:docs.0",
    })
}

/// What a thing's setting keeps of `op`'s aspect when the op is about history: kept 30 min
/// after replaced, or purge on replace (`Step::Setting`, `base_setting`).
fn keep_of(op: u8) -> Option<History> {
    match op % OPS {
        16 | 21..=26 | 30 | 35 | 36 => Some(History::Keep { until: None, after: Some(HOUR / 2) }),
        17..=20 | 31 => Some(History::PurgeOnReplace),
        _ => None,
    }
}

/// Who may purge `op`'s writes when not the default: any writer on the purge-on-replace aspects.
fn by_of(op: u8) -> Option<PurgeBy> {
    matches!(op % OPS, 17..=20 | 31).then_some(PurgeBy::Writer)
}

/// The setting a thing the harness makes as its admin starts with (spec/history.md §3 The
/// setting): the kept aspects, the map and the text 30 min after replaced, the gone ones purged on
/// replace, the list until half an hour after `now` (a bound passing while held), messages for
/// good, the signal for good or 30 min after each fire (`odd`).
fn base_setting(now: Time, odd: bool) -> osis_schema::core_types::RetentionSetting {
    let d = History::Keep { until: None, after: Some(HOUR / 2) };
    let until = History::Keep { until: Some(now.0 + HOUR / 2), after: None };
    let on = |a: &str, h: History| (ak(a), osis_schema::core_types::RetentionEntry { history: Some(h), ..Default::default() });
    [on("t:kept.0", d), on("t:keptset.0", d), on("t:keptmap.0", d), on("t:map.0", d), on("t:text.0", d), on("t:gone.0", History::PurgeOnReplace), on("t:gonemap.0", History::PurgeOnReplace), on("t:list.0", until), on(msg().as_str(), History::FOREVER), on(sig().as_str(), if odd { d } else { History::FOREVER })].into_iter().collect()
}

/// The aspect `Step::Message` writes: kept for good by `base_setting` (a permanent delta).
fn msg() -> Ak {
    ak("t:msg.0")
}

/// The signal `Step::Signal` writes.
fn sig() -> Ak {
    ak("t:sig~0")
}

/// The aspect a purge of `commit` on `t` names: its signal or message write if it has one on
/// `t`, else `t:reg.0` (a register write).
fn purged_ak(e: &osis_engine::Engine, commit: &CommitId, t: Tid) -> Ak {
    let on = |x: &Ak| e.header(commit).is_some_and(|h| h.aspects.iter().any(|a| a.tid == t && a.ak == *x));
    if on(&sig()) {
        sig()
    } else if on(&msg()) {
        msg()
    } else {
        ak("t:reg.0")
    }
}

/// The expiry of `op`'s writes after their commit's wall time, if any (spec/crdt.md §4.7): a
/// second (a peer's own clock steps pass it) or half an hour (a global advance does). With
/// `k` 2 the commit also writes `t:rec.0`, expiring with it (one expiry per commit): two
/// parts, so split delivery makes one a late part, maybe arriving after T.
fn expiry_of(op: u8, v: u8) -> Option<u64> {
    matches!(op % OPS, 27..=29 | 32).then_some(if v.is_multiple_of(2) { 1_000 } else { HOUR / 2 })
}

/// The op of a `Write`: k and v from small domains, so writers collide.
fn content_op(op: u8, k: u8, v: u8) -> (Ak, PathOp) {
    let key = |k: u8| PathSeg::Key(s(&format!("k{}", k % 3)));
    let val = format!("v{v}");
    let at = (v % 3) as usize;
    let po = match op % OPS {
        0 => PathOp { path: vec![], op: Op::Set(s(&val)) },
        1 => PathOp { path: vec![], op: Op::Add(s(&format!("t{}", v % 4))) },
        2 => PathOp { path: vec![], op: Op::Remove(s(&format!("t{}", v % 4))) },
        3 => PathOp { path: vec![key(k)], op: Op::Set(item(&val, v as i64)) },
        // a write inside an entry, maybe another writer's
        4 => PathOp { path: vec![key(k), PathSeg::Field(1)], op: Op::Set(Value::Int(v as i64)) },
        5 => PathOp { path: vec![], op: Op::Remove(s(&format!("k{}", k % 3))) },
        6 => PathOp { path: vec![PathSeg::Field(0), key(k)], op: Op::Set(s(&val)) },
        7 => PathOp { path: vec![PathSeg::Field(1)], op: Op::Set(s(&val)) },
        // a text inside a map entry
        8 => PathOp { path: vec![key(k)], op: Op::Insert { at: 0, items: vec![s(&val)] } },
        9 => PathOp { path: vec![key(k)], op: Op::Delete { at, len: 1 } },
        10 => PathOp { path: vec![], op: Op::Insert { at, items: vec![s(&val)] } },
        11 => PathOp { path: vec![], op: Op::Delete { at, len: 2 } },
        12 => PathOp { path: vec![], op: Op::Set(s(&val)) },
        13 => PathOp { path: vec![], op: Op::Inc(Value::Int(1 + v as i64)) },
        14 => PathOp { path: vec![], op: Op::Insert { at, items: vec![s(&val)] } },
        15 => PathOp { path: vec![PathSeg::Field(0)], op: Op::Set(s(&val)) },
        19 => PathOp { path: vec![key(k)], op: Op::Set(s(&val)) },
        20 => PathOp { path: vec![], op: Op::Remove(s(&format!("k{}", k % 3))) },
        21 if v.is_multiple_of(2) => PathOp { path: vec![], op: Op::Add(s(&format!("t{}", k % 3))) },
        21 => PathOp { path: vec![], op: Op::Remove(s(&format!("t{}", k % 3))) },
        22 => PathOp { path: vec![key(k), PathSeg::Field(1)], op: Op::Set(Value::Int(v as i64)) },
        // kept twins of text inserts and deletes, map removals, text in a map entry
        23..=26 => return content_op([10, 11, 5, 8][(op % OPS - 23) as usize], k, v),
        27..=29 => return content_op([0, 3, 10][(op % OPS - 27) as usize], k, v),
        30 => return content_op(14, k, v),
        32 => PathOp { path: vec![], op: Op::Insert { at, items: vec![s(&val)] } },
        33 => PathOp { path: vec![PathSeg::Index(0)], op: Op::Set(s(&val)) },
        34 => PathOp { path: vec![], op: Op::Delete { at, len: 1 } },
        35 => PathOp { path: vec![key(k)], op: Op::Set(s(&val)) },
        36 => PathOp { path: vec![], op: Op::Remove(s(&format!("k{}", k % 3))) },
        _ => PathOp { path: vec![], op: Op::Set(s(&val)) },
    };
    (aspect_of(op), po)
}

/// The ops an untyped `Write` can write: no sequences, counters or removals.
const UNTYPED: [u8; 14] = [0, 1, 3, 4, 6, 7, 15, 16, 17, 18, 19, 22, 27, 28];

/// The schema's key of `op`'s aspect.
fn key_of(op: u8) -> &'static osis_schema::Aspect<Value> {
    match aspect_of(op).as_str() {
        "t:reg.0" => &REG,
        "t:tags.0" => &TAGS,
        "t:map.0" => &MAP,
        "t:book.0" => &BOOK,
        "t:docs.0" => &DOCS,
        "t:text.0" => &TEXT,
        "t:brief.0" => &BRIEF,
        "t:count.0" => &COUNT,
        "t:list.0" => &LIST,
        "t:listtext.0" => &LISTTEXT,
        "t:rec.0" => &REC,
        "t:kept.0" => &KEPT,
        "t:gone.0" => &GONE,
        "t:gonemap.0" => &GONEMAP,
        "t:keptset.0" => &KEPTSET,
        "t:keptmap.0" => &KEPTMAP,
        a => panic!("no key for {a}"),
    }
}

/// `po` made to fit `by`'s view of the aspect: sequence offsets within it (a delete of an empty
/// sequence inserts), a write inside an absent map entry the whole entry.
fn fit(e: &mut osis_engine::Engine, t: Tid, a: &Ak, mut po: PathOp) -> PathOp {
    let top = e.get(&t, a).ok().flatten();
    let mut at = top.as_ref();
    let mut entry = true;
    for seg in &po.path {
        let k = match seg {
            PathSeg::Key(k) => k.clone(),
            PathSeg::Field(i) => Value::Int(*i as i64),
            _ => return po,
        };
        at = match at {
            Some(Value::Map(m)) => m.get(&k),
            _ => None,
        };
        entry &= at.is_some() || matches!(seg, PathSeg::Field(_));
    }
    let len = match at {
        Some(Value::Str(x)) => x.chars().count(),
        Some(Value::List(x)) => x.len(),
        _ => 0,
    };
    match &mut po.op {
        Op::Insert { at, .. } => *at = (*at).min(len),
        Op::Delete { .. } if len == 0 => po.op = Op::Insert { at: 0, items: vec![s("x")] },
        Op::Delete { at, len: n } => {
            *at = (*at).min(len - 1);
            *n = (*n).min(len - *at);
        }
        Op::Set(_) if a.as_str() == "t:map.0" && po.path.len() == 2 && !entry => {
            po.path.truncate(1);
            po.op = Op::Set(item("whole", 1));
        }
        _ => {}
    }
    po
}

/// Points an aimed step's author and things at ones that can write it as far as that peer can
/// tell, `t` choosing among them, and whether it found one: a step none can write stays as it is
/// (and is refused by construction).
fn aim(st: &Step, lp: &mut LocalPeer, things: &[Tid], ids: &[Tid], own: &[Vec<CommitId>]) -> (Step, bool) {
    use Step::*;
    // the first of the authors from `by` on with such a thing, and which of its things
    let pick = |lp: &LocalPeer, by: usize, t: usize, ok: &dyn Fn(&LocalPeer, usize, &Tid) -> bool| -> Option<(usize, usize)> {
        (0..3).map(|i| (by + i) % 3).find_map(|b| {
            let c: Vec<usize> = (0..things.len()).filter(|i| ok(lp, b, &things[*i])).collect();
            (!c.is_empty()).then(|| (b, c[t % c.len()]))
        })
    };
    // what each peer holds, for a compaction
    let holding: Vec<BTreeSet<(Tid, Ak)>> = if matches!(st, Compact { .. }) { lp.peers.iter_mut().map(|p| p.engine.all_aspects().unwrap().into_iter().collect()).collect() } else { Vec::new() };
    // for an undo, the first author from `by` on with an own commit its revert writes, held to
    // the author's roles (`check_revertible_as`) and in an `Undo`'s reach (`back` is a `u8`), and
    // the indexes in `own` of those, oldest first
    let undoable: Option<(usize, Vec<usize>)> = match st {
        Undo { by, .. } => (0..3).map(|i| (by + i) % 3).find_map(|b| {
            let e = &mut lp.peers[b].engine;
            let me = e.tid();
            let c: Vec<usize> = own[b].iter().enumerate().filter(|(i, id)| own[b].len() - i <= 256 && e.check_revertible_as(**id, me).is_ok_and(|w| w)).map(|(i, _)| i).collect();
            (!c.is_empty()).then_some((b, c))
        }),
        _ => None,
    };
    // each author's role on each thing it knows
    let roles: Vec<std::collections::BTreeMap<Tid, Option<Role>>> = lp.peers.iter_mut().take(3).map(|p| {
        let known: Vec<Tid> = things.iter().copied().filter(|t| p.engine.knows(t)).collect();
        known.into_iter().map(|t| (t, p.engine.role_on(&t).unwrap())).collect()
    }).collect();
    let want = |r: Role| { let roles = &roles; move |_: &LocalPeer, by: usize, t: &Tid| roles[by].get(t).is_some_and(|x| *x >= Some(r)) };
    let lp = &*lp;
    let write = want(Role::Write);
    let admin = want(Role::Admin);
    let aimed = match st.clone() {
        Write { by, t, op, k, v } => pick(lp, by, t, &write).map(|(by, t)| Write { by, t, op, k, v }),
        Typed { by, t, op, k, v } => pick(lp, by, t, &write).map(|(by, t)| Typed { by, t, op, k, v }),
        SetGrant { by, t, holder, role } => {
            let held = |lp: &LocalPeer, b: usize, x: &Tid| admin(lp, b, x) && (role.is_some() || lp.peers[b].engine.roster(x).contains_key(&ids[holder]));
            pick(lp, by, t, &held).map(|(by, t)| SetGrant { by, t, holder, role })
        }
        Lower { by, t, holder, at, to_read } => {
            let above = |lp: &LocalPeer, b: usize, x: &Tid| admin(lp, b, x) && lp.peers[b].engine.roster(x).get(&ids[holder]).is_some_and(|e| !to_read || e.role > Role::Read);
            pick(lp, by, t, &above).map(|(by, t)| Lower { by, t, holder, at, to_read })
        }
        Leave { by, t } => pick(lp, by, t, &|lp, b, x| lp.peers[b].engine.roster(x).contains_key(&ids[b])).map(|(by, t)| Leave { by, t }),
        Setting { by, t, op, rule } => pick(lp, by, t, &admin).map(|(by, t)| Setting { by, t, op, rule }),
        PurgeSet { by, t, op, v, fits } => pick(lp, by, t, &write).map(|(by, t)| PurgeSet { by, t, op, v, fits }),
        Compact { by, t, op } => {
            // an op of an aspect the author holds
            let holds = |lp: &LocalPeer, b: usize, x: &Tid| write(lp, b, x) && holding[b].contains(&(*x, aspect_of(op)));
            pick(lp, by, t, &holds).map(|(by, t)| Compact { by, t, op })
        }
        // only an actor is a mint admin (spec/permissions.md §1.3 Mint admin)
        New { by, admin, write: w } => pick(lp, by, admin, &|lp, b, x| write(lp, b, x) && lp.peers[b].engine.is_actor(x)).map(|(by, admin)| New { by, admin, write: w }),
        Nested { by, other, t, k, text, compact, also } => pick(lp, by, t, &|lp, b, x| write(lp, b, x) && write(lp, other, x)).filter(|x| x.0 != other).map(|(by, t)| Nested { by, other, t, k, text, compact, also }),
        NestedItem { by, other, t, k, compact, also } => pick(lp, by, t, &|lp, b, x| write(lp, b, x) && write(lp, other, x)).filter(|x| x.0 != other).map(|(by, t)| NestedItem { by, other, t, k, compact, also }),
        Message { by, t, v } => pick(lp, by, t, &write).map(|(by, t)| Message { by, t, v }),
        Signal { by, t, v } => pick(lp, by, t, &write).map(|(by, t)| Signal { by, t, v }),
        PurgeNamed { by, t, of, back, v } => pick(lp, by, t, &write).filter(|x| x.0 == by).map(|(by, t)| PurgeNamed { by, t, of, back, v }),
        Purge { by, t, of, back, v } => pick(lp, by, t, &write).filter(|x| x.0 == by).map(|(by, t)| Purge { by, t, of, back, v }),
        PurgeAuthor { by, t, of } => pick(lp, by, t, &write).filter(|x| x.0 == by).map(|(by, t)| PurgeAuthor { by, t, of }),
        RecordOnly { by, admin: Some(t) } => pick(lp, by, t, &write).map(|(by, t)| RecordOnly { by, admin: Some(t) }),
        GrantFlow { by, t, holder, role } => pick(lp, by, t, &admin).map(|(by, t)| GrantFlow { by, t, holder, role }),
        RemoveFlow { by, t, holder, lower } => {
            let h = if holder < 3 { ids[holder] } else { things[0] };
            let held = |lp: &LocalPeer, b: usize, x: &Tid| admin(lp, b, x) && lp.peers[b].engine.roster(x).get(&h).is_some_and(|e| !lower || e.role > Role::Write);
            pick(lp, by, t, &held).map(|(by, t)| RemoveFlow { by, t, holder, lower })
        }
        // one of the last of them
        Undo { back, .. } => undoable.map(|(by, c)| Undo { by, back: (own[by].len() - 1 - c[c.len() - 1 - back as usize % c.len()]) as u8 }),
        _ => None,
    };
    match aimed {
        Some(x) => (x, true),
        None => (st.clone(), false),
    }
}

fn random_step(rng: &mut Rng) -> Step {
    let by = rng.below(3) as usize;
    let t = rng.below(8) as usize;
    let aim = |x: Step| Step::Aim(Box::new(x));
    match rng.below(45) {
        0..=7 => aim(Step::Typed { by, t, op: rng.below(DRAWN as u64) as u8, k: rng.below(3) as u8, v: rng.below(10) as u8 }),
        8..=10 => aim(Step::Write { by, t, op: rng.pick(&UNTYPED), k: rng.below(3) as u8, v: rng.below(10) as u8 }),
        39 | 40 => {
            let other = (by + 1 + rng.below(2) as usize) % 3;
            aim(Step::NestedItem { by, other, t, k: rng.below(3) as u8, compact: rng.below(3) != 0, also: rng.below(2) == 0 })
        }
        41..=43 => Step::Forged { by, a: t, b: rng.below(8) as usize, how: rng.below(4) as u8, op: rng.below(DRAWN as u64) as u8, k: rng.below(3) as u8, v: rng.below(10) as u8 },
        44 => Step::NewTop { by },
        11..=13 => aim(Step::SetGrant { by: rng.pick(&[0, 0, 2]), t, holder: rng.pick(&[1, 2]), role: rng.pick(&[None, Some(Role::Read), Some(Role::Write), Some(Role::Write), Some(Role::Admin)]) }),
        14..=17 => aim(Step::Lower { by: rng.pick(&[0, 0, 2]), t, holder: rng.pick(&[1, 2]), at: rng.below(6) as u8, to_read: rng.below(3) == 0 }),
        18 => aim(Step::Leave { by: rng.pick(&[1, 2]), t }),
        19..=21 => aim(Step::Compact { by, t, op: rng.below(DRAWN as u64) as u8 }),
        22 | 23 => aim(Step::New { by: rng.pick(&[0, 0, 2]), admin: t, write: rng.below(2) == 0 }),
        24..=27 => {
            let other = (by + 1 + rng.below(2) as usize) % 3;
            // one draw: `compact` as before `also` (x % 6 % 3 == x % 3)
            let (k, text, c) = (rng.below(3) as u8, rng.below(2) == 0, rng.below(6));
            aim(Step::Nested { by, other, t, k, text, compact: c % 3 != 0, also: c >= 3 })
        }
        28 => aim(Step::Undo { by, back: rng.below(3) as u8 }),
        29..=31 => {
            let from = rng.below(3) as usize;
            Step::Sync { from, to: (from + 1 + rng.below(2) as usize) % 3 }
        }
        32..=35 => {
            let from = rng.below(3) as usize;
            Step::Send { from, to: (from + 1 + rng.below(2) as usize) % 3, back: rng.below(3) as u8 }
        }
        36 => Step::Advance { who: None, ms: HOUR + rng.below(HOUR) },
        _ => Step::Advance { who: Some(rng.below(3) as usize), ms: 1 + rng.below(2_000) },
    }
}

/// Puts `po` on `op`'s aspect of `t`, typed (fitted to the author's view) or not.
fn op_on(m: &mut Mutation, e: &mut osis_engine::Engine, t: Tid, op: u8, po: PathOp, typed: bool) {
    if typed {
        let po = fit(e, t, &aspect_of(op), po);
        m.op(t, key_of(op), po).unwrap();
    } else {
        m.op(t, &aspect_of(op), po).unwrap();
    }
}

/// `op`'s write on `t` (`Write`), with its purge-by, expiry and second aspect.
fn write_op(m: &mut Mutation, e: &mut osis_engine::Engine, t: Tid, op: u8, k: u8, v: u8, typed: bool) {
    let a = aspect_of(op);
    if let Some(r) = by_of(op) {
        m.purge_by(t, &a, r).unwrap();
    }
    if let Some(ms) = expiry_of(op, v) {
        let at = Time(e.now().0 + ms);
        m.expires(t, &a, at).unwrap();
        if k == 2 {
            // one expiry per commit (spec/history.md §9): the second aspect shares it
            op_on(m, e, t, 15, content_op(15, k, v).1, typed);
            m.expires(t, &aspect_of(15), at).unwrap();
        }
    }
    op_on(m, e, t, op, content_op(op, k, v).1, typed);
    // a second key in the same delta: one replaced leaves the body a live write
    if op % OPS == 19 && v.is_multiple_of(2) {
        op_on(m, e, t, op, content_op(op, k + 1, v).1, typed);
    }
}

/// `holder`'s grant on `t` as remove + put (`None`: removed), spec/permissions.md §2.1.
fn grant_write(by: &osis_engine::Engine, t: Tid, holder: Tid, e: Option<osis_schema::core_types::Grant>) -> Mutation {
    let mut m = Mutation::new();
    m.op(t, &osis_schema::core_types::ROLES, PathOp { path: vec![], op: Op::Remove(Value::Weak(holder)) }).unwrap();
    if let Some(e) = &e {
        m.op(t, &osis_schema::core_types::ROLES, PathOp { path: vec![PathSeg::Key(Value::Weak(holder))], op: Op::Set(e.to_value()) }).unwrap();
    }
    // an explicit removal, or a write that audits, carries a frontier: an empty one unless the
    // caller sets its own (with none a removal is a finalize, spec/permissions.md §2.3, spec/validity.md §1)
    if by.needs_frontier(&t, &holder, e.as_ref()) {
        m.frontier(osis_perm::Frontier::default());
    }
    m
}

/// A history as played: every commit made, in the order made, and the things.
#[derive(Clone)]
pub(crate) struct Played {
    pub(crate) packs: Vec<Package>,
    /// Each pack's header expiry, read once (a copy held in part keeps its header).
    expires: Vec<Option<u64>>,
    /// Each commit's author peer (3: none of the three).
    authors: Vec<usize>,
    /// How many of `packs` are the setup (identities, G, the first grants).
    pub(crate) base: usize,
    pub(crate) things: Vec<Tid>,
    pub(crate) now: Time,
    /// What each step made.
    tally: Tally,
    /// Keys a node showed differently after its sync exchange than before (`Seen::restored`).
    restored: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// What the per-node checks judged (`Seen::judged`).
    judged: std::sync::Arc<[std::sync::atomic::AtomicU64; 2]>,
    /// Deliveries at an earlier clock whose move to `now` changed a state or a body (`Clock`).
    moved: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Bodies the judged nodes dropped as covered (`drop_covered`).
    dropped: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// How many commits were made before each step.
    steps_at: Vec<usize>,
    /// Held sets of their own: what was made before each `HeldHere`, and the setup with each
    /// `Removals`' commits (on a thing of its own, so held-model judges its removals whatever
    /// else of the history waits).
    own_sets: Vec<Vec<usize>>,
    /// A `settled` history: its settling tail's first commit (`settling`). Every order delivers
    /// the tail last, as made, so each settling compaction counts when it arrives; the node then
    /// shows what the keep-everything node does before the sync exchange too, on `settled_last`.
    settle_from: Option<usize>,
    /// The aspects some writer compacted (or could, nothing having changed) after the last commit
    /// of another step, keyed as `shown` keys them: in a `settled` history, those settled. An
    /// aspect no writer is left to compact, or the tail does not compact, is not, nor any on a
    /// thing held only through `holds.0`s not settled.
    settled_last: BTreeSet<(String, String)>,
    /// Commits `withhold` gives in part for good.
    withheld: u64,
    /// `Cfg::model`: the history for the held-model adapter, and what it compared.
    model: Option<std::sync::Arc<(crate::held::History, std::sync::Mutex<crate::held::Coverage>)>>,
    /// The work of its deliveries: ingests (`ingest`) and nodes copied at branches (`Tree`).
    ingests: std::sync::Arc<std::sync::atomic::AtomicU64>,
    copies: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// The node every node under test starts as: a reader of G holding it and its other things
    /// (`share_top`), given what its access to them needs (`setup`), so it keeps what it receives
    /// of them in any order.
    reader: std::sync::Arc<std::sync::Mutex<Peer>>,
    /// The history's three peers as it left them: what an author shows of its own commits.
    writers: std::sync::Arc<std::sync::Mutex<Vec<Peer>>>,
    /// The grants on the things outside G (`share_top`), each with the holder it names: setup,
    /// never played.
    pub(crate) access: Vec<(Tid, Package)>,
    /// The locators a node under test follows (G and the things outside it), as told by their
    /// granters: in memory, so followed again on each fork (`fresh`).
    pub(crate) told: Vec<osis_blob::Locator>,
    /// What enters the node closure of a node under test, from the history (`held::Walk`).
    pub(crate) walk: std::sync::Arc<crate::held::Walk>,
    /// A written history (`play_in`): what `reader` and the setup's commits are a function of
    /// (seed, addenda, `now`, the access and the setup's commits), naming the nodes kept as they
    /// took the setup (`after_setup`).
    setup: Option<String>,
}

/// Per step kind: how many ran and how many made a commit, and why the others made none.
#[derive(Clone, Debug, Default)]
struct Tally {
    kinds: BTreeMap<String, (u64, u64)>,
    refused: BTreeMap<(String, String), u64>,
    commits: u64,
}

impl Tally {
    fn add(&mut self, o: &Tally) {
        for (k, v) in &o.kinds {
            let e = self.kinds.entry(k.clone()).or_default();
            e.0 += v.0;
            e.1 += v.1;
        }
        for (k, v) in &o.refused {
            *self.refused.entry(k.clone()).or_default() += v;
        }
        self.commits += o.commits;
    }

    /// Runs and commit-making runs, over every kind that should commit.
    fn totals(&self) -> (u64, u64) {
        self.kinds.values().fold((0, 0), |a, v| (a.0 + v.0, a.1 + v.1))
    }

    fn show(&self) -> String {
        let (n, m) = self.totals();
        let mut out = format!("{m} of {n} commit steps made commits ({} no commit), {} commits", pct(n - m, n), self.commits);
        for (k, v) in &self.kinds {
            let _ = write!(out, "\n  {k}: {} of {} none", v.0 - v.1, v.0);
            for ((_, why), c) in self.refused.iter().filter(|x| x.0.0 == *k) {
                let _ = write!(out, ", {why} {c}");
            }
        }
        out
    }
}

fn pct(x: u64, of: u64) -> String {
    format!("{:.0}%", 100.0 * x as f64 / of.max(1) as f64)
}

/// A refusal's name, for `Tally`: the error up to its fields, with its message if it has one.
fn why<T, E: std::fmt::Debug>(r: &Result<T, E>) -> Option<String> {
    r.as_ref().err().map(|e| {
        let e = format!("{e:?}");
        let name = e.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("");
        match e.split('"').nth(1) {
            Some(msg) => format!("{name}({msg})"),
            None => name.to_string(),
        }
    })
}

/// `r`, a commit made past the writer's rules, its ID noted in `unchecked`.
fn noting<E>(r: Result<Option<CommitId>, E>, unchecked: &mut BTreeSet<CommitId>) -> Result<Option<CommitId>, E> {
    if let Ok(Some(id)) = &r {
        unchecked.insert(*id);
    }
    r
}

/// A fresh node under test: it answers removals with no addenda, so what it reads is a function of
/// the commits it received alone (`Engine::write_addenda`; the witness rule has its own tests).
/// A reader of G holding it, given what its access needs (`Played::reader`), so it keeps what it
/// receives of what it holds in any order; opened over a copy of that node, so each held set's oracle (`made`, a copy that
/// never opened) also compares every order against a node that never opened.
pub(crate) fn fresh(played: &Played) -> Peer {
    let p = played.reader.lock().unwrap_or_else(|e| e.into_inner()).fork(FRESH).unwrap();
    let mut p = under_test(p, played.now);
    for l in &played.told {
        p.engine.follow_locator(l).unwrap();
    }
    p
}

/// `fresh`, copied rather than opened.
fn made(played: &Played) -> Peer {
    let p = played.reader.lock().unwrap_or_else(|e| e.into_inner()).copy().unwrap();
    under_test(p, played.now)
}

/// A fresh node of its own for a history played by hand: it answers removals with no addenda
/// (`fresh`), holds `g` and reads it once given the grant `grant_fresh` wrote. Its account is
/// forked from one made once per process (making one costs about a tenth of `held_set_decides`).
fn fresh_holding(now: Time, g: Tid, told: &osis_blob::Locator) -> Peer {
    let mut p = under_test(fresh_base().fork(FRESH).unwrap(), now);
    p.engine.hold(osis_base::Strong(g)).unwrap();
    p.engine.follow_locator(told).unwrap();
    p
}

/// Peer 0's locator of `g`: what a grantee of `g` is told (`fresh_holding`).
fn told_of(lp: &mut LocalPeer, g: Tid) -> osis_blob::Locator {
    lp.peers[0].engine.locator(&g, Vec::new()).unwrap().expect("a locator")
}

/// The account every node under test is (`fresh_base`), forked at `now`, holding nothing yet:
/// the judging node of the judgment vectors (tests/it/judgment.rs), granted in the setup.
pub(crate) fn judge_at(now: Time) -> Peer {
    under_test(fresh_base().fork(FRESH).unwrap(), now)
}

/// The account `fresh_holding` forks, made once per process.
fn fresh_base() -> std::sync::MutexGuard<'static, Peer> {
    static BASE: std::sync::OnceLock<std::sync::Mutex<Peer>> = std::sync::OnceLock::new();
    BASE.get_or_init(|| std::sync::Mutex::new(Peer::new(FRESH, ACCOUNT_AT).unwrap())).lock().unwrap_or_else(|e| e.into_inner())
}

/// Peer `by`, an admin of `g`, grants the fresh nodes under test read on it (`fresh`), their
/// account's chain delivered to every peer first as a sync carries it, every peer keeping their
/// account: the grant's commits.
fn grant_fresh(lp: &mut LocalPeer, by: usize, g: Tid) -> Vec<CommitId> {
    let mut b = fresh_base();
    let reader = b.engine.tid();
    // twice: some of the account is kept only once the first round's commits are held
    for _ in 0..2 {
        for i in 0..lp.peers.len() {
            lp.peers[i].know(&[reader]).unwrap();
            lp.take_from(&mut b, i).unwrap();
        }
    }
    drop(b);
    lp.peers[by].engine.grant(&g, &reader, &grant(Role::Read)).unwrap().commits
}

/// When a node under test makes its account: its commits date from before any clock under test,
/// so none parks for drift.
const ACCOUNT_AT: Time = Time(T0.0 - 2 * 86_400_000);

fn under_test(mut p: Peer, now: Time) -> Peer {
    p.clock.set(now);
    p.engine.write_addenda(false);
    p
}

/// `LocalPeer::new` with every peer answering removals with no addenda (`fresh`).
fn local_peer_off(n: usize, seed: u64, t: Time) -> LocalPeer {
    let mut lp = LocalPeer::new(n, seed, t).unwrap();
    for p in &mut lp.peers {
        p.engine.write_addenda(false);
    }
    lp
}

/// The peers `play_with` starts from, their tids and G: built once per seed (`LocalPeer::cached`).
fn setup(seed: u64, addenda: bool) -> (LocalPeer, (Vec<Tid>, Tid)) {
    let mut lp = if addenda { LocalPeer::new(3, seed, T0).unwrap() } else { local_peer_off(3, seed, T0) };
    lp.sync_all().unwrap();
    let ids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
    // G's holding strong on the node root in a commit of its own: the root is local (spec/sync-set.md §1)
    let mut m = Mutation::new();
    let g = m.create(lp.peers[0].engine.held_record(ids[0]).unwrap());
    m.set(g, &REG, &s("g")).unwrap();
    m.set(g, &osis_schema::core_types::RETENTION, &base_setting(lp.peers[0].engine.now(), false)).unwrap();
    lp.peers[0].commit(m).unwrap();
    lp.hold(g);
    lp.peers[0].engine.set_actor(&g, true).unwrap();
    set_grant(&mut lp.peers[0].engine, g, ids[1], Some(grant(Role::Write)), None);
    set_grant(&mut lp.peers[0].engine, g, ids[2], Some(grant(Role::Admin)), None);
    let grant = grant_fresh(&mut lp, 0, g);
    lp.sync_all().unwrap();
    // the node under test (`Played::reader`), apart from the three: peer 3, from its access
    // alone, parked at `ACCOUNT_AT` (its own writes date from before any clock under test, so an
    // earlier clock judges the rest as it arrives): holding G, given its grant (waiting for G's
    // record, which the history brings)
    let mut reader = under_test(fresh_base().fork(FRESH).unwrap(), ACCOUNT_AT);
    reader.engine.hold(osis_base::Strong(g)).unwrap();
    reader.engine.follow_locator(&lp.peers[0].engine.locator(&g, Vec::new()).unwrap().expect("G's locator")).unwrap();
    for id in &grant {
        let pk = lp.peers[0].engine.package(id).unwrap().unwrap();
        reader.receive(&pk.bytes, pk.blobs.clone()).unwrap();
    }
    reader.reexamine().unwrap();
    lp.peers.push(reader);
    (lp, (ids, g))
}

/// Plays `steps` on three peers: 0 is G's mint admin and gives 1 write and 2 admin on it. The
/// peers write no addenda (`play_with` for histories carrying them).
/// A new thing's record (its epochs derived) at peer `by`, held by the node root's strong in a commit of its
/// own (spec/sync-set.md §2 Minting a thing), so the commit making it is on it alone. That commit
/// is on the peer's node root, which no other node syncs: marked `seen`, never played.
fn held_record(lp: &mut LocalPeer, by: usize, seen: &mut BTreeSet<CommitId>) -> osis_base::CreationRecord {
    let me = lp.peers[by].engine.tid();
    held_record_of(lp, by, me, seen)
}

/// `held_record` of a thing minted with admin `admin`.
fn held_record_of(lp: &mut LocalPeer, by: usize, admin: Tid, seen: &mut BTreeSet<CommitId>) -> osis_base::CreationRecord {
    let e = &mut lp.peers[by].engine;
    let before: BTreeSet<CommitId> = e.commit_ids().into_iter().collect();
    let rec = e.held_record(admin).unwrap();
    seen.extend(e.commit_ids().into_iter().filter(|c| !before.contains(c)));
    rec
}

/// Peer `by`'s new thing `t` outside G (its mint admin `by`'s account or node
/// thing) shared as G is: every other peer and the nodes under test (`reader`, `Played::reader`)
/// hold it and read it, granted through the flow (`write`: that peer granted write instead).
/// Each peer's hold is on its node root, which no other node syncs: marked `seen`, never played;
/// the grants are marked `seen` too, as the setup's: each node under test takes them before the
/// history (`access`, pending until the record comes), as a node is granted a thing before it
/// fetches it. The grants, which the peers sync among them.
#[allow(clippy::too_many_arguments)]
fn share_top(lp: &mut LocalPeer, by: usize, t: Tid, reader: Tid, write: Option<usize>, seen: &mut BTreeSet<CommitId>, access: &mut Access) -> Vec<CommitId> {
    let ids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
    for j in (0..3).filter(|j| *j != by) {
        let before: BTreeSet<CommitId> = lp.peers[j].engine.commit_ids().into_iter().collect();
        lp.hold_at(j, t);
        seen.extend(lp.peers[j].engine.commit_ids().into_iter().filter(|c| !before.contains(c)));
    }
    let mut grants = Vec::new();
    for (h, role) in (0..3).filter(|j| *j != by).map(|j| (ids[j], if write == Some(j) { Role::Write } else { Role::Read })).chain([(reader, Role::Read)]) {
        let made = lp.peers[by].engine.grant(&t, &h, &grant(role)).unwrap().commits;
        access.grants.extend(made.iter().map(|id| (h, lp.peers[by].engine.package(id).unwrap().unwrap())));
        grants.extend(made);
    }
    seen.extend(grants.iter().copied());
    grants
}

/// What the nodes under test are given of the things outside G before the history
/// (`share_top`): the grants to them.
#[derive(Default)]
struct Access {
    grants: Vec<(Tid, Package)>,
}

/// Peer `to` learns `t`'s record chain as peer `from` holds it (each record up to the first
/// admin minted with a key), as the certificates a grant comes with bring it.
fn give_chain(lp: &mut LocalPeer, from: usize, to: usize, t: Tid) {
    let mut recs = Vec::new();
    let mut x = Some(t);
    while let Some(y) = x {
        let Some(r) = lp.peers[from].engine.core.created(&y).cloned() else { break };
        x = r.mint_admin();
        recs.push(r);
    }
    lp.peers[to].engine.learn_records(recs).unwrap();
}

/// A history written in a test (`play_in`, `written`).
pub(crate) fn play(seed: u64, steps: &[Step]) -> Played {
    play_in(seed, steps, false, true)
}

/// A drawn history: `play`, the three peers answering removals with addenda when `addenda`
/// (spec/validity.md §2.4 Writing addenda): the fresh nodes judging them still write none.
pub(crate) fn play_with(seed: u64, steps: &[Step], addenda: bool) -> Played {
    play_in(seed, steps, addenda, false)
}

/// `play_with`. A `written` history (one a test spells out: a fixed set per process) keeps the
/// nodes it starts from right after they took the setup's commits (`Played::setup`), each built
/// once per process and copied (`after_setup`); a drawn one keeps none, as each draws its clock
/// anew.
fn play_in(seed: u64, steps: &[Step], addenda: bool, written: bool) -> Played {
    let (mut lp, (ids, g)) = LocalPeer::cached(&format!("order::play/{seed}/{addenda}"), || setup(seed, addenda));
    let mut reader = lp.peers.pop().unwrap();
    let reader_id = reader.engine.tid();
    // things outside G (`share_top`), and what the nodes under test take first of them
    let mut tops: Vec<Tid> = Vec::new();
    let mut access = Access::default();
    let mut seen: BTreeSet<CommitId> = BTreeSet::new();
    let mut packs = Vec::new();
    let mut authors = Vec::new();
    let mut own: Vec<Vec<CommitId>> = vec![Vec::new(); 3];
    // collects the commits peer `i` made since the last call
    let collect = |lp: &mut LocalPeer, i: usize, seen: &mut BTreeSet<CommitId>, packs: &mut Vec<Package>, authors: &mut Vec<usize>, own: &mut Vec<Vec<CommitId>>| {
        let roots: BTreeSet<Tid> = lp.peers.iter().filter_map(|p| p.engine.node_root()).collect();
        for id in lp.peers[i].engine.commit_ids() {
            // a commit on a node root alone stays at its node: the root is local (spec/sync-set.md §1)
            let local = lp.peers[i].engine.header(&id).is_some_and(|h| h.aspects.iter().all(|a| roots.contains(&a.tid)));
            if seen.insert(id) && !local {
                let by = lp.peers[i].engine.header(&id).map(|h| h.signer);
                let author = ids.iter().position(|x| Some(*x) == by);
                // from its author's node, which holds it whole: another may have dropped its parts
                // on what it needs nothing of (another account's root); a fire is held only where
                // it was opened (its sender never applies it)
                let whole = lp.peers[author.unwrap_or(i)].engine.package(&id).unwrap();
                packs.push(whole.or_else(|| lp.peers[i].engine.package(&id).unwrap()).unwrap());
                authors.push(author.unwrap_or(3));
                if by == Some(ids[i]) {
                    own[i].push(id);
                }
            }
        }
    };
    for i in 0..3 {
        collect(&mut lp, i, &mut seen, &mut packs, &mut authors, &mut own);
    }
    let base = packs.len();
    let mut things = vec![g];
    let mut mint_admin: BTreeMap<Tid, Tid> = BTreeMap::new();
    // things held from their admin by a strong in a commit of their own (`RecordOnly` with one as admin)
    let mut strong_in: Vec<(Tid, Tid, CommitId)> = Vec::new();
    // wall times of each peer's commits (frontier points)
    let mut marks: Vec<Vec<Time>> = vec![Vec::new(); 3];
    let mut tally = Tally::default();
    // each made thing's creating commit (`Forged` tells of it)
    let mut made_by: BTreeMap<Tid, (usize, CommitId)> = BTreeMap::new();
    // each record-only thing's mint admin
    let mut firsts: BTreeMap<Tid, Tid> = BTreeMap::new();
    // the blobs of `BadPart`, with what their authors' own copies dropped
    let mut forged: BTreeMap<CommitId, Vec<u8>> = BTreeMap::new();
    // every other commit made past the writer's rules: a peer may refuse it as bad input
    let mut unchecked: BTreeSet<CommitId> = BTreeSet::new();
    // per aspect compacted since the last commit of another step: whether a peer could
    let mut compacted_last: BTreeMap<(String, String), bool> = BTreeMap::new();
    let mut steps_at = Vec::new();
    let mut own_sets = Vec::new();
    for st in steps {
        let (old, st) = match st {
            Step::Old(x) => (true, &**x),
            x => (false, x),
        };
        for p in &mut lp.peers {
            p.engine.core.skip_writer_rules = old;
        }
        let aimed;
        // an aimed step none can write: refused by construction (`aim`)
        let mut unaimed = false;
        let st = match st {
            Step::Aim(x) => {
                let found;
                (aimed, found) = aim(x, &mut lp, &things, &ids, &own);
                unaimed = !found;
                &aimed
            }
            x => x,
        };
        let before = packs.len();
        steps_at.push(before);
        // typed twins play in the arm of the untyped step
        let (typed, st_) = match st.clone() {
            Step::Typed { by, t, op, k, v } => (true, Step::Write { by, t, op, k, v }),
            Step::NestedItem { by, other, t, k, compact, also } => (true, Step::Nested { by, other, t, k, text: false, compact, also }),
            x => (matches!(x, Step::Nested { text: true, .. }), x),
        };
        let th = |t: usize| things[t % things.len()];
        // why this step made no commit, when refused
        let mut no: Option<String> = None;
        // a `RemoveFlow` of a mint admin's grant
        let mut record = false;
        let acted = match st_ {
            Step::Aim(_) | Step::Old(_) | Step::Typed { .. } | Step::NestedItem { .. } => unreachable!("aimed and twinned above"),
            Step::Write { by, t, op, k, v } => {
                let mut m = Mutation::new();
                write_op(&mut m, &mut lp.peers[by].engine, th(t), op, k, v, typed);
                let r = lp.peers[by].commit(m);
                no = why(&r);
                if r.is_ok_and(|x| x.is_some()) {
                    marks[by].push(lp.peers[by].engine.now());
                }
                Some(by)
            }
            Step::Mixed { by, t, op, k, v } => {
                let (a, po) = content_op(op, k, v);
                let (a2, po2) = content_op(15, k, v);
                let mut m = Mutation::new();
                if let Some(r) = by_of(op) {
                    let _ = m.purge_by(th(t), &a, r);
                }
                let _ = m.op(th(t), &a2, po2);
                if m.op(th(t), &a, po).is_ok() && lp.peers[by].commit(m).is_ok_and(|x| x.is_some()) {
                    marks[by].push(lp.peers[by].engine.now());
                }
                Some(by)
            }
            Step::SetGrant { by, t, holder, role } => {
                let m = grant_write(&lp.peers[by].engine, th(t), ids[holder], role.map(grant));
                no = why(&lp.peers[by].commit(m));
                Some(by)
            }
            Step::Grant { by, t, holder, role, until, may_grant, flow } => {
                let e = osis_schema::core_types::Grant { until: until.map(|ms| Time(lp.peers[by].engine.now().0 + ms)), may_grant, ..grant(role) };
                if flow {
                    lp.peers[by].engine.grant(&th(t), &ids[holder], &e).unwrap();
                } else {
                    let m = grant_write(&lp.peers[by].engine, th(t), ids[holder], Some(e));
                    lp.peers[by].commit(m).unwrap().expect("a grant writes");
                }
                Some(by)
            }
            Step::Lower { by, t, holder, at, to_read } => {
                let t = th(t);
                let mut below = BTreeSet::from([t]);
                loop {
                    let more: Vec<Tid> = mint_admin.iter().filter(|(c, p)| below.contains(p) && !below.contains(c)).map(|(c, _)| *c).collect();
                    if more.is_empty() {
                        break;
                    }
                    below.extend(more);
                }
                let ms = &marks[holder];
                let as_of = match (at as usize).checked_sub(1) {
                    None => Time(ms.first().map_or(T0.0, |x| x.0 - 1)),
                    Some(i) => ms.get(i).copied().unwrap_or_else(|| lp.peers[by].engine.now()),
                };
                let scope = LoweringScope { roles: BTreeMap::from([(ids[holder], BTreeSet::from([t]))]), content: BTreeMap::from([(ids[holder], below)]) };
                let f = lp.peers[by].engine.frontier(&scope, as_of);
                no = why(&f);
                if let Ok(f) = f {
                    let mut m = grant_write(&lp.peers[by].engine, t, ids[holder], to_read.then_some(grant(Role::Read)));
                    m.frontier(osis_perm::Frontier::new(f.commits));
                    // the histories reach every state a thing may be in, adminless included
                    no = why(&lp.peers[by].engine.leaving_adminless(|e| e.commit(m)));
                }
                Some(by)
            }
            Step::Leave { by, t } => {
                let d = osis_engine::flows::Lowering { holder: ids[by], new: None, retain: None };
                no = why(&lp.peers[by].engine.leaving_adminless(|e| e.lower(&th(t), &d)));
                Some(by)
            }
            Step::Compact { by, t, op } => {
                no = why(&lp.peers[by].engine.snapshot(&th(t), &aspect_of(op)));
                Some(by)
            }
            Step::CompactHolds { by, t } => {
                no = why(&lp.peers[by].engine.snapshot(&th(t), &ak("holds.0")));
                Some(by)
            }
            Step::New { by, admin: p, write } => {
                let admin = th(p);
                let mut m = Mutation::new();
                // held from the node root (local: in a commit of its own, never played), else
                // from its admin beside its creation
                let e = &lp.peers[by].engine;
                let t = if admin == e.tid() || !e.closure_holds(&admin) { m.create(held_record_of(&mut lp, by, admin, &mut seen)) } else { lp.peers[by].engine.new_thing(&mut m, admin) };
                if write {
                    m.set(t, &REG, &s("n")).unwrap();
                }
                let r = lp.peers[by].commit(m);
                lp.hold(t);
                no = why(&r);
                if let Ok(Some(id)) = r {
                    things.push(t);
                    mint_admin.insert(t, admin);
                    made_by.insert(t, (by, id));
                }
                Some(by)
            }
            Step::Nested { by, other, t, k, text, compact, also } => {
                let (put, inner) = if text { (8, 8) } else { (3, 4) };
                let a = aspect_of(put);
                let mut m = Mutation::new();
                if also {
                    let _ = m.set(th(t), &REG, &s("also"));
                }
                op_on(&mut m, &mut lp.peers[by].engine, th(t), put, content_op(put, k, 1).1, typed);
                let r = lp.peers[by].commit(m);
                no = why(&r);
                if let Ok(Some(id)) = r {
                    marks[by].push(lp.peers[by].engine.now());
                    if let Some(pk) = lp.package_carried(by, other, &id).unwrap() {
                        lp.deliver(other, &pk).unwrap();
                    }
                    lp.peers[other].clock.advance(1);
                    let mut m = Mutation::new();
                    op_on(&mut m, &mut lp.peers[other].engine, th(t), inner, content_op(inner, k, 7).1, typed);
                    if lp.peers[other].commit(m).is_ok_and(|x| x.is_some()) {
                        marks[other].push(lp.peers[other].engine.now());
                    }
                    if compact {
                        lp.peers[other].clock.advance(1);
                        let _ = lp.peers[other].engine.snapshot(&th(t), &a);
                    }
                }
                collect(&mut lp, by, &mut seen, &mut packs, &mut authors, &mut own);
                Some(other)
            }
            Step::Undo { by, back } => {
                let n = own[by].len();
                if let Some(id) = n.checked_sub(1 + back as usize).and_then(|i| own[by].get(i)).copied() {
                    no = why(&lp.peers[by].engine.revert(&id));
                }
                Some(by)
            }
            Step::Message { by, t, v } => {
                let mut m = Mutation::new();
                m.set(th(t), &msg(), &s(&format!("m{v}"))).unwrap();
                no = why(&lp.peers[by].commit(m));
                Some(by)
            }
            Step::Signal { by, t, v } => {
                let mut m = Mutation::new();
                m.set(th(t), &sig(), &s(&format!("s{v}"))).unwrap();
                no = why(&lp.peers[by].commit(m));
                Some(by)
            }
            Step::PurgeNamed { by, t, of, back, v } => {
                let t = th(t);
                if let Some(commit) = own[of].len().checked_sub(1 + back as usize).and_then(|i| own[of].get(i)).copied() {
                    let a = purged_ak(&lp.peers[by].engine, &commit, t);
                    // named by the stamp any node binds the ID to (its header or its forgotten
                    // name); none does: no request can name it by ID (spec/history.md §12 Forgetting)
                    match lp.peers.iter().find_map(|p| p.engine.purge_item(&commit, t, a.clone())) {
                        Some(item) => {
                            let mut m = Mutation::new();
                            m.purge(item);
                            m.set(t, &REG, &s(&format!("p{v}"))).unwrap();
                            no = why(&lp.peers[by].commit(m));
                        }
                        None => no = Some("UnknownCommit".into()),
                    }
                }
                Some(by)
            }
            Step::Purge { by, t, of, back, v } => {
                let t = th(t);
                let k = ak("t:reg.0");
                let named = own[of].len().checked_sub(1 + back as usize).and_then(|i| own[of].get(i)).copied();
                let mut m = Mutation::new();
                let a = match named {
                    Some(commit) => purged_ak(&lp.peers[by].engine, &commit, t),
                    None => k,
                };
                // by ID as `PurgeNamed`: refused where no node binds the ID to a stamp
                let item = match named {
                    Some(commit) => lp.peers.iter().find_map(|p| p.engine.purge_item(&commit, t, a.clone())),
                    None => Some(osis_commit::PurgeItem::Aspect { tid: t, ak: a.clone() }),
                };
                match item {
                    Some(item) => {
                        m.purge(item);
                        m.set(t, &REG, &s(&format!("p{v}"))).unwrap();
                        no = why(&lp.peers[by].commit(m));
                    }
                    None => no = Some("UnknownCommit".into()),
                }
                Some(by)
            }
            Step::PurgeAuthor { by, t, of } => {
                let (t, author) = (th(t), lp.peers[of].engine.tid());
                let mut m = Mutation::new();
                let now = lp.peers[by].engine.now();
                m.set(t, &osis_schema::core_types::PURGE, &now).unwrap();
                let item = osis_commit::PurgeItem::Author { tid: t, ak: msg(), author };
                m.purge(item);
                no = why(&lp.peers[by].commit(m));
                Some(by)
            }
            Step::Sync { from, to } => {
                // a hostile commit `to` refuses stops `sync`: then each package is given alone,
                // the refused ones dropped
                if let Err(e) = lp.sync(from, to) {
                    assert_eq!(osis_base::Classified::class(&e), osis_base::ErrorClass::BadInput, "{e}");
                    for pk in lp.packages_for(from, to).unwrap() {
                        if let Err(e) = lp.deliver(to, &pk) {
                            assert_eq!(osis_base::Classified::class(&e), osis_base::ErrorClass::BadInput, "{e}");
                            assert!(forged.contains_key(&pk.id) || unchecked.contains(&pk.id), "an honest commit refused: {e}");
                        }
                    }
                }
                None
            }
            Step::Send { from, to, back } => {
                let n = own[from].len();
                if let Some(id) = n.checked_sub(1 + back as usize).and_then(|i| own[from].get(i)).copied()
                    && let Some(pk) = lp.package_carried(from, to, &id).unwrap()
                    && let Err(e) = lp.deliver(to, &pk)
                {
                    assert!(osis_base::Classified::class(&e) == osis_base::ErrorClass::BadInput && (unchecked.contains(&id) || forged.contains_key(&id)), "an honest commit refused: {e}");
                }
                None
            }
            Step::Forged { by, a, b, how, op, k, v } => {
                let (a, b) = (th(a), th(b));
                for x in [a, b] {
                    if !lp.peers[by].engine.knows(&x)
                        && let Some((from, id)) = made_by.get(&x)
                        && let Some(pk) = lp.peers[*from].engine.package(id).unwrap()
                    {
                        // the forger takes what it likes
                        let _ = lp.deliver_any(by, &pk);
                    }
                }
                let other = ids[(by + 1 + v as usize % 2) % 3];
                let mut m = Mutation::new();
                let grant_on = |m: &mut Mutation, t: Tid, holder: Tid, e: osis_schema::core_types::Grant| {
                    m.op(t, &osis_schema::core_types::ROLES, PathOp { path: vec![], op: Op::Remove(Value::Weak(holder)) }).unwrap();
                    m.op(t, &osis_schema::core_types::ROLES, PathOp { path: vec![PathSeg::Key(Value::Weak(holder))], op: Op::Set(e.to_value()) }).unwrap();
                };
                match how % 4 {
                    // half of them acting for thing `b` (notes/path-form.md, Whom a write is by): valid
                    // only while `by` holds write on it
                    0 => {
                        write_op(&mut m, &mut lp.peers[by].engine, a, op, k, v, true);
                        if v % 2 == 1 {
                            m.act_as(b);
                        }
                    }
                    1 => {
                        write_op(&mut m, &mut lp.peers[by].engine, a, op, k, v, true);
                        write_op(&mut m, &mut lp.peers[by].engine, b, op / 2, k, v, true);
                        // one expiry per commit (spec/history.md §9): `b`'s write shares `a`'s
                        if let Some(ms) = expiry_of(op, v) {
                            let at = Time(lp.peers[by].engine.now().0 + ms);
                            m.expires(b, &aspect_of(op / 2), at).unwrap();
                        }
                    }
                    2 => {
                        grant_on(&mut m, a, other, grant(Role::Write));
                        grant_on(&mut m, b, other, grant(Role::Write));
                    }
                    _ => grant_on(&mut m, a, ids[by], osis_schema::core_types::Grant { may_grant: v % 2 == 0, ..grant(Role::Admin) }),
                }
                no = why(&noting(lp.peers[by].engine.commit_hostile(m), &mut unchecked));
                Some(by)
            }
            Step::BadPart { by, a, b, how } => {
                let (a, b) = (th(a), th(b));
                for x in [a, b] {
                    if !lp.peers[by].engine.knows(&x)
                        && let Some((from, id)) = made_by.get(&x)
                        && let Some(pk) = lp.peers[*from].engine.package(id).unwrap()
                    {
                        // the forger takes what it likes
                        let _ = lp.deliver_any(by, &pk);
                    }
                }
                let other = ids[(by + 1) % 3];
                let mut m = Mutation::new();
                let roles = osis_schema::core_types::ROLES;
                let mut bad = BTreeSet::new();
                if how % 2 == 0 {
                    m.set(a, &REG, &s("beside bad")).unwrap();
                    m.set(b, &REG, &s("bad")).unwrap();
                    bad.insert((b, Ak::new("t:reg.0").unwrap()));
                } else {
                    for x in [a, b] {
                        m.op(x, &roles, PathOp { path: vec![PathSeg::Key(Value::Weak(other))], op: Op::Set(grant(Role::Write).to_value()) }).unwrap();
                    }
                    bad.insert((b, Ak::new("roles.0").unwrap()));
                }
                match lp.peers[by].engine.commit_forged(m, bad) {
                    Ok(Some((id, bytes))) => {
                        forged.insert(id, bytes);
                    }
                    Ok(None) => {}
                    Err(e) => no = why(&Err::<(), _>(e)),
                }
                Some(by)
            }
            Step::BigLower { by, t, holder } => {
                let t = th(t);
                let now = lp.peers[by].engine.now();
                let scope = LoweringScope { roles: BTreeMap::from([(ids[holder], BTreeSet::from([t]))]), content: BTreeMap::from([(ids[holder], BTreeSet::from([t]))]) };
                let f = lp.peers[by].engine.frontier(&scope, now);
                no = why(&f);
                if let Ok(mut f) = f {
                    for i in 0..4000u32 {
                        let b = i.to_be_bytes();
                        let mut c = [7u8; 32];
                        c[..4].copy_from_slice(&b);
                        f.commits.insert(CommitId(c));
                    }
                    let mut m = grant_write(&lp.peers[by].engine, t, ids[holder], None);
                    m.frontier(osis_perm::Frontier::new(f.commits));
                    no = why(&lp.peers[by].commit(m));
                }
                Some(by)
            }
            Step::Advance { who, ms } => {
                match who {
                    Some(i) => lp.peers[i].clock.advance(ms),
                    None => lp.advance(ms),
                }
                None
            }
            Step::WalkSides => {
                for p in &mut lp.peers {
                    crate::disputes::walk_sides(p);
                }
                None
            }
            Step::HeldHere => {
                own_sets.push((0..packs.len()).collect());
                None
            }
            Step::RecordOnly { by, admin } => {
                let first = admin.map_or(ids[by], th);
                let r = lp.peers[by].engine.create_with_admin(&first);
                no = why(&r);
                if let Ok((t, done)) = r {
                    // held from its admin where it lives (`Engine::hold_where_it_lives`): the
                    // commit on the admin carries the strong
                    if let Some(u) = admin.map(th)
                        && let Some(c) = done.commits.iter().find(|c| lp.peers[by].engine.header(c).is_some_and(|h| h.aspects.iter().any(|a| a.tid == u && a.ak.as_str() == "holds.0")))
                    {
                        strong_in.push((t, u, *c));
                    }
                    if let Some(id) = done.commits.first() {
                        made_by.insert(t, (by, *id));
                        if admin.is_none() {
                            share_top(&mut lp, by, t, reader_id, None, &mut seen, &mut access);
                            tops.push(t);
                        }
                    }
                    let mut m = Mutation::new();
                    m.set(t, &REG, &s("o")).unwrap();
                    no = why(&lp.peers[by].commit(m));
                    things.push(t);
                    firsts.insert(t, first);
                    marks[by].push(lp.peers[by].engine.now());
                }
                Some(by)
            }
            Step::GrantFlow { by, t, holder, role } => {
                let h = if holder < 3 { ids[holder] } else { things[0] };
                // only an actor is granted a role: the thing is made one where `by` may
                if holder >= 3 {
                    let _ = lp.peers[by].engine.set_actor(&h, true);
                }
                no = why(&lp.peers[by].engine.grant(&th(t), &h, &grant(role)));
                Some(by)
            }
            Step::RemoveFlow { by, t, holder, lower } => {
                let h = if holder < 3 { ids[holder] } else { things[0] };
                record = firsts.get(&th(t)) == Some(&h);
                let d = osis_engine::flows::Lowering { holder: h, new: lower.then(|| grant(Role::Write)), retain: None };
                no = why(&lp.peers[by].engine.lower(&th(t), &d));
                Some(by)
            }
            Step::NewTop { by } => {
                let mut m = Mutation::new();
                let t = m.create(held_record(&mut lp, by, &mut seen));
                m.set(t, &REG, &s("top")).unwrap();
                m.set(t, &osis_schema::core_types::RETENTION, &base_setting(lp.peers[by].engine.now(), things.len() % 2 == 1)).unwrap();
                let id = lp.peers[by].commit(m).unwrap().expect("a creation writes");
                things.push(t);
                made_by.insert(t, (by, id));
                share_top(&mut lp, by, t, reader_id, None, &mut seen, &mut access);
                tops.push(t);
                Some(by)
            }
            Step::Hostile { by, t, holder, role, may_grant } => {
                let m = grant_write(&lp.peers[by].engine, th(t), ids[holder], role.map(|r| osis_schema::core_types::Grant { may_grant, ..grant(r) }));
                noting(lp.peers[by].engine.commit_hostile(m), &mut unchecked).unwrap().expect("a grant write writes");
                Some(by)
            }
            Step::HostileKeys { by, t, field } => {
                let v = None::<osis_schema::core_types::Keyset>.to_value();
                let mut m = Mutation::new();
                m.op(th(t), &osis_schema::core_types::KEYS, PathOp { path: vec![PathSeg::Field(field)], op: Op::Set(v) }).unwrap();
                noting(lp.peers[by].engine.commit_hostile(m), &mut unchecked).unwrap().expect("a keys.0 write writes");
                Some(by)
            }
            Step::Setting { by, t, op, rule } => {
                use osis_schema::core_types::{RetentionEntry, RetentionSetting};
                let keep = RetentionEntry { history: keep_of(op), ..RetentionEntry::default() };
                let every = |e: RetentionEntry| RetentionSetting { default: Some(e), ..RetentionSetting::default() };
                let mut rules = match rule % 4 {
                    0 => RetentionSetting::default(),
                    1 => RetentionSetting::from_iter([(aspect_of(op), keep)]),
                    2 => every(RetentionEntry::default()),
                    _ => every(keep),
                };
                // messages stay kept for good: the permanent deltas `Emphasis::Purges` reaches
                rules.rules.entry(msg()).or_insert(RetentionEntry { history: Some(History::FOREVER), ..RetentionEntry::default() });
                let m = {
                    let mut m = Mutation::new();
                    m.set(th(t), &osis_schema::core_types::RETENTION, &rules).unwrap();
                    // a second part beside the setting (another aspect and purge-by), so the setting may arrive late
                    if rule % 2 == 1 {
                        m.set(th(t), &REG, &s("beside")).unwrap();
                    }
                    m
                };
                no = why(&if rule & 4 != 0 { noting(lp.peers[by].engine.commit_hostile(m), &mut unchecked) } else { lp.peers[by].commit(m) });
                Some(by)
            }
            Step::PurgeSet { by, t, op, v, fits } => {
                let a = aspect_of(op);
                let mut m = Mutation::new();
                write_op(&mut m, &mut lp.peers[by].engine, th(t), op, 0, v, true);
                let writer = PurgeBy::Writer;
                m.purge_by(th(t), &a, if fits { PurgeBy::default() } else { writer }).unwrap();
                // a commit with a second part, its purge-by its own, in the same class when `v` says;
                // one expiry (spec/history.md §9)
                if v % 2 == 1 && a != aspect_of(0) {
                    let o = aspect_of(0);
                    write_op(&mut m, &mut lp.peers[by].engine, th(t), 0, 1, v, true);
                    m.purge_by(th(t), &o, if v % 4 == 1 { if fits { PurgeBy::default() } else { writer } } else { PurgeBy::Admin }).unwrap();
                    if let Some(ms) = expiry_of(op, v) {
                        m.expires(th(t), &o, Time(lp.peers[by].engine.now().0 + ms)).unwrap();
                    }
                }
                no = why(&noting(lp.peers[by].engine.commit_hostile(m), &mut unchecked));
                Some(by)
            }
            Step::HostileWrite { by, t, v } => {
                let mut m = Mutation::new();
                m.set(th(t), &REG, &s(&format!("v{v}"))).unwrap();
                noting(lp.peers[by].engine.commit_hostile(m), &mut unchecked).unwrap();
                Some(by)
            }
            Step::Two { by, a, b, v } => {
                let mut m = Mutation::new();
                m.set(th(a), &REG, &s(&format!("v{v}"))).unwrap();
                m.set(th(b), &REG, &s(&format!("v{v}"))).unwrap();
                no = why(&noting(lp.peers[by].engine.commit_hostile(m), &mut unchecked));
                Some(by)
            }
            Step::Three { by, a, b, c, v } => {
                let mut m = Mutation::new();
                for x in [th(a), th(b), th(c)] {
                    m.set(x, &REG, &s(&format!("v{v}"))).unwrap();
                }
                // `None` (as for `Two`, `HostileWrite`): the values were there already, no commit
                noting(lp.peers[by].engine.commit_hostile(m), &mut unchecked).unwrap();
                Some(by)
            }
            Step::TwoGrants { by, a, b, holder, role } => {
                let mut m = Mutation::new();
                for x in [th(a), th(b)] {
                    m.op(x, &osis_schema::core_types::ROLES, PathOp { path: vec![], op: Op::Remove(Value::Weak(ids[holder])) }).unwrap();
                    m.op(x, &osis_schema::core_types::ROLES, PathOp { path: vec![PathSeg::Key(Value::Weak(ids[holder]))], op: Op::Set(grant(role).to_value()) }).unwrap();
                }
                no = why(&noting(lp.peers[by].engine.commit_hostile(m), &mut unchecked));
                Some(by)
            }
            Step::NestedTyped { by, other, t, k } => {
                let key = PathSeg::Key(s(&format!("k{k}")));
                let mut m = Mutation::new();
                m.op(th(t), &MAP, PathOp { path: vec![key.clone()], op: Op::Set(item("v1", 1)) }).unwrap();
                let id = lp.peers[by].commit(m).unwrap().expect("a put");
                if let Some(pk) = lp.package_carried(by, other, &id).unwrap() {
                    lp.deliver(other, &pk).unwrap();
                }
                lp.peers[other].clock.advance(1);
                let mut m = Mutation::new();
                m.op(th(t), &MAP, PathOp { path: vec![key, PathSeg::Field(1)], op: Op::Set(Value::Int(7)) }).unwrap();
                lp.peers[other].commit(m).unwrap().expect("a write");
                lp.peers[other].clock.advance(1);
                lp.peers[other].engine.snapshot(&th(t), &ak("t:map.0")).unwrap();
                collect(&mut lp, by, &mut seen, &mut packs, &mut authors, &mut own);
                Some(other)
            }
            Step::Removals { by, other, v } => {
                // one aspect per commit: no part of them is held away for good (`withhold`)
                let po = |path: Vec<PathSeg>, op: Op| PathOp { path, op };
                let tag = s(&format!("t{}", v % 4));
                let mut m = Mutation::new();
                let t = m.create(held_record(&mut lp, by, &mut seen));
                let made = lp.peers[by].commit(m).unwrap().expect("a creation writes");
                assert_eq!(lp.peers[by].engine.header(&made).unwrap().aspects.len(), 1, "a creation alone");
                things.push(t);
                made_by.insert(t, (by, made));
                let one = |lp: &mut LocalPeer, p: usize, a: &osis_schema::Aspect<Value>, x: PathOp| {
                    let mut m = Mutation::new();
                    m.op(t, a, x).unwrap();
                    lp.peers[p].commit(m).unwrap().expect("a write")
                };
                let mut sent = vec![made];
                // history kept on the list and text: only kept writes are undone (spec/history.md §14)
                let mut m = Mutation::new();
                m.set(t, &osis_schema::core_types::RETENTION, &base_setting(lp.peers[by].engine.now(), false)).unwrap();
                sent.push(lp.peers[by].commit(m).unwrap().expect("a setting writes"));
                sent.push(one(&mut lp, by, &TAGS, po(vec![], Op::Add(tag.clone()))));
                sent.push(one(&mut lp, by, &LIST, po(vec![], Op::Insert { at: 0, items: vec![s(&format!("a{v}")), s("b")] })));
                sent.push(one(&mut lp, by, &TEXT, po(vec![], Op::Insert { at: 0, items: vec![s("abcd")] })));
                sent.extend(share_top(&mut lp, by, t, reader_id, Some(other), &mut seen, &mut access));
                tops.push(t);
                // its record chain first, as certificates bring it (`by`'s node thing's record)
                give_chain(&mut lp, by, other, t);
                // as its units carry them: again once its grant lets it read `t`
                for _ in 0..2 {
                    for id in &sent {
                        if let Some(pk) = lp.package_carried(by, other, id).unwrap() {
                            lp.deliver(other, &pk).unwrap();
                        }
                    }
                }
                lp.peers[by].clock.advance(1);
                let dels = [one(&mut lp, by, &LIST, po(vec![], Op::Delete { at: 0, len: 1 })), one(&mut lp, by, &TEXT, po(vec![], Op::Delete { at: 1, len: 2 }))];
                // later than the deletes' stamps, which a seen future commit may hold above `by`'s clock
                let deleted = dels.iter().map(|d| lp.peers[by].engine.header(d).unwrap().ts.wall_ms().0).max().unwrap();
                lp.peers[other].clock.set(Time(deleted.max(lp.peers[other].engine.now().0) + 1));
                one(&mut lp, other, &LIST, po(vec![PathSeg::Index(0)], Op::Set(s(&format!("x{v}")))));
                one(&mut lp, other, &TAGS, po(vec![], Op::Remove(tag)));
                lp.peers[by].clock.advance(1);
                for d in dels {
                    lp.peers[by].engine.revert(&d).unwrap();
                }
                for p in [by, other] {
                    marks[p].push(lp.peers[p].engine.now());
                }
                collect(&mut lp, by, &mut seen, &mut packs, &mut authors, &mut own);
                Some(other)
            }
            Step::TypedField { by, t, k, v } => {
                let mut m = Mutation::new();
                m.op(th(t), &MAP, PathOp { path: vec![PathSeg::Key(s(&format!("k{k}"))), PathSeg::Field(1)], op: Op::Set(Value::Int(v as i64)) }).unwrap();
                lp.peers[by].commit(m).unwrap().expect("a write");
                Some(by)
            }
            Step::Paged { by, t } => {
                let big: osis_base::ValueMap = (0..1100).map(|i| (s(&format!("key-{i:05}")), s(&"x".repeat(40)))).collect();
                let mut m = Mutation::new();
                m.set(th(t), &BIG, &Value::Map(big)).unwrap();
                let id = lp.peers[by].commit(m).unwrap().expect("a write");
                assert!(!crate::common::linked_blobs(&mut lp.peers[by].engine, &id).is_empty(), "paged");
                Some(by)
            }
            Step::Large { by, t } => {
                let mut m = Mutation::new();
                m.set(th(t), &BLOB, &Value::Bytes(vec![7; osis_base::format::CHUNK_THRESHOLD + 1])).unwrap();
                let id = lp.peers[by].commit(m).unwrap().expect("a write");
                assert!(!crate::common::linked_blobs(&mut lp.peers[by].engine, &id).is_empty(), "chunked");
                Some(by)
            }
            Step::LinkedLower { by, t, holder } => {
                let t = th(t);
                let scope = LoweringScope { roles: BTreeMap::from([(ids[holder], BTreeSet::from([t]))]), content: BTreeMap::from([(ids[holder], BTreeSet::from([t]))]) };
                let as_of = lp.peers[by].engine.now();
                let mut f = lp.peers[by].engine.frontier(&scope, as_of).unwrap();
                // padded with IDs no commit has, just past the threshold: these go in the vectors
                let mut i = 0u32;
                while osis_base::encode(&f.to_value()).len() <= osis_base::format::CHUNK_THRESHOLD {
                    for _ in 0..50 {
                        let b = i.to_be_bytes();
                        let mut id = [7; 32];
                        id[..4].copy_from_slice(&b);
                        f.commits.insert(CommitId(id));
                        i += 1;
                    }
                }
                let mut m = grant_write(&lp.peers[by].engine, t, ids[holder], None);
                m.frontier(osis_perm::Frontier::new(f.commits));
                let id = lp.peers[by].commit(m).unwrap().expect("a removal");
                assert!(lp.peers[by].engine.header(&id).unwrap().links.frontier.is_some(), "the frontier goes by link");
                Some(by)
            }
        };
        if let Some(i) = acted {
            collect(&mut lp, i, &mut seen, &mut packs, &mut authors, &mut own);
            if matches!(st, Step::Removals { .. }) {
                own_sets.push((0..base).chain(before..packs.len()).collect());
            }
            // a holds compaction tallies as a compaction: whether one commits follows the
            // history's roles and what it made, as for any other aspect
            let kind = if matches!(st, Step::CompactHolds { .. }) { "Compact".to_string() } else { format!("{st:?}") };
            let kind = kind.split(' ').next().unwrap().to_string() + if matches!(st, Step::Nested { text: true, .. }) { "(text)" } else if record { "(record)" } else { "" } + if unaimed { "(unaimed)" } else { "" } + if old { "(old)" } else { "" };
            match st {
                Step::Compact { t, .. } | Step::CompactHolds { t, .. } => {
                    let a = if let Step::Compact { op, .. } = st { aspect_of(*op) } else { ak("holds.0") };
                    let k = (format!("{:?}", things[t % things.len()]), a.as_str().to_string());
                    let could = packs.len() > before || !no.as_deref().is_some_and(|x| x.starts_with("Permission"));
                    *compacted_last.entry(k).or_default() |= could;
                }
                _ if packs.len() > before => compacted_last.clear(),
                _ => {}
            }
            let e = tally.kinds.entry(kind.clone()).or_default();
            e.0 += 1;
            if packs.len() > before {
                e.1 += 1;
            } else {
                *tally.refused.entry((kind, no.unwrap_or("no change".into()))).or_default() += 1;
            }
        }
        // every writer that applied a purge re-snapshots as node-sync does: a node that never
        // held a purged write (one missing when purged counts as never received and is not
        // fetched again) reads as its holders once it holds the snapshot (spec/history.md §8 Purge)
        for i in 0..3 {
            lp.peers[i].engine.purge_resnapshots().unwrap();
            collect(&mut lp, i, &mut seen, &mut packs, &mut authors, &mut own);
        }
    }
    tally.commits = (packs.len() - base) as u64;
    let mut settled_last: BTreeSet<(String, String)> = compacted_last.into_iter().filter(|x| x.1).map(|x| x.0).collect();
    // the fresh nodes' clock: the latest of the writers' (nothing parks for drift)
    let now = lp.peers.iter().map(|p| p.engine.now()).max().unwrap();
    for pk in &mut packs {
        if let Some(b) = forged.get(&pk.id) {
            pk.bytes = b.clone();
        }
    }
    // the nodes under test hold the things outside G and take their access first (`share_top`),
    // told of each (its granter's locator, followed): they enter those things by them
    let mut told: Vec<osis_blob::Locator> = Vec::new();
    for t in std::iter::once(&g).chain(&tops) {
        if let Some(l) = (0..3).find_map(|i| lp.peers[i].engine.locator(t, Vec::new()).ok().flatten()) {
            told.push(l);
        }
    }
    for t in &tops {
        reader.engine.hold(osis_base::Strong(*t)).unwrap();
    }
    for l in &told {
        reader.engine.follow_locator(l).unwrap();
    }
    let Access { grants: access } = access;
    for (_, pk) in &access {
        reader.receive(&pk.bytes, pk.blobs.clone()).unwrap();
    }
    // the nodes under test are sent what the units they come to sync carry, as each author
    // sees it (`LocalPeer::trimmed`), never another thing's content, which would wait there
    // (spec/commits.md §4 Outside the node closure): what they sync at any point while given
    // everything (twice over: a pack taken before what it waits on comes again), so a thing
    // read only for a while is sent too; the probe as it took the
    // setup's packs the first time kept for a written history
    let setup = written.then(|| format!("{seed}/{addenda}/{}/{tops:?}/{:?}/{:?}", now.0, access.iter().map(|(t, pk)| (*t, pk.id)).collect::<Vec<_>>(), packs[..base].iter().map(|pk| pk.id).collect::<Vec<_>>()));
    let synced: osis_engine::local_peer::Synced = {
        let mut build = || {
            let mut probe = under_test(reader.copy().unwrap(), now);
            for pk in &packs[..base] {
                let _ = probe.receive(&pk.bytes, pk.blobs.clone());
            }
            probe
        };
        let mut probe = match &setup {
            None => build(),
            Some(key) => kept(&format!("order::probe/{key}"), build),
        };
        let mut ever = osis_engine::local_peer::synced_by(&mut probe.engine).unwrap();
        for pk in packs[base..].iter().chain(&packs) {
            let _ = probe.receive(&pk.bytes, pk.blobs.clone());
            osis_engine::local_peer::join(&mut ever, &osis_engine::local_peer::synced_by(&mut probe.engine).unwrap());
        }
        ever
    };
    let packs: Vec<Package> = packs.iter().zip(&authors).map(|(pk, a)| {
        // by its author's node, else a node of the three holding it
        let by = (*a < 3).then_some(*a).or_else(|| (0..3).find(|i| lp.peers[*i].engine.header(&pk.id).is_some()));
        match by {
            Some(i) => lp.trimmed(i, pk, &synced).unwrap(),
            None => pk.clone(),
        }
    }).collect();
    // G and the things outside it the nodes under test hold, and the things minted with them as admin
    let roots: BTreeSet<Tid> = [g].into_iter().chain(tops.iter().copied()).collect();
    let minted: Vec<(Tid, Tid, CommitId)> = mint_admin.iter().filter_map(|(t, p)| made_by.get(t).map(|(_, id)| (*t, *p, *id))).chain(strong_in).collect();
    // a thing held only through strongs in `holds.0`s not settled is not: a node that dropped
    // such a strong while invalid holds the thing again only once it fetches it
    let mut apart: BTreeSet<Tid> = BTreeSet::new();
    loop {
        let unsettled = |p: &Tid| apart.contains(p) || !settled_last.contains(&(format!("{p:?}"), "holds.0".to_string()));
        let more: Vec<Tid> = minted.iter().map(|x| x.0).filter(|t| !apart.contains(t) && minted.iter().filter(|x| x.0 == *t).all(|x| unsettled(&x.1))).collect();
        if more.is_empty() {
            break;
        }
        apart.extend(more);
    }
    settled_last.retain(|k| !apart.iter().any(|t| format!("{t:?}") == k.0));
    let walk = std::sync::Arc::new(crate::held::Walk { roots, minted });
    let expires = packs.iter().map(|pk| osis_commit::CommitBlob::decode(&pk.bytes).ok().and_then(|b| b.header.expires)).collect();
    Played { walk, access, told, packs, expires, authors, base, things, now, tally, restored: Default::default(), judged: Default::default(), moved: Default::default(), dropped: Default::default(), steps_at, own_sets, settle_from: None, settled_last, withheld: 0, model: None, ingests: Default::default(), copies: Default::default(), reader: std::sync::Arc::new(std::sync::Mutex::new(reader)), writers: std::sync::Arc::new(std::sync::Mutex::new(std::mem::take(&mut lp.peers))), setup }
}

/// The node `build` makes, built once per process under `key` (`osis_base::copying::cached`):
/// a copy of it, going on as it would (notes/test-harnesses.md, Copied worlds).
fn kept(key: &str, build: impl FnOnce() -> Peer) -> Peer {
    osis_base::copying::cached(key, build, |p: &mut Peer| p.copy().unwrap())
}

/// Per body (commit, thing, aspect): when it was replaced, for keep-for-D (spec/history.md §1).
type Replaced = BTreeMap<(CommitId, Tid, Ak), Option<osis_base::Ts>>;

fn replaced_of(e: &mut osis_engine::Engine) -> Replaced {
    let mut out = Replaced::new();
    for id in e.commit_ids() {
        let Some(h) = e.header(&id) else { continue };
        for a in &h.aspects {
            out.insert((id, a.tid, a.ak.clone()), e.replaced_at(&id, &a.tid, &a.ak).unwrap());
        }
    }
    out
}
/// What a node shows its user, from the API alone: each aspect's read (or the error reading it)
/// and each of the history's things' roster, keyed by (thing, aspect) as printed (`ROSTER` for a
/// roster). An aspect a node holds nothing of reads `Ok(None)`.
type Shown = BTreeMap<(String, String), Shows>;

/// One thing a node shows: a read, compared as a value and printed only for a message (printing
/// every read was a fifth of `held_set_decides_exhaustive`), or an error or roster as printed.
#[derive(Clone, PartialEq, Hash)]
enum Shows {
    Read(Option<Value>),
    Printed(String),
}

impl std::fmt::Display for Shows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Shows::Read(v) => write!(f, "Ok({v:?})"),
            Shows::Printed(s) => f.write_str(s),
        }
    }
}

impl std::fmt::Debug for Shows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}

/// As printed, for the scripted examples that name what a node reads.
impl PartialEq<&str> for Shows {
    fn eq(&self, other: &&str) -> bool {
        let printed = self.to_string();
        printed == *other
    }
}

const ROSTER: &str = "roster";
const NOTHING: Shows = Shows::Read(None);

fn shown(p: &mut Peer, things: &[Tid]) -> Shown {
    let e = &mut p.engine;
    let mut out = Shown::new();
    for (t, a) in e.all_aspects().unwrap() {
        let v = match e.get(&t, &a) {
            Ok(v) => Shows::Read(v),
            Err(err) => Shows::Printed(format!("{:?}", Err::<(), _>(err))),
        };
        out.insert((format!("{t:?}"), a.as_str().to_string()), v);
    }
    for t in things {
        out.insert((format!("{t:?}"), ROSTER.to_string()), Shows::Printed(format!("{:?}", e.roster(t))));
    }
    out
}

/// The first key where `got` shows other than `want`, outside `skip`.
fn shown_differs(want: &Shown, got: &Shown, skip: &dyn Fn(&(String, String)) -> bool) -> Option<String> {
    let of = |m: &Shown, k: &(String, String)| m.get(k).cloned().unwrap_or(NOTHING);
    want.keys().chain(got.keys()).find(|k| of(want, k) != of(got, k) && !skip(k)).map(|k| format!("{} {}:\n  want {}\n  got  {}", k.0, k.1, of(want, k), of(got, k)))
}

/// What a node holding `held` and keeping every body shows (`keep_bodies`): what each node given
/// those commits is judged against, so that arrival orders agree because each equals it.
struct Oracle {
    held: Vec<usize>,
    /// At `played.now`, and at `later_than` (every bound and expiry past).
    now: Shown,
    later: Shown,
}

fn oracle(played: &Played, held: &[usize]) -> Oracle {
    let mut p = made(played);
    p.engine.keep_bodies(true);
    // a forged package may be refused, never fail the node
    for &i in held {
        let pk = &played.packs[i];
        received(&mut p, &pk.bytes, pk.blobs.clone());
    }
    p.tick().unwrap();
    pass_end(&mut p);
    crate::disputes::walk_sides(&mut p);
    // a purge drops at this node too: what one that fell left missing comes back as anywhere
    fetch_missing(&mut p, played, held);
    let now = shown(&mut p, &played.things);
    p.clock.set(later_than(played));
    p.tick().unwrap();
    fetch_missing(&mut p, played, held);
    let later = shown(&mut p, &played.things);
    Oracle { held: held.to_vec(), now, later }
}

/// Past every keep bound and expiry the ops draw (30 min) from any death by `played.now`; close
/// enough that a body held long past its bound shows.
fn later_than(played: &Played) -> Time {
    Time(played.now.0 + 2 * HOUR)
}

/// The sync exchange, as a node's sync makes it: every held
/// commit the node itself counts a part of missing is fetched again from the peer (the history's
/// packs, which a peer holding the unit keeps), until none is or a round changes nothing; then
/// the pass ends (`Engine::settle_needs`: a copy may bring back what nothing held needs). Only the
/// node's own count and pulls (`give`) decide: a node that fails to count a body missing never
/// gets it back.
fn fetch_missing(p: &mut Peer, played: &Played, held: &[usize]) {
    // a part missing, or a snapshot held as its leftover lacking a write no longer gone (its
    // purge fell): each counts as never received for fetching (spec/history.md §8 Falling, as
    // node-sync's `read_facts` judges it)
    let missing = |p: &mut Peer| -> BTreeSet<CommitId> {
        let mut out: BTreeSet<CommitId> = p.engine.commit_parts_missing().into_iter().filter(|(_, m)| !m.is_empty()).map(|(c, _)| c).collect();
        for &i in held {
            let id = played.packs[i].id;
            let n = p.engine.header(&id).map_or(0, |h| h.aspects.len());
            if (0..n).any(|ai| p.engine.part_short(&id, ai)) {
                out.insert(id);
            }
        }
        out
    };
    let mut was = missing(p);
    while !was.is_empty() {
        for &i in held.iter().filter(|&&i| was.contains(&played.packs[i].id)) {
            let pk = &played.packs[i];
            give(played, p, &pk.bytes, pk.blobs.clone());
        }
        p.reexamine().unwrap();
        let now = missing(p);
        if now == was {
            break;
        }
        was = now;
    }
    // the exchange is a pass: what it brought that nothing held needs goes
    pass_end(p);
}

/// The units node `p` syncs (`Engine::sync_set`).
fn synced(p: &mut Peer) -> BTreeSet<osis_engine::sync::Unit> {
    p.engine.sync_set().map(|s| s.ids.keys().copied().collect()).unwrap_or_default()
}

/// Node `p` receives a package: a forged or unjudgeable one may be refused, but never fail the
/// node (a local error, `Corrupt` among them, would leave it never holding the commit: a read
/// difference far from its cause).
fn received(p: &mut Peer, bytes: &[u8], blobs: Vec<(osis_base::BlobId, Vec<u8>)>) {
    if let Err(e) = p.receive(bytes, blobs) {
        assert_ne!(osis_base::Classified::class(&e), osis_base::ErrorClass::Local, "receiving fails the node: {e}");
    }
}

/// Node `p` receives a package, as node-sync gives it: then each unit it pulled anew
/// (spec/sync-judgement.md §4 Dropped bodies: a strong newly reaching a thing whose content it
/// does not hold) or that joined its sync set (spec/sync-streams.md §4 Joining: from the start, a
/// unit it stopped included, spec/sync-set.md §3 Stopping) lists again every entry its sources
/// hold: here every pack of the history the node was given (`Peer::given`; later ones arrive in
/// their turn), again until no pull from the start is left.
fn give(played: &Played, p: &mut Peer, bytes: &[u8], blobs: Vec<(osis_base::BlobId, Vec<u8>)>) {
    let mut before = synced(p);
    received(p, bytes, blobs);
    // each round pulls only for a unit newly synced or a strong newly in the node closure,
    // brought by the round before: at most a round per pack given and one more
    for _ in 0..=played.packs.len() {
        let now = synced(p);
        let joined = now.difference(&before).next().is_some();
        before = now;
        if !std::mem::take(&mut p.pulled_anew).is_empty() | joined {
            // a source keeps no commit past its expiry (spec/history.md §9)
            let now = p.engine.now().0;
            let again: Vec<&Package> = played.packs.iter().zip(&played.expires).filter(|(pk, e)| p.given.contains(&pk.id) && e.is_none_or(|t| t > now)).map(|x| x.0).collect();
            for pk in again {
                received(p, &pk.bytes, pk.blobs.clone());
            }
        } else {
            return;
        }
    }
    panic!("still pulling from the start after a round per pack given");
}

/// A pass ends, as at a node's sync with no source in flight (spec/sync-set.md §3 Release: at
/// once): a loss of read access judged before it drops (`Engine::role_duties`, spec/keys.md
/// §15 Lost access, When it learns it: a complete pass begun after the loss ended), every thing
/// that left the node closure is released, then what the pass brought that nothing held needs
/// goes (`Engine::settle_needs`). Without the drop a node given a grant and then its removal
/// keeps the secrets the grant gave and reads on, where one given the removal first never took
/// them; without the release a thing a strong held for a while (until a removal arrived
/// invalidating it) stays, one never held goes: what a node holds would follow arrival order.
fn pass_end(p: &mut Peer) {
    p.engine.role_duties().unwrap();
    let left: BTreeSet<Tid> = p.engine.left_closure();
    p.engine.released(&left).unwrap();
    p.engine.settle_needs().unwrap();
}

/// P3: no value of a delta past its expiry, or that a held purge request drops, is left in
/// the state or in a held body (spec/history.md Final, spec/history.md §9).
fn value_past_end(p: &mut Peer, played: &Played, now: Time) -> Option<String> {
    let e = &mut p.engine;
    let mut ids = e.commit_ids();
    ids.sort();
    let requests: Vec<CommitId> = ids.iter().filter(|c| e.header(c).is_some_and(|h| !h.purge.is_empty())).copied().collect();
    for id in &ids {
        let Some(h) = e.header(id) else { continue };
        for a in &h.aspects {
            let expired = h.expires.is_some_and(|t| t <= now.0);
            let purged = requests.iter().find(|pc| e.purge_stands(pc, id, &a.tid, &a.ak));
            if !expired && purged.is_none() {
                continue;
            }
            played.judged[1].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if let Some(w) = e.value_held_of(id, &a.tid, &a.ak).unwrap() {
                return Some(format!("{w} holds a value of {id:?} ({:?}) {:?} {}, expired {expired}, purged by {purged:?}", h.kind, a.tid, a.ak.as_str()));
            }
        }
    }
    let pending: Vec<CommitId> = e.pending().into_iter().map(|x| x.0).collect();
    for id in pending {
        if let Some(w) = e.pending_value_past_end(&id, now).unwrap() {
            return Some(format!("the waiting copy of {id:?} holds a value: {w}"));
        }
    }
    None
}

/// `Cfg::model`: where the node and held-model judge what it holds differently (`held::compare`);
/// with `drops`, the node's covered drops since the last call are judged too; `quiet` after a
/// pass end with nothing since.
fn model_differs(p: &mut Peer, played: &Played, drops: Option<&mut crate::held::Drops>, quiet: bool) -> Option<String> {
    let m = played.model.as_ref()?;
    let mut cov = crate::held::Coverage::default();
    let d = crate::held::compare(&mut p.engine, &m.0, &mut cov, drops, quiet.then_some(&*played.walk));
    m.1.lock().unwrap().add(&cov);
    d
}

/// The per-node properties of node `p`, given the commits keep-everything node `o` holds as a
/// delivery `w` (from the history) describes, at `played.now` and again at `later_than`:
/// - held-model's judgment (`Cfg::model`, `held::compare`);
/// - the permission index equals its walk from scratch;
/// - after the sync exchange (`fetch_missing`), it shows what `o` shows, but on an aspect a part
///   Before the exchange a node may rightly show less: a body dropped under a
///   snapshot that later fell, an edit dropped while it did not count, a purge that fell, each
///   missing until a copy arrives or a writer next compacts (spec/overview.md Determinism),
///   so in a `settled` history (every writer compacts last) it shows what `o` does before too, but
///   on an aspect no writer is left to compact;
/// - P3 `value_past_end`, before and after the exchange: no purged or expired value is held.
///
/// Leaves `p` past `later_than`, having fetched.
fn node_checks(p: &mut Peer, played: &Played, o: &Oracle) -> Result<(), String> {
    let at = |p: &mut Peer, want: &Shown, when: &str| -> Result<(), String> {
        let at = p.engine.now();
        value_past_end(p, played, at).or_else(|| model_differs(p, played, None, true)).map_or(Ok(()), |d| Err(format!("{when}: {d}")))?;
        if p.engine.perm_digest(false) != p.engine.perm_digest(true) {
            return Err(format!("{when}: the permission index differs from its walk from scratch"));
        }
        // the engine side of the joint property (spec/sync-judgement.md §2 Evidence of a unit)
        if let Some(d) = p.engine.check_evidence().unwrap() {
            return Err(format!("{when}: evidence: {d}"));
        }
        let before = shown(p, &played.things);
        // every writer compacted last: nothing is left apart until a copy arrives, on the aspects
        // a writer compacted (rosters: role commits are never dropped)
        let unsettled = |k: &(String, String)| k.1 != ROSTER && !played.settled_last.contains(k);
        if let Some(d) = shown_differs(want, &before, &unsettled).filter(|_| played.settle_from.is_some()) {
            return Err(format!("{when}, settled: shows other than the node keeping every body: {d}"));
        }
        fetch_missing(p, played, &o.held);
        let after = shown(p, &played.things);
        if let Some(d) = value_past_end(p, played, at) {
            return Err(format!("{when}, after the sync exchange: {d}"));
        }
        played.judged[0].fetch_add(after.len() as u64, std::sync::atomic::Ordering::Relaxed);
        if let Some(d) = shown_differs(want, &after, &|_| false) {
            return Err(format!("{when}, after the sync exchange: shows other than the node keeping every body: {d}"));
        }
        let back = after.iter().filter(|(k, v)| before.get(*k) != Some(*v)).count();
        played.restored.fetch_add(back as u64, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    };
    at(p, &o.now, "now")?;
    p.clock.set(later_than(played));
    p.tick().unwrap();
    // with no pass in flight, what the tick took out of the node closure is released at once
    // (spec/sync-set.md §3 Release)
    pass_end(p);
    drop_covered(played, p);
    at(p, &o.later, "later")?;
    forgetting_alike(p, played)
}

/// spec/validity.md §4 What gives: another's role commit giving nothing here goes whole with its
/// last entry (`release_entry`, as sync does past its bringer's budget) and nothing read moves
/// with it: the node shows and lists the disputes it did, so what it keeps of another side (a
/// dispute's contested write) is all its reading needs, whoever wrote the rest.
fn forgetting_alike(p: &mut Peer, played: &Played) -> Result<(), String> {
    let idle: Vec<CommitId> = p.engine.commit_ids().into_iter().filter(|c| p.engine.header(c).is_some_and(|h| h.kind.is_role()) && !p.engine.gives(c)).collect();
    if idle.is_empty() {
        return Ok(());
    }
    let (shows, listed) = (shown(p, &played.things), crate::disputes::listed(p));
    for c in &idle {
        p.engine.release_entry(c).unwrap();
    }
    if let Some(d) = shown_differs(&shows, &shown(p, &played.things), &|_| false) {
        return Err(format!("forgetting role commits giving nothing ({}) moved a read: {d}", idle.len()));
    }
    let now = crate::disputes::listed(p);
    if now != listed {
        return Err(format!("forgetting role commits giving nothing moved the disputes:\n  want {listed:?}\n  got  {now:?}"));
    }
    Ok(())
}

/// `node_checks` of a fresh node given `order` (all of it held) on `way`, against the
/// keep-everything node holding the same commits.
fn order_checks(played: &Played, order: &[usize]) -> Result<(), String> {
    let mut held = order.to_vec();
    held.sort();
    let o = oracle(played, &held);
    let mut p = deliver(played, order);
    node_checks(&mut p, played, &o)
}

/// A node given `order` (all of it held) that reopens after every ingest passes `node_checks`
/// against `o`, as every node given it without reopening does: a reopen moves where pending
/// commits apply (so when a part dropped while invalid is valid again), never what the node shows
/// once it has fetched what it counts missing.
fn reopens_alike(played: &Played, order: &[usize], o: &Oracle) -> Result<(), String> {
    let mut p = deliver_with(played, order, None, None, None, &mut |p| p.engine.reload().unwrap());
    node_checks(&mut p, played, o)
}

/// A node holding what peers keep once covered bodies go (spec/validity.md §1.7 Frontier: a frontier
/// lists commit IDs; §2.6: a valid snapshot vouches for what it carries): every role commit and
/// snapshot whole, each other commit without the parts a held snapshot covers at the node keeping
/// every body, on the walk's side of each dispute as every node checked (none of it when that leaves
/// no part), as made. `node_checks` it against `o`, the
/// whole set's keep-everything node; how many parts it left out.
fn covered_away(played: &Played, o: &Oracle) -> Result<usize, String> {
    let mut full = fresh(played);
    full.engine.keep_bodies(true);
    for pk in &played.packs {
        received(&mut full, &pk.bytes, pk.blobs.clone());
    }
    full.reexamine().unwrap();
    crate::disputes::walk_sides(&mut full);
    let snaps: Vec<(CommitId, Tid, Ak)> = full.engine.commit_ids().iter().filter_map(|c| full.engine.header(c).filter(|h| h.kind.is_compaction()).map(|h| h.aspects.iter().map(|a| (*c, a.tid, a.ak.clone())).collect::<Vec<_>>())).flatten().collect();
    let mut packs = played.packs.clone();
    let (mut order, mut ais, mut left) = (Vec::new(), BTreeMap::new(), 0);
    for (i, pk) in played.packs.iter().enumerate() {
        let h = full.engine.header(&pk.id).filter(|h| !h.kind.is_role() && !h.kind.is_compaction());
        let covered: BTreeSet<usize> = h.as_ref().map_or(BTreeSet::new(), |h| (0..h.aspects.len()).filter(|ai| snaps.iter().any(|(s, t, k)| *t == h.aspects[*ai].tid && *k == h.aspects[*ai].ak && full.engine.covered(s, &pk.id, t, k).unwrap() == Some(true))).collect());
        if covered.is_empty() {
            order.push(i);
            continue;
        }
        let mut b = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
        let had = b.parts.len();
        b.parts.retain(|p| !covered.contains(&p.ai));
        left += had - b.parts.len();
        if had > 0 && b.parts.is_empty() {
            continue;
        }
        ais.insert(i, b.parts.iter().map(|p| p.ai).collect::<BTreeSet<usize>>());
        packs[i].bytes = b.encode();
        order.push(i);
    }
    let away = Played { packs, ..played.clone() };
    let mut p = deliver(&away, &order);
    node_checks(&mut p, played, o)?;
    Ok(left)
}

const FRESH: u64 = 0x5eed_f00d;

/// The history as the seed's fresh nodes get it: as made, or (`!settled`, by `seed % 3` unless
/// `away` or `every_seed`) half of the commits with parts on several aspects held in part for good
/// (the first such commit always when `away`). As made when `settled`: a part a node never got is
/// not held before the sync exchange, so no compaction settles it there (a `required^.0` body,
/// never snapshotted, changes validity on its own), spec/overview.md Determinism: the node
/// reads as if it never had it until it arrives.
fn withhold(mut played: Played, seed: u64, cfg: Cfg) -> Played {
    let Cfg { settled, away, every_seed, .. } = cfg;
    let mut rng = Rng(seed.wrapping_mul(0x2545_f491_4f6c_dd1d) | 1);
    if settled || !(every_seed || away || !seed.is_multiple_of(3)) {
        return played;
    }
    let mut first = away;
    for i in played.base..played.packs.len() {
        let mut b = osis_commit::CommitBlob::decode(&played.packs[i].bytes).unwrap();
        let ais: BTreeSet<usize> = b.parts.iter().map(|x| x.ai).collect();
        if ais.len() > 1 && (std::mem::take(&mut first) || rng.below(2) == 0) {
            let keep = ais.iter().copied().nth(rng.below(ais.len() as u64) as usize).unwrap();
            b.parts.retain(|x| x.ai == keep);
            played.packs[i].bytes = b.encode();
            played.withheld += 1;
        }
    }
    played
}

/// A move of a delivery: pack `i` ingested whole, or (`Some(ai)`) with its parts on its `ai`th
/// aspect only, the rest of the commit arriving late (spec/commits.md §4: a late delta joins on
/// arrival); or the delivery's end (`finish`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Move {
    Ingest(usize, Option<usize>),
    Finish { late: bool },
}

/// The ingests delivering `order`: each pack whole or, with `split` (late parts), each commit
/// with parts on several aspects first with those of one of them, the rest of it as late parts at
/// the end (before a settled history's settling tail), in reverse. Each pick is drawn from `split`
/// and the moves before it, so deliveries sharing a prefix share its picks (`Tree`).
fn ingests(played: &Played, order: &[usize], split: Option<u64>) -> Vec<Move> {
    let mix = |h: u64, m: &Move| -> u64 {
        let (i, ai) = match m {
            Move::Ingest(i, ai) => (*i as u64 + 1, ai.map_or(0, |a| a as u64 + 1)),
            Move::Finish { .. } => (0, 0),
        };
        (h ^ i.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ ai.wrapping_mul(0xbf58_476d_1ce4_e5b9)).wrapping_mul(0x94d0_49bb_1331_11eb).rotate_left(29)
    };
    let (mut out, mut late, mut h) = (Vec::new(), Vec::new(), split.unwrap_or(0));
    let push = |out: &mut Vec<Move>, m: Move, h: &mut u64| {
        *h = mix(*h, &m);
        out.push(m);
    };
    for &i in order {
        if played.settle_from.is_some_and(|f| i >= f) {
            for j in std::mem::take(&mut late).into_iter().rev() {
                push(&mut out, Move::Ingest(j, None), &mut h);
            }
        }
        let mut ai = None;
        if split.is_some() {
            let b = osis_commit::CommitBlob::decode(&played.packs[i].bytes).unwrap();
            let ais: BTreeSet<usize> = b.parts.iter().map(|x| x.ai).collect();
            if ais.len() > 1 {
                let pick = Rng(mix(h, &Move::Ingest(i, None)) | 1).below(ais.len() as u64) as usize;
                ai = ais.iter().copied().nth(pick);
                late.push(i);
            }
        }
        push(&mut out, Move::Ingest(i, ai), &mut h);
    }
    for j in late.into_iter().rev() {
        push(&mut out, Move::Ingest(j, None), &mut h);
    }
    out
}

/// The node every delivery starts from.
fn judged_node(played: &Played) -> Peer {
    fresh(played)
}

/// For a written history (`Played::setup`) whose delivery `moves` takes the setup's commits
/// first, as made: a copy of the judged node that took them (`kept`, by the setup and those
/// commits as given), for the moves after them.
fn after_setup(played: &Played, moves: &[Move]) -> Option<Peer> {
    let b = played.base;
    let setup = played.setup.as_ref().filter(|_| b > 0 && moves.len() >= b && moves[..b].iter().enumerate().all(|(i, m)| *m == Move::Ingest(i, None)))?;
    let mut h = osis_base::hash::Hasher::new();
    for pk in &played.packs[..b] {
        h.update(&(pk.bytes.len() as u64).to_le_bytes()).update(&pk.bytes);
        for (id, blob) in &pk.blobs {
            h.update(&id.0).update(&(blob.len() as u64).to_le_bytes()).update(blob);
        }
    }
    let given = osis_base::hex::encode(&h.finalize());
    Some(kept(&format!("order::judged/{setup}/{given}"), || {
        let mut p = judged_node(played);
        for i in 0..b {
            take_move(played, &mut p, Move::Ingest(i, None));
        }
        p
    }))
}

/// Node `p` takes ingest `m` (`Move::Ingest`).
fn ingest(played: &Played, p: &mut Peer, m: Move) {
    let Move::Ingest(i, ai) = m else { unreachable!("{m:?} is no ingest") };
    let pk = &played.packs[i];
    played.ingests.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    match ai {
        None => give(played, p, &pk.bytes, pk.blobs.clone()),
        Some(ai) => {
            let mut b = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
            b.parts.retain(|x| x.ai == ai);
            give(played, p, &b.encode(), pk.blobs.clone())
        }
    }
}

/// What a judged node does after every ingest and clock move: takes the walk's side in each
/// dispute it detected (`disputes::walk_sides`), so its trust set is empty wherever it is judged
/// (spec/validity.md §5.1 Trust set), and runs sync's covered drops (`drop_covered`; `drops` first notes
/// the parts it holds other than whole, `held::Drops::before`, so held-model judges each drop by
/// the part as it was just before).
fn settle(played: &Played, p: &mut Peer, drops: Option<&std::cell::RefCell<crate::held::Drops>>) {
    crate::disputes::walk_sides(p);
    if let Some(d) = drops {
        d.borrow_mut().before(&p.engine);
    }
    drop_covered(played, p);
}

/// A delivery's end (`each` after each step): a late-parts delivery reexamines, then what is due
/// runs and the pass ends (`Engine::settle_needs`), as a node runs it before every read (a purge request's floor passing judges its
/// purge-on-replace bodies again, spec/history.md §4). Then the wakes have missed nothing a full
/// scan of the pending commits would apply: checked once a delivery, at its end, where a wake lost
/// on the way shows unless a later wake made it up (a scan after every ingest cost a quarter of
/// `held_set_decides_plain`).
fn finish(p: &mut Peer, late: bool, each: &mut dyn FnMut(&mut Peer)) {
    each(p);
    if late {
        let _ = p.reexamine();
        each(p);
    }
    p.tick().unwrap();
    // the pass ended: what left the node closure is released, what it brought that nothing
    // held needs goes
    pass_end(p);
    each(p);
    let lost = p.engine.lost_wakes().unwrap();
    assert!(lost.is_empty(), "applied by a full scan, missed by the wakes: {lost:?}");
}

/// A fresh node given `packs` in `order` (from the setup taken, `after_setup`).
fn deliver(played: &Played, order: &[usize]) -> Peer {
    let path = ingests(played, order, None);
    match after_setup(played, &path) {
        Some(p) => deliver_on(played, p, &path[played.base..], false, None, None, &mut |_| {}),
        None => deliver_on(played, judged_node(played), &path, false, None, None, &mut |_| {}),
    }
}

/// A delivery's clock (`deliver_with`): the first `at` ingests at wall time `early`, then the
/// clock moves to the history's end (`tick`: the expiries, purge-on-replace drops and drift parks
/// due in between run) and the rest arrive.
#[derive(Clone, Copy, Debug)]
struct Clock {
    at: usize,
    early: Time,
}

/// A seeded clock for delivering `order` (`deliver_with`): a split after 1 to all of its
/// commits, and an early time around the latest `ts` of the commits before it: just after (a
/// one-second expiry or keep bound may pass at the move), just before (those commits ahead of
/// the clock, within drift), up to an hour after, or anywhere from an hour before the first
/// commit to the end (commits parked for drift).
fn clock_of(played: &Played, order: &[usize], rng: &mut Rng) -> Clock {
    let ts = |i: usize| osis_commit::CommitBlob::decode_stored(&played.packs[i].bytes).map_or(0, |b| b.header.ts.wall_ms().0);
    let at = 1 + rng.below(order.len() as u64) as usize;
    let last = order[..at].iter().map(|&i| ts(i)).max().unwrap_or(0);
    let first = order.iter().map(|&i| ts(i)).min().unwrap_or(0).saturating_sub(HOUR);
    let early = match rng.below(4) {
        0 => last + rng.below(2_000),
        1 => last.saturating_sub(rng.below(2_000)),
        2 => last + rng.below(HOUR),
        _ => first + rng.below(played.now.0.saturating_sub(first) + 1),
    };
    Clock { at, early: Time(early.min(played.now.0)) }
}

/// Covered drops (`crate::covered::drop_all_covered`), run where a node would drop: after each ingest and each tick, so the judged nodes drop what the snapshots and
/// own replaces they hold let them, and held-model judges each drop (`held::compare`).
fn drop_covered(played: &Played, p: &mut Peer) {
    let n = crate::covered::drop_all_covered(&mut p.engine).unwrap().len();
    played.dropped.fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
}

/// A `Clock`'s move: node `p`'s clock to `played.now` and what is due run, counted in
/// `played.moved` when a state or the index changed (a coverage tally, compared nowhere).
fn move_clock(played: &Played, p: &mut Peer) {
    let states = |p: &mut Peer| -> Vec<String> { p.engine.all_aspects().unwrap().into_iter().map(|(t, a)| format!("{:?}", p.engine.state(&t, &a).unwrap())).collect() };
    let (before, index) = (states(p), p.engine.index_digest());
    p.clock.set(played.now);
    p.tick().unwrap();
    if states(p) != before || !index.diff(&p.engine.index_digest()).is_empty() {
        played.moved.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// A fresh node (`judged_node`) given `packs` in `order` (with `split`, late parts: `ingests`),
/// settling (`settle`) and calling `each` after every ingest; with `clock`, the first ingests at an
/// earlier time (`Clock`). The node is made at `played.now` either way and its clock set back, so
/// its own things are the same as every fresh node's.
fn deliver_with(played: &Played, order: &[usize], split: Option<u64>, clock: Option<Clock>, drops: Option<&std::cell::RefCell<crate::held::Drops>>, each: &mut dyn FnMut(&mut Peer)) -> Peer {
    let path = ingests(played, order, split);
    let p = if clock.is_some() { fresh(played) } else { judged_node(played) };
    deliver_on(played, p, &path, split.is_some(), clock, drops, each)
}

/// `deliver_with` from node `p`, its moves `path` (late parts among them when `late`).
fn deliver_on(played: &Played, mut p: Peer, path: &[Move], late: bool, clock: Option<Clock>, drops: Option<&std::cell::RefCell<crate::held::Drops>>, each: &mut dyn FnMut(&mut Peer)) -> Peer {
    let mut each = |p: &mut Peer| {
        settle(played, p, drops);
        each(p)
    };
    if let Some(c) = clock {
        p.clock.set(c.early);
    }
    for (done, &m) in path.iter().enumerate() {
        if clock.is_some_and(|c| c.at == done) {
            move_clock(played, &mut p);
        }
        ingest(played, &mut p, m);
        each(&mut p);
    }
    if clock.is_some_and(|c| c.at >= path.len()) {
        move_clock(played, &mut p);
        each(&mut p);
    }
    finish(&mut p, late, &mut each);
    p
}

/// What a delivery in a `Tree` is for, judged at its end (`check_orders`): held set `h`'s `k`th
/// order as it is or with late parts, the `k`th rest after it, its reference.
#[derive(Clone, Copy, Debug)]
enum End {
    Order(usize, usize),
    Late(usize, usize),
    Rest(usize, usize),
    Reference(usize),
}

/// Where a check ranks among a seed's (its first failure is the one reported): held set, kind
/// (an order as it is, with late parts, at an earlier clock, a rest, reopening, the reference),
/// index.
type Key = (usize, u8, usize);

impl End {
    /// What its check is a function of besides the node: the check (an order's, with its reopen;
    /// the other ends' `node_checks`) and the oracle judging it.
    fn class(self) -> (u8, usize) {
        match self {
            End::Order(h, _) => (0, h),
            End::Late(h, _) => (1, h),
            End::Rest(..) => (1, 0),
            End::Reference(h) => (5, h),
        }
    }

    fn key(self) -> Key {
        match self {
            End::Order(h, k) => (h, 0, k),
            End::Late(h, k) => (h, 1, k),
            End::Rest(h, k) => (h, 3, k),
            End::Reference(h) => (h, 5, 0),
        }
    }
}

/// A seed's deliveries as a tree of their moves (`deliver_with` without clock or `each`): a prefix
/// shared by several is taken once, by one node copied (`Peer::copy`, a node going on as the
/// original would) for each way on from where they part.
#[derive(Default)]
struct Tree {
    kids: BTreeMap<Move, Tree>,
    ends: Vec<End>,
    /// `Tree::shape`, once asked.
    shape: std::sync::OnceLock<u64>,
}

impl Tree {
    fn add(&mut self, played: &Played, order: &[usize], split: Option<u64>, end: End) {
        let mut t = self;
        for m in ingests(played, order, split).into_iter().chain([Move::Finish { late: split.is_some() }]) {
            t = t.kids.entry(m).or_default();
        }
        t.ends.push(end);
    }

    /// A digest of its moves and its ends' classes (`End::class`), every way down: from equal nodes,
    /// two trees of one shape reach equal nodes judged alike.
    fn shape(&self) -> u64 {
        *self.shape.get_or_init(|| {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            let mut ends: Vec<(u8, usize)> = self.ends.iter().map(|e| e.class()).collect();
            ends.sort();
            ends.hash(&mut h);
            for (m, kid) in &self.kids {
                (m, kid.shape()).hash(&mut h);
            }
            h.finish()
        })
    }

    /// How many ends it has, every way down.
    fn count(&self) -> u64 {
        self.ends.len() as u64 + self.kids.values().map(Tree::count).sum::<u64>()
    }

    /// Its first end by rank (`End::key`).
    fn first(&self) -> End {
        self.ends.iter().copied().chain(self.kids.values().map(Tree::first)).min_by_key(|e| e.key()).expect("a tree ends")
    }
}

/// A task of `walk`: the tree below a node, from a node at a branch (`At`) given the move into
/// it; an end; a task of its own.
enum Task<'t> {
    Down(&'t Tree, Option<Move>, std::sync::Arc<At>),
    End(End, std::sync::Arc<At>),
    Job(usize),
}

/// A node at a branch and how many ways on have yet to take it: each takes a copy but the last,
/// which takes the node itself, so a branch of n ways makes n - 1 copies however its tasks
/// interleave on the pool's threads.
struct At(std::sync::Mutex<(Option<Peer>, usize)>);

impl At {
    fn new(p: Peer, ways: usize) -> std::sync::Arc<At> {
        std::sync::Arc::new(At(std::sync::Mutex::new((Some(p), ways))))
    }
}

/// The node at a branch, for one way on (`At`).
fn take_node(played: &Played, at: &At) -> Peer {
    let mut a = at.0.lock().unwrap_or_else(|e| e.into_inner());
    a.1 -= 1;
    if a.1 == 0 {
        return a.0.take().unwrap();
    }
    played.copies.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    a.0.as_mut().unwrap().copy().unwrap()
}

/// Node `p` takes move `m`, as `deliver_with` without clock or `each`.
fn take_move(played: &Played, p: &mut Peer, m: Move) {
    match m {
        Move::Ingest(..) => {
            ingest(played, p, m);
            settle(played, p, None);
        }
        Move::Finish { late } => finish(p, late, &mut |p| settle(played, p, None)),
    }
}

/// A check outside a `Tree` (`walk`).
type Job<'j> = (Key, Box<dyn Fn() -> Result<Seen, String> + Sync + 'j>);

/// Every delivery of `tree` from a fresh node (`judged_node`), each judged at its end by `end`,
/// and `jobs`, on up to `threads` threads (`pool`): every result, by key. With `alike`, the walk is
/// over the tree's nodes up to equality (`node_key`; every move and check is a function of the node
/// it starts from): an end is judged once per class and node, and a branch walked once per shape
/// and node (`Tree::shape`); what goes unwalked counts in `Seen::alike`.
fn walk(played: &Played, tree: &Tree, threads: usize, jobs: &[Job], alike: bool, end: &(dyn Fn(End, Peer) -> Result<Seen, String> + Sync)) -> Vec<(Key, Result<Seen, String>)> {
    let out = std::sync::Mutex::new(Vec::new());
    // a shrink's candidate (`SHRINKING`) stops at its first failure: no task starts after one
    let (stop_first, stopped) = (SHRINKING.get(), std::sync::atomic::AtomicBool::new(false));
    let put = |k: Key, r: Result<Seen, String>| {
        if stop_first && r.is_err() {
            stopped.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        out.lock().unwrap_or_else(|e| e.into_inner()).push((k, r));
    };
    let met = std::sync::Mutex::new(std::collections::HashSet::new());
    // whether node `p` is the first met of `what` (an end's class or a branch's shape)
    let first = |what: (u8, u64), p: &mut Peer| !alike || met.lock().unwrap().insert((what, node_key(played, p)));
    let judge = |e: End, mut p: Peer| -> Result<Seen, String> {
        let (c, h) = e.class();
        match first((c, h as u64), &mut p) {
            true => end(e, p),
            false => Ok(Seen { alike: 1, ..Seen::default() }),
        }
    };
    let mut tasks: Vec<Task> = (0..jobs.len()).map(Task::Job).collect();
    // the way down taking the setup first, as made, with no branch or end before it is through,
    // from the node that took it (`after_setup`); the root, a branch then, to the other ways
    let mut setup = (tree, Vec::new());
    while setup.1.len() < played.base && (setup.1.is_empty() || setup.0.ends.is_empty() && setup.0.kids.len() == 1) {
        let m = Move::Ingest(setup.1.len(), None);
        let Some(kid) = setup.0.kids.get(&m) else { break };
        setup = (kid, [setup.1, vec![m]].concat());
    }
    match after_setup(played, &setup.1) {
        None => tasks.push(Task::Down(tree, None, At::new(judged_node(played), 1))),
        Some(p) => {
            let after = Task::Down(setup.0, None, At::new(p, 1));
            if tree.kids.len() == 1 && tree.ends.is_empty() {
                tasks.push(after);
            } else {
                // as a `Task::Down` at the root: the first node met, its ends, then its ways on
                let mut root = judged_node(played);
                assert!(first((6, tree.shape()), &mut root));
                let others: Vec<(&Move, &Tree)> = tree.kids.iter().filter(|(m, _)| **m != setup.1[0]).collect();
                let root = At::new(root, tree.ends.len() + others.len());
                tasks.extend(tree.ends.iter().map(|&e| Task::End(e, root.clone())));
                tasks.push(after);
                tasks.extend(others.into_iter().map(|(&m, kid)| Task::Down(kid, Some(m), root.clone())));
            }
        }
    }
    pool(tasks, threads, |task, add| {
        if stopped.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let r = match task {
            Task::Job(j) => (jobs[j].0, caught(&jobs[j].1)),
            Task::End(e, at) => (e.key(), caught(|| judge(e, take_node(played, &at)))),
            Task::Down(below, m, at) => {
                // down to the next branch or end; a failure on the way is every end's below, ranked
                // as the first of them
                let walked = caught(|| {
                    let (mut t, mut p) = (below, take_node(played, &at));
                    if let Some(m) = m {
                        take_move(played, &mut p, m);
                    }
                    while t.ends.is_empty() && t.kids.len() == 1 {
                        let (&m, kid) = t.kids.iter().next().unwrap();
                        take_move(played, &mut p, m);
                        t = kid;
                    }
                    Ok((t, p))
                });
                let (t, p) = match walked {
                    Ok(x) => x,
                    Err(d) => {
                        let first = below.first();
                        put(first.key(), Err(format!("on the way to {first:?}: {d}")));
                        return;
                    }
                };
                if t.kids.is_empty() && t.ends.len() == 1 {
                    let e = t.ends[0];
                    (e.key(), caught(|| judge(e, p)))
                } else {
                    let mut p = p;
                    if !first((6, t.shape()), &mut p) {
                        put(t.first().key(), Ok(Seen { alike: t.count(), ..Seen::default() }));
                        return;
                    }
                    let at = At::new(p, t.ends.len() + t.kids.len());
                    for &e in &t.ends {
                        add(Task::End(e, at.clone()));
                    }
                    for (&m, kid) in &t.kids {
                        add(Task::Down(kid, Some(m), at.clone()));
                    }
                    return;
                }
            }
        };
        put(r.0, r.1);
    });
    let mut out = out.into_inner().unwrap_or_else(|e| e.into_inner());
    out.sort_by_key(|a| a.0);
    out
}

/// Runs `tasks` and every task they add (`run`'s second argument) on up to `threads` threads,
/// newest first (a tree walked depth first, few of its branch nodes held at once), each task
/// holding a permit (`Permit`) and no thread holding one while it waits for a task.
fn pool<T: Send>(tasks: Vec<T>, threads: usize, run: impl Fn(T, &dyn Fn(T)) + Sync) {
    use std::sync::{Condvar, Mutex};
    type Queue<T> = Mutex<(Vec<T>, usize)>;
    // a task's end, a panic's too: the last wakes every waiting thread to stop
    struct Done<'a, T>(&'a Queue<T>, &'a Condvar);
    impl<T> Drop for Done<'_, T> {
        fn drop(&mut self) {
            let mut q = self.0.lock().unwrap_or_else(|e| e.into_inner());
            q.1 -= 1;
            if q.1 == 0 && q.0.is_empty() {
                self.1.notify_all();
            }
        }
    }
    let (queue, cv): (Queue<T>, Condvar) = (Mutex::new((tasks, 0)), Condvar::new());
    let (queue, cv) = (&queue, &cv);
    let workers: Vec<u64> = (0..threads.max(1) as u64).collect();
    par_map(&workers, threads, |_| loop {
        let task = {
            let mut q = cv.wait_while(queue.lock().unwrap_or_else(|e| e.into_inner()), |q| q.0.is_empty() && q.1 > 0).unwrap_or_else(|e| e.into_inner());
            let Some(task) = q.0.pop() else { return };
            q.1 += 1;
            task
        };
        let _done = Done(queue, cv);
        let _p = Permit::take();
        run(task, &|t| {
            queue.lock().unwrap_or_else(|e| e.into_inner()).0.push(t);
            cv.notify_one();
        });
    });
}

/// `OSIS_ORDER_DUMP`: on a failure, each commit whose index entry at node `p` differs from the
/// keep-everything node's holding `held` at the same clock (validity, dropped and why, stood in,
/// stripped, own live, missing), and both nodes' pending commits: where a read difference starts.
fn explain(played: &Played, held: &[usize], p: &mut Peer, what: &str) {
    if std::env::var("OSIS_ORDER_DUMP").is_err() {
        return;
    }
    let mut o = fresh(played);
    o.engine.keep_bodies(true);
    for &i in held {
        let pk = &played.packs[i];
        let _ = o.receive(&pk.bytes, pk.blobs.clone());
    }
    o.clock.set(p.engine.now());
    o.tick().unwrap();
    crate::disputes::walk_sides(&mut o);
    fetch_missing(&mut o, played, held);
    let (a, b) = (p.engine.index_digest(), o.engine.index_digest());
    let mut out = format!("index differences ({what}), node at {:?}:\n", p.engine.now());
    let pack = |c: &CommitId| played.packs.iter().position(|q| q.id == *c);
    for (i, pk) in played.packs.iter().enumerate() {
        let (x, y) = (commit_state(played, &p.engine, &a, &pk.id), commit_state(played, &o.engine, &b, &pk.id));
        if x == y {
            continue;
        }
        let h = o.engine.header(&pk.id).or_else(|| p.engine.header(&pk.id));
        let desc = h.map(|h| format!("{:?} {:?} [{}]", h.kind, h.ts, h.aspects.iter().map(|a| format!("{:?} {}", a.tid, a.ak.as_str())).collect::<Vec<_>>().join(", "))).unwrap_or_default();
        let _ = writeln!(out, "#{i}{} peer {} {desc}\n  node {x}\n  keep {y}", if held.contains(&i) { "" } else { " (not held)" }, played.authors.get(i).map_or("?".into(), |a| a.to_string()));
    }
    for (c, why) in p.engine.pending() {
        let _ = writeln!(out, "node pending #{:?}: {why:?}", pack(&c));
    }
    for (c, why) in o.engine.pending() {
        let _ = writeln!(out, "keep pending #{:?}: {why:?}", pack(&c));
    }
    // a copy of a missing part not fetched again: no wake named it
    for (who, q) in [("node", &*p), ("keep", &o)] {
        for d in q.discarded.iter().filter(|d| !d.carries()) {
            let _ = writeln!(out, "{who} missing a part of #{:?}", pack(&d.commit));
        }
    }
    eprintln!("{out}");
}

/// Commit `id`'s index entry at engine `e` (its digest `d`), for the dumps: valid per part, the
/// parts dropped and why (`DropFor`: covered by which packs, invalid, ...), stood in, stripped,
/// own live, missing; `absent` when the node holds no entry.
fn commit_state(played: &Played, e: &osis_engine::Engine, d: &osis_engine::engine::IndexDigest, id: &CommitId) -> String {
    let pack = |c: &CommitId| played.packs.iter().position(|q| q.id == *c);
    match d.commits.get(id) {
        None => "absent".to_string(),
        Some(c) => {
            let why: Vec<String> = e.core.ix.commits.get(id).map(|m| m.dropped_parts().map(|(ai, d)| format!("{ai}: {:?} by {:?}", d.why, d.covered_by.iter().map(pack).collect::<Vec<_>>())).collect()).unwrap_or_default();
            format!("valid {:?} dropped {:?} {why:?} stripped {:?} own live {:?} missing {:?}", c.valid, c.dropped, c.stripped, c.own_live, c.missing)
        }
    }
}

/// `OSIS_ORDER_DUMP`: on an order's failure, prints the packs (index, held-model's `#N`: id, author, kind, aspects)
/// and, after every ingest of the order's node, each read that changed (a value, or `absent` once a
/// key is gone, as when its thing leaves the node closure) and each commit whose index entry
/// changed (`commit_state`: a part dropped while invalid shows its `Invalid` drop, then `missing`
/// once it is valid again). Every failing check prints, the shrink's too (`OSIS_ORDER_SHRINK=1`).
fn dump_order(played: &Played, order: &[usize]) {
    if std::env::var("OSIS_ORDER_DUMP").is_err() {
        return;
    }
    let mut out = String::new();
    let p = deliver(played, order);
    for (i, pk) in played.packs.iter().enumerate() {
        let who = played.authors.get(i).map_or("?".into(), |a| a.to_string());
        // held-model's messages number commits by unit (`#N`)
        let model = played.model.as_ref().and_then(|m| m.0.number(&pk.id)).map_or(String::new(), |n| format!(" (model #{n})"));
        match p.engine.header(&pk.id) {
            Some(h) => {
                let aspects: Vec<String> = h.aspects.iter().map(|a| format!("{:?} {}", a.tid, a.ak.as_str())).collect();
                let _ = writeln!(out, "#{i}{model} {:?} peer {who} {:?} {:?} {:?}: {}", pk.id, h.kind, h.form, h.ts, aspects.join(", "));
                if h.links.purge.is_some() && h.purge.is_empty() {
                    let _ = writeln!(out, "  purges by link (unresolved)");
                }
                for item in &h.purge {
                    let _ = writeln!(out, "  purges {}", purge_item(played, &p, item));
                }
            }
            None => {
                let _ = writeln!(out, "#{i} {:?} peer {who}: no header", pk.id);
            }
        }
    }
    let _ = writeln!(out, "--- order {order:?}: reads and index entries as they change");
    let mut last = Shown::new();
    let mut states: Vec<String> = vec!["absent".to_string(); played.packs.len()];
    let mut n = 0;
    deliver_with(played, order, None, None, None, &mut |p| {
        let step = order.get(n).map_or("end".to_string(), |i| format!("#{i}"));
        n += 1;
        let now = shown(p, &played.things);
        for (k, v) in &now {
            if last.get(k) != Some(v) {
                let _ = writeln!(out, "  after {step}: {} {} = {v}", k.0, k.1);
            }
        }
        for k in last.keys().filter(|k| !now.contains_key(*k)) {
            let _ = writeln!(out, "  after {step}: {} {} absent", k.0, k.1);
        }
        last = now;
        let d = p.engine.index_digest();
        for (i, pk) in played.packs.iter().enumerate() {
            let st = commit_state(played, &p.engine, &d, &pk.id);
            if st != states[i] {
                let _ = writeln!(out, "  after {step}: index #{i} {st}");
                states[i] = st;
            }
        }
    });
    eprintln!("{out}");
}

/// A purge list item for `dump_order`, a `Commit` item with the packs it names (`p` holds the
/// order's headers).
fn purge_item(played: &Played, p: &Peer, item: &osis_commit::PurgeItem) -> String {
    use osis_commit::PurgeItem::*;
    match item {
        Commit { tid, ak, ts, src } => {
            // a commit-form source is the commit's ID; a session's, its stamp on the aspect
            let names = |q: &Package| match src.kind() {
                osis_crdt::SourceKind::Commit(id) => q.id == *id,
                _ => p.engine.header(&q.id).is_some_and(|h| h.ts == *ts && h.aspects.iter().any(|a| a.tid == *tid && a.ak == *ak)),
            };
            let named: Vec<String> = played.packs.iter().enumerate().filter(|(_, q)| names(q)).map(|(j, _)| format!("#{j}")).collect();
            format!("commit {tid:?} {} {ts:?} {src:?}: {}", ak.as_str(), if named.is_empty() { "no pack this order holds".to_string() } else { named.join(" ") })
        }
        Aspect { tid, ak } => format!("aspect {tid:?} {} (every earlier delta)", ak.as_str()),
        Author { tid, ak, author } => format!("author {tid:?} {} by {author:?} (every earlier delta)", ak.as_str()),
    }
}


/// How much of the order space a check covers.
#[derive(Clone, Copy, Debug)]
struct Cfg {
    /// Every order of the held commits after the setup when there are at most this many.
    all_up_to: usize,
    /// `all_up_to` applies to partial held sets too (else to the whole set only).
    every_held: bool,
    /// Random shuffles of each held set.
    random: usize,
    /// Partial held sets (`held_sets`).
    partial: usize,
    /// Which of each held set's orders are tried again with late parts (only a held set with a
    /// commit with parts on several aspects: otherwise they deliver the same bytes).
    split: Twins,
    /// How many of each held set's orders are tried again at an earlier clock (`Clock`): as made
    /// and reversed, then a sample spread evenly over the rest.
    clock: usize,
    /// How many of the whole set's first orders are tried again reopening after every ingest
    /// (`reopens_alike`).
    reopens: usize,
    /// Fresh nodes are given some multi-part commits in part for good, by seed (`withhold`).
    withhold: bool,
    /// With `withhold`: whatever the seed.
    every_seed: bool,
    /// `settled` histories: the whole held set only, equal before the sync exchange too.
    settled: bool,
    /// Every node judged is also compared with held-model (`held::compare`).
    model: bool,
    /// The history's peers answer removals with addenda (`play_with`).
    addenda: bool,
    /// Parts away: fresh nodes sync things and hold half the multi-part commits in part for good
    /// (`withhold`), and the whole set is also given without what its snapshots cover
    /// (`covered_away`).
    away: bool,
}

/// A held set's orders tried again with late parts (`Cfg::split`).
#[derive(Clone, Copy, Debug)]
enum Twins {
    /// The first n (as made, reversed, ...; `usize::MAX`: every one).
    First(usize),
    /// The named three (as made, reversed, as fetched: of an exhaustive size's orders only the
    /// last two reorder the setup) and `TWIN_SHARE` of the rest rounded up, drawn from the seed
    /// (`twins`).
    Share,
}

/// The share of a held set's enumerated orders (past the named three) `Twins::Share` tries
/// again with late parts. Minor consequence: a twin differs from its order only in which parts
/// come first and its late parts at the end, and is about as costly as the order and its checks
/// together (late-part ingest wakes and judges again what waited on it). A quarter: the twins'
/// half of the exhaustive size drops to an eighth (8 seeds 2170 -> 1250 G) while a held set of
/// 723 orders still gets 183 twins, each gate's fresh seeds drawing other orders. At 0 each held
/// set with a multi-part commit gets the named three only; at 1 every order.
const TWIN_SHARE: f64 = 0.25;

/// The indices of `n` orders `split` tries again with late parts; `Share` a seeded draw past the
/// named three.
fn twins(split: Twins, n: usize, rng: &mut Rng) -> Vec<usize> {
    match split {
        Twins::First(m) => (0..m.min(n)).collect(),
        Twins::Share => {
            let named = 3.min(n);
            let mut rest: Vec<usize> = (named..n).collect();
            let m = ((rest.len() as f64 * TWIN_SHARE).ceil() as usize).min(rest.len());
            for i in 0..m {
                let j = i + rng.below((rest.len() - i) as u64) as usize;
                rest.swap(i, j);
            }
            rest.truncate(m);
            rest.sort();
            (0..named).chain(rest).collect()
        }
    }
}

/// The one order config (`held_set_decides`): as made, reversed, as fetched, every order of a
/// whole set of at most 4 commits after the setup, shuffles, four partial held sets, two orders
/// each with late parts, at an earlier clock and (the whole set's) reopening after every ingest;
/// every node judged by held-model too. Sizes change the counts (`Size`), never the kinds.
const ORDERS: Cfg = Cfg { all_up_to: 4, every_held: false, random: 2, partial: 4, split: Twins::First(2), clock: 2, reopens: 2, withhold: true, every_seed: false, settled: false, model: true, addenda: false, away: false };

/// A hand-written history's orders, none shuffled or drawn: as made, reversed and as a first
/// sync fetches it, of the whole set and two first-sync prefixes. None reopening after every
/// ingest: that property is the generator's (`held_set_decides`), and its two deliveries with a
/// reload per ingest cost more than the rest of a named history's checks.
const NAMED: Cfg = Cfg { all_up_to: 0, random: 0, partial: 2, split: Twins::First(0), clock: 0, reopens: 0, withhold: false, model: false, ..ORDERS };

/// The arrival orders of `held` tried: as made (the reference), reversed, every order of the
/// held commits after the setup when there are at most `all_up_to` (and the whole set is held,
/// unless `every_held`), and `random` shuffles of everything; a settled history's tail last in
/// each, as made (`Played::settle_from`).
fn orders(played: &Played, held: &[usize], cfg: Cfg, rng: &mut Rng) -> Vec<Vec<usize>> {
    let n = held.len();
    let mut out = vec![held.to_vec(), held.iter().rev().copied().collect(), fill_order(played, held)];
    let rest: Vec<usize> = held.iter().copied().filter(|&i| i >= played.base).collect();
    if (n == played.packs.len() || cfg.every_held) && rest.len() <= cfg.all_up_to {
        for p in crate::common::perms(rest.len()) {
            out.push((0..played.base).chain(p.into_iter().map(|i| rest[i])).collect());
        }
    }
    for _ in 0..cfg.random {
        let mut o = held.to_vec();
        for i in (1..n).rev() {
            o.swap(i, rng.below(i as u64 + 1) as usize);
        }
        out.push(o);
    }
    if let Some(f) = played.settle_from {
        for o in &mut out {
            let tail: Vec<usize> = held.iter().copied().filter(|&i| i >= f).collect();
            o.retain(|&i| i < f);
            o.extend(tail);
        }
    }
    out
}

/// `held` as a first sync fetches it (spec/sync-judgement.md §3): what judging needs, then newest first.
fn fill_order(played: &Played, held: &[usize]) -> Vec<usize> {
    let mut o = held.to_vec();
    let rank = |i: usize| osis_commit::CommitBlob::decode_stored(&played.packs[i].bytes).map_or(0, |b| osis_engine::per_unit::fetch_order(&b.header));
    o.sort_by_cached_key(|&i| {
        let r = rank(i);
        (r != 0, std::cmp::Reverse(r))
    });
    o
}

/// The held sets tried: everything, `partial` partial ones, then the history's own sets
/// (`Played::own_sets`). The partial ones in turn: a first sync part way (the setup and the first
/// half of it, then three quarters: it reads as if the rest never came), then alternately without
/// one writer's commits after the setup (as a node that never heard from it) and without a random
/// third of them.
fn held_sets(played: &Played, partial: usize, rng: &mut Rng) -> Vec<Vec<usize>> {
    let n = played.packs.len();
    let mut out = vec![(0..n).collect::<Vec<_>>()];
    let fill = fill_order(played, &(0..n).collect::<Vec<_>>());
    for part in [n / 2, n * 3 / 4].into_iter().take(partial) {
        let mut keep: Vec<usize> = fill[..part].iter().copied().chain(0..played.base).collect();
        keep.sort();
        keep.dedup();
        if !out.contains(&keep) {
            out.push(keep);
        }
    }
    for j in 0..partial.saturating_sub(2) {
        let peer = rng.below(3) as usize;
        let keep: Vec<usize> = (0..n).filter(|&i| i < played.base || if j % 2 == 0 { played.authors[i] != peer } else { rng.below(3) != 0 }).collect();
        if !out.contains(&keep) {
            out.push(keep);
        }
    }
    for keep in &played.own_sets {
        if !out.contains(keep) {
            out.push(keep.clone());
        }
    }
    out
}

/// What a passing history reached.
#[derive(Clone, Debug, Default)]
struct Seen {
    orders: usize,
    /// Seeds passed per emphasis (`Emphasis`).
    emphases: BTreeMap<String, u64>,
    /// Its steps' outcomes.
    tally: Tally,
    /// Commit steps and those that made a commit, outside settled histories (whose tail tries
    /// every compaction, most refused).
    steps: (u64, u64),
    /// The reference node's pending commits, by reason, over the held sets.
    pending: BTreeMap<String, u64>,
    /// The reference node's commits with an invalid part, over the held sets.
    invalid: u64,
    /// Commits with a part on each aspect, the whole set held.
    aspects: BTreeMap<String, u64>,
    /// The reference node's `retention^.0` parts fallen invalid, over the held sets.
    fallen: u64,
    /// Permanent deltas the reference node shows purged, over the held sets.
    purged_permanent: u64,
    /// Deltas the reference node shows purged by a request by author, over the held sets.
    by_author: u64,
    /// Keys (aspects, rosters) a node showed differently after its sync exchange than before:
    /// what fetching a body missing again (a fallen purge or cover, an edit that counts again)
    /// brought back.
    restored: u64,
    /// What the per-node checks judged: keys compared with the oracle, deltas past their expiry
    /// or purged (`value_past_end`).
    judged: [u64; 2],
    /// Deliveries at an earlier clock (`Clock`), and those whose move changed a state or a body.
    clocked: u64,
    moved: u64,
    /// Bodies the judged nodes dropped as covered (`drop_covered`).
    dropped: u64,
    /// Orders delivered reopening after every ingest (`reopens_alike`).
    reopened: u64,
    /// Held sets with a multi-part commit, those of them given late-parts orders, and those
    /// orders (`Cfg::split`).
    twins: (u64, u64, u64),
    /// Parts left out as covered (`covered_away`), commits held in part for good (`withhold`).
    covered_away: u64,
    withheld: u64,
    /// Settled histories checked.
    settled: u64,
    /// What the held-model comparison covered (`Cfg::model`).
    model: crate::held::Coverage,
    /// The deliveries' work: ingests and nodes copied (`Played::ingests`).
    ingests: u64,
    copies: u64,
    /// Tree ends judged as an alike end (`walk`).
    alike: u64,
}

impl Seen {
    fn add(&mut self, o: &Seen) {
        self.orders += o.orders;
        self.tally.add(&o.tally);
        self.steps = (self.steps.0 + o.steps.0, self.steps.1 + o.steps.1);
        self.invalid += o.invalid;
        self.fallen += o.fallen;
        self.purged_permanent += o.purged_permanent;
        self.by_author += o.by_author;
        self.restored += o.restored;
        for (x, y) in self.judged.iter_mut().zip(&o.judged) {
            *x += y;
        }
        self.clocked += o.clocked;
        self.moved += o.moved;
        self.dropped += o.dropped;
        self.reopened += o.reopened;
        self.twins = (self.twins.0 + o.twins.0, self.twins.1 + o.twins.1, self.twins.2 + o.twins.2);
        self.covered_away += o.covered_away;
        self.withheld += o.withheld;
        self.settled += o.settled;
        self.ingests += o.ingests;
        self.copies += o.copies;
        self.alike += o.alike;
        self.model.add(&o.model);
        for (k, v) in &o.pending {
            *self.pending.entry(k.clone()).or_default() += v;
        }
        for (k, v) in &o.aspects {
            *self.aspects.entry(k.clone()).or_default() += v;
        }
        for (k, v) in &o.emphases {
            *self.emphases.entry(k.clone()).or_default() += v;
        }
    }

    /// The coverage tally: a run that did not reach what the generator is for is a harness bug
    /// (the oracle would pass while testing nothing). Every floor follows from the run's size:
    /// every run judged nodes; each emphasis that ran outside the exhaustive cap reached its own
    /// outcome (`by`: those seeds per emphasis; a capped history may stop before its start ends);
    /// seeds of every emphasis outside the cap (`open`) reached a commit of every step kind tried
    /// ten times or more (an unaimed one aside: `aim`) and every judging path (a clock move over 300 clocked deliveries).
    fn floors(&self, open: &Seen, by: &BTreeMap<String, Seen>) {
        let fail = |what: &str| -> ! { panic!("held_set_decides: {what}:\n{}\n{open:?}", open.tally.show()) };
        if self.judged[0] == 0 || self.model.compared == 0 {
            fail("no node judged against the oracle and held-model");
        }
        // every held set with a multi-part commit had its parts arrive late in some order
        if self.twins.1 < self.twins.0 {
            fail(&format!("{} of {} held sets with a multi-part commit tried with late parts", self.twins.1, self.twins.0));
        }
        // each emphasis's outcome, over its own seeds
        type Reached = fn(&Seen) -> bool;
        let checks: [(Emphasis, &str, Reached); 8] = [
            (Emphasis::Purges, "a permanent delta purged by name and one by author", |s| s.purged_permanent > 0 && s.by_author > 0),
            (Emphasis::Keeps, "kept writes on a register, a set and a map, and held-model judging a covered drop of a replaced body", |s| ["t:kept.0", "t:keptset.0", "t:keptmap.0"].iter().all(|a| s.aspects.contains_key(*a)) && s.model.reached.get("covered drops judged").is_some_and(|n| *n > 0)),
            (Emphasis::Settings, "a setting fell", |s| s.fallen > 0),
            (Emphasis::RecordOnly, "a mint admin's record grant removed", |s| s.tally.kinds.get("RemoveFlow(record)").is_some_and(|x| x.1 > 0)),
            (Emphasis::Lists, "list elements written, some by a writer predating the undo expiry rule", |s| s.aspects.contains_key("t:listtext.0") && s.tally.kinds.iter().any(|(k, x)| k.ends_with("(old)") && x.1 > 0)),
            (Emphasis::PartsAway, "parts held away and parts left out as covered", |s| s.withheld > 0 && s.covered_away > 0),
            (Emphasis::Settled, "a settled history judged before its exchange", |s| s.settled > 0),
            (Emphasis::Addenda, "an addendum written", |s| s.aspects.contains_key(osis_schema::core_types::ADDENDA_AK)),
        ];
        for (e, what, reached) in checks {
            if by.get(&format!("{e:?}")).is_some_and(|s| !reached(s)) {
                fail(&format!("{e:?} seeds ran, but not {what}"));
            }
        }
        // every emphasis's seeds tried with late parts; every history's `Removals`, as
        // held-model judged them in its own held set (`held::compare`, `Played::own_sets`), but
        // a settled one's: it tries the whole set alone (`check_orders`), where a role commit
        // waiting takes the roles out of held-model's scope, so no settled seed reaches them by
        // construction
        let settled = format!("{:?}", Emphasis::Settled);
        for (e, s) in by {
            if s.twins.2 == 0 {
                fail(&format!("{e} seeds ran, but no order with late parts"));
            }
            if *e == settled {
                continue;
            }
            for k in crate::held::REMOVALS {
                if !s.model.reached.get(k).is_some_and(|n| *n > 0) {
                    fail(&format!("{e} seeds ran, but held-model judged no {k}"));
                }
            }
        }
        if !EMPHASES.iter().all(|e| by.contains_key(&format!("{e:?}"))) {
            return;
        }
        let (n, m) = open.steps;
        if m * 2 < n {
            fail(&format!("{m} of {n} commit steps made a commit"));
        }
        // a kind refused ten times in a row is refused always (most kinds commit half the time
        // or more); an unaimed step is refused by construction
        for (k, (n, c)) in &open.tally.kinds {
            if *n >= 10 && *c == 0 && !k.contains("(unaimed)") {
                fail(&format!("none of {n} {k} steps made a commit"));
            }
        }
        let paths = [
            ("an invalid part", open.invalid > 0),
            ("a commit waiting for what it needs", !open.pending.is_empty()),
            ("a signal write held and judged by held-model", open.aspects.contains_key("t:sig~0") && open.model.reached.get("signal parts").is_some_and(|n| *n > 0)),
            // about one clocked delivery in fifty moves something: judged over 300 or more
            ("a move of an earlier clock changing a state or a body", open.moved > 0 || open.clocked < 300),
            ("purged or expired deltas judged", open.judged[1] > 0),
            // most seeds of every emphasis reach it, no seed by construction (an order's early
            // clock may park the write until its cover arrives): `live_body_dropped_as_covered_is_judged`
            ("held-model judging a live body dropped as covered", open.model.reached.get("live drops judged").is_some_and(|n| *n > 0)),
            ("a reopen after every ingest", open.reopened > 0),
            ("an order with late parts", open.twins.2 > 0),
            ("a sync exchange bringing content back", open.restored > 0),
        ];
        for (what, ok) in paths {
            if !ok {
                fail(&format!("a whole emphasis cycle reached no {what}"));
            }
        }
    }
}

/// Checks one written history (`play`): what it reached, or the first mismatch found, described
/// (a panic counts). The named tests' one entry: it prints what a passing history reached
/// (`Seen`), shown under `--nocapture`, so two revisions' outputs compare by a diff. Its orders
/// run on the process's permits as a drawn history's do (`check_on`): a test's wall is its
/// longest chain of deliveries, not their sum.
fn check(seed: u64, steps: &[Step], cfg: Cfg) -> Result<Seen, String> {
    let r = caught(|| check_orders(threads("OSIS_SEED_THREADS"), seed, steps, cfg, true));
    if let Ok(seen) = &r {
        println!("order check (seed {seed}): {seen:?}");
    }
    r
}

/// `check` of a drawn history (`play_with`), so it shrinks, with its orders on up to `threads`
/// threads, each part holding a permit (`testenv::Permit`).
fn check_on(threads: usize, seed: u64, steps: &[Step], cfg: Cfg) -> Result<Seen, String> {
    caught(|| check_orders(threads, seed, steps, cfg, false))
}

/// One held set's deliveries (`check_orders`).
struct HeldSet {
    held: Vec<usize>,
    /// How its failures are named.
    of: String,
    orders: Vec<Vec<usize>>,
    /// The orders tried again with late parts.
    twins: Vec<usize>,
    /// How many orders are tried again at an earlier clock.
    clocks: usize,
    /// The held set, then the rest (both ways): ends as the whole set's node.
    rests: Vec<Vec<usize>>,
    /// How many of the first orders are tried reopening after every ingest.
    reopens: usize,
}

/// The history `check_orders` delivers: `steps` played (`written`, `play_in`), settled and held
/// away as `cfg` says.
fn played_of(seed: u64, steps: &[Step], cfg: Cfg, written: bool) -> Played {
    let _p = Permit::take();
    let played = play_in(seed, steps, cfg.addenda, written);
    let played = if cfg.settled { settling(played, steps) } else { played };
    let played = if cfg.withhold { withhold(played, seed, cfg) } else { played };
    let model = cfg.model.then(|| std::sync::Arc::new((crate::held::History::new(&played.packs), std::sync::Mutex::new(crate::held::Coverage::default()))));
    Played { model, ..played }
}

fn check_orders(threads: usize, seed: u64, steps: &[Step], cfg: Cfg, written: bool) -> Result<Seen, String> {
    let played = &played_of(seed, steps, cfg, written);
    let mut rng = Rng(seed ^ 0x0de5_ab1e | 1);
    let mut seen = Seen { tally: played.tally.clone(), ..Seen::default() };
    let n = played.packs.len();
    let whole: Vec<usize> = (0..n).collect();
    // late parts only matter for a commit with parts on several aspects
    let multi: Vec<bool> = played.packs.iter().map(|pk| osis_commit::CommitBlob::decode(&pk.bytes).is_ok_and(|b| b.parts.iter().any(|x| x.ai != b.parts[0].ai))).collect();
    // the held sets, the whole set first (`held_sets`), each with its orders drawn in turn
    let sets: Vec<HeldSet> = held_sets(played, cfg.partial, &mut rng).into_iter().take(if cfg.settled { 1 } else { usize::MAX }).enumerate().map(|(h, held)| {
        let orders = orders(played, &held, cfg, &mut rng);
        // the orders tried again with late parts, drawn from the seed (its own stream per held set)
        let twins = if held.iter().any(|&i| multi[i]) {
            let mut r = Rng(seed.wrapping_mul(0x2545_f491_4f6c_dd1d) ^ (h as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
            twins(cfg.split, orders.len(), &mut r)
        } else {
            Vec::new()
        };
        // a partial set, then the rest (both ways), ends as the whole set's node
        let rests = if h == 0 {
            Vec::new()
        } else {
            let rest: Vec<usize> = (0..n).filter(|i| !held.contains(i)).collect();
            vec![held.iter().chain(&rest).copied().collect(), held.iter().chain(rest.iter().rev()).copied().collect()]
        };
        // a node reopening after every ingest (its clock moving) reads as one that never did
        let reopens = if held == whole && played.settle_from.is_none() { cfg.reopens.min(orders.len()) } else { 0 };
        let of = format!("held {held:?} of {n} commits (base {})", played.base);
        HeldSet { clocks: cfg.clock.min(orders.len()), held, of, orders, twins, rests, reopens }
    }).collect();
    let hs: Vec<u64> = (0..sets.len() as u64).collect();
    let oracles: Vec<Oracle> = pooled_map(&hs, threads, |h| caught(|| Ok(oracle(played, &sets[h as usize].held)))).into_iter().collect::<Result<_, _>>()?;
    for s in &sets {
        let with_multi = s.held.iter().any(|&i| multi[i]);
        seen.orders += s.orders.len() + s.twins.len() + s.clocks;
        seen.twins = (seen.twins.0 + u64::from(with_multi), seen.twins.1 + u64::from(!s.twins.is_empty()), seen.twins.2 + s.twins.len() as u64);
        seen.clocked += s.clocks as u64;
        seen.reopened += s.reopens as u64;
    }
    // every delivery without a clock, as one tree: the reference (as made), each order as it is
    // and with late parts (picks drawn from the seed), the rests
    let salt = seed.wrapping_mul(0xd1b5_4a32_d192_ed03) | 1;
    let mut tree = Tree::default();
    for (h, s) in sets.iter().enumerate() {
        tree.add(played, &s.orders[0], None, End::Reference(h));
        for (k, order) in s.orders.iter().enumerate() {
            tree.add(played, order, None, End::Order(h, k));
        }
        for &k in &s.twins {
            tree.add(played, &s.orders[k], Some(salt), End::Late(h, k));
        }
        for (k, order) in s.rests.iter().enumerate() {
            tree.add(played, order, None, End::Rest(h, k));
        }
    }
    // the tree's ends, judged
    let end = |e: End, mut p: Peer| -> Result<Seen, String> {
        match e {
            End::Reference(h) => Ok(reference(played, &sets[h].held, h == 0, &mut p)),
            End::Order(h, k) => {
                let (s, order) = (&sets[h], &sets[h].orders[k]);
                let before = shown(&mut p, &played.things);
                p.engine.reload().unwrap();
                if let Some(d) = p.engine.misjudged() {
                    return Err(format!("{}, order #{k} {order:?}: judged anew after a reopen: {d}", s.of));
                }
                p.reexamine().unwrap();
                if let Some(d) = shown_differs(&before, &shown(&mut p, &played.things), &|_| false) {
                    return Err(format!("{}, order #{k} {order:?}: reopen differs: {d}", s.of));
                }
                node_checks(&mut p, played, &oracles[h]).map(|_| Seen::default()).map_err(|d| {
                    explain(played, &s.held, &mut p, &d);
                    dump_order(played, order);
                    format!("{}, order #{k} {order:?}: {d}", s.of)
                })
            }
            End::Late(h, k) => {
                let (s, order) = (&sets[h], &sets[h].orders[k]);
                node_checks(&mut p, played, &oracles[h]).map(|_| Seen::default()).map_err(|d| {
                    explain(played, &s.held, &mut p, &d);
                    format!("{}: order #{k} with late parts {order:?}: {d}", s.of)
                })
            }
            End::Rest(h, k) => node_checks(&mut p, played, &oracles[0]).map(|_| Seen::default()).map_err(|d| format!("{}, then the rest: order {:?}: {d}", sets[h].of, sets[h].rests[k])),
        }
    };
    // the `i`th clocked order of held set `h`: as made, reversed, then evenly spread over the rest,
    // its first commits delivered at an earlier clock (`clock_of`, drawn from its own rng)
    let clocked = |h: usize, i: usize| -> Result<Seen, String> {
        let s = &sets[h];
        let clock_base = seed.wrapping_mul(0xbf58_476d_1ce4_e5b9) ^ (s.held.len() as u64).wrapping_mul(0x94d0_49bb_1331_11eb);
        let k = if i < 2 || s.clocks <= 2 { i } else { 2 + (i - 2) * (s.orders.len() - 2) / (s.clocks - 2) };
        let order = &s.orders[k];
        let c = clock_of(played, order, &mut Rng(clock_base ^ (k as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1));
        // `Cfg::model`: held-model judges the node after every ingest too, at the early clock and
        // after the move (a drop before its bound or a value kept past its expiry shows only
        // between ticks)
        let mut early: Option<String> = None;
        let mut done = 0;
        let drops = std::cell::RefCell::new(crate::held::Drops::default());
        let mut p = deliver_with(played, order, None, Some(c), Some(&drops), &mut |p| {
            done += 1;
            if early.is_none() {
                early = model_differs(p, played, Some(&mut drops.borrow_mut()), false).map(|d| format!("after {done} ingests at {:?}: {d}", p.engine.now()));
                if let Some(d) = &early {
                    explain(played, &s.held, p, d);
                }
            }
        });
        early
            .map_or(Ok(()), Err)
            .and_then(|_| node_checks(&mut p, played, &oracles[h]).inspect_err(|d| explain(played, &s.held, &mut p, d)))
            .map(|_| Seen::default())
            .map_err(|d| format!("{}: order #{k} at an earlier clock {c:?} {order:?}: {d}", s.of))
    };
    let reopened = |h: usize, k: usize| -> Result<Seen, String> {
        let order = &sets[h].orders[k];
        reopens_alike(played, order, &oracles[h]).map(|_| Seen::default()).map_err(|d| format!("{}, order {order:?} reopened after every ingest: {d}", sets[h].of))
    };
    // the whole set without what its snapshots cover
    let away = || -> Result<Seen, String> {
        let covered_away = covered_away(played, &oracles[0]).map_err(|d| format!("{} without what its snapshots cover: {d}", sets[0].of))? as u64;
        Ok(Seen { covered_away, ..Seen::default() })
    };
    // the checks outside the tree
    let mut jobs: Vec<Job> = Vec::new();
    for (h, s) in sets.iter().enumerate() {
        let (clocked, reopened) = (&clocked, &reopened);
        jobs.extend((0..s.clocks).map(|i| ((h, 2, i), Box::new(move || clocked(h, i)) as Box<dyn Fn() -> Result<Seen, String> + Sync>)));
        jobs.extend((0..s.reopens).map(|k| ((h, 4, k), Box::new(move || reopened(h, k)) as Box<dyn Fn() -> Result<Seen, String> + Sync>)));
    }
    if cfg.away {
        jobs.push(((sets.len(), 0, 0), Box::new(away)));
    }
    for (_, r) in walk(played, &tree, threads, &jobs, true, &end) {
        seen.add(&r?);
    }
    seen.withheld = played.withheld;
    if played.settle_from.is_none() {
        seen.steps = played.tally.totals();
    }
    seen.settled = u64::from(played.settle_from.is_some());
    if let Some(m) = &played.model {
        seen.model = m.1.lock().unwrap().clone();
    }
    let load = |x: &std::sync::atomic::AtomicU64| x.load(std::sync::atomic::Ordering::Relaxed);
    seen.restored = load(&played.restored);
    seen.moved = load(&played.moved);
    seen.dropped = load(&played.dropped);
    seen.judged = std::array::from_fn(|i| load(&played.judged[i]));
    seen.ingests = load(&played.ingests);
    seen.copies = load(&played.copies);
    Ok(seen)
}

/// The reference's tallies: held set `held` delivered as made (`whole`: the whole set).
fn reference(played: &Played, held: &[usize], whole: bool, p: &mut Peer) -> Seen {
    let mut seen = Seen::default();
    for t in &played.things {
        for c in p.engine.purged_on(t, &msg()).unwrap().into_keys() {
            seen.purged_permanent += u64::from(p.engine.header(&c).is_some_and(|h| h.aspects.iter().any(|a| a.tid == *t && a.ak == msg() && p.engine.permanent(&h, a))));
        }
        let (rows, _) = p.engine.held_parts(t, &msg(), osis_engine::engine::listing::CommitFrom::Oldest, usize::MAX - 1, usize::MAX).unwrap();
        for r in &rows {
            if let osis_engine::engine::listing::PartBody::Purged(by) = &r.body {
                seen.by_author += u64::from(p.engine.header(by).is_some_and(|h| h.purge.iter().any(|i| matches!(i, osis_commit::PurgeItem::Author { .. }))));
            }
        }
    }
    if p.discards > 0 {
        *seen.pending.entry("Awaits".to_string()).or_default() += 1;
    }
    for (_, why) in p.engine.pending() {
        let why = format!("{why:?}");
        *seen.pending.entry(why.split('(').next().unwrap_or("").to_string()).or_default() += 1;
    }
    if whole {
        for id in p.engine.commit_ids() {
            for a in p.engine.header(&id).into_iter().flat_map(|h| h.aspects.clone()) {
                *seen.aspects.entry(a.ak.as_str().to_string()).or_default() += 1;
            }
        }
    }
    let idx = p.engine.index_digest();
    let invalid = idx.commits.values().filter(|c| c.valid.contains(&false)).count();
    seen.invalid += invalid as u64;
    seen.fallen += p.engine.fallen_settings() as u64;
    if std::env::var("OSIS_ORDER_STATS").is_ok() {
        eprintln!("{} of {} commits held ({} base), {} with an invalid part, {} pending, {} things", held.len(), played.packs.len(), played.base, invalid, p.engine.pending().len(), played.things.len());
    }
    seen
}

/// Shrinks a failing history: chunks of steps dropped ddmin-style, halves first down to single
/// steps, swept again while any drops (`testenv::shrink`, at most `SHRINK_CANDIDATES` candidates;
/// a removal redraws the seed's orders and held sets, so a step one sweep kept may go in the
/// next); a halving shortens every later candidate, which single-step passes reached only one
/// step at a time. A `settled` history keeps its settling tail whole: one cut short settles
/// nothing. A candidate fails only as the original did (`failure_class`: its check and what
/// differs, numbers and lists aside), so the shrink cannot drift to another bug; another failure
/// is printed once per kind. `OSIS_SHRINK_MATCH=<text>` keeps to failures containing the text
/// instead, `OSIS_SHRINK_ANY=1` to any failure. A candidate's checks stop at its first failure
/// (`SHRINKING`); the shrunk history is checked whole once more for the failure it reports.
fn shrink(threads: usize, seed: u64, steps: Vec<Step>, cfg: Cfg) -> (Vec<Step>, String) {
    use osis_base::testenv::{SHRINK_CANDIDATES, str_var, u64_var};
    let first = check_on(threads, seed, &steps, cfg).unwrap_err();
    let class = failure_class(&first);
    let pattern = str_var("OSIS_SHRINK_MATCH");
    let any = u64_var("OSIS_SHRINK_ANY").is_some_and(|n| n != 0);
    let keeps = |e: &str| match &pattern {
        Some(p) => e.contains(p.as_str()),
        None => any || failure_class(e) == class,
    };
    eprintln!("seed {seed}: shrinking {} steps, keeping to {}", steps.len(), pattern.as_ref().map_or(if any { "any failure".to_string() } else { format!("failures of the kind {class:?}") }, |p| format!("failures containing {p:?}")));
    let tail = if cfg.settled { settled(Vec::new()).len() } else { 0 };
    let (head, kept) = steps.split_at(steps.len() - tail);
    let mut others = BTreeSet::new();
    let fails = |h: &[Step]| {
        let all: Vec<Step> = h.iter().chain(kept).cloned().collect();
        SHRINKING.set(true);
        let r = check_on(threads, seed, &all, cfg);
        SHRINKING.set(false);
        match r {
            Err(e) if keeps(&e) => true,
            Err(e) => {
                if others.insert(failure_class(&e)) {
                    eprintln!("seed {seed}: shrink: a candidate of {} steps fails otherwise (not kept): {}", all.len(), e.lines().next().unwrap_or(""));
                }
                false
            }
            Ok(_) => false,
        }
    };
    let found = |h: &[Step], tried: u64| eprintln!("seed {seed}: shrink: {} steps fail after {tried} candidates", h.len() + tail);
    let shrunk = osis_base::testenv::shrink(head.to_vec(), SHRINK_CANDIDATES, fails, |_| Vec::new(), found);
    let cut = if shrunk.candidates >= SHRINK_CANDIDATES { " (budget spent: SHRINK_CANDIDATES)" } else { "" };
    let out: Vec<Step> = shrunk.steps.into_iter().chain(kept.iter().cloned()).collect();
    eprintln!("seed {seed}: shrunk {} -> {} steps in {} candidates{cut}", steps.len(), out.len(), shrunk.candidates);
    let err = check_on(threads, seed, &out, cfg).expect_err("the shrunk history fails");
    (out, err)
}

thread_local! {
    /// A shrink's candidate is being checked on this thread: `walk` stops at its first failure.
    static SHRINKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// What kind of failure `err` is, for a shrink to keep to: its kind (`testenv::failure_class`:
/// numbers, IDs, clocks, orders and lists aside) without the order's preamble (`held … of # commits`, which order, `after # ingests`,
/// `now`/`later`, `on the way to …`): the check that failed and what differed. A shrink redraws
/// orders and held sets, so the same bug turns up under another preamble.
fn failure_class(err: &str) -> String {
    let out = osis_base::testenv::failure_class(err);
    let preamble = |seg: &str| seg.starts_with("held …") || seg.starts_with("held ") || seg.starts_with("on the way to") || seg.starts_with("order ") || seg.starts_with("after # ingests") || seg == "now" || seg == "later";
    let segs: Vec<&str> = out.split(": ").skip_while(|seg| preamble(seg)).collect();
    let rest = segs.join(": ");
    rest.strip_prefix("now, ").or_else(|| rest.strip_prefix("later, ")).unwrap_or(&rest).to_string()
}

/// `steps` as Rust a scripted test compiles (`use Step::*;` in scope): `{:?}` with the boxes of
/// `Aim` and `Old` and the paths of `Role` (whose variants `Sync` and `Write` are also steps') and
/// `Twins` written out.
fn rust_of(x: &impl std::fmt::Debug) -> String {
    let text = format!("{x:?}");
    let mut out = String::new();
    let mut boxed = Vec::new();
    let mut rest = text.as_str();
    while let Some(c) = rest.chars().next() {
        if c.is_alphabetic() {
            let n = rest.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(rest.len());
            let (word, after) = rest.split_at(n);
            match word {
                "Aim" | "Old" if after.starts_with('(') => {
                    out.push_str(word);
                    out.push_str("(Box::new(");
                    boxed.push(true);
                    rest = &after[1..];
                    continue;
                }
                "Sync" | "Read" | "Write" | "Admin" if !after.starts_with(" {") => out.push_str("Role::"),
                "First" | "Share" => out.push_str("Twins::"),
                _ => {}
            }
            out.push_str(word);
            rest = after;
            continue;
        }
        match c {
            '(' => boxed.push(false),
            ')' if boxed.pop() == Some(true) => out.push(')'),
            _ => {}
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    if out.starts_with('[') { format!("vec!{out}") } else { out }
}

/// What a seed leans toward, by `seed % 8`: every feature is drawn in every history, each from its
/// own stream (`generate`), and the emphasis raises one group's share or shapes the whole
/// history (settled, addenda, parts away).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Emphasis {
    /// Permanent messages, signal writes, purges by name, wide and by author.
    Purges,
    /// Writes under keep-at-least (after replaced, or until T) and their compactions.
    Keeps,
    /// History settings set and fallen.
    Settings,
    /// Things made by their record alone, grants and removals through the flows.
    RecordOnly,
    /// Sequences: expiring list elements, texts, writers predating the undo expiry rule.
    Lists,
    /// Multi-part commits held in part for good, split over things, bad parts, covered parts left
    /// out (`Cfg::away`).
    PartsAway,
    /// Every writer compacts last (`settled`): alike before the sync exchange too.
    Settled,
    /// The writers answer removals with addenda (`play_with`).
    Addenda,
}

const EMPHASES: [Emphasis; 8] = [Emphasis::Purges, Emphasis::Keeps, Emphasis::Settings, Emphasis::RecordOnly, Emphasis::Lists, Emphasis::PartsAway, Emphasis::Settled, Emphasis::Addenda];

fn emphasis(seed: u64) -> Emphasis {
    EMPHASES[(seed % EMPHASES.len() as u64) as usize]
}

/// A step of a thing's history setting: an admin's change, or a write past the writer's check.
fn required_step(r: &mut Rng) -> Step {
    let (by, t, op) = (r.below(3) as usize, r.below(3) as usize, r.below(DRAWN as u64) as u8);
    Step::Aim(Box::new(if r.below(3) == 0 {
        Step::Setting { by: r.pick(&[0, 0, 2]), t, op, rule: r.below(4) as u8 }
    } else {
        Step::PurgeSet { by, t, op, v: r.below(10) as u8, fits: r.below(4) == 0 }
    }))
}

/// The ops of writes that keep history: after replaced (registers, sets, map fields, texts, a
/// map of strings), and until an absolute time (a list insert).
const KEPT_OPS: [u8; 9] = [16, 21, 22, 23, 24, 30, 35, 36, 26];
/// Sequence ops: texts in a map entry, texts, lists, kept texts, expiring list elements, others'
/// writes in them and their removals.
const SEQ_OPS: [u8; 12] = [8, 9, 10, 11, 14, 23, 24, 26, 32, 32, 33, 34];

/// One history of `len` steps for `seed`, and its emphasis. Every step first draws its group
/// (`General` mostly; the emphasis's own group five times its share), then draws its step from
/// that group's own stream, so a change to one group's draws leaves every other group's steps
/// as they were. Groups other than `General` act on the first three things, so their steps meet.
/// The emphasis also shapes the whole history: a start that reaches its outcome (a fallen
/// setting, a record-only thing, an addendum, a signal) and is held as a set of its own
/// (`HeldHere`), the settling tail.
fn generate(seed: u64, len: usize) -> (Emphasis, Vec<Step>) {
    use Step::*;
    let e = emphasis(seed);
    let stream = |k: u64| Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(k.wrapping_mul(0xd1b5_4a32_d192_ed03)) | 1);
    let mut pick = stream(1);
    let (mut general, mut purges, mut keeps, mut required, mut record, mut lists, mut parts) = (stream(2), stream(3), stream(4), stream(5), stream(6), stream(7), stream(8));
    let aim = |x: Step| Aim(Box::new(x));
    let mut h = Vec::new();
    // the start an emphasis needs, from its group's stream
    match e {
        // a signal, a message purged by author and one purged by name
        Emphasis::Purges => {
            let v = purges.below(10) as u8;
            let tick = Advance { who: None, ms: 1_000 };
            h.extend([aim(Signal { by: 1, t: 0, v }), Message { by: 1, t: 0, v }, Sync { from: 1, to: 0 }, tick.clone(), PurgeAuthor { by: 0, t: 0, of: 1 }, Message { by: 2, t: 0, v }, Sync { from: 2, to: 0 }, tick, Purge { by: 0, t: 0, of: 2, back: 0, v }]);
        }
        // a kept register write replaced and compacted, a list element kept until T, a register
        // purged on replace replaced (its writer covers it, every node drops it: a covered drop
        // held-model judges), then writes on a kept set and map (an even `v` adds to the set)
        Emphasis::Keeps => {
            let tick = Advance { who: None, ms: 10 };
            h.extend([Typed { by: 0, t: 0, op: 16, k: 0, v: keeps.below(10) as u8 }, tick.clone(), Typed { by: 0, t: 0, op: 16, k: 0, v: 2 * keeps.below(5) as u8 }, tick.clone(), Compact { by: 0, t: 0, op: 16 }, Typed { by: 0, t: 0, op: 30, k: 0, v: keeps.below(10) as u8 }, tick.clone()]);
            h.extend([Typed { by: 0, t: 0, op: 31, k: 0, v: 1 }, tick.clone(), Typed { by: 0, t: 0, op: 31, k: 0, v: 2 }, tick]);
            h.extend([21, 35].map(|op| Typed { by: keeps.below(3) as usize, t: 0, op, k: keeps.below(3) as u8, v: 2 * keeps.below(5) as u8 }));
        }
        Emphasis::Settings => {
            let op = required.pick(&KEPT_OPS);
            // the mint admin's setting stands and 1 writes; Carol's, a second on, falls when Alice
            // lowers her as of the setup (Carol has no writes before it)
            h.extend([Setting { by: 0, t: 0, op, rule: 3 }, Advance { who: None, ms: 1_000 }, Setting { by: 2, t: 0, op, rule: 2 }, PurgeSet { by: 1, t: 0, op, v: 1, fits: false }, Sync { from: 2, to: 0 }, Lower { by: 0, t: 0, holder: 2, at: 0, to_read: false }]);
        }
        // an expiring list element by a writer predating the undo expiry rule, another's edit in it
        Emphasis::Lists => {
            let v = 2 * lists.below(5) as u8;
            h.extend([Old(Box::new(Typed { by: 0, t: 0, op: 32, k: 0, v })), Typed { by: 1, t: 0, op: 33, k: 0, v: v + 1 }]);
        }
        // a record-only thing (thing 1), another admin, and its mint admin's record grant removed
        // two two-part commits by G's mint admin (`withhold` holds one in part), every peer
        // given them, then its snapshots of both aspects covering them (`covered_away` leaves
        // those parts out)
        Emphasis::PartsAway => {
            let op = parts.pick(&[17, 18, 19, 31]);
            let v = parts.below(5) as u8;
            let tick = Advance { who: None, ms: 10 };
            h.extend([Mixed { by: 0, t: 0, op, k: 0, v }, tick.clone(), Mixed { by: 0, t: 0, op, k: 0, v: v + 5 }, tick, Compact { by: 0, t: 0, op: 15 }, Compact { by: 0, t: 0, op }, Sync { from: 0, to: 1 }, Sync { from: 0, to: 2 }]);
        }
        Emphasis::RecordOnly => h.extend([RecordOnly { by: 0, admin: None }, GrantFlow { by: 0, t: 1, holder: 2, role: Role::Admin }, RemoveFlow { by: 0, t: 1, holder: 0, lower: false }]),
        Emphasis::Addenda => {
            // Bob's write reaches Carol, Alice lowers him with a frontier before it, Carol applies
            // the lowering and vouches for the write, and grants Bob write again
            h.extend([Write { by: 1, t: 0, op: 0, k: 0, v: 0 }, Sync { from: 1, to: 2 }, Advance { who: None, ms: 1_000 }, Lower { by: 0, t: 0, holder: 1, at: 0, to_read: false }, Sync { from: 0, to: 2 }, SetGrant { by: 2, t: 0, holder: 1, role: Some(Role::Write) }]);
        }
        _ => {}
    }
    // a node that synced once the start is made: what it reaches is judged as reached
    if !h.is_empty() {
        h.push(HeldHere);
    }
    // group shares: general, purges, keeps, required, record-only, lists, parts
    let mut weights = [40u64, 6, 6, 5, 4, 5, 4];
    let own = match e {
        Emphasis::Purges => Some(1),
        Emphasis::Keeps => Some(2),
        Emphasis::Settings => Some(3),
        Emphasis::RecordOnly => Some(4),
        Emphasis::Lists => Some(5),
        Emphasis::PartsAway => Some(6),
        _ => None,
    };
    if let Some(g) = own {
        weights[g] *= 5;
    }
    let total: u64 = weights.iter().sum();
    while h.len() + 1 < len {
        let mut x = pick.below(total);
        let g = weights.iter().position(|w| x < *w || { x -= w; false }).unwrap_or(0);
        h.push(match g {
            0 => random_step(&mut general),
            1 => {
                let r = &mut purges;
                let (by, t, v) = (r.below(3) as usize, r.below(3) as usize, r.below(10) as u8);
                match r.below(10) {
                    0..=3 => aim(Message { by, t, v }),
                    4 | 5 => aim(Purge { by: r.below(3) as usize, t, of: by, back: r.below(4) as u8, v }),
                    6 => aim(PurgeNamed { by: r.below(3) as usize, t, of: r.below(3) as usize, back: r.below(3) as u8, v }),
                    7 => aim(PurgeAuthor { by: r.below(3) as usize, t, of: by }),
                    _ => aim(Signal { by, t, v }),
                }
            }
            2 => {
                let r = &mut keeps;
                let (by, t, op) = (r.below(3) as usize, r.below(2) as usize, r.pick(&KEPT_OPS));
                match r.below(10) {
                    0..=4 => aim(Typed { by, t, op, k: r.below(3) as u8, v: r.below(10) as u8 }),
                    5..=7 => aim(Compact { by, t, op }),
                    8 => aim(Undo { by, back: r.below(3) as u8 }),
                    _ => Send { from: by, to: (by + 1 + r.below(2) as usize) % 3, back: r.below(3) as u8 },
                }
            }
            3 => required_step(&mut required),
            4 => {
                let r = &mut record;
                let (by, t) = (r.below(3) as usize, r.below(8) as usize);
                match r.below(6) {
                    0 if r.below(2) == 0 => RecordOnly { by, admin: None },
                    0 => aim(RecordOnly { by, admin: Some(0) }),
                    1 | 2 => aim(GrantFlow { by, t, holder: r.below(4) as usize, role: r.pick(&[Role::Read, Role::Write, Role::Admin, Role::Admin]) }),
                    _ => aim(RemoveFlow { by, t, holder: r.below(4) as usize, lower: r.below(4) == 0 }),
                }
            }
            5 => {
                let r = &mut lists;
                let (by, t, op) = (r.below(3) as usize, r.below(2) as usize, r.pick(&SEQ_OPS));
                let step = match r.below(10) {
                    0..=5 => aim(Typed { by, t, op, k: r.below(3) as u8, v: r.below(10) as u8 }),
                    6 | 7 => aim(Compact { by, t, op }),
                    8 => aim(Undo { by, back: r.below(3) as u8 }),
                    _ => Advance { who: Some(by), ms: 400 + r.below(800) },
                };
                // a writer predating the undo expiry rule, in a quarter of the writes and undos
                if !matches!(step, Advance { .. }) && !matches!(&step, Aim(x) if matches!(**x, Compact { .. })) && r.below(4) == 0 { Old(Box::new(step)) } else { step }
            }
            _ => {
                let r = &mut parts;
                let (by, a, b) = (r.below(3) as usize, r.below(3) as usize, r.below(3) as usize);
                let op = r.pick(&[17, 18, 19, 19, 20, 30, 31]);
                match r.below(13) {
                    // a removal whose frontier goes by link
                    12 => BigLower { by: 0, t: a, holder: 1 + b % 2 },
                    0..=3 => Mixed { by, t: a % 2, op, k: r.below(3) as u8, v: r.below(10) as u8 },
                    // a snapshot covering what a node may then hold away
                    10 | 11 => aim(Compact { by, t: a % 2, op: r.pick(&[op, 15, 0]) }),
                    4 => Two { by, a, b: (a + 1 + b % 2) % 3, v: r.below(10) as u8 },
                    // one role commit on two things
                    5 => TwoGrants { by, a, b: (a + 1 + b % 2) % 3, holder: (by + 1) % 3, role: r.pick(&[Role::Read, Role::Write]) },
                    6 => BadPart { by, a, b: (a + 1) % 3, how: r.below(2) as u8 },
                    7 => aim(Nested { by, other: (by + 1 + r.below(2) as usize) % 3, t: a, k: r.below(3) as u8, text: r.below(2) == 0, compact: r.below(2) == 0, also: true }),
                    8 => Forged { by, a, b, how: 1, op: 27 + r.below(3) as u8, k: 2, v: r.below(10) as u8 },
                    _ => {
                        let from = r.below(3) as usize;
                        Sync { from, to: (from + 1 + r.below(2) as usize) % 3 }
                    }
                }
            }
        });
    }
    // every history ends in removals held-model judges (a list element's, chars brought back, a
    // present tag's): on a thing of its own, so no earlier step's roles decide them; last, so
    // the exhaustive size's cap keeps its random prefixes
    let mut r = stream(9);
    let by = r.below(3) as usize;
    h.push(Removals { by, other: (by + 1 + r.below(2) as usize) % 3, v: r.below(10) as u8 });
    if e == Emphasis::Settled {
        h = settled(h);
    }
    (e, h)
}

/// `cfg` for a history of emphasis `e`.
fn cfg_of(e: Emphasis, cfg: Cfg) -> Cfg {
    Cfg { settled: e == Emphasis::Settled, addenda: e == Emphasis::Addenda, away: e == Emphasis::PartsAway, ..cfg }
}

/// The longest prefix of `steps` making at most `max` commits after the setup, for the
/// exhaustive size: read off one play (a prefix of a history plays as its start, so the commits
/// made before step k are what its first k steps make). A play that panics keeps its length:
/// `check` reports it.
fn cap(seed: u64, steps: &[Step], addenda: bool, max: usize) -> Vec<Step> {
    let Ok(p) = caught(|| Ok::<_, String>(play_with(seed, steps, addenda))) else { return steps.to_vec() };
    let made = |k: usize| p.steps_at.get(k).copied().unwrap_or(p.packs.len()) - p.base;
    let k = (0..=steps.len()).take_while(|&k| made(k) <= max).last().unwrap_or(0);
    steps[..k].to_vec()
}

/// A run of `held_set_decides`: seeds, steps per history, the orders, and for the exhaustive size
/// the bound on commits after the setup.
struct Size {
    name: &'static str,
    seeds: Vec<u64>,
    len: usize,
    cfg: Cfg,
    exhaustive: Option<usize>,
}

/// The environment's range (`OSIS_ORDER_START`, `OSIS_ORDER_SEEDS`, or `OSIS_ORDER_SEED` alone),
/// a tenth of `full` unless `OSIS_FULL=1`; `OSIS_ORDER_LEN` sets the steps, `OSIS_ORDER_CLOCK`
/// the orders per held set at an earlier clock.
fn from_env(name: &'static str, full: std::ops::Range<u64>, len: usize, cfg: Cfg, exhaustive: Option<usize>) -> Size {
    use osis_base::testenv::{Seeds, large, u64_var};
    let range = Seeds::from_env("OSIS_ORDER_START", "OSIS_ORDER_SEEDS", large(full));
    range.announce(&format!("order::held_set_decides ({name})"));
    let seeds = u64_var("OSIS_ORDER_SEED").map_or_else(|| range.range.collect(), |s| vec![s]);
    let len = u64_var("OSIS_ORDER_LEN").map_or(len, |n| n as usize);
    let clock = u64_var("OSIS_ORDER_CLOCK").map_or(cfg.clock, |n| n as usize);
    Size { name, seeds, len, cfg: Cfg { clock, ..cfg }, exhaustive }
}

/// `plain`: 80 seeds of 60 steps at large size (`OSIS_FULL=1`), a tenth at small size.
fn plain() -> Size {
    from_env("plain", 0..80, 60, Cfg { random: 6, partial: 6, ..ORDERS }, None)
}

/// Every order of the whole set and of every held set, a drawn quarter of them with late parts
/// (`Twins::Share`), of histories of at most 6 commits after the setup (720 orders), 24 of them at
/// an earlier clock.
fn exhaustive() -> Size {
    from_env("exhaustive", 0..80, 40, Cfg { all_up_to: 6, every_held: true, random: 0, partial: 4, split: Twins::Share, clock: 24, ..ORDERS }, Some(6))
}

impl Size {
    /// The command that replays `seed`.
    fn replay(&self, seed: u64) -> String {
        let test = if self.exhaustive.is_some() { "held_set_decides_exhaustive" } else { "held_set_decides_plain" };
        format!("OSIS_ORDER_SEED={seed} OSIS_ORDER_LEN={} cargo test -p osis-engine --test it -- --ignored --exact order::{test}", self.len)
    }
}

/// Checks the histories of `size`'s seeds (one seed per task, a thread per core) and reports every
/// failing one, each with the command that replays it; then the coverage tally (`Seen::floors`)
/// over all of them, unless one seed ran. `OSIS_ORDER_SHRINK=1` shrinks each failure first (slow: a shrink reruns the
/// check per dropped step).
fn held_set_decides_at(size: Size) {
    use osis_base::testenv::u64_var;
    let mut by: BTreeMap<String, Seen> = BTreeMap::new();
    let mut open = Seen::default();
    let threads = threads("OSIS_SEED_THREADS");
    let (t0, cpu) = (std::time::Instant::now(), osis_base::testenv::Cpu::now());
    // up to a seed per thread in flight, each seed's deliveries on every thread, all of it
    // holding the process's permits (`check_on`)
    let results = par_map(&size.seeds, threads, |seed| {
        let (e, steps) = generate(seed, size.len);
        let cfg = cfg_of(e, size.cfg);
        let steps = match size.exhaustive {
            Some(max) => {
                let _p = Permit::take();
                cap(seed, &steps, cfg.addenda, max)
            }
            None => steps,
        };
        if std::env::var("OSIS_ORDER_STATS").is_ok() {
            eprintln!("seed {seed} ({e:?}): {}", rust_of(&steps));
        }
        let r = check_on(threads, seed, &steps, cfg).map(|s| Seen { emphases: BTreeMap::from([(format!("{e:?}"), 1)]), ..s });
        let fail = r.as_ref().is_err().then(|| {
            let shrunk = u64_var("OSIS_ORDER_SHRINK").is_some_and(|n| n != 0);
            let (steps, err) = if shrunk { shrink(threads, seed, steps, cfg) } else { (steps, r.clone().unwrap_err()) };
            let what = if shrunk { "shrunk" } else { "as made; OSIS_ORDER_SHRINK=1 shrinks it" };
            // the failure's first line on the seed line: what tools/known_failures.txt patterns match
            let (head, rest) = err.split_once('\n').unwrap_or((&err, ""));
            let msg = format!("seed {seed}, {e:?} (replay: {}; {what}, for check({seed}, &h, {})): {head}\nlet h = {};\n{rest}", size.replay(seed), rust_of(&cfg), rust_of(&steps));
            eprintln!("{msg}\n");
            msg
        });
        (r.unwrap_or_default(), fail)
    });
    let mut seen = Seen::default();
    for r in &results {
        seen.add(&r.0);
        // an emphasis's outcome needs its whole start: none is judged under the exhaustive cap
        if size.exhaustive.is_none() {
            open.add(&r.0);
            for e in r.0.emphases.keys() {
                by.entry(e.clone()).or_default().add(&r.0);
            }
        }
    }
    let fails: Vec<String> = results.into_iter().filter_map(|x| x.1).collect();
    // always shown: the counts are what a passing run is read for
    osis_base::testenv::visible(true, &format!("order::held_set_decides ({}): {} seeds from {}, {} steps, {} orders in the passing ones ({} with late parts; {} ingests, {} nodes copied, {} ends judged as an alike one), {} failing, {:.1} s, {:.1} CPU-s; held-model compared {} aspects over {} nodes", size.name, size.seeds.len(), size.seeds.first().copied().unwrap_or(0), size.len, seen.orders, seen.twins.2, seen.ingests, seen.copies, seen.alike, fails.len(), t0.elapsed().as_secs_f64(), cpu.secs_since(), seen.model.compared, seen.model.nodes));
    if std::env::var("OSIS_ORDER_STATS").is_ok() {
        let late: BTreeMap<&String, (u64, u64)> = by.iter().map(|(e, s)| (e, (s.twins.0, s.twins.2))).collect();
        eprintln!("held sets with a multi-part commit and orders with late parts, by emphasis: {late:?}");
        eprintln!("{}\nemphases {:?}, pending {:?}, invalid {}, aspects {:?}, judged {:?}, {} of {} early clocks moved, {} bodies dropped as covered, model reached {:?}, skipped {:?}", seen.tally.show(), seen.emphases, seen.pending, seen.invalid, seen.aspects, seen.judged, seen.moved, seen.clocked, seen.dropped, seen.model.reached, seen.model.skipped);
    }
    assert!(fails.is_empty(), "{} histories judged differently by what was held:\n{}", fails.len(), fails.join("\n\n"));
    // a floor is over many seeds: one seed (a replay) reaches what its history holds, no more
    if size.seeds.len() == 1 {
        osis_base::testenv::visible(true, "order::held_set_decides: one seed, so the coverage floors (Seen::floors) are not checked");
        return;
    }
    seen.floors(&open, &by);
}

// The shrink's harness pieces: a failure's kind ignores which order and held set found it and
// every number and list, never the check or what differed; a printed history is the Rust that
// built it.
#[test]
fn shrink_keeps_the_failures_kind_and_prints_rust() {
    use Step::*;
    let a = failure_class("held [0, 1, 2] of 31 commits (base 24), order #3 [2, 0, 1]: now: held-model differs: commit c0ffee (#91) on Tid(7a) t:reg.0: the node holds its body, a held right holder's snapshot covers it\nmodel input ...");
    let b = failure_class("held [0, 2] of 12 commits (base 9): order #0 at an earlier clock Clock { at: 5 } [0, 2]: after 4 ingests at Time(17): held-model differs: commit beef12 (#7) on Tid(01) t:reg.0: the node holds its body, a held right holder's snapshot covers it");
    assert_eq!(a, b);
    assert_eq!(a, "held-model differs: commit # … on Tid… t:reg.#: the node holds its body, a held right holder's snapshot covers it");
    assert_ne!(a, failure_class("held [0] of 3 commits (base 2), order #0 [0]: later: the permission index differs from its walk from scratch"));
    assert_eq!(failure_class("on the way to Order(0, 1): panicked: receiving fails the node: Corrupt(\"x\")"), "panicked: receiving fails the node: Corrupt…");
    let h = vec![Aim(Box::new(SetGrant { by: 0, t: 1, holder: 2, role: Some(Role::Write) })), Write { by: 1, t: 0, op: 3, k: 0, v: 2 }, Old(Box::new(Sync { from: 0, to: 1 })), TwoGrants { by: 0, a: 0, b: 1, holder: 2, role: Role::Sync }];
    assert_eq!(rust_of(&h), "vec![Aim(Box::new(SetGrant { by: 0, t: 1, holder: 2, role: Some(Role::Write) })), Write { by: 1, t: 0, op: 3, k: 0, v: 2 }, Old(Box::new(Sync { from: 0, to: 1 })), TwoGrants { by: 0, a: 0, b: 1, holder: 2, role: Role::Sync }]");
    assert!(rust_of(&ORDERS).contains("split: Twins::First(2)"));
}

// A delivery tree's failure on the way to its ends (here an ingest of a pack the history lacks)
// is a result of the first end below it, its message kept, and the other ways on still run.
#[test]
fn tree_failure_on_the_way_is_its_first_ends() {
    let (e, steps) = generate(0, 1);
    let played = &played_of(0, &steps, cfg_of(e, NAMED), false);
    let mut tree = Tree::default();
    let order: Vec<usize> = (0..played.packs.len()).collect();
    tree.add(played, &order, None, End::Order(0, 0));
    let lacking = tree.kids.entry(Move::Ingest(usize::MAX, None)).or_default();
    for k in [2, 1] {
        lacking.kids.entry(Move::Finish { late: false }).or_default().ends.push(End::Order(0, k));
    }
    let r = walk(played, &tree, 2, &[], false, &|_, _| Ok(Seen::default()));
    assert_eq!(r.len(), 2, "{r:?}");
    assert!(r[0].0 == (0, 0, 0) && r[0].1.is_ok(), "{r:?}");
    assert!(r[1].0 == (0, 0, 1) && r[1].1.as_ref().is_err_and(|d| d.contains("on the way to Order(0, 1)") && d.contains("index out of bounds")), "{r:?}");
}

/// Everything a delivery left at node `p` (`tree_ends_are_fresh_deliveries`), by name: its
/// stores' bytes as on disk and decrypted, its indexes, what it shows, its pending and thrown-out
/// commits, its clock.
fn node_state(played: &Played, p: &mut Peer) -> Vec<(&'static str, String)> {
    let discarded: Vec<CommitId> = p.discarded.iter().map(|d| d.commit).collect();
    vec![
        ("store bytes", format!("{:?}", (p.backend.dump(), p.blob_disk.0.dump()))),
        ("store rows", format!("{:?}", p.engine.store_dump().unwrap())),
        ("indexes", format!("{:?}", p.engine.index_digest())),
        ("shown", format!("{:?}", shown(p, &played.things))),
        ("pending", format!("{:?}", p.engine.pending())),
        ("thrown out", format!("{:?}", (discarded, p.discards, p.redelivered))),
        ("clock", format!("{:?}", p.engine.now())),
    ]
}

/// A digest of `node_state` but the stores' bytes (which differ by the order rows were written
/// in) and the indexes: two nodes with one key hold the same rows, pending and thrown-out
/// commits and clock, and show the same, so each move and check of `check_orders` takes them
/// alike (`walk`). The indexes are left out: each node's drop checks its live indexes against
/// its store's rows loaded afresh (`Engine::check_index`), so of two nodes with the same rows and
/// different indexes one fails there, judged alike or not. Hashed, not printed: printing a
/// store's rows costs as much as judging the node.
fn node_key(played: &Played, p: &mut Peer) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    p.engine.store_dump().unwrap().hash(&mut h);
    format!("{:?}", (p.engine.pending(), p.engine.now())).hash(&mut h);
    shown(p, &played.things).hash(&mut h);
    (p.discarded.iter().map(|d| d.commit).collect::<Vec<_>>(), p.discards, p.redelivered).hash(&mut h);
    h.finish()
}

// spec: none (the order harness: notes/test-harnesses.md, Copied worlds). The delivery tree
// (`walk`) is exact: each delivery's end, reached from nodes copied where deliveries part
// (`Peer::copy`) on several threads, is the node a fresh replay of that delivery alone makes, byte
// for byte. Histories of the parts-away emphasis (seed `8i + 5` for each `i` of `OSIS_ORDER_START`
// and `OSIS_ORDER_SEEDS`: 10 at large size), whose ends hold pending and thrown-out commits and
// parts away; 3 held sets each, whole and partial, each order as it is and with late parts.
#[test]
#[ignore = "property"]
fn tree_ends_are_fresh_deliveries_plain() {
    use osis_base::testenv::{Seeds, large, reach_floor};
    let range = Seeds::from_env("OSIS_ORDER_START", "OSIS_ORDER_SEEDS", large(0..10));
    range.announce("order::tree_ends_are_fresh_deliveries");
    let seeds: Vec<u64> = range.range.map(|i| i * EMPHASES.len() as u64 + 5).collect();
    assert!(seeds.iter().all(|s| matches!(emphasis(*s), Emphasis::PartsAway)));
    let tallies = par_map(&seeds, 2, |seed| {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
        let (late, waiting, thrown) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
        let (e, steps) = generate(seed, 10);
        let cfg = cfg_of(e, Cfg { all_up_to: 0, random: 0, ..ORDERS });
        let played = &played_of(seed, &steps, cfg, false);
        let mut rng = Rng(seed | 1);
        let mut deliveries = Vec::new();
        for held in held_sets(played, 3, &mut rng) {
            for order in orders(played, &held, cfg, &mut rng) {
                deliveries.push((order.clone(), None));
                deliveries.push((order, Some(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)));
            }
        }
        let mut tree = Tree::default();
        for (d, (order, split)) in deliveries.iter().enumerate() {
            tree.add(played, order, *split, End::Order(0, d));
            late.fetch_add(usize::from(ingests(played, order, *split).iter().any(|m| matches!(m, Move::Ingest(_, Some(_))))), Relaxed);
        }
        let end = |e: End, mut p: Peer| -> Result<Seen, String> {
            let End::Order(_, d) = e else { unreachable!() };
            let (order, split) = &deliveries[d];
            let mut fresh = deliver_with(played, order, *split, None, None, &mut |_| {});
            waiting.fetch_add(usize::from(!fresh.engine.pending().is_empty()), Relaxed);
            thrown.fetch_add(usize::from(!fresh.discarded.is_empty()), Relaxed);
            let (got, want) = (node_state(played, &mut p), node_state(played, &mut fresh));
            match got.iter().zip(&want).find(|(g, w)| g != w) {
                // from the first difference: a store's bytes print long
                Some((g, w)) => {
                    let at = g.1.bytes().zip(w.1.bytes()).take_while(|(a, b)| a == b).count().saturating_sub(100);
                    let from = |x: &str| x.get(at..).unwrap_or("").chars().take(400).collect::<String>();
                    Err(format!("seed {seed}, {order:?} split {split:?}: the tree's node differs in its {} (from byte {at} printed):\n  fresh {}\n  tree  {}", g.0, from(&w.1), from(&g.1)))
                }
                None => Ok(Seen::default()),
            }
        };
        for (_, r) in walk(played, &tree, 4, &[], false, &end) {
            r.unwrap();
        }
        [played.copies.load(Relaxed) as usize, late.into_inner(), waiting.into_inner(), thrown.into_inner()]
    });
    // per seed, about a quarter of the mean over seeds 0..21 (least: 24, 12, 6, 6)
    for (k, (what, per)) in [("nodes copied", 6), ("deliveries with late parts", 3), ("ends with a pending commit", 2), ("ends with a thrown-out commit", 2)].into_iter().enumerate() {
        reach_floor(&format!("order::tree_ends_are_fresh_deliveries: {what}"), tallies.iter().map(|t| t[k]), per, 1);
    }
}

// spec/overview.md Determinism (: a node's state and its judgment of every
// write are functions of the data it holds, never of arrival order); spec/commits.md §4, spec/history.md §4 (keep at least), §3 (the setting; for a duration D after replaced), §8, §9; spec/crdt.md §4.6, §4.7, §4.8,
// §5.7; spec/permissions.md §1, §2, spec/keys.md §13 Rotation duties, spec/sync-judgement.md §2 Evidence of a unit, spec/validity.md §1, §1, §2.3 (addenda), spec/history.md §2: one generator
// (`generate`), every node in every order judged by `node_checks` against the node keeping
// every body and against held-model.
// At small size (a tenth of large; `OSIS_FULL=1` large).
#[test]
#[ignore = "property"]
fn held_set_decides_plain() {
    held_set_decides_at(plain());
}

// The same over short histories, in every order of every held set.
#[test]
#[ignore = "property"]
fn held_set_decides_exhaustive() {
    held_set_decides_at(exhaustive());
}

// spec/commits.md §4 Apply (a write is taken in only with the epoch it names), spec/overview.md
// Determinism: over drawn histories and held sets, a node taking a held set's role commits first
// and one taking its content commits first show alike and pend alike. A content part joined
// ahead of the rotation of the epoch it names waits again once that rotation shows the epoch
// waiting (`apply::atomic::wait_again`; with it off, content-first nodes show parts the other
// keeps waiting); a minting's record stays known either way (`apply::epoch_waits`: with
// `created.0` waiting too, the grants on the minted thing pend in one order only). Both read after the sync exchange (`fetch_missing`). Seeds as `held_set_decides_plain` (`OSIS_ORDER_START`, `OSIS_ORDER_SEEDS`).
#[test]
#[ignore = "property"]
fn rotations_first_or_last_read_alike_plain() {
    let size = from_env("rotations first or last", 0..80, 60, Cfg { partial: 6, ..ORDERS }, None);
    let fails: Vec<String> = par_map(&size.seeds, threads("OSIS_SEED_THREADS"), |seed| {
        let (e, steps) = generate(seed, size.len);
        let cfg = Cfg { model: false, ..cfg_of(e, size.cfg) };
        caught(|| {
            let played = played_of(seed, &steps, cfg, false);
            let role = |i: &usize| osis_commit::CommitBlob::decode(&played.packs[*i].bytes).is_ok_and(|b| b.header.kind.is_role());
            let mut rng = Rng(seed ^ 0x0de5_ab1e | 1);
            for held in held_sets(&played, cfg.partial, &mut rng) {
                let (setup, rest): (Vec<usize>, Vec<usize>) = held.iter().partition(|i| **i < played.base);
                let (roles, content): (Vec<usize>, Vec<usize>) = rest.into_iter().partition(role);
                // after the sync exchange, as `node_checks` reads: what a budget threw out is fetched
                let read = |order: Vec<usize>| {
                    let mut p = deliver(&played, &order);
                    fetch_missing(&mut p, &played, &held);
                    let pending: BTreeSet<CommitId> = p.engine.pending().into_iter().map(|x| x.0).collect();
                    (shown(&mut p, &played.things), pending)
                };
                let first = read(setup.iter().chain(&roles).chain(&content).copied().collect());
                let last = read(setup.iter().chain(&content).chain(&roles).copied().collect());
                if let Some(d) = shown_differs(&first.0, &last.0, &|_| false) {
                    return Err(format!("held {held:?}: content first shows other than roles first: {d}"));
                }
                if first.1 != last.1 {
                    return Err(format!("held {held:?}: content first pends {:?}, roles first {:?}", last.1, first.1));
                }
            }
            Ok(())
        })
        .err()
        .map(|err| format!("seed {seed}, {e:?} (replay: OSIS_ORDER_SEED={seed} OSIS_ORDER_LEN={} ... order::rotations_first_or_last_read_alike_plain): {err}", size.len))
    })
    .into_iter()
    .flatten()
    .collect();
    assert!(fails.is_empty(), "{} histories read by arrival order:\n{}", fails.len(), fails.join("\n\n"));
}

// spec/validity.md §2.6, spec/crdt.md §4.6: 2's snapshot, invalid once 0 lowers 2 to read,
// gave 1's text creations (1's put not held); stripping them leaves no record of them, as at a
// node that never joined the snapshot.
#[test]
fn seq_stripped_copies_leave_no_records() {
    use Step::*;
    let h = vec![Nested { by: 1, other: 2, t: 0, k: 1, text: true, compact: true, also: false }, SetGrant { by: 0, t: 0, holder: 2, role: Some(Role::Read) }];
    let played = play(0, &h);
    // without 1's put: the entry's creation is held only through 2's snapshot
    let held: Vec<usize> = (0..played.packs.len()).filter(|i| *i != played.base).collect();
    let state = |order: &[usize]| {
        let mut p = deliver(&played, order);
        format!("{:?}", p.engine.state(&played.things[0], &ak("t:docs.0")).unwrap())
    };
    let as_made = state(&held);
    assert_eq!(as_made, state(&held.iter().rev().copied().collect::<Vec<_>>()));
    assert!(!as_made.contains("created: None, content: None, pos: [], deleted: None"), "no record without a write: {as_made}");
}

// spec/validity.md §2.6 (Copies: a list naming a snapshot names the commits it carries): 2 sets
// the register and compacts it; 0 receives the snapshot alone, then removes 2, so its frontier
// lists the snapshot and not the write. A node holding everything holds 2's write valid, by the
// snapshot the removal's list names, in whichever order the three arrive.
#[test]
fn a_list_naming_a_snapshot_keeps_the_write_it_carries() {
    use Step::*;
    let h = vec![Typed { by: 2, t: 0, op: 0, k: 0, v: 9 }, Compact { by: 2, t: 0, op: 0 }, Send { from: 2, to: 0, back: 0 }, Lower { by: 0, t: 0, holder: 2, at: u8::MAX, to_read: false }];
    let played = play(0, &h);
    let b = played.base;
    assert_eq!(played.packs.len(), b + 3, "the write, the snapshot, the removal");
    let (write, t, a) = (played.packs[b].id, played.things[0], ak("t:reg.0"));
    let removal = osis_commit::CommitBlob::decode_stored(&played.packs[b + 2].bytes).unwrap().header;
    let listed: Vec<CommitId> = removal.frontier.iter().flat_map(|f| f.iter().copied()).collect();
    assert!(listed.contains(&played.packs[b + 1].id) && !listed.contains(&write), "the frontier names the snapshot and not the write: {listed:?}");
    for last in [b, b + 1, b + 2] {
        let order: Vec<usize> = (0..b + 3).filter(|i| *i != last).chain([last]).collect();
        assert_eq!(deliver(&played, &order).engine.body_valid(&write, &t, &a), Some(true), "{last} last");
    }
}

// spec/crdt.md §4.8, spec/history.md §1: a kept text's insert dies at its delete's `ts` whether
// the delete is held after it or before it.
#[test]
fn seq_death_delete_first() {
    use Step::*;
    // on an empty text the first inserts (`fit`), the second deletes it
    let h = vec![Typed { by: 0, t: 0, op: 24, k: 0, v: 6 }, Typed { by: 0, t: 0, op: 24, k: 0, v: 9 }];
    let played = play(0, &h);
    let b = played.base;
    let insert = played.packs[b].id;
    let death = |order: Vec<usize>| deliver(&played, &order).engine.replaced_at(&insert, &played.things[0], &ak("t:text.0")).unwrap();
    assert!(death((0..b + 2).collect()).is_some(), "the delete held last dates it");
    assert!(death((0..b).chain([b + 1, b]).collect()).is_some(), "the delete held first dates it");
}

// spec/commits.md §4: not only hostile, not only chains: one commit on G and H, at a node lacking
// H's creation record. Whichever part comes first, H's waits alone and G's applies.
#[test]
fn chainless_part_creation_missing() {
    use Step::*;
    let h = vec![New { by: 0, admin: 0, write: true }, Two { by: 0, a: 0, b: 1, v: 7 }];
    let played = play(0, &h);
    let last = played.packs.last().unwrap();
    let part = |tid: Tid| {
        let mut b = osis_commit::CommitBlob::decode(&last.bytes).unwrap();
        let hd = b.header.clone();
        b.parts.retain(|x| hd.aspects[x.ai].tid == tid);
        b.encode()
    };
    let read = |first: Tid, second: Tid| {
        let mut p = fresh(&played);
        for pk in &played.packs[..played.base] {
            p.receive(&pk.bytes, pk.blobs.clone()).unwrap();
        }
        for t in [first, second] {
            let _ = p.receive(&part(t), last.blobs.clone());
        }
        p.reexamine().unwrap();
        (p.engine.get(&played.things[0], &ak("t:reg.0")).unwrap(), p.engine.pending().len())
    };
    let (g, t) = (played.things[0], played.things[1]);
    assert_eq!(read(g, t), read(t, g));
}

/// `h`, then every peer holds what the others do, takes the walk's side in each dispute (as the
/// judged nodes do), fetches again what it dropped while invalid on its first side (a snapshot
/// written without it would not carry it) and compacts every aspect of every thing it may write
/// (`holds.0` first: a thing a strong dropped while invalid brings in is in no node closure, so
/// nothing on it counts until the strong comes back): spec/history.md §9's waiting part past its expiry and spec/overview.md
/// Determinism's limits last until a writer next compacts or writes, so a node given the
/// compactions last (each counting when it arrives: one dropped while it did not count repairs
/// nothing, spec/history.md §10 Invalid) shows what the keep-everything node does before its sync
/// exchange too.
fn settled(mut h: Vec<Step>) -> Vec<Step> {
    use Step::*;
    let sync = |h: &mut Vec<Step>| {
        for from in 0..3 {
            for to in (0..3).filter(|to| *to != from) {
                h.push(Sync { from, to });
            }
        }
    };
    h.push(Advance { who: None, ms: 3 * HOUR });
    sync(&mut h);
    sync(&mut h);
    h.push(WalkSides);
    sync(&mut h);
    // holds first: a node that dropped a strong while invalid holds the thing it brings in, so
    // that thing's compactions count when they arrive
    for t in 0..12 {
        h.extend((0..3).map(|by| CompactHolds { by, t }));
    }
    for t in 0..12 {
        for op in [0, 1, 3, 6, 8, 10, 12, 13, 14, 15, 16, 17, 18, 19, 21, 22, 27, 28, 29, 32, 35] {
            h.extend((0..3).map(|by| Compact { by, t, op }));
        }
    }
    sync(&mut h);
    h
}

/// The pack of the setup's grant on G to peer `to` (0's grant naming `to`'s account; `to` authors
/// a commit in the history).
fn setup_grant(played: &Played, to: usize) -> usize {
    let decode = |i: usize| osis_commit::CommitBlob::decode(&played.packs[i].bytes).unwrap();
    let account = played.authors.iter().position(|a| *a == to).map(|i| decode(i).header.signer).unwrap();
    (0..played.base)
        .find(|&i| played.authors[i] == 0 && decode(i).header.aspects.iter().any(|a| a.tid == played.things[0] && a.ak.as_str() == "roles.0") && played.packs[i].bytes.windows(15).any(|w| w == account.as_bytes()))
        .unwrap()
}

/// `played`, the history `steps`: when they end with `settled`'s tail (not cut short, as the
/// exhaustive size's cap cuts it), marked settled from the tail's first commit.
///
/// A thing with a `retention^.0` delta in the history settles nothing: one dropped while invalid
/// and missing again changes what its thing keeps until its copy comes back, and no compaction
/// carries it (the setup's, by the mint admin, never falls).
fn settling(mut played: Played, steps: &[Step]) -> Played {
    let tail = settled(Vec::new());
    let Some(at) = steps.len().checked_sub(tail.len()).filter(|&at| steps[at..] == tail[..]) else { return played };
    let from = played.steps_at.get(at).copied().unwrap_or(played.packs.len());
    let required: BTreeSet<String> = played.packs[played.base..].iter().filter_map(|pk| osis_commit::CommitBlob::decode_stored(&pk.bytes).ok()).flat_map(|b| b.header.aspects.iter().filter(|a| a.ak.as_str() == "retention^.0").map(|a| format!("{:?}", a.tid)).collect::<Vec<_>>()).collect();
    played.settled_last.retain(|k| !required.contains(&k.0));
    Played { settle_from: Some(from), ..played }
}

// spec/commits.md §4 Outside the node closure: 0 mints things whose mint admins are things of
// the history, a chain of holders. A node given them in a settled history's order takes in the chain a thing per
// round of the wake for things entering its node closure, each round applying commits pending
// when the wake began: the rounds stay within that bound (`Engine::run`'s loop guard).
#[test]
fn wake_for_a_chain_entering_the_node_closure_stays_in_bound() {
    use Step::*;
    let aim = |x: Step| Aim(Box::new(x));
    let h = settled(vec![aim(New { by: 0, admin: 5, write: false }), aim(RecordOnly { by: 0, admin: Some(0) }), aim(New { by: 0, admin: 2, write: false }), aim(New { by: 0, admin: 7, write: true })]);
    check(0, &h, Cfg { settled: true, ..NAMED }).unwrap();
}

// spec/history.md §10 Invalid, spec/sync-compaction.md §1: a body dropped while invalid and valid again is
// missing until a copy arrives or a writer next compacts. 1 writes G's register and 0 lowers 1
// to read (keeping the write), then 2 and itself: no writer is left to compact G, so the settled
// check spares G's register before the sync exchange. A node given 1's write after its lowering
// and before its grant keeps it waiting (spec/commits.md §4 Unjudgeable: the lowering, ordered
// after it, is no evidence) and reads it once the grant comes, never dropping it.
#[test]
fn settled_check_spares_aspects_no_writer_compacted() {
    use Step::*;
    let h = vec![Write { by: 1, t: 0, op: 0, k: 0, v: 1 }, Sync { from: 1, to: 0 }, Lower { by: 0, t: 0, holder: 1, at: 9, to_read: true }, Lower { by: 0, t: 0, holder: 2, at: 9, to_read: false }, Lower { by: 0, t: 0, holder: 0, at: 9, to_read: true }];
    let h = settled(h);
    let played = settling(play(0, &h), &h);
    let g = (format!("{:?}", played.things[0]), "t:reg.0".to_string());
    assert!(!played.settled_last.contains(&g), "no writer compacts: {:?}", played.tally);
    // the setup but 1's grant, the history from its end, then the grant
    let grant = setup_grant(&played, 1);
    let mut order: Vec<usize> = (0..played.base).filter(|i| *i != grant).collect();
    order.extend((played.base..played.packs.len()).rev());
    order.push(grant);
    let mut p = deliver(&played, &order);
    assert_eq!(shown(&mut p, &played.things)[&g], "Ok(Some(Str(\"v1\")))", "1's write waited for its grant");
    order_checks(&played, &order).unwrap();
}

// The generator's undo (`aim`): an aimed undo goes to the first author from its own on with an own
// commit whose revert writes, held to that author's roles, so it commits; with none it is refused
// by construction and tallied unaimed, which the step-kind floor leaves aside (`Seen::floors`).
#[test]
fn an_aimed_undo_commits_or_is_unaimed() {
    use Step::*;
    let a = |s| Aim(Box::new(s));
    let tick = Advance { who: None, ms: 1 };
    let h = vec![a(Undo { by: 1, back: 0 }), tick.clone(), a(Typed { by: 0, t: 0, op: 23, k: 0, v: 5 }), tick, a(Undo { by: 1, back: 2 })];
    let kinds = play(0, &h).tally.kinds;
    assert_eq!((kinds.get("Undo(unaimed)"), kinds.get("Undo")), (Some(&(1, 0)), Some(&(1, 1))), "{kinds:?}");
}

// spec/crdt.md §5.7: 0 inserts `v5` and deletes the `5` (both kept, so the delete undoes), 1
// compacts (its snapshot has no char for the `5`), 0 undoes the delete. Held, the snapshot and the
// undelete: both orders read `v5`.
#[test]
fn undelete_with_snapshot_of_deleted() {
    use Step::*;
    let tick = Advance { who: None, ms: 1 };
    let h = vec![Typed { by: 0, t: 0, op: 23, k: 0, v: 5 }, tick.clone(), Typed { by: 0, t: 0, op: 24, k: 0, v: 1 }, Sync { from: 0, to: 1 }, tick.clone(), Compact { by: 1, t: 0, op: 24 }, tick, Undo { by: 0, back: 0 }];
    let played = play(0, &h);
    let (b, n) = (played.base, played.packs.len());
    let read = |rest: [usize; 2]| deliver(&played, &(0..b).chain(rest).collect::<Vec<_>>()).engine.get(&played.things[0], &ak("t:text.0")).unwrap();
    assert_eq!(read([n - 2, n - 1]), Some(Value::Str("v5".into())));
    assert_eq!(read([n - 1, n - 2]), Some(Value::Str("v5".into())));
}

// spec/history.md §1, spec/crdt.md §4.8 (when a body was replaced from the bodies a node holds; the order of arrival does not matter): three writes of
// a kept register (kept after replaced, `base_setting`), X < Y < Z; X is
// replaced at Y and Y at Z, delivered in order or Z first.
#[test]
fn replaced_alike_in_any_order() {
    use Step::*;
    let h: Vec<Step> = (0..3).flat_map(|by| [Write { by, t: 0, op: 16, k: 0, v: [1, 2, 4][by] }, Advance { who: None, ms: 1000 }]).collect();
    let played = play(0, &h);
    let n = played.packs.len();
    let mut seen = Vec::new();
    for order in [(0..n).collect::<Vec<_>>(), (0..played.base).chain((played.base..n).rev()).collect()] {
        let mut p = deliver(&played, &order);
        seen.push(replaced_of(&mut p.engine).into_iter().filter(|x| x.1.is_some() && x.0.2.as_str() == "t:kept.0").collect::<Vec<_>>());
    }
    let (x, y) = (played.packs[played.base].id, played.packs[played.base + 1].id);
    let at = |i: usize, c: CommitId| seen[i].iter().find(|e| e.0.0 == c).and_then(|e| e.1);
    let ty = deliver(&played, &(0..n).collect::<Vec<_>>()).engine.header(&y).unwrap().ts;
    assert!(seen[0].len() == 2 && seen[0] == seen[1] && at(0, x) == Some(ty) && at(0, y).is_some(), "{seen:?}");
}

// spec/history.md §4: one body under purge on replace with two keys, one replaced: the other stays
// read, as at the node keeping every body. The generator rarely reaches this.
#[test]
fn live_write_outlives_its_body_at_the_bound() {
    use Step::*;
    let w = |k, v| Aim(Box::new(Typed { by: 0, t: 0, op: 19, k, v }));
    check(0, &[w(0, 0), w(0, 1)], NAMED).unwrap();
}

// spec/crdt.md §4.7-4.8 (Revival): a purged register write is gone and supersedes nothing, so the
// write before it dies at the next valid write, not at the purged one.
#[test]
fn register_death_skips_a_purged_killer() {
    let mut lp = local_peer_off(1, 0, T0);
    let me = lp.peers[0].engine.tid();
    let mut m = Mutation::new();
    let t = lp.peers[0].engine.new_thing(&mut m, me);
    m.set(t, &REG, &s("g")).unwrap();
    m.set(t, &osis_schema::core_types::RETENTION, &base_setting(lp.peers[0].engine.now(), false)).unwrap();
    lp.peers[0].commit(m).unwrap();
    lp.hold(t);
    grant_fresh(&mut lp, 0, t);
    // each commit packaged as made, before a later purge drops its body
    let mut packs: Vec<Package> = lp.peers[0].engine.commit_ids().iter().map(|id| lp.peers[0].engine.package(id).unwrap().unwrap()).collect();
    let mut put = |v: &str, purge: Option<CommitId>| {
        lp.advance(1_000);
        let mut m = Mutation::new();
        if let Some(commit) = purge {
            m.purge_commit(commit, t, ak("t:kept.0"));
        }
        m.set(t, &KEPT, &s(v)).unwrap();
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        packs.push(lp.peers[0].engine.package(&id).unwrap().unwrap());
        id
    };
    let w1 = put("1", None);
    let w2 = put("2", None);
    let w3 = put("3", Some(w2));
    let told = told_of(&mut lp, t);
    let mut p = fresh_holding(lp.peers[0].engine.now(), t, &told);
    p.engine.keep_bodies(true);
    for pk in &packs {
        p.receive(&pk.bytes, pk.blobs.clone()).unwrap();
    }
    assert!(!p.engine.body_not_dropped(&w2, &t, &ak("t:kept.0")), "the purge dropped w2");
    let w3_ts = p.engine.header(&w3).unwrap().ts;
    assert_eq!(p.engine.replaced_at(&w1, &t, &ak("t:kept.0")).unwrap(), Some(w3_ts));
}

// spec/history.md §1, spec/crdt.md §4.8 When (a text element's creation dies at the earliest
// delete after its latest undelete): a kept text inserted, deleted, the delete undone and the
// text deleted again. The insert's body is replaced at the second delete.
#[test]
fn text_redelete_replaced_at_delete_after_undelete() {
    use Step::*;
    let tick = Advance { who: None, ms: 1 };
    let h = vec![Typed { by: 0, t: 0, op: 23, k: 0, v: 0 }, tick.clone(), Typed { by: 0, t: 0, op: 24, k: 0, v: 0 }, tick.clone(), Undo { by: 0, back: 0 }, tick, Typed { by: 0, t: 0, op: 24, k: 0, v: 0 }];
    let played = play(0, &h);
    let mut p = deliver(&played, &(0..played.packs.len()).collect::<Vec<_>>());
    let text = osis_base::Ak::new("t:text.0").unwrap();
    let mut ids: Vec<(osis_base::Ts, CommitId, Tid)> = p.engine.commit_ids().into_iter().filter_map(|id| p.engine.header(&id).and_then(|h| h.aspects.iter().find(|a| a.ak == text).map(|a| (h.ts, id, a.tid)))).collect();
    ids.sort();
    let [(_, ins, t), (del, ..), _, (redel, ..)] = ids[..] else { panic!("{ids:?}") };
    assert!(del < redel);
    assert_eq!(p.engine.replaced_at(&ins, &t, &text).unwrap(), Some(redel));
}

// spec/history.md §1 (a snapshot's body is replaced at the latest death among its dead writes): a snapshot carries a dying write only when its body holds a write of its
// stamp: A puts entry k0 (a struct) in a kept map and undoes it; B, holding both, compacts (its
// snapshot holds nothing of the put's stamp); C, holding the put alone, sets a field of k0 after
// the snapshot. A node taking the field write, the snapshot, the undo and the put last dates the
// put's field dead at C's write while holding the snapshot, which never carried it: the snapshot
// is not replaced (was: credited from its frontier, taken after the put and before the date).
#[test]
fn snapshot_after_late_dated_death_not_credited() {
    use Step::*;
    let tick = Advance { who: None, ms: 1 };
    // the map kept for D after replaced (the thing's setting); k1 stays
    let h = vec![Setting { by: 0, t: 0, op: 22, rule: 1 }, Send { from: 0, to: 1, back: 0 }, Send { from: 0, to: 2, back: 0 }, Typed { by: 0, t: 0, op: 22, k: 0, v: 8 }, Send { from: 0, to: 1, back: 0 }, Send { from: 0, to: 2, back: 0 }, tick.clone(), Typed { by: 0, t: 0, op: 22, k: 1, v: 5 }, Send { from: 0, to: 1, back: 0 }, Send { from: 0, to: 2, back: 0 }, tick.clone(), Undo { by: 0, back: 1 }, Send { from: 0, to: 1, back: 0 }, tick.clone(), Compact { by: 1, t: 0, op: 22 }, tick, TypedField { by: 2, t: 0, k: 0, v: 7 }];
    let played = play(0, &h);
    // past the setting and its writer's covers of the bodies it put under the floor `base_setting`'s
    // purged aspects carry to the default (spec/history.md §3 Floor)
    let b = played.base + 3;
    assert_eq!(played.packs.len(), b + 5);
    let (put, other, undo, snap, field) = (b, b + 1, b + 2, b + 3, b + 4);
    let order: Vec<usize> = (0..b).chain([other, field, snap, undo, put]).collect();
    let mut p = deliver(&played, &order);
    let a = osis_base::Ak::new("t:map.0").unwrap();
    let ids: Vec<CommitId> = [put, undo, snap, field].iter().map(|i| played.packs[*i].id).collect();
    let t = p.engine.header(&ids[2]).unwrap().aspects[0].tid;
    assert_eq!(p.engine.header(&ids[2]).unwrap().kind, osis_commit::Kind::ContentSnapshot);
    assert!(p.engine.replaced_at(&ids[0], &t, &a).unwrap().is_some(), "the put died");
    assert_eq!(p.engine.replaced_at(&ids[2], &t, &a).unwrap(), None, "not replaced");
}

// spec/history.md §10 (never received): a body dropped for its keep bounds counts as never received:
// B's write kills A's purge-on-replace write (and so A's snapshot of it) where it arrives before
// B's lowering, which makes it invalid; the snapshot dropped there leaves the snapshot indexes
// until a copy arrives again and joins.
#[test]
fn snapshot_dropped_before_flip_joins_again() {
    use Step::*;
    let h = vec![Write { by: 0, t: 3, op: 18, k: 0, v: 2 }, Compact { by: 0, t: 4, op: 18 }, SetGrant { by: 0, t: 6, holder: 1, role: Some(Role::Admin) }, Write { by: 1, t: 7, op: 15, k: 2, v: 7 }, Nested { by: 0, other: 2, t: 4, k: 0, text: false, compact: true, also: true }, Lower { by: 0, t: 0, holder: 1, at: 4, to_read: false }, SetGrant { by: 2, t: 2, holder: 2, role: Some(Role::Admin) }, Write { by: 2, t: 4, op: 0, k: 1, v: 8 }, Lower { by: 0, t: 4, holder: 2, at: 1, to_read: true }, Write { by: 1, t: 0, op: 18, k: 2, v: 5 }];
    let played = play(0, &h);
    let made: Vec<usize> = (0..played.packs.len()).collect();
    let order = [15, 7, 19, 12, 5, 8, 20, 1, 10, 0, 17, 18, 9, 14, 3, 13, 6, 2, 16, 11, 4];
    assert_eq!(order_checks(&played, &made), Ok(()));
    assert_eq!(order_checks(&played, &order), Ok(()));
    // the seed's longer shrink: the dropped snapshot leaves the carried-writes index too
    let h2 = vec![Nested { by: 1, other: 2, t: 0, k: 1, text: false, compact: false, also: false }, Lower { by: 2, t: 6, holder: 2, at: 4, to_read: true }, Lower { by: 0, t: 6, holder: 2, at: 1, to_read: false }, Write { by: 0, t: 3, op: 18, k: 0, v: 2 }, Compact { by: 0, t: 4, op: 18 }, Write { by: 1, t: 0, op: 15, k: 0, v: 3 }, SetGrant { by: 0, t: 4, holder: 1, role: Some(Role::Read) }, SetGrant { by: 0, t: 6, holder: 1, role: Some(Role::Admin) }, Advance { who: None, ms: 3721574 }, Write { by: 1, t: 7, op: 15, k: 2, v: 7 }, Nested { by: 0, other: 2, t: 4, k: 0, text: false, compact: true, also: true }, Lower { by: 0, t: 0, holder: 1, at: 4, to_read: false }, SetGrant { by: 0, t: 7, holder: 2, role: Some(Role::Write) }, Compact { by: 1, t: 7, op: 4 }, Sync { from: 0, to: 2 }, Write { by: 1, t: 1, op: 4, k: 1, v: 3 }, Write { by: 2, t: 4, op: 0, k: 1, v: 8 }, Lower { by: 0, t: 4, holder: 2, at: 1, to_read: true }, SetGrant { by: 0, t: 7, holder: 1, role: Some(Role::Write) }, Write { by: 1, t: 0, op: 18, k: 2, v: 5 }];
    let played = play(0, &h2);
    let held = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 14, 15, 16, 18, 20, 23, 24, 25, 27];
    let order = [3, 8, 27, 4, 24, 0, 10, 2, 25, 23, 12, 14, 16, 9, 5, 6, 18, 1, 15, 7, 20];
    assert_eq!(order_checks(&played, &held), Ok(()));
    assert_eq!(order_checks(&played, &order), Ok(()));
}

// spec/history.md §1 (when a body was replaced), §10 (a copy arriving joins as a late part): a snapshot's carried write killed by a lower-stamped write dies for it at
// its `ts`; a copy of a body dropped for its keep bounds joins again: A's
// purge-on-replace snapshot carries B's entry, which B's undo (stamped before the snapshot, unseen
// by A) killed; A's lowering of B then makes the undo invalid. Held after the undo, the snapshot
// dropped (keeping its frontiers); with the lowering first, it stays. A drop before a flip,
// though the invalid killer is stamped before the snapshot (`flip` counts such killers).
#[test]
fn snapshot_dropped_by_earlier_stamped_kill_joins_again() {
    use Step::*;
    let h = vec![Write { by: 1, t: 1, op: 19, k: 0, v: 1 }, Sync { from: 1, to: 0 }, Compact { by: 1, t: 4, op: 0 }, Undo { by: 1, back: 1 }, Advance { who: None, ms: 6766743 }, Compact { by: 0, t: 0, op: 20 }, Lower { by: 0, t: 6, holder: 1, at: 1, to_read: false }];
    let played = play(0, &h);
    let made: Vec<usize> = (0..played.packs.len()).collect();
    let rev: Vec<usize> = made.iter().rev().copied().collect();
    assert_eq!(order_checks(&played, &made), Ok(()));
    assert_eq!(order_checks(&played, &rev), Ok(()));
}

// spec/crdt.md §4.6 Un-merge, §4.7 (gone writes), spec/history.md §8 (purge): a purged delta whose
// body was dropped as covered is gone from the coverer's copies too, and a later write that
// superseded it and is un-merged changes nothing of that: the older write the cover never held
// reads in either order of the lowering and the rest.
#[test]
fn purged_covered_write_reads_alike_through_unmerge() {
    let mut lp = local_peer_off(3, 0, T0);
    lp.sync_all().unwrap();
    let ids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
    let mut m = Mutation::new();
    let g = lp.peers[0].engine.new_thing(&mut m, ids[0]);
    m.set(g, &KEPT, &s("k")).unwrap();
    lp.peers[0].commit(m).unwrap();
    lp.hold(g);
    set_grant(&mut lp.peers[0].engine, g, ids[1], Some(grant(Role::Write)), None);
    set_grant(&mut lp.peers[0].engine, g, ids[2], Some(grant(Role::Write)), None);
    grant_fresh(&mut lp, 0, g);
    lp.sync_all().unwrap();
    // the setup as made, so the fresh nodes are granted G before they take what it holds
    let mut packs: Vec<Package> = {
        let at = lp.peers[0].engine.now();
        {
            let told = told_of(&mut lp, g);
            lp.packages_to_peer(0, &mut fresh_holding(at, g, &told)).unwrap()
        }
    };
    let mut seen: BTreeSet<CommitId> = packs.iter().map(|p| p.id).collect();
    let mut take = |lp: &mut LocalPeer, i: usize| -> CommitId {
        let mut last = None;
        for id in lp.peers[i].engine.commit_ids() {
            if seen.insert(id) {
                packs.push(lp.peers[i].engine.package(&id).unwrap().unwrap());
                last = Some(id);
            }
        }
        last.unwrap()
    };
    let set = |lp: &mut LocalPeer, i: usize, v: &str| {
        let mut m = Mutation::new();
        m.set(g, &REG, &s(v)).unwrap();
        lp.peers[i].commit(m).unwrap().unwrap();
    };
    // peer 1's old write, unknown to peer 0 (its snapshot does not cover it)
    set(&mut lp, 1, "old");
    let c0 = take(&mut lp, 1);
    lp.advance(10);
    set(&mut lp, 0, "secret");
    let c = take(&mut lp, 0);
    lp.advance(10);
    lp.peers[0].engine.snapshot(&g, &ak("t:reg.0")).unwrap().unwrap();
    let snap = take(&mut lp, 0);
    lp.advance(10);
    set(&mut lp, 2, "w");
    let w = take(&mut lp, 2);
    lp.advance(10);
    // peer 2 lowered as of before its write: w is invalid
    let scope = LoweringScope { roles: BTreeMap::from([(ids[2], BTreeSet::from([g]))]), content: BTreeMap::from([(ids[2], BTreeSet::from([g]))]) };
    let before = Time(lp.peers[2].engine.header(&w).unwrap().ts.wall_ms().0 - 1);
    let f = lp.peers[0].engine.frontier(&scope, before).unwrap();
    let mut m = grant_write(&lp.peers[0].engine, g, ids[2], None);
    m.frontier(osis_perm::Frontier::new(f.commits));
    lp.peers[0].commit(m).unwrap().unwrap();
    let lower = take(&mut lp, 0);
    lp.advance(10);
    let mut m = Mutation::new();
    m.set(g, &KEPT, &s("k2")).unwrap();
    m.purge_commit(c, g, ak("t:reg.0"));
    lp.peers[0].commit(m).unwrap().unwrap();
    let purge = take(&mut lp, 0);
    let now = lp.peers.iter().map(|p| p.engine.now()).max().unwrap();
    let base: Vec<&Package> = packs.iter().filter(|p| ![c0, c, snap, w, lower, purge].contains(&p.id)).collect();
    let by = |id: CommitId| packs.iter().find(|p| p.id == id).unwrap();
    let mut got = Vec::new();
    for order in [[c0, c, snap, w, purge, lower], [lower, c0, c, snap, w, purge]] {
        let mut p = fresh_holding(now, g, &told_of(&mut lp, g));
        for pk in &base {
            p.receive(&pk.bytes, pk.blobs.clone()).unwrap();
        }
        for id in order {
            p.receive(&by(id).bytes, by(id).blobs.clone()).unwrap();
            if id == snap {
                // node-sync's compaction drop of the covered body
                p.engine.drop_body(&c, &g, &ak("t:reg.0")).unwrap();
            }
        }
        assert!(!p.engine.body_not_dropped(&snap, &g, &ak("t:reg.0")), "the purge drops the snapshot");
        got.push(p.engine.get(&g, &ak("t:reg.0")).unwrap());
    }
    assert_eq!(got, vec![Some(s("old")), Some(s("old"))]);
}

// spec/crdt.md §4.7 (gone writes), spec/validity.md §2.6: a purged delta whose body was dropped
// as covered is gone from the coverer's copies; when the coverer turns invalid nothing of it comes
// back: "old", which it replaced, reads alike at once, after a rebuild and after a restart.
#[test]
fn purged_covered_write_stays_gone_when_its_cover_falls() {
    let mut lp = local_peer_off(3, 0, T0);
    lp.sync_all().unwrap();
    let ids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
    let mut m = Mutation::new();
    let g = lp.peers[0].engine.new_thing(&mut m, ids[0]);
    m.set(g, &KEPT, &s("k")).unwrap();
    lp.peers[0].commit(m).unwrap();
    lp.hold(g);
    set_grant(&mut lp.peers[0].engine, g, ids[1], Some(grant(Role::Write)), None);
    set_grant(&mut lp.peers[0].engine, g, ids[2], Some(grant(Role::Write)), None);
    grant_fresh(&mut lp, 0, g);
    lp.sync_all().unwrap();
    let set = |lp: &mut LocalPeer, i: usize, v: &str| {
        let mut m = Mutation::new();
        m.set(g, &REG, &s(v)).unwrap();
        lp.peers[i].commit(m).unwrap().unwrap()
    };
    set(&mut lp, 1, "old");
    lp.sync_all().unwrap();
    lp.advance(10);
    let c = set(&mut lp, 0, "secret");
    lp.sync_all().unwrap();
    lp.advance(10);
    let snap = lp.peers[2].engine.snapshot(&g, &ak("t:reg.0")).unwrap().unwrap();
    lp.advance(10);
    lp.sync_all().unwrap();
    lp.advance(10);
    let mut m = Mutation::new();
    m.set(g, &KEPT, &s("k2")).unwrap();
    m.purge_commit(c, g, ak("t:reg.0"));
    let purge = lp.peers[0].commit(m).unwrap().unwrap();
    lp.advance(10);
    // peer 2 lowered as of before its snapshot: it turns invalid
    let scope = LoweringScope { roles: BTreeMap::from([(ids[2], BTreeSet::from([g]))]), content: BTreeMap::from([(ids[2], BTreeSet::from([g]))]) };
    let before = Time(lp.peers[2].engine.header(&snap).unwrap().ts.wall_ms().0 - 1);
    let f = lp.peers[0].engine.frontier(&scope, before).unwrap();
    let mut m = grant_write(&lp.peers[0].engine, g, ids[2], None);
    m.frontier(osis_perm::Frontier::new(f.commits));
    let lower = lp.peers[0].commit(m).unwrap().unwrap();
    let now = lp.peers.iter().map(|p| p.engine.now()).max().unwrap();
    // the history from peer 1, which holds the write whole (peer 0 purged it), then the
    // snapshot, then peer 0's purge and lowering
    // a fresh node told of its grant (peer 0's locator)
    let link = told_of(&mut lp, g);
    let told = || fresh_holding(now, g, &link);
    let base = lp.packages_to_peer(1, &mut told()).unwrap();
    let pks = lp.packages_to_peer(0, &mut told()).unwrap();
    let by = |id: CommitId| pks.iter().find(|p| p.id == id).unwrap().clone();
    let snap_pk = lp.peers[2].engine.package(&snap).unwrap().unwrap();
    let mut p = told();
    for pk in base.iter().filter(|pk| ![snap, purge, lower].contains(&pk.id)) {
        p.receive(&pk.bytes, pk.blobs.clone()).unwrap();
    }
    p.receive(&snap_pk.bytes, snap_pk.blobs.clone()).unwrap();
    assert_eq!(p.engine.covered(&snap, &c, &g, &ak("t:reg.0")).unwrap(), Some(true), "S covers the write");
    // node-sync's compaction drop of the covered body
    p.engine.drop_body(&c, &g, &ak("t:reg.0")).unwrap();
    p.receive(&by(purge).bytes, by(purge).blobs.clone()).unwrap();
    p.receive(&by(lower).bytes, by(lower).blobs.clone()).unwrap();
    p.reexamine().unwrap();
    let after = p.engine.get(&g, &ak("t:reg.0")).unwrap();
    p.engine.rebuild_state(&g, &ak("t:reg.0")).unwrap();
    assert_eq!(p.engine.get(&g, &ak("t:reg.0")).unwrap(), after, "rebuilt");
    p.restart(FRESH + 1).unwrap();
    assert_eq!(p.engine.get(&g, &ak("t:reg.0")).unwrap(), after, "restarted");
    assert_eq!(after, Some(s("old")), "the purged write gone: what it replaced reads");
}

// spec/crdt.md §4.7 (gone writes): a part of an expired delta arriving after T, later than the
// rest of its commit (dropped at expiry while missing), reads as the whole commit does: gone, so
// "old" reads.
#[test]
fn expired_late_part_reads_alike() {
    let mut lp = local_peer_off(2, 0, T0);
    lp.sync_all().unwrap();
    let ids: Vec<Tid> = (0..2).map(|i| lp.peers[i].engine.tid()).collect();
    let mut m = Mutation::new();
    let g = lp.peers[0].engine.new_thing(&mut m, ids[0]);
    lp.peers[0].commit(m).unwrap();
    lp.hold(g);
    set_grant(&mut lp.peers[0].engine, g, ids[1], Some(grant(Role::Write)), None);
    grant_fresh(&mut lp, 0, g);
    lp.sync_all().unwrap();
    let mut m = Mutation::new();
    m.set(g, &REG, &s("old")).unwrap();
    lp.peers[1].commit(m).unwrap().unwrap();
    lp.sync_all().unwrap();
    lp.advance(10);
    let mut m = Mutation::new();
    let now = lp.peers[0].engine.now();
    m.set(g, &REG, &s("brief")).unwrap();
    m.expires(g, &REG, Time(now.0 + 1000)).unwrap();
    m.set(g, &KEPT, &s("k")).unwrap();
    m.expires(g, &KEPT, Time(now.0 + 1000)).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    lp.sync_all().unwrap();
    lp.advance(2000);
    let packs: Vec<Package> = lp.peers[0].engine.commit_ids().iter().map(|id| lp.peers[0].engine.package(id).unwrap().unwrap()).collect();
    let now = lp.peers.iter().map(|p| p.engine.now()).max().unwrap();
    let mut got = Vec::new();
    for split in [false, true] {
        let mut p = fresh_holding(now, g, &told_of(&mut lp, g));
        for pk in packs.iter().filter(|pk| pk.id != c) {
            p.receive(&pk.bytes, pk.blobs.clone()).unwrap();
        }
        let pk = packs.iter().find(|pk| pk.id == c).unwrap();
        if split {
            let mut b = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
            let reg = b.header.aspects.iter().position(|a| a.ak.as_str() == "t:reg.0");
            let keep = b.parts.iter().map(|x| x.ai).filter(|ai| Some(*ai) != reg).max().unwrap();
            b.parts.retain(|x| x.ai == keep);
            p.receive(&b.encode(), pk.blobs.clone()).unwrap();
        }
        p.receive(&pk.bytes, pk.blobs.clone()).unwrap();
        let _ = p.reexamine();
        got.push(p.engine.get(&g, &ak("t:reg.0")).unwrap());
    }
    assert_eq!(got, vec![Some(s("old")), Some(s("old"))]);
}

// A snapshot carries another's writes nested in an expiring put's entry in the
// entry's key-erased record (spec/crdt.md §4.7), their own delta keyed. When the snapshot turns invalid (its
// author removed) its copies go though their own delta is held, so the
// state is the keyed record alone, as when the snapshot was invalid on arrival.
#[test]
fn invalid_snapshot_key_erased_copies_go() {
    use Step::*;
    let old = |x: Step| Old(Box::new(x));
    let h = vec![Lower { by: 0, t: 0, holder: 2, at: 3, to_read: true }, Lower { by: 2, t: 3, holder: 2, at: 0, to_read: false }, Write { by: 1, t: 3, op: 28, k: 1, v: 0 }, Sync { from: 1, to: 0 }, old(Nested { by: 0, other: 1, t: 0, k: 1, text: false, compact: true, also: true }), Compact { by: 1, t: 4, op: 5 }, old(Write { by: 0, t: 2, op: 7, k: 1, v: 9 }), old(Nested { by: 0, other: 2, t: 7, k: 2, text: false, compact: true, also: true }), SetGrant { by: 0, t: 4, holder: 2, role: Some(Role::Write) }, old(Write { by: 0, t: 3, op: 1, k: 0, v: 4 }), SetGrant { by: 0, t: 7, holder: 1, role: Some(Role::Write) }, old(Write { by: 0, t: 7, op: 5, k: 2, v: 3 }), SetGrant { by: 0, t: 0, holder: 1, role: None }];
    let played = play(0, &h);
    // the held set `check` failed on: neither the put (11) nor its author's nested write (13)
    // (as positions past the setup)
    let held: Vec<usize> = (0..played.base).chain([1, 3, 5, 6, 7, 8, 9, 11, 13].map(|i| i + played.base)).collect();
    let reversed: Vec<usize> = held.iter().rev().copied().collect();
    let map = |order: &[usize]| deliver(&played, order).engine.state(&played.things[0], &ak("t:map.0")).unwrap();
    let (made, rev) = (map(&held), map(&reversed));
    assert!(format!("{made:?}").contains("k1"), "the nested writes' own delta keeps them keyed");
    assert_eq!(made, rev);
}




// spec/crdt.md §4.6, §4.7: 2 puts k0 expiring in a second, 1 writes inside it, 0 passes the
// expiry and compacts (its copy of 2's writes key-erased), then lowers 2 below the put. A node
// that held all of it before the expiry and one given it after read alike once both are past
// it. Only the put's writes go: 1's write stays held, hidden (its entry has no creation).
#[test]
fn key_erased_copy_keeps_record_before_expiry() {
    use Step::*;
    let h = vec![
        Write { by: 2, t: 0, op: 28, k: 0, v: 0 },
        Sync { from: 2, to: 0 },
        Sync { from: 2, to: 1 },
        Write { by: 1, t: 0, op: 4, k: 0, v: 5 },
        Advance { who: Some(0), ms: 2000 },
        Compact { by: 0, t: 0, op: 3 },
        Lower { by: 0, t: 0, holder: 2, at: 0, to_read: false },
        Sync { from: 1, to: 0 },
    ];
    let played = play(0, &h);
    let all: Vec<usize> = (0..played.packs.len()).collect();
    let mut after = deliver(&played, &all);
    let mut before = fresh(&played);
    before.clock.set(T0);
    for pk in &played.packs {
        let _ = before.engine.ingest(&pk.bytes, pk.blobs.clone());
    }
    before.clock.set(played.now);
    before.tick().unwrap();
    let k = (format!("{:?}", played.things[0]), "t:map.0".to_string());
    let (a, b) = (shown(&mut after, &played.things), shown(&mut before, &played.things));
    assert_eq!(a.get(&k), b.get(&k));
    // the rule's point, inside the state: 1's value record stays
    for p in [&mut after, &mut before] {
        let st = format!("{:?}", p.engine.state(&played.things[0], &ak("t:map.0")).unwrap());
        assert!(st.contains("value: Int(5)"), "1's write is kept: {st}");
    }
}

// spec/history.md §8 (Purge), spec/history.md §2: held-model (`held.rs`) judges what each node
// holds alike: a writer's purge of an admin's delta, without the right, drops nothing; an
// admin's purge of a writer's delta drops it. Also a default-test run of the adapter.
#[test]
fn held_model_agrees_on_purge_rights() {
    use Step::*;
    let h = vec![
        Write { by: 2, t: 0, op: 0, k: 0, v: 1 },
        Write { by: 1, t: 0, op: 0, k: 0, v: 2 },
        Sync { from: 2, to: 1 },
        Sync { from: 1, to: 2 },
        Purge { by: 1, t: 0, of: 2, back: 0, v: 3 },
        Purge { by: 2, t: 0, of: 1, back: 0, v: 4 },
    ];
    let seen = check(0, &h, Cfg { model: true, ..NAMED }).unwrap();
    assert!(seen.model.compared > 0 && seen.model.reached.get("purged").is_some_and(|n| *n > 0), "{:?}", seen.model);
}

// A commit that kills the last live write of a body under purge on replace and whose purge
// request names that body: in whichever order the request and the named delta arrive, the body
// goes (spec/history.md §8, spec/crdt.md §4.7: nothing of a purged delta is held) and the
// request's write reads.
#[test]
fn kill_and_purge_in_one_commit_drops_the_body() {
    use Step::*;
    // 1 writes before the setting reaches it: it owes no cover of its own; a moment after the
    // setting's register write, so its own write wins until the request's kills it
    let h = vec![Setting { by: 0, t: 0, op: 17, rule: 3 }, Advance { who: None, ms: 1 }, Write { by: 1, t: 0, op: 0, k: 0, v: 1 }, Sync { from: 1, to: 0 }, Purge { by: 0, t: 0, of: 1, back: 0, v: 2 }];
    let played = play(0, &h);
    let n = played.packs.len();
    let (t, a) = (played.things[0], ak("t:reg.0"));
    // the steps' commits, besides the covers writers owe under the setting and the purger's re-snapshot
    let plain: Vec<usize> = (played.base..n).filter(|i| !osis_commit::CommitBlob::decode(&played.packs[*i].bytes).unwrap().header.kind.is_compaction()).collect();
    assert_eq!(plain.len(), 3, "{:?}", played.tally.show());
    let (w, r) = (plain[1], plain[2]);
    let (write, purge) = (played.packs[w].id, played.packs[r].id);
    let made: Vec<usize> = (0..n).collect();
    let request_first: Vec<usize> = (0..r).filter(|i| *i != w).chain([r, w]).chain(r + 1..n).collect();
    for order in [made, request_first] {
        let mut p = deliver(&played, &order);
        assert_eq!(p.engine.get(&t, &a).unwrap(), Some(s("p2")), "the request's write killed it");
        assert!(p.engine.purge_stands(&purge, &write, &t, &a), "the request names the write and stands");
        let m = p.engine.core.ix.commits.get(&write).unwrap();
        let ai = m.header.aspects.iter().position(|x| x.tid == t && x.ak == a).unwrap();
        assert!(m.is_dropped(ai) && !m.stripped(ai), "order {order:?}: dropped: dropped {:?} stripped {:?}", m.dropped(ai), m.stripped(ai));
    }
}

// spec/history.md §3 (for a duration D after replaced), §1 (a snapshot's body is replaced at the latest death among its dead writes): A puts entry k0 in a kept
// map; A compacts (S1); B sets a field of k0 (its first death); C, not holding B's write,
// writes k1 and compacts twice, both snapshots carrying k0's dead field again; A removes k0 (the
// rest of it dies). S1 is replaced at the removal, not at C's second snapshot: copies of a dead
// write are no further deaths. Held-model's date bounds every node's keep in the named orders
// (`held::keep_for_d`).
#[test]
fn kept_snapshot_replaced_at_latest_death_any_order() {
    use Step::*;
    let a = |ms| Advance { who: None, ms };
    let h = vec![
        Typed { by: 0, t: 0, op: 35, k: 0, v: 1 },
        Sync { from: 0, to: 1 },
        Sync { from: 0, to: 2 },
        a(10),
        Compact { by: 0, t: 0, op: 35 },
        a(10),
        Typed { by: 1, t: 0, op: 35, k: 0, v: 2 },
        a(10),
        Typed { by: 2, t: 0, op: 35, k: 1, v: 3 },
        Compact { by: 2, t: 0, op: 35 },
        a(10),
        Typed { by: 2, t: 0, op: 35, k: 1, v: 4 },
        Compact { by: 2, t: 0, op: 35 },
        Sync { from: 1, to: 0 },
        a(10),
        Typed { by: 0, t: 0, op: 36, k: 0, v: 0 },
        Sync { from: 2, to: 0 },
    ];
    let (judged, _) = keep_for_d_named(&h);
    assert!(judged > 0);
}

// spec/history.md §3 (for a duration D after replaced): C's text snapshot (B's insert, C's delete; B re-deleted it
// concurrently) is replaced at B's re-delete, as held-model dates it, not at A's later insert
// (`held::keep_for_d`'s count dated later).
#[test]
fn kept_text_snapshot_replaced_at_the_re_delete() {
    use Step::*;
    let a = |s: Step| Aim(Box::new(s));
    let h = vec![a(Typed { by: 2, t: 0, op: 35, k: 0, v: 1 }), a(Typed { by: 1, t: 0, op: 24, k: 1, v: 1 }), Sync { from: 1, to: 2 }, a(Compact { by: 0, t: 0, op: 35 }), a(Typed { by: 2, t: 0, op: 24, k: 1, v: 0 }), a(Typed { by: 1, t: 1, op: 22, k: 1, v: 1 }), a(Typed { by: 1, t: 0, op: 24, k: 1, v: 7 }), a(Typed { by: 2, t: 0, op: 22, k: 0, v: 5 }), Advance { who: Some(0), ms: 1220 }, a(Typed { by: 0, t: 0, op: 24, k: 1, v: 1 }), a(Compact { by: 2, t: 0, op: 24 })];
    let (_, later) = keep_for_d_named(&h);
    assert_eq!(later, 0, "dated later than held-model");
}

/// `held::keep_for_d` of history `h` in the named orders (as made, reversed, as fetched; the order
/// harness's own checks too): no body dated early; how many were judged and dated later.
fn keep_for_d_named(h: &[Step]) -> (usize, usize) {
    check(0, h, NAMED).unwrap();
    let played = play(0, h);
    let hist = crate::held::History::new(&played.packs);
    let all: Vec<usize> = (0..played.packs.len()).collect();
    let (mut judged, mut later) = (0, 0);
    for order in orders(&played, &all, NAMED, &mut Rng(1)) {
        let mut p = deliver(&played, &order);
        let (j, l, early) = crate::held::keep_for_d(&mut p.engine, &hist);
        assert_eq!(early, None, "order {order:?}");
        judged += j;
        later += l;
    }
    (judged, later)
}

// spec/validity.md §5.1 (Trust set): 2 removes 0's record grant on G while 0, not having seen
// it, lowers 2 to read. A node given 0's write first trusts it (its default side) until it takes
// the walk's side; held-model has no trust set, so every delivery takes the walk's side before
// each judgment, held-model's after every ingest included.
#[test]
fn judged_under_the_walks_side_after_every_ingest() {
    use Step::*;
    let h = vec![RemoveFlow { by: 2, t: 0, holder: 0, lower: false }, Lower { by: 0, t: 0, holder: 2, at: 4, to_read: true }];
    let played = play(0, &h);
    let played = Played { model: Some(std::sync::Arc::new((crate::held::History::new(&played.packs), Default::default()))), ..played };
    let n = played.packs.len();
    let (mut disputes, mut differs) = (0, None);
    deliver_with(&played, &(0..n).rev().collect::<Vec<_>>(), None, None, None, &mut |p| {
        disputes += crate::disputes::walk_sides(p);
        differs = differs.take().or_else(|| model_differs(p, &played, None, false));
    });
    assert!(disputes > 0, "a dispute");
    assert_eq!(differs, None);
}

// The harness's covered-drop check (`held::compare`, spec/history.md §4 Keep at least) catches a
// node dropping bodies in history: three kept register writes, then a snapshot covering them; the
// first two, in history (kept 30 min after replaced), dropped by hand in one step are flagged,
// each judged with the other already gone too.
#[test]
fn harness_flags_a_covered_drop_in_history() {
    use Step::*;
    let tick = Advance { who: None, ms: 10 };
    let w = |v| Typed { by: 0, t: 0, op: 16, k: 0, v };
    let h = vec![w(1), tick.clone(), w(2), tick.clone(), w(3), tick, Compact { by: 0, t: 0, op: 16 }];
    let played = play(0, &h);
    let hist = crate::held::History::new(&played.packs);
    let n = played.packs.len();
    let mut p = deliver(&played, &(0..n).collect::<Vec<_>>());
    let (t, a) = (played.things[0], aspect_of(16));
    let writes: Vec<CommitId> = played.packs[played.base..].iter().map(|pk| osis_commit::CommitBlob::decode(&pk.bytes).unwrap()).filter(|b| !b.header.kind.is_compaction() && b.header.aspects.iter().any(|x| x.tid == t && x.ak == a)).map(|b| b.id()).collect();
    assert_eq!(writes.len(), 3, "{:?}", played.tally.show());
    let (mut cov, mut drops) = (crate::held::Coverage::default(), crate::held::Drops::default());
    assert_eq!(crate::held::compare(&mut p.engine, &hist, &mut cov, Some(&mut drops), Some(&played.walk)), None);
    for c in &writes[..2] {
        p.engine.drop_body(c, &t, &a).unwrap();
    }
    let d = crate::held::compare(&mut p.engine, &hist, &mut cov, Some(&mut drops), Some(&played.walk)).expect("the drops are flagged");
    assert!(d.contains("dropped as covered"), "{d}");
    assert_eq!(cov.differs.get("dropped a body in history"), Some(&2), "{:?}", cov.differs);
}

// The harness's covered-drop check also catches a node dropping a live body before its live
// bound (spec/history.md §3 Kept while live): a kept register write (kept 30 min after replaced,
// so live for good) and a plain one (no history, no bound), each under a snapshot covering it,
// both dropped by hand: the kept one is flagged, the plain one judged and spared. The snapshots
// arrive outside a delivery, so node-sync's
// covered drops (`drop_covered`) do not run first.
#[test]
fn harness_flags_a_live_drop_before_its_live_bound() {
    use Step::*;
    let h = vec![Typed { by: 0, t: 0, op: 16, k: 0, v: 1 }, Typed { by: 0, t: 0, op: 0, k: 0, v: 1 }, Advance { who: None, ms: 10 }, Compact { by: 0, t: 0, op: 16 }, Compact { by: 0, t: 0, op: 0 }];
    let played = play(0, &h);
    let hist = crate::held::History::new(&played.packs);
    let n = played.packs.len();
    assert!(played.packs[n - 2..].iter().all(|pk| osis_commit::CommitBlob::decode(&pk.bytes).unwrap().header.kind.is_compaction()));
    let mut p = deliver(&played, &(0..n - 2).collect::<Vec<_>>());
    for pk in &played.packs[n - 2..] {
        p.receive(&pk.bytes, pk.blobs.clone()).unwrap();
    }
    let t = played.things[0];
    let write = |a: &Ak| -> Vec<CommitId> { played.packs[played.base..].iter().map(|pk| osis_commit::CommitBlob::decode(&pk.bytes).unwrap()).filter(|b| !b.header.kind.is_compaction() && b.header.aspects.iter().any(|x| x.tid == t && x.ak == *a)).map(|b| b.id()).collect() };
    let (kept, plain) = (aspect_of(16), aspect_of(0));
    let (wk, wp) = (write(&kept), write(&plain));
    assert_eq!((wk.len(), wp.len()), (1, 1), "{:?}", played.tally.show());
    let (mut cov, mut drops) = (crate::held::Coverage::default(), crate::held::Drops::default());
    assert_eq!(crate::held::compare(&mut p.engine, &hist, &mut cov, Some(&mut drops), None), None);
    p.engine.drop_body(&wk[0], &t, &kept).unwrap();
    p.engine.drop_body(&wp[0], &t, &plain).unwrap();
    let d = crate::held::compare(&mut p.engine, &hist, &mut cov, Some(&mut drops), None).expect("the drop is flagged");
    assert!(d.contains("live") && d.contains(kept.as_str()), "{d}");
    assert_eq!(cov.differs.get("dropped a live body before its live bound"), Some(&1), "{:?}", cov.differs);
    assert_eq!(cov.reached.get("live drops judged"), Some(&2), "{:?}", cov.reached);
}

// spec/history.md §3 Kept while live: 0 writes G's plain register and compacts it. A node given
// both in turn holds the write, then drops it as covered (`drop_covered`, as after every ingest):
// held-model judges that drop of a live body (a plain register's has no live bound, so rightly
// dropped). Generated histories reach it only where an order's early clock leaves the write
// applied before its cover arrives.
#[test]
fn live_body_dropped_as_covered_is_judged() {
    use Step::*;
    let h = vec![Typed { by: 0, t: 0, op: 0, k: 0, v: 1 }, Advance { who: None, ms: 10 }, Compact { by: 0, t: 0, op: 0 }];
    let played = play(0, &h);
    let hist = crate::held::History::new(&played.packs);
    let n = played.packs.len();
    assert!(osis_commit::CommitBlob::decode(&played.packs[n - 1].bytes).unwrap().header.kind.is_compaction(), "{:?}", played.tally.show());
    let drops = std::cell::RefCell::new(crate::held::Drops::default());
    let (mut cov, mut differs) = (crate::held::Coverage::default(), Vec::new());
    deliver_with(&played, &(0..n).collect::<Vec<_>>(), None, None, Some(&drops), &mut |p| differs.extend(crate::held::compare(&mut p.engine, &hist, &mut cov, Some(&mut drops.borrow_mut()), None)));
    assert_eq!(differs, Vec::<String>::new());
    assert!(played.dropped.load(std::sync::atomic::Ordering::Relaxed) > 0, "the write dropped as covered");
    assert_eq!(cov.reached.get("live drops judged"), Some(&1), "{:?}", cov.reached);
}

// The harness's covered-drop check judges a drop of a body last seen out of scope by that body
// as read then (the model is fed it empty there, which reads as live): two kept register writes
// by 0 (kept 30 min after replaced), then a write by 1 that waits for 1's setup (out of the model,
// so the aspect is out of scope), then 1's setup and a snapshot arrive. Both of 0's writes are
// dropped by hand: the first, out of history, is judged and spared; the second, replaced by 1's
// just now, is in history and flagged.
#[test]
fn harness_judges_a_drop_of_a_body_seen_out_of_scope() {
    use Step::*;
    let w = |by, v| Typed { by, t: 0, op: 16, k: 0, v };
    let h = vec![w(0, 1), Advance { who: None, ms: 10 }, w(0, 2), Advance { who: None, ms: HOUR }, w(1, 3), Compact { by: 0, t: 0, op: 16 }];
    let played = play(0, &h);
    let hist = crate::held::History::new(&played.packs);
    let n = played.packs.len();
    let (t, a) = (played.things[0], aspect_of(16));
    let (first, second) = (played.packs[played.base].id, played.packs[played.base + 1].id);
    assert!(osis_commit::CommitBlob::decode(&played.packs[n - 1].bytes).unwrap().header.kind.is_compaction(), "{:?}", played.tally.show());
    let setup: Vec<usize> = (0..played.base).filter(|&i| played.authors[i] == 1).collect();
    assert!(!setup.is_empty());
    let mut p = deliver(&played, &(0..n - 1).filter(|i| !setup.contains(i)).collect::<Vec<_>>());
    assert!(!p.engine.pending().is_empty(), "1's write waits");
    let (mut cov, mut drops) = (crate::held::Coverage::default(), crate::held::Drops::default());
    assert_eq!(crate::held::compare(&mut p.engine, &hist, &mut cov, Some(&mut drops), Some(&played.walk)), None);
    assert!(cov.skipped.contains_key("waits for a reason outside the model"), "{:?}", cov.skipped);
    for &i in setup.iter().chain([&(n - 1)]) {
        p.receive(&played.packs[i].bytes, played.packs[i].blobs.clone()).unwrap();
    }
    p.engine.settle_needs().unwrap();
    assert!(p.engine.pending().is_empty(), "{:?}", p.engine.pending());
    p.engine.drop_body(&first, &t, &a).unwrap();
    p.engine.drop_body(&second, &t, &a).unwrap();
    let d = crate::held::compare(&mut p.engine, &hist, &mut cov, Some(&mut drops), None).expect("the second drop is flagged");
    assert!(d.contains("dropped as covered"), "{d}");
    assert_eq!(cov.differs.get("dropped a body in history"), Some(&1), "{:?}", cov.differs);
    assert_eq!(cov.reached.get("covered drops judged"), Some(&2), "{:?}", cov.reached);
    assert_eq!(cov.reached.get("covered drops unjudged"), None, "{:?}", cov.reached);
}

// The coverage floor's removals are the generator's by construction: a new thing whose creation
// part is held away for good (`Cfg::away`) leaves its commits, a grant among them, waiting at
// every node holding them, which takes the role input out of held-model's scope in every held
// set; the history's `Removals`, held as a set of its own with the setup (`Played::own_sets`),
// is judged all the same.
#[test]
fn removals_judged_whatever_else_waits() {
    use Step::*;
    let h = vec![Removals { by: 1, other: 2, v: 5 }, NewTop { by: 0 }, SetGrant { by: 0, t: 2, holder: 1, role: Some(Role::Write) }];
    let seen = check(0, &h, Cfg { all_up_to: 0, random: 0, partial: 2, split: Twins::First(0), clock: 0, reopens: 0, away: true, ..ORDERS }).unwrap();
    assert!(seen.pending.contains_key("UnknownCreated"), "{:?}", seen.pending);
    for k in crate::held::REMOVALS {
        assert!(seen.model.reached.get(k).is_some_and(|n| *n > 0), "{k}: {:?}", seen.model.reached);
    }
}

// spec/history.md §10 Invalid: 0 lowers 1 to read, 2 (having seen it) grants 1 write again, 1
// writes G's register, then 0 lowers 2 and itself to read, so 1 alone compacts last. A node given 2's own admin grant
// after all of it drops 1's write and 1's compactions as invalid, and once they count
// reads "g" until it fetches them again; given the grant before the compactions it reads 1's
// value, as the node keeping every body does. So a settled history delivers its compactions last.
#[test]
fn compaction_dropped_while_invalid_repairs_nothing() {
    use Step::*;
    let h = settled(vec![
        Lower { by: 0, t: 0, holder: 1, at: 9, to_read: true },
        Sync { from: 0, to: 2 },
        SetGrant { by: 2, t: 0, holder: 1, role: Some(Role::Write) },
        Write { by: 1, t: 0, op: 0, k: 0, v: 1 },
        Sync { from: 1, to: 0 },
        Sync { from: 2, to: 0 },
        Lower { by: 0, t: 0, holder: 2, at: 9, to_read: true },
        Lower { by: 0, t: 0, holder: 0, at: 9, to_read: true },
    ]);
    let played = settling(play(0, &h), &h);
    let g = (format!("{:?}", played.things[0]), "t:reg.0".to_string());
    assert!(played.settled_last.contains(&g), "1 compacts last: {:?}", played.tally);
    let n = played.packs.len();
    let o = oracle(&played, &(0..n).collect::<Vec<_>>());
    let grant = setup_grant(&played, 2);
    let without = || (0..n).filter(move |&i| i != grant);
    let read = |order: Vec<usize>| shown(&mut deliver(&played, &order), &played.things)[&g].clone();
    assert_eq!(read(without().chain([grant]).collect()), "Ok(Some(Str(\"g\")))", "1's write and compactions dropped while invalid");
    let f = played.settle_from.unwrap();
    let first = without().take_while(|&i| i < f).chain([grant]).chain(without().skip_while(|&i| i < f));
    assert_eq!(read(first.collect()), o.now[&g]);
    assert_ne!(o.now[&g], "Ok(Some(Str(\"g\")))");
}

// spec/commits.md §4 Acts on a verdict, spec/history.md §10 Invalid: 0 lowers 2 to read on G and grants it write again;
// 2 makes thing T with admin G (its strong in G's `holds.0`) and writes T's `t:docs.0`. A node given
// all but the re-grant judges the strong on the lowering, ordered before it: invalid, dropped.
// Valid once the re-grant arrives, it is missing, so T is in no node closure there and nothing on
// T applies, until a writer compacts G's `holds.0` (`settled` compacts holds before content): a
// node given the compactions last reads T as the node keeping every body does.
#[test]
fn strong_dropped_while_invalid_comes_back_by_a_holds_compaction() {
    use Step::*;
    let h = settled(vec![SetGrant { by: 0, t: 0, holder: 2, role: Some(Role::Read) }, SetGrant { by: 0, t: 0, holder: 2, role: Some(Role::Write) }, New { by: 2, admin: 0, write: false }, Typed { by: 2, t: 1, op: 26, k: 2, v: 4 }]);
    let played = settling(play(0, &h), &h);
    let docs = (format!("{:?}", played.things[1]), "t:docs.0".to_string());
    assert!(played.settled_last.contains(&docs), "every writer compacts T's docs last: {:?}", played.tally);
    let n = played.packs.len();
    let o = oracle(&played, &(0..n).collect::<Vec<_>>());
    assert_eq!(o.now[&docs], "Ok(Some(Map({Str(\"k2\"): Str(\"v4\")})))");
    let f = played.settle_from.unwrap();
    let aspects = |i: usize| osis_commit::CommitBlob::decode_stored(&played.packs[i].bytes).map(|b| b.header.aspects.iter().map(|a| (a.tid, a.ak.as_str().to_string())).collect::<Vec<_>>()).unwrap_or_default();
    let making = (played.base..f).find(|&i| aspects(i).iter().any(|a| a.1 == "holds.0")).unwrap();
    let regrant = (played.base..f).filter(|&i| played.authors[i] == 0 && aspects(i).contains(&(played.things[0], "roles.0".to_string()))).nth(1).unwrap();
    let ahead: Vec<usize> = (0..f).filter(|&i| i != regrant).chain([regrant]).collect();
    let read = |p: &mut Peer| shown(p, &played.things).get(&docs).cloned().unwrap_or(NOTHING);
    let mut p = deliver(&played, &ahead);
    assert!(p.engine.commit_parts_missing().into_iter().any(|(c, m)| c == played.packs[making].id && !m.is_empty()), "the strong is dropped while invalid and missing");
    assert_eq!(read(&mut p), NOTHING, "T is in no node closure");
    assert_eq!(read(&mut deliver(&played, &ahead.into_iter().chain(f..n).collect::<Vec<_>>())), o.now[&docs]);
}

// spec/commits.md §4 Unjudgeable: 2 makes thing T with admin G (its strong in G's `holds.0`) and
// writes T's `t:docs.0`; then 0 lowers 2 to write on G. A node given that lowering, then the
// commit making T, before 2's admin grant on G: the lowering, ordered after the strong, is no
// evidence for it, so the strong waits for the grant, never judged on the lowering alone nor
// dropped, and that node reads T as the node keeping every body does, before the compactions too.
#[test]
fn a_strong_after_a_lowering_waits_for_its_grant() {
    use Step::*;
    let h = settled(vec![New { by: 2, admin: 0, write: false }, Typed { by: 2, t: 1, op: 26, k: 2, v: 4 }, SetGrant { by: 0, t: 0, holder: 2, role: Some(Role::Write) }]);
    let played = settling(play(0, &h), &h);
    let docs = (format!("{:?}", played.things[1]), "t:docs.0".to_string());
    assert!(played.settled_last.contains(&docs), "every writer compacts T's docs last: {:?}", played.tally);
    let n = played.packs.len();
    let o = oracle(&played, &(0..n).collect::<Vec<_>>());
    assert_eq!(o.now[&docs], "Ok(Some(Map({Str(\"k2\"): Str(\"v4\")})))");
    let (grant, f) = (setup_grant(&played, 2), played.settle_from.unwrap());
    let aspects = |i: usize| osis_commit::CommitBlob::decode_stored(&played.packs[i].bytes).map(|b| b.header.aspects.iter().map(|a| (a.tid, a.ak.as_str().to_string())).collect::<Vec<_>>()).unwrap_or_default();
    let making = (played.base..f).find(|&i| aspects(i).iter().any(|a| a.1 == "holds.0")).unwrap();
    let lower = (played.base..f).rfind(|&i| played.authors[i] == 0 && aspects(i).contains(&(played.things[0], "roles.0".to_string()))).unwrap();
    let ahead: Vec<usize> = (0..played.base).filter(|&i| i != grant).chain([lower]).chain((played.base..f).filter(|&i| i != lower)).chain([grant]).collect();
    let read = |p: &mut Peer| shown(p, &played.things).get(&docs).cloned().unwrap_or(NOTHING);
    let mut p = deliver(&played, &ahead);
    assert!(!p.engine.commit_parts_missing().into_iter().any(|(c, m)| c == played.packs[making].id && !m.is_empty()), "the strong is never dropped");
    assert_eq!(read(&mut p), o.now[&docs]);
    assert_eq!(read(&mut deliver(&played, &ahead.into_iter().chain(f..n).collect::<Vec<_>>())), o.now[&docs]);
}

// spec/keys.md §15 Lost access, No secret taken back: 0 makes T with admin G, takes admin there
// and removes G's record grant, grants G read (T is given random epochs, its secrets boxed to G), writes T's
// `t:docs.0`, then removes G. A reader of G given that as made takes T's read secrets with the
// grant and keeps them past the removal until a pass begun after the loss ends (When it learns
// it); one given T's creation last applies the rest at once, where its roles give no secret, and
// never takes them. So a pass end runs the lost-access drop (`pass_end`): then both read T as
// the node holding every commit does, as absent.
#[test]
fn secrets_of_a_removed_grant_drop_at_the_pass_end() {
    use Step::*;
    let h = vec![
        New { by: 0, admin: 0, write: false },
        SetGrant { by: 0, t: 1, holder: 0, role: Some(Role::Admin) },
        RemoveFlow { by: 0, t: 1, holder: 3, lower: false },
        GrantFlow { by: 0, t: 1, holder: 3, role: Role::Read },
        Typed { by: 0, t: 1, op: 26, k: 2, v: 1 },
        RemoveFlow { by: 0, t: 1, holder: 3, lower: false },
    ];
    let played = play(0, &h);
    assert!(played.tally.refused.is_empty(), "{:?}", played.tally.refused);
    let (n, base) = (played.packs.len(), played.base);
    let docs = (format!("{:?}", played.things[1]), "t:docs.0".to_string());
    let read = |p: &mut Peer| shown(p, &played.things).get(&docs).cloned().unwrap_or(NOTHING);
    let o = oracle(&played, &(0..n).collect::<Vec<_>>());
    assert_eq!(o.now.get(&docs).cloned().unwrap_or(NOTHING), NOTHING);
    let mut read_t = false;
    let mut p = deliver_with(&played, &(0..n).collect::<Vec<_>>(), None, None, None, &mut |p| read_t |= read(p) != NOTHING);
    assert!(read_t, "as made, the grant's secrets read T");
    assert_eq!(read(&mut p), NOTHING);
    let creation_last: Vec<usize> = (0..base).chain(base + 1..n).chain([base]).collect();
    assert_eq!(read(&mut deliver(&played, &creation_last)), NOTHING);
}

// spec/commits.md §4 (Unjudgeable): a node whose clock is behind gets a write on a new thing
// first (thrown out: the thing's record is unknown), then the thing's creation (pending: its
// `ts` past `MAX_DRIFT` ahead). When the clock catches up the creation applies, its record
// arrives, and the write is fetched again: the node reads what the node given both on time does.
#[test]
fn record_from_drift_parked_creation_wakes_thrown_out_write() {
    use Step::*;
    let played = play(0, &[NewTop { by: 0 }, Write { by: 0, t: 1, op: 0, k: 0, v: 1 }]);
    let (creation, write) = (&played.packs[played.base], &played.packs[played.base + 1]);
    let ts = osis_commit::CommitBlob::decode_stored(&creation.bytes).unwrap().header.ts.wall_ms().0;
    let mut p = fresh(&played);
    p.clock.set(Time(ts - osis_base::format::MAX_DRIFT_MS - 1));
    for pk in &played.packs[..played.base] {
        p.receive(&pk.bytes, pk.blobs.clone()).unwrap();
    }
    assert!(matches!(p.receive(&write.bytes, write.blobs.clone()).unwrap(), osis_engine::Ingested::Pending(_, osis_engine::Reason::MissingChain(_) | osis_engine::Reason::UnknownCreated(_))));
    assert!(matches!(p.receive(&creation.bytes, creation.blobs.clone()).unwrap(), osis_engine::Ingested::Pending(..)));
    p.clock.set(played.now);
    p.tick().unwrap();
    p.engine.settle_needs().unwrap();
    let all: Vec<usize> = (0..played.packs.len()).collect();
    assert_eq!(shown(&mut p, &played.things), shown(&mut deliver(&played, &all), &played.things));
}

/// `h` played, then a node whose clock is just past `MAX_DRIFT` behind the history's `ts`es given
/// `first`, then `then` (both waiting for their `ts`, or `then` only once the clock caught up when
/// `late`); its clock catches up: it shows what the node given everything on time does.
fn caught_up(h: &[Step], first: usize, then: usize, late: bool) {
    let played = play(0, h);
    let (a, b) = (&played.packs[played.base + first], &played.packs[played.base + then]);
    let ts = |pk: &Package| osis_commit::CommitBlob::decode_stored(&pk.bytes).unwrap().header.ts.wall_ms().0;
    let mut p = fresh(&played);
    for pk in &played.packs[..played.base] {
        p.receive(&pk.bytes, pk.blobs.clone()).unwrap();
    }
    p.clock.set(Time(ts(a).min(ts(b)) - osis_base::format::MAX_DRIFT_MS - 1));
    assert!(matches!(p.receive(&a.bytes, a.blobs.clone()).unwrap(), osis_engine::Ingested::Pending(..)), "a part thrown out, the rest waits for its `ts`");
    if !late {
        assert!(matches!(p.receive(&b.bytes, b.blobs.clone()).unwrap(), osis_engine::Ingested::Pending(..)));
    }
    p.clock.set(played.now);
    p.tick().unwrap();
    if late {
        p.receive(&b.bytes, b.blobs.clone()).unwrap();
    }
    p.engine.settle_needs().unwrap();
    let all: Vec<usize> = (0..played.packs.len()).collect();
    assert_eq!(shown(&mut p, &played.things), shown(&mut deliver(&played, &all), &played.things));
}

// spec/commits.md §4 (Unjudgeable): a content commit on G and a new thing, its `ts` ahead, comes
// before the thing's creation (also ahead): its part on the thing is thrown out and the rest waits.
// When the clock catches up the creation applies first (by `ts`) and the commit after it in the same
// pass, the record already held: the thrown-out part is fetched again all the same.
#[test]
fn record_held_when_a_waiting_commit_applies_fetches_its_thrown_out_part() {
    use Step::*;
    caught_up(&[NewTop { by: 0 }, Two { by: 0, a: 0, b: 1, v: 3 }], 1, 0, false);
}

// spec/commits.md §4 (Unjudgeable): as above for a role commit (grants on G and a new thing), which
// a pass applies before the creation: its part on the thing waits as a slot, and the creation's
// record wakes it.
#[test]
fn record_after_a_waiting_role_commit_applies_fetches_its_thrown_out_part() {
    use Step::*;
    caught_up(&[NewTop { by: 0 }, TwoGrants { by: 0, a: 0, b: 1, holder: 1, role: Role::Write }], 1, 0, false);
}

// The order harness's parts-away node (`covered_away`) leaves out what the keep-everything node's
// snapshots cover, judged on the walk's side of the admin dispute the history makes, as every node
// checked is (`disputes::walk_sides`): on its default side a snapshot valid there covered a write
// that the walk's side reads, so the fresh node read the older value.
#[test]
fn covered_away_judged_on_the_walks_side() {
    use Step::*;
    let h = vec![Mixed { by: 0, t: 0, op: 17, k: 0, v: 8 }, Mixed { by: 2, t: 0, op: 18, k: 2, v: 1 }, Aim(Box::new(Compact { by: 2, t: 0, op: 24 })), Aim(Box::new(RemoveFlow { by: 1, t: 1, holder: 0, lower: false })), Aim(Box::new(Setting { by: 2, t: 0, op: 18, rule: 3 })), Aim(Box::new(SetGrant { by: 0, t: 7, holder: 2, role: Some(Role::Read) })), Aim(Box::new(Nested { by: 0, other: 1, t: 1, k: 2, text: true, compact: true, also: true })), RecordOnly { by: 2, admin: None }];
    check(0, &h, Cfg { away: true, ..NAMED }).unwrap();
}

// spec/crdt.md §4.7 (gone writes), spec/commits.md §4 Unjudgeable: 0
// makes a thing reading "n", then writes G and the thing's register in one commit expiring in a
// second. A node given that commit past its expiry before the thing's record throws the thing's
// part out, and once the record comes the part counts as never received; a node given the record
// first holds the part until it expires. Both read "n".
#[test]
fn expired_part_given_before_its_record_reads_what_came_before() {
    use Step::*;
    let h = vec![New { by: 0, admin: 0, write: true }, Forged { by: 0, a: 1, b: 0, how: 1, op: 27, k: 2, v: 4 }, Advance { who: None, ms: 2_000 }];
    let played = play(0, &h);
    let n = played.packs.len();
    let read = |order: Vec<usize>| {
        let mut p = deliver(&played, &order);
        fetch_missing(&mut p, &played, &order);
        shown(&mut p, &played.things)
    };
    let k = (format!("{:?}", played.things[1]), "t:reg.0".to_string());
    assert_eq!(read((0..n).collect())[&k], "Ok(Some(Str(\"n\")))");
    assert_eq!(read((0..n).rev().collect())[&k], "Ok(Some(Str(\"n\")))");
    check(0, &h, NAMED).unwrap();
}

// spec/crdt.md §4.7, spec/history.md §8 Purge: a purged write has no effect on the read at any
// node, whether or not it held the body. 0 writes m4 and 1 m8 on G's register; 0 lowers 1
// backdated and grants it write again, so m8 is valid; 2, holding none of it, purges 1's deltas
// there. Given it in that order a node drops m8 as invalid, counts it missing once valid, and holds
// it missing when purged; given m8 last, valid under the purge, it holds m8 and removes its
// writes. Both read m4, the value m8 replaced.
#[test]
fn a_purged_write_reads_as_never_held_whatever_reaches_first() {
    use Step::*;
    let h = vec![Message { by: 0, t: 0, v: 4 }, Advance { who: None, ms: 1000 }, Message { by: 1, t: 0, v: 8 }, Advance { who: None, ms: 1000 }, Lower { by: 0, t: 0, holder: 1, at: 0, to_read: false }, SetGrant { by: 0, t: 0, holder: 1, role: Some(Role::Write) }, Advance { who: None, ms: 1000 }, PurgeAuthor { by: 2, t: 0, of: 1 }];
    let played = play(0, &h);
    let n = played.packs.len();
    // the last four packs: m8, the lowering, the re-grant, the purge
    let whole: Vec<usize> = (0..n).collect();
    let late: Vec<usize> = (0..n - 4).chain([n - 3, n - 2, n - 1, n - 4]).collect();
    let k = (format!("{:?}", played.things[0]), msg().as_str().to_string());
    let reads = |order: &[usize]| {
        let mut p = deliver(&played, order);
        fetch_missing(&mut p, &played, &whole);
        shown(&mut p, &played.things)[&k].clone()
    };
    assert_eq!(reads(&whole), "Ok(Some(Str(\"m4\")))", "m8 missing when purged");
    assert_eq!(reads(&late), "Ok(Some(Str(\"m4\")))", "m8 held, then removed");
    order_checks(&played, &whole).unwrap();
    order_checks(&played, &late).unwrap();
}

// spec/history.md §3 The setting (a body leaves history no earlier than replaced) and Bodies and
// deaths (a write of a delta invalid here supersedes nothing): 0's setting keeps G's register 30
// min after replaced and writes it; 2, unaware 0 removed it before all its writes, keeps no
// history, replaces the register and compacts; 0 replaces it again hours later. Given the removal last,
// 2's writes and setting turn invalid in one step: 0's first write is replaced only by 0's later
// write, and the new timeline walks its row only once the transaction has dated it so (the
// leaving debug check fails on a row left early).
#[test]
fn a_superseder_turning_invalid_dates_its_victim_before_the_timeline_walks() {
    use Step::*;
    let h = vec![
        Setting { by: 0, t: 0, op: 16, rule: 3 },
        Sync { from: 0, to: 2 },
        Lower { by: 0, t: 0, holder: 2, at: 0, to_read: false },
        Setting { by: 2, t: 0, op: 16, rule: 2 },
        Write { by: 2, t: 0, op: 0, k: 0, v: 1 },
        Compact { by: 2, t: 0, op: 0 },
        Advance { who: None, ms: 2 * HOUR },
        Write { by: 0, t: 0, op: 0, k: 0, v: 2 },
    ];
    let played = play(0, &h);
    let n = played.packs.len();
    // the removal, not the rotation 0's later write makes first
    let role = |i: &usize| osis_commit::CommitBlob::decode(&played.packs[*i].bytes).is_ok_and(|b| b.header.kind.is_role() && b.header.aspects.iter().any(|a| a.ak.as_str() == "roles.0"));
    let lower: Vec<usize> = (played.base..n).filter(role).collect();
    assert_eq!(lower.len(), 1, "{:?}", played.tally.show());
    let order: Vec<usize> = (0..n).filter(|i| !lower.contains(i)).chain(lower.iter().copied()).collect();
    assert_eq!(order_checks(&played, &order), Ok(()));
}

// spec/history.md §3 The setting (an aspect turning dated has every held part dated): a purge-on-
// replace write to G's register, then a setting keeping every aspect's history whose commit also
// writes the register: at the node applying the setting the register turns dated in the same
// transaction its earlier body is replaced, and that body is dated (the rows debug check).
#[test]
fn a_register_turning_dated_beside_its_replacing_write_dates_its_bodies() {
    use Step::*;
    let a = |s| Aim(Box::new(s));
    let h = vec![a(PurgeSet { by: 0, t: 1, op: 11, v: 1, fits: false }), a(Setting { by: 2, t: 1, op: 22, rule: 3 })];
    check(2, &h, Cfg { random: 0, partial: 0, clock: 0, reopens: 0, model: false, ..ORDERS }).unwrap();
}

// spec/history.md §1 Bodies and deaths: 0's setting (beside a register write) and 1's
// purge-on-replace write, given with late parts: one transaction takes the setting's late part
// (dated at the end's first pass) and drops it under purge on replace before its last pass,
// which dates it again from what the first pass dated (the rows debug check).
#[test]
fn a_part_held_and_dropped_in_one_transaction_is_dated_out() {
    use Step::*;
    let h = vec![Setting { by: 0, t: 0, op: 30, rule: 3 }, PurgeSet { by: 1, t: 0, op: 30, v: 1, fits: false }, Aim(Box::new(Typed { by: 1, t: 1, op: 26, k: 1, v: 6 }))];
    check(301049014002, &h, Cfg { reopens: 0, random: 0, partial: 0, all_up_to: 0, clock: 0, ..ORDERS }).unwrap();
}

// spec/commits.md §4 (Unjudgeable): as above, the creation arriving only after the waiting commit
// applied without its part on the thing: the record wakes the part, fetched again from the copy the
// node kept of the commit (node-sync keeps its entry, `reopen_undropped`).
#[test]
fn record_after_a_waiting_commit_applied_fetches_its_thrown_out_part() {
    use Step::*;
    caught_up(&[NewTop { by: 0 }, Two { by: 0, a: 0, b: 1, v: 3 }], 1, 0, true);
    caught_up(&[NewTop { by: 0 }, TwoGrants { by: 0, a: 0, b: 1, holder: 1, role: Role::Write }], 1, 0, true);
}

// spec/history.md §8 Purge, Never received, spec/crdt.md §4.7: the keep-everything node judges 2's
// m8 invalid under 0's backdated lowering of 2 and drops it; walking 2's side of the dispute (2
// removed 0) turns it valid and 2's purge of it standing at once, so it is missing when purged:
// never received, not fetched again. It reads 1's m4, as a node that held m8 and removed it does.
#[test]
fn purge_of_a_part_dropped_while_invalid_reads_alike() {
    use Step::*;
    let h = vec![Message { by: 1, t: 0, v: 4 }, Lower { by: 0, t: 0, holder: 2, at: 0, to_read: true }, RemoveFlow { by: 2, t: 0, holder: 0, lower: false }, Message { by: 2, t: 0, v: 8 }, PurgeNamed { by: 2, t: 0, of: 2, back: 0, v: 1 }];
    let played = play(0, &h);
    let whole: Vec<usize> = (0..played.packs.len()).collect();
    order_checks(&played, &whole).unwrap();
    order_checks(&played, &whole.iter().rev().copied().collect::<Vec<_>>()).unwrap();
}

// spec/commits.md §4 Unjudgeable: 2 makes a record-only thing t2 and removes from it G's grant it
// never had, then makes u with admin t2; 0 (G's mint admin) forges one commit putting 2 write on t2
// and u. The removal, ordered before the forgery, is a held write on G's grant on t2: the forgery's
// part on t2 is judged there, invalid, and no write is held on the grant of its path to u, so that
// part waits; every node alike, as held-model says
// (`receive::a_removal_ordered_before_a_part_is_evidence`).
#[test]
fn a_removal_ordered_before_a_forgery_is_evidence_on_two_record_linked_things() {
    use Step::*;
    let a = |s| Aim(Box::new(s));
    let h = vec![RecordOnly { by: 0, admin: None }, RecordOnly { by: 2, admin: None }, a(RemoveFlow { by: 2, t: 2, holder: 3, lower: false }), Sync { from: 2, to: 0 }, a(New { by: 2, admin: 5, write: false }), Forged { by: 0, a: 6, b: 7, how: 2, op: 19, k: 1, v: 5 }];
    check(5019, &h, Cfg { model: true, ..NAMED }).unwrap();
}

// spec/validity.md §1.5: 0 grants G admin on its thing t and lowers its own record grant
// there to write, so 0 is t's admin through G alone; 2 then removes 0 from G with a frontier
// listing none of those writes. 0's class on t falls with it (t is reached from G by G's grant,
// not by a record chain), so the grant and the lowering go to D and t reads its record grant
// alone, as held-model (and roles-model's joint walk) judge it.
#[test]
fn a_removal_from_a_holder_audits_what_the_holders_grants_reach() {
    use Step::*;
    let a = |s| Aim(Box::new(s));
    let h = vec![RecordOnly { by: 0, admin: None }, GrantFlow { by: 0, t: 1, holder: 2, role: Role::Admin }, RemoveFlow { by: 0, t: 1, holder: 0, lower: false }, NewTop { by: 0 }, a(GrantFlow { by: 0, t: 3, holder: 3, role: Role::Admin }), a(RemoveFlow { by: 0, t: 3, holder: 0, lower: true }), a(NestedItem { by: 0, other: 1, t: 4, k: 1, compact: false, also: false }), Sync { from: 1, to: 2 }, a(RemoveFlow { by: 2, t: 5, holder: 0, lower: false }), RecordOnly { by: 1, admin: None }, Removals { by: 1, other: 0, v: 9 }];
    check(197373046315, &h, Cfg { model: true, ..NAMED }).unwrap();
}

// spec/history.md §1 Bodies and deaths: 2 types into a text, then undoes it twice: the first
// undo resets the text above the insert, the second deletes its element, whose record outlives the
// reset for that later flag. The insert's creation is pruned by the reset, so its body is replaced
// at the reset and, out of history hours later, a node drops it under a writer's snapshot; held-model
// agrees it is no live body.
#[test]
fn a_creation_pruned_under_a_later_delete_is_replaced() {
    use Step::*;
    let a = |s| Aim(Box::new(s));
    let h = vec![a(Typed { by: 2, t: 1, op: 11, k: 1, v: 0 }), a(Undo { by: 2, back: 1 }), a(Undo { by: 2, back: 1 }), Advance { who: None, ms: 5500918 }, a(Compact { by: 0, t: 0, op: 23 })];
    check(1117, &h, Cfg { model: true, clock: 2, away: true, ..NAMED }).unwrap();
}


// spec/sync-set.md §3 Release, spec/history.md §12 (What a held thing needs: what a node holds
// outside its node closure is a function of what it holds): admin 2 mints a thing with admin G,
// holding it from G's `holds.0` in the same commit; admin 0 removes 2 with no frontier, so that
// write is invalid. A node given the creation first holds the thing for a while, one given the
// removal first never does: once the pass ends, each has released what left its node closure,
// so both read alike (the thing not held). Fails when a pass's end keeps what left the node
// closure (the harness's nodes then read as their arrival order went).
#[test]
fn a_thing_held_for_a_while_reads_as_one_never_held_once_the_pass_ends() {
    use Step::*;
    let h = vec![New { by: 2, admin: 0, write: true }, SetGrant { by: 0, t: 0, holder: 2, role: None }];
    check(0, &h, NAMED).unwrap();
}



// spec/crdt.md §4.8: a delete arriving after a later delete of a range (the undo of an insert)
// splits that range record; the join supersedes no write of the range's other element, which a
// death read at the join's reach before and after (`Fragment::reach_after`) must not count as dead
// (a death with no superseder is `Corrupt`, refusing the commit at that node for good). Reversed:
// the undo, then the delete of "v" and "v", then the inserts.
#[test]
fn a_delete_splitting_a_held_range_delete_kills_nothing_of_its_other_elements() {
    use Step::*;
    let h = vec![Typed { by: 0, t: 0, op: 10, k: 0, v: 0 }, Typed { by: 0, t: 0, op: 10, k: 0, v: 1 }, Typed { by: 0, t: 0, op: 11, k: 0, v: 0 }, Undo { by: 0, back: 1 }];
    check(0, &h, NAMED).unwrap();
}




// spec/wire.md §4 Split (a reader opens an entry with a key a part carries, else with the roles
// secrets up the thing's record chain), notes/principles.md (a fresh load and the live node agree):
// 1 writes two things in one split commit; a node given it with one thing's parts alone opens the
// other's entry up that thing's record chain, then releases that thing with its record. Its entry
// opens nowhere then, so its path waits, live as after a reload.
#[test]
fn a_path_opened_up_a_released_things_record_chain_waits() {
    use Step::*;
    let h = vec![Aim(Box::new(SetGrant { by: 0, t: 6, holder: 2, role: None })), Aim(Box::new(RecordOnly { by: 2, admin: Some(0) })), Aim(Box::new(New { by: 0, admin: 1, write: false })), Forged { by: 1, a: 1, b: 2, how: 1, op: 28, k: 2, v: 5 }, Sync { from: 1, to: 0 }];
    check(0, &h, Cfg { away: true, ..NAMED }).unwrap();
}

// spec/history.md §8 (Falling): one lacking a write no longer gone
// counts as never received for fetching. 0 writes a setting with "beside" on the register and compacts
// it; 2 purges the register's every delta, and 0 lowers 2, so the purge falls. A node that took
// the purge holds 0's snapshot stripped of "beside" and the setting's write dropped under it; the
// sync exchange fetches the snapshot again and it reads "beside". Failed while the harness's
// exchange fetched missing parts alone.
#[test]
fn a_leftover_short_of_a_fallen_purge_is_fetched_in_the_exchange() {
    use Step::*;
    let h = vec![Setting { by: 0, t: 0, op: 16, rule: 3 }, Setting { by: 2, t: 0, op: 16, rule: 2 }, Aim(Box::new(Purge { by: 2, t: 1, of: 1, back: 3, v: 7 })), Aim(Box::new(Lower { by: 0, t: 0, holder: 2, at: 2, to_read: false }))];
    // the case is a partial held set's (a node that took the purge): six of them (`held_sets`)
    check(0, &h, Cfg { model: true, partial: 6, ..NAMED }).unwrap();
}

// spec/commits.md §4 Unjudgeable (a commit whose every held part is unjudgeable pends): 2 makes a
// thing independent (its `sync.0` records a step) and grants itself write on it along G, listing
// that step's delete key; 1 removes 2 from G backdated before the `sync.0` write, so that write is
// invalid, no valid write places the step, and every part of the grant is unjudgeable. A node
// given the grant before the removal applies it, then must pend it again, as one given the
// removal first does.
#[test]
fn a_commit_pends_again_when_its_every_part_turns_unjudgeable() {
    use Step::*;
    let h = vec![Lower { by: 0, t: 0, holder: 1, at: 0, to_read: false }, Aim(Box::new(Typed { by: 0, t: 1, op: 26, k: 0, v: 2 })), Mixed { by: 1, t: 0, op: 18, k: 2, v: 9 }, Aim(Box::new(Lower { by: 0, t: 5, holder: 2, at: 1, to_read: false })), Aim(Box::new(RemoveFlow { by: 0, t: 7, holder: 1, lower: false })), Aim(Box::new(GrantFlow { by: 1, t: 6, holder: 2, role: Role::Admin })), Aim(Box::new(New { by: 0, admin: 0, write: true })), Forged { by: 2, a: 7, b: 7, how: 0, op: 25, k: 1, v: 1 }, Aim(Box::new(GrantFlow { by: 2, t: 7, holder: 2, role: Role::Write }))];
    check(0, &h, Cfg { model: true, addenda: true, ..NAMED }).unwrap();
}

// spec/commits.md §4 Unjudgeable (a node's own applied commit does not pend): the history of
// `a_commit_pends_again_when_its_every_part_turns_unjudgeable` at 2, the grant's
// author, given every commit: the grant every other node pends stays held there, its parts
// invalid, as an own invalid part is kept (spec/history.md §10 Invalid).
#[test]
fn an_own_commit_turning_unjudgeable_stays_at_its_node() {
    use Step::*;
    let h = vec![Lower { by: 0, t: 0, holder: 1, at: 0, to_read: false }, Aim(Box::new(Typed { by: 0, t: 1, op: 26, k: 0, v: 2 })), Mixed { by: 1, t: 0, op: 18, k: 2, v: 9 }, Aim(Box::new(Lower { by: 0, t: 5, holder: 2, at: 1, to_read: false })), Aim(Box::new(RemoveFlow { by: 0, t: 7, holder: 1, lower: false })), Aim(Box::new(GrantFlow { by: 1, t: 6, holder: 2, role: Role::Admin })), Aim(Box::new(New { by: 0, admin: 0, write: true })), Forged { by: 2, a: 7, b: 7, how: 0, op: 25, k: 1, v: 1 }, Aim(Box::new(GrantFlow { by: 2, t: 7, holder: 2, role: Role::Write }))];
    let played = play_with(0, &h, true);
    let (i, pk) = played.packs.iter().enumerate().rev().find(|(i, pk)| played.authors[*i] == 2 && osis_commit::CommitBlob::decode(&pk.bytes).is_ok_and(|b| b.header.aspects.iter().any(|a| a.ak.as_str() == "roles.0"))).expect("2's grant");
    let id = pk.id;
    // a fresh node given every commit pends it
    let mut fresh = played.reader.lock().unwrap().copy().unwrap();
    for pk in &played.packs {
        let _ = fresh.receive(&pk.bytes, pk.blobs.clone());
    }
    assert!(fresh.engine.header(&id).is_none() && fresh.engine.pending().iter().any(|(c, _)| *c == id), "#{i} pends at a fresh node");
    let mut w = played.writers.lock().unwrap();
    let p = &mut w[2];
    for pk in &played.packs {
        let _ = p.receive(&pk.bytes, pk.blobs.clone());
    }
    let n = p.engine.header(&id).expect("held at its author").aspects.len();
    assert!(!p.engine.pending().iter().any(|(c, _)| *c == id), "#{i} does not pend at its author");
    assert!((0..n).all(|ai| p.engine.part_valid(&id, ai) != Some(true)), "#{i}: no part valid at its author");
}

// spec/commits.md §4 Apply (a write is taken in only with the epoch it names), spec/history.md §5:
// node 1 writes t0, is removed and granted write again, then writes rotating t0 first, so its
// parts name an epoch that waits at a node lacking what that epoch's keyset names. A node that
// joined such a part (or 2's snapshot carrying it) before the rotation came makes it wait once
// the rotation does (failed: it stayed joined, `shows other than the node keeping every body`),
// and a covered drop of a slot whose late copy waits looks at that copy again (failed: `applied
// by a full scan, missed by the wakes`).
#[test]
fn parts_wait_with_their_epoch_whatever_came_first() {
    use Step::*;
    let h = vec![Write { by: 1, t: 0, op: 0, k: 0, v: 0 }, Sync { from: 1, to: 2 }, Advance { who: None, ms: 1000 }, Lower { by: 0, t: 0, holder: 1, at: 0, to_read: false }, Sync { from: 0, to: 2 }, SetGrant { by: 2, t: 0, holder: 1, role: Some(Role::Write) }, Aim(Box::new(Typed { by: 1, t: 1, op: 35, k: 1, v: 6 })), Aim(Box::new(GrantFlow { by: 1, t: 3, holder: 0, role: Role::Admin })), Aim(Box::new(Nested { by: 1, other: 2, t: 0, k: 1, text: true, compact: true, also: false })), Aim(Box::new(Typed { by: 1, t: 7, op: 8, k: 2, v: 4 }))];
    check(158330171871, &h, Cfg { all_up_to: 4, every_held: false, random: 6, partial: 6, split: Twins::First(2), clock: 2, reopens: 2, withhold: true, every_seed: false, settled: false, model: true, addenda: true, away: false }).unwrap();
}

// spec/commits.md §4 Pending (a part waits under its applied commit): 2's forged commit has a part
// waiting for its write epoch when its slot is dropped as invalid. The stored copy then brings
// nothing for that slot and is looked at again (failed: `applied by a full scan, missed by the
// wakes`: only a covered drop woke it).
#[test]
fn a_slot_going_under_a_waiting_copy_wakes_it() {
    use Step::*;
    let a = |s| Aim(Box::new(s));
    let h = vec![a(Message { by: 2, t: 2, v: 3 }), a(Nested { by: 1, other: 2, t: 0, k: 0, text: false, compact: true, also: true }), a(Typed { by: 0, t: 1, op: 14, k: 1, v: 2 }), a(Nested { by: 1, other: 2, t: 5, k: 1, text: true, compact: true, also: false }), a(Lower { by: 2, t: 0, holder: 1, at: 2, to_read: false }), a(Lower { by: 2, t: 7, holder: 2, at: 2, to_read: true }), Forged { by: 2, a: 2, b: 0, how: 1, op: 6, k: 0, v: 1 }];
    check(2388029967, &h, Cfg { all_up_to: 4, every_held: false, random: 6, partial: 6, split: Twins::First(2), clock: 2, reopens: 2, withhold: true, every_seed: false, settled: false, model: true, addenda: true, away: false }).unwrap();
}

// spec/commits.md §4 Apply (a `created.0` part never waits for its epoch; Judged again):
// node 0 lowers 2 on t1 (rotating t1 to n3), mints Z under t1 (its parts name n3) and grants 2
// write on Z. Without the lowering, n3 waits, and with it the minting's content parts. Z's record
// is known and the grant applies whichever came first: the rotation, or the minting and grant
// (failed: Z's record followed the minting's epoch, so the grant pended in one order and, in the
// other, unwinding it faulted and set the rotation aside).
#[test]
fn a_record_waits_for_no_epoch() {
    use Step::*;
    let h = vec![Lower { by: 0, t: 1, holder: 2, at: 5, to_read: false }, New { by: 0, admin: 4, write: true }, SetGrant { by: 0, t: 3, holder: 2, role: Some(Role::Write) }];
    let played = play(0, &h);
    let b = played.base;
    let kind = |i: usize| osis_commit::CommitBlob::decode_stored(&played.packs[i].bytes).unwrap().header;
    assert_eq!(played.packs.len(), b + 4, "the lowering, its rotation, the minting, the grant");
    assert!(kind(b + 1).aspects.iter().any(|a| a.ak.as_str() == "keys.0") && kind(b + 2).aspects.iter().any(|a| a.ak.as_str() == "created.0"));
    let (rotation, minting, grant) = (b + 1, b + 2, b + 3);
    for order in [[rotation, minting, grant], [grant, minting, rotation], [minting, rotation, grant]] {
        let p = deliver(&played, &(0..b).chain(order).collect::<Vec<_>>());
        let pending: Vec<(CommitId, osis_engine::Reason)> = p.engine.pending();
        assert!(matches!(pending.as_slice(), [(c, osis_engine::Reason::Epoch(..))] if *c == played.packs[minting].id), "{order:?}: only the minting's content waits, for n3: {pending:?}");
        assert!(p.engine.header(&played.packs[grant].id).is_some(), "{order:?}: the grant on Z applies");
    }
}

// spec/commits.md §4 Judged alone, Apply (order independence): node 0 lowers 2 on t1 (rotating t1
// to n3), writes on t1, then a commit whose one part, naming n3, does not decode. Without the
// lowering n3 waits. Whether the rotation came first (the part waits for n3) or last (judged at
// once), the commit is refused as bad input: its header applies in neither order (failed: given
// the rotation first, the header applied and the bad part pended for n3).
#[test]
fn a_bad_part_is_bad_while_its_epoch_waits() {
    use Step::*;
    let h = vec![Lower { by: 0, t: 1, holder: 2, at: 5, to_read: false }, Write { by: 0, t: 1, op: 0, k: 0, v: 0 }, BadPart { by: 0, a: 1, b: 1, how: 0 }];
    let played = play(0, &h);
    let b = played.base;
    assert_eq!(played.packs.len(), b + 4, "the lowering, its rotation, a write, the bad commit");
    let (rotation, bad) = (b + 1, b + 3);
    let header = |i: usize| osis_commit::CommitBlob::decode(&played.packs[i].bytes).unwrap().header;
    assert!(header(rotation).aspects.iter().any(|a| a.ak.as_str() == "keys.0"));
    assert!(header(bad).aspects.iter().all(|a| a.ak.as_str() == "t:reg.0"), "one content part");
    // without the lowering n3 waits: the write pends for it in every order
    for order in [[rotation, b + 2, bad], [bad, b + 2, rotation], [b + 2, bad, rotation]] {
        let p = deliver(&played, &(0..b).chain(order).collect::<Vec<_>>());
        assert!(p.engine.header(&played.packs[bad].id).is_none(), "{order:?}: refused as bad input");
        let pending: Vec<CommitId> = p.engine.pending().into_iter().map(|x| x.0).collect();
        assert_eq!(pending, vec![played.packs[b + 2].id], "{order:?}: only the write waits");
    }
}

