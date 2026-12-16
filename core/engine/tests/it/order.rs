#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Arrival-order examples (spec/overview.md Determinism: what a node shows is a function of the
//! commits it holds, never of the order they came in). Each test plays a minimal history over
//! three writers (`Step`, `play`) and gives its commits to fresh nodes in named orders; `check`
//! gives them as made, reversed and as a first sync fetches them, and judges each node
//! (`node_checks`) against one holding the same commits and keeping every body. Every node takes
//! the walk's side in each fork it detected after every ingest (`forks::walk_sides`): a default
//! side is first received, so it may rightly differ by arrival order (spec/validity.md §1: alike
//! under the same trust set).

use crate::common;
use common::*;
use osis_base::{Ak, CommitId, Role, Tid, Value, Time};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_engine::Mutation;
use osis_engine::local_peer::{LocalPeer, Package, Peer};
use osis_engine::LoweringScope;
use osis_schema::{History, Codec, PurgeBy};
use std::collections::{BTreeMap, BTreeSet};

const HOUR: u64 = 3_600_000;

/// One step of a history. Thing indexes are taken modulo the things made so far (0 is G, owned
/// by peer 0), so any subsequence of a history is a history.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    /// A content write (`op` picks the aspect and shape) by `by` on thing `t`.
    Write { by: usize, t: usize, op: u8, k: u8, v: u8 },
    /// `holder`'s grant on `t` set to `role` (a grant, re-grant or lowering without frontier).
    SetGrant { by: usize, t: usize, holder: usize, role: Option<Role> },
    /// An explicit lowering (removal, or to read) with a frontier as of one of the holder's
    /// writes (`at`: 0 before all of them, backdated; the last: now).
    Lower { by: usize, t: usize, holder: usize, at: u8, to_read: bool },
    /// A compaction snapshot of one aspect (`op` as in `Write`).
    Compact { by: usize, t: usize, op: u8 },
    /// A compaction snapshot of `holds.0`: the strongs bringing things into the node closure,
    /// which no op writes.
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
    /// A write of `s{v}` to the signal `t:sig~0` (spec/history.md §7 Signals), kept as `t`'s base
    /// setting says.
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
    /// `Write` with the aspect's schema, its sequence offsets fitted to the writer's view
    /// (`fit`). `Write` is untyped: it cannot write sequences or counters and its puts hold a
    /// map encoding beside a field write's struct encoding (a `Slots` position).
    Typed { by: usize, t: usize, op: u8, k: u8, v: u8 },
    /// A commit past the writer's rules (`Engine::commit_hostile`), `how` % 4: a content write on
    /// `a` (for odd `v` acting for `b`); one on each of `a` and `b`; one role commit setting another
    /// peer's grant on both; `by` raising its own grant on `a`. The author is told of a thing it does
    /// not know first, so it may hold no path to it.
    Forged { by: usize, a: usize, b: usize, how: u8, op: u8, k: u8, v: u8 },
    /// A commit past the writer's rules with a part that hashes right and is bad by itself, `how` % 2:
    /// a content write on `a` and `b`, `b`'s part not decoding; a grant write on both, `b`'s not
    /// decoding.
    BadPart { by: usize, a: usize, b: usize, how: u8 },
    /// A new thing whose mint admin is peer `by` itself: no grant of G reaches it.
    NewTop { by: usize },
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
    /// `by` sets field 1 of entry `k` of `t:map.0` to `v`.
    TypedField { by: usize, t: usize, k: u8, v: u8 },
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

/// The aspect a purge of `commit` on `t` names: its message write if it has one on `t`, else
/// `t:reg.0` (a register write).
fn purged_ak(e: &osis_engine::Engine, commit: &CommitId, t: Tid) -> Ak {
    let on = |x: &Ak| e.header(commit).is_some_and(|h| h.aspects.iter().any(|a| a.tid == t && a.ak == *x));
    if on(&msg()) {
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
        let at = Time(e.wall().0 + ms);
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
    /// The node every node under test starts as: a reader of G holding it and its other things
    /// (`share_top`), given what its access to them needs (`setup`), so it keeps what it receives
    /// of them in any order.
    reader: std::sync::Arc<std::sync::Mutex<Peer>>,
    /// The grants on the things outside G (`share_top`), each with the holder it names: setup,
    /// never played.
    pub(crate) access: Vec<(Tid, Package)>,
    /// The locators a node under test follows (G and the things outside it), as told by their
    /// granters: in memory, so followed again on each fork (`fresh`).
    pub(crate) told: Vec<osis_blob::Locator>,
    /// `reader` once it took the setup's commits, as made: where deliveries starting with them start.
    after_setup: std::sync::Arc<std::sync::Mutex<Option<Peer>>>,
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
/// forked from one made once per process.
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
fn local_peer_off(n: usize, t: Time) -> LocalPeer {
    let mut lp = LocalPeer::new(n, 0, t).unwrap();
    for p in &mut lp.peers {
        p.engine.write_addenda(false);
    }
    lp
}

/// The peers `play` starts from, their tids and G: built once per process (`LocalPeer::cached`).
fn setup() -> (LocalPeer, (Vec<Tid>, Tid)) {
    let mut lp = local_peer_off(3, T0);
    lp.sync_all().unwrap();
    let ids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
    // G's holding strong on the node thing in a commit of its own (spec/sync-set.md §1)
    let mut m = Mutation::new();
    let g = m.create(lp.peers[0].engine.held_record(ids[0]).unwrap());
    m.set(g, &REG, &s("g")).unwrap();
    m.set(g, &osis_schema::core_types::RETENTION, &base_setting(lp.peers[0].engine.wall(), false)).unwrap();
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

/// A new thing's record (its epochs derived) at peer `by`, held by the node thing's strong in a commit of its
/// own (spec/sync-set.md §2 Minting a thing), so the commit making it is on it alone. That commit
/// is on the peer's node thing, which no other node reads: marked `seen`, never played.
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
/// Each peer's hold is on its node thing, which no other node reads: marked `seen`, never played;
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
    // the node under test first: its grant freezes the read epochs it is boxed at (spec/keys.md
    // §3 Freezing), which a write names, so it holds their freezing grant as a reader fetches it
    for (h, role) in [(reader, Role::Read)].into_iter().chain((0..3).filter(|j| *j != by).map(|j| (ids[j], if write == Some(j) { Role::Write } else { Role::Read }))) {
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

/// Plays `steps` on three peers: 0 is G's mint admin and gives 1 write and 2 admin on it. No
/// peer writes addenda (`local_peer_off`).
pub(crate) fn play(steps: &[Step]) -> Played {
    let (mut lp, (ids, g)) = LocalPeer::cached("order::play", setup);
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
        let nodes: BTreeSet<Tid> = lp.peers.iter().map(|p| p.engine.tid()).collect();
        for id in lp.peers[i].engine.commit_ids() {
            // a node thing's content stays at its node: no other reads it (spec/sync-set.md §1)
            let local = lp.peers[i].engine.header(&id).is_some_and(|h| h.aspects.iter().all(|a| nodes.contains(&a.tid) && !osis_schema::core_types::is_role_class(a.ak.as_str())));
            if seen.insert(id) && !local {
                let by = lp.peers[i].engine.header(&id).map(|h| h.author);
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
    // wall times of each peer's commits (frontier points)
    let mut marks: Vec<Vec<Time>> = vec![Vec::new(); 3];
    // each made thing's creating commit (`Forged` tells of it)
    let mut made_by: BTreeMap<Tid, (usize, CommitId)> = BTreeMap::new();
    // the blobs of `BadPart`, with what their authors' own copies dropped
    let mut forged: BTreeMap<CommitId, Vec<u8>> = BTreeMap::new();
    // every other commit made past the writer's rules: a peer may refuse it as bad input
    let mut unchecked: BTreeSet<CommitId> = BTreeSet::new();
    for st in steps {
        // typed twins play in the arm of the untyped step
        let (typed, st_) = match st.clone() {
            Step::Typed { by, t, op, k, v } => (true, Step::Write { by, t, op, k, v }),
            x => (matches!(x, Step::Nested { text: true, .. }), x),
        };
        let th = |t: usize| things[t % things.len()];
        let acted = match st_ {
            Step::Typed { .. } => unreachable!("twinned above"),
            Step::Write { by, t, op, k, v } => {
                let mut m = Mutation::new();
                write_op(&mut m, &mut lp.peers[by].engine, th(t), op, k, v, typed);
                if lp.peers[by].commit(m).unwrap().is_some() {
                    marks[by].push(lp.peers[by].engine.wall());
                }
                Some(by)
            }
            Step::SetGrant { by, t, holder, role } => {
                let m = grant_write(&lp.peers[by].engine, th(t), ids[holder], role.map(grant));
                lp.peers[by].commit(m).unwrap();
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
                    Some(i) => ms.get(i).copied().unwrap_or_else(|| lp.peers[by].engine.wall()),
                };
                let scope = LoweringScope { roles: BTreeMap::from([(ids[holder], BTreeSet::from([t]))]), content: BTreeMap::from([(ids[holder], below)]) };
                let f = lp.peers[by].engine.frontier(&scope, as_of).unwrap();
                let mut m = grant_write(&lp.peers[by].engine, t, ids[holder], to_read.then_some(grant(Role::Read)));
                m.frontier(osis_perm::Frontier::new(f.commits));
                // the histories reach every state a thing may be in, adminless included
                lp.peers[by].engine.leaving_adminless(|e| e.commit(m)).unwrap();
                Some(by)
            }
            Step::Compact { by, t, op } => {
                lp.peers[by].engine.snapshot(&th(t), &aspect_of(op)).unwrap();
                Some(by)
            }
            Step::CompactHolds { by, t } => {
                lp.peers[by].engine.snapshot(&th(t), &ak("holds.0")).unwrap();
                Some(by)
            }
            Step::New { by, admin: p, write } => {
                let admin = th(p);
                // only an actor is a mint admin (spec/permissions.md §1.3 Mint admin)
                if p > 0 {
                    lp.peers[by].engine.set_actor(&admin, true).unwrap();
                }
                let mut m = Mutation::new();
                // held from the node thing (in a commit of its own, never played), else
                // from its admin beside its creation
                let e = &lp.peers[by].engine;
                let t = if admin == e.tid() || !e.closure_holds(&admin) { m.create(held_record_of(&mut lp, by, admin, &mut seen)) } else { lp.peers[by].engine.new_thing(&mut m, admin) };
                if write {
                    m.set(t, &REG, &s("n")).unwrap();
                }
                let id = lp.peers[by].commit(m).unwrap().expect("a creation writes");
                lp.hold(t);
                things.push(t);
                mint_admin.insert(t, admin);
                made_by.insert(t, (by, id));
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
                let id = lp.peers[by].commit(m).unwrap().expect("a put");
                marks[by].push(lp.peers[by].engine.wall());
                if let Some(pk) = lp.package_carried(by, other, &id).unwrap() {
                    lp.deliver(other, &pk).unwrap();
                }
                lp.peers[other].clock.advance(1);
                let mut m = Mutation::new();
                op_on(&mut m, &mut lp.peers[other].engine, th(t), inner, content_op(inner, k, 7).1, typed);
                if lp.peers[other].commit(m).is_ok_and(|x| x.is_some()) {
                    marks[other].push(lp.peers[other].engine.wall());
                }
                if compact {
                    lp.peers[other].clock.advance(1);
                    let _ = lp.peers[other].engine.snapshot(&th(t), &a);
                }
                collect(&mut lp, by, &mut seen, &mut packs, &mut authors, &mut own);
                Some(other)
            }
            Step::Undo { by, back } => {
                let n = own[by].len();
                if let Some(id) = n.checked_sub(1 + back as usize).and_then(|i| own[by].get(i)).copied() {
                    lp.peers[by].engine.revert(&id).unwrap();
                }
                Some(by)
            }
            Step::Message { by, t, v } => {
                let mut m = Mutation::new();
                m.set(th(t), &msg(), &s(&format!("m{v}"))).unwrap();
                lp.peers[by].commit(m).unwrap();
                Some(by)
            }
            Step::Signal { by, t, v } => {
                let mut m = Mutation::new();
                m.set(th(t), &sig(), &s(&format!("s{v}"))).unwrap();
                lp.peers[by].commit(m).unwrap();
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
                            lp.peers[by].commit(m).unwrap();
                        }
                        None => panic!("{st:?}: no node binds the commit to a stamp"),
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
                        lp.peers[by].commit(m).unwrap();
                    }
                    None => panic!("{st:?}: no node binds the commit to a stamp"),
                }
                Some(by)
            }
            Step::PurgeAuthor { by, t, of } => {
                let (t, author) = (th(t), lp.peers[of].engine.tid());
                let mut m = Mutation::new();
                let now = lp.peers[by].engine.wall();
                m.set(t, &osis_schema::core_types::PURGE, &now).unwrap();
                let item = osis_commit::PurgeItem::Author { tid: t, ak: msg(), author };
                m.purge(item);
                lp.peers[by].commit(m).unwrap();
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
                            let at = Time(lp.peers[by].engine.wall().0 + ms);
                            m.expires(b, &aspect_of(op / 2), at).unwrap();
                        }
                    }
                    2 => {
                        grant_on(&mut m, a, other, grant(Role::Write));
                        grant_on(&mut m, b, other, grant(Role::Write));
                    }
                    _ => grant_on(&mut m, a, ids[by], osis_schema::core_types::Grant { may_grant: v % 2 == 0, ..grant(Role::Admin) }),
                }
                noting(lp.peers[by].engine.commit_hostile(m), &mut unchecked).unwrap();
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
                if let Some((id, bytes)) = lp.peers[by].engine.commit_forged(m, bad).unwrap() {
                    forged.insert(id, bytes);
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
            Step::RecordOnly { by, admin } => {
                let first = admin.map_or(ids[by], th);
                let (t, done) = lp.peers[by].engine.create_with_admin(&first).unwrap();
                made_by.insert(t, (by, *done.commits.first().expect("a creation writes")));
                if admin.is_none() {
                    share_top(&mut lp, by, t, reader_id, None, &mut seen, &mut access);
                    tops.push(t);
                }
                let mut m = Mutation::new();
                m.set(t, &REG, &s("o")).unwrap();
                lp.peers[by].commit(m).unwrap();
                things.push(t);
                marks[by].push(lp.peers[by].engine.wall());
                Some(by)
            }
            Step::GrantFlow { by, t, holder, role } => {
                let h = if holder < 3 { ids[holder] } else { things[0] };
                // only an actor is granted a role: the thing is made one where `by` may
                if holder >= 3 {
                    let _ = lp.peers[by].engine.set_actor(&h, true);
                }
                lp.peers[by].engine.grant(&th(t), &h, &grant(role)).unwrap();
                Some(by)
            }
            Step::RemoveFlow { by, t, holder, lower } => {
                let h = if holder < 3 { ids[holder] } else { things[0] };
                let d = osis_engine::flows::Lowering { holder: h, new: lower.then(|| grant(Role::Write)), retain: None };
                lp.peers[by].engine.lower(&th(t), &d).unwrap();
                Some(by)
            }
            Step::NewTop { by } => {
                let mut m = Mutation::new();
                let t = m.create(held_record(&mut lp, by, &mut seen));
                m.set(t, &REG, &s("top")).unwrap();
                m.set(t, &osis_schema::core_types::RETENTION, &base_setting(lp.peers[by].engine.wall(), things.len() % 2 == 1)).unwrap();
                let id = lp.peers[by].commit(m).unwrap().expect("a creation writes");
                things.push(t);
                made_by.insert(t, (by, id));
                share_top(&mut lp, by, t, reader_id, None, &mut seen, &mut access);
                tops.push(t);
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
                // messages stay kept for good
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
                if rule & 4 != 0 {
                    noting(lp.peers[by].engine.commit_hostile(m), &mut unchecked).unwrap();
                } else {
                    lp.peers[by].commit(m).unwrap();
                }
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
                        m.expires(th(t), &o, Time(lp.peers[by].engine.wall().0 + ms)).unwrap();
                    }
                }
                noting(lp.peers[by].engine.commit_hostile(m), &mut unchecked).unwrap();
                Some(by)
            }
            Step::Two { by, a, b, v } => {
                let mut m = Mutation::new();
                m.set(th(a), &REG, &s(&format!("v{v}"))).unwrap();
                m.set(th(b), &REG, &s(&format!("v{v}"))).unwrap();
                noting(lp.peers[by].engine.commit_hostile(m), &mut unchecked).unwrap();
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
                noting(lp.peers[by].engine.commit_hostile(m), &mut unchecked).unwrap();
                Some(by)
            }
            Step::TypedField { by, t, k, v } => {
                let mut m = Mutation::new();
                m.op(th(t), &MAP, PathOp { path: vec![PathSeg::Key(s(&format!("k{k}"))), PathSeg::Field(1)], op: Op::Set(Value::Int(v as i64)) }).unwrap();
                lp.peers[by].commit(m).unwrap().expect("a write");
                Some(by)
            }
        };
        if let Some(i) = acted {
            collect(&mut lp, i, &mut seen, &mut packs, &mut authors, &mut own);
        }
        // every writer that applied a purge re-snapshots in that transaction: a node that never
        // held a purged write (one missing when purged counts as never received and is not
        // fetched again) reads as its holders once it holds the snapshot (spec/history.md §8 Purge)
        for i in 0..3 {
            collect(&mut lp, i, &mut seen, &mut packs, &mut authors, &mut own);
        }
    }
    // the fresh nodes' clock: the latest of the writers' (nothing parks for drift)
    let now = lp.peers.iter().map(|p| p.engine.wall()).max().unwrap();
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
    // read only for a while is sent too
    let synced: osis_engine::local_peer::Synced = {
        let mut probe = under_test(reader.copy().unwrap(), now);
        for pk in &packs[..base] {
            let _ = probe.receive(&pk.bytes, pk.blobs.clone());
        }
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
    let expires = packs.iter().map(|pk| osis_commit::CommitBlob::decode(&pk.bytes).ok().and_then(|b| b.header.expires)).collect();
    Played { access, told, packs, expires, authors, base, things, now, reader: std::sync::Arc::new(std::sync::Mutex::new(reader)), after_setup: Default::default() }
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

/// One thing a node shows: a read, compared as a value and printed only for a message, or an
/// error or roster as printed.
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

/// The first key where `got` shows other than `want`.
fn shown_differs(want: &Shown, got: &Shown) -> Option<String> {
    let of = |m: &Shown, k: &(String, String)| m.get(k).cloned().unwrap_or(NOTHING);
    want.keys().chain(got.keys()).find(|k| of(want, k) != of(got, k)).map(|k| format!("{} {}:\n  want {}\n  got  {}", k.0, k.1, of(want, k), of(got, k)))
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
    p.engine.keep_bodies();
    // a forged package may be refused, never fail the node
    for &i in held {
        let pk = &played.packs[i];
        received(&mut p, &pk.bytes, pk.blobs.clone());
    }
    p.tick().unwrap();
    upkeep(&mut p);
    crate::forks::walk_sides(&mut p);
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
            if (0..n).any(|ai| p.engine.part_short(&id, ai).unwrap()) {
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
    upkeep(p);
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
            let now = p.engine.wall().0;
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
fn upkeep(p: &mut Peer) {
    p.engine.role_duties().unwrap();
    let left: BTreeSet<Tid> = p.engine.left_closure();
    p.engine.released(&left).unwrap();
    p.engine.settle_needs().unwrap();
}

/// P3: no value of a delta past its expiry, or that a held purge request drops, is left in
/// the state or in a held body (spec/history.md Final, spec/history.md §9).
fn value_past_end(p: &mut Peer, now: Time) -> Option<String> {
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

/// The per-node properties of node `p`, given the commits keep-everything node `o` holds as a
/// delivery `w` (from the history) describes, at `played.now` and again at `later_than`:
/// - the permission index equals its walk from scratch;
/// - after the sync exchange (`fetch_missing`), it shows what `o` shows: before it a node may rightly show less, a body
///   dropped under a snapshot that later fell, say, missing until a copy arrives or a writer next compacts (spec/overview.md Determinism);
/// - P3 `value_past_end`, before and after the exchange: no purged or expired value is held.
///
/// Leaves `p` past `later_than`, having fetched.
fn node_checks(p: &mut Peer, played: &Played, o: &Oracle) -> Result<(), String> {
    let at = |p: &mut Peer, want: &Shown, when: &str| -> Result<(), String> {
        let at = p.engine.wall();
        value_past_end(p, at).map_or(Ok(()), |d| Err(format!("{when}: {d}")))?;
        if p.engine.perm_digest(false) != p.engine.perm_digest(true) {
            return Err(format!("{when}: the permission index differs from its walk from scratch"));
        }
        // the engine side of the joint property (spec/sync-judgement.md §2 Evidence of a unit)
        if let Some(d) = p.engine.check_evidence().unwrap() {
            return Err(format!("{when}: evidence: {d}"));
        }
        fetch_missing(p, played, &o.held);
        let after = shown(p, &played.things);
        if let Some(d) = value_past_end(p, at) {
            return Err(format!("{when}, after the sync exchange: {d}"));
        }
        if let Some(d) = shown_differs(want, &after) {
            return Err(format!("{when}, after the sync exchange: shows other than the node keeping every body: {d}"));
        }
        Ok(())
    };
    at(p, &o.now, "now")?;
    p.clock.set(later_than(played));
    p.tick().unwrap();
    // with no pass in flight, what the tick took out of the node closure is released at once
    // (spec/sync-set.md §3 Release)
    upkeep(p);
    drop_covered(p);
    at(p, &o.later, "later")
}

/// `node_checks` of a fresh node given `order`, against the node holding the same commits and
/// keeping every body; a reopen of it first shows the same and judges nothing anew.
fn order_checks(played: &Played, order: &[usize]) {
    let mut held = order.to_vec();
    held.sort();
    judged(played, &oracle(played, &held), order);
}

fn judged(played: &Played, o: &Oracle, order: &[usize]) {
    let mut p = deliver(played, order);
    let before = shown(&mut p, &played.things);
    p.engine.reload().unwrap();
    assert_eq!(p.engine.misjudged(), None, "{order:?}: judged anew after a reopen");
    p.reexamine().unwrap();
    assert_eq!(shown_differs(&before, &shown(&mut p, &played.things)), None, "{order:?}: a reopen differs");
    node_checks(&mut p, played, o).unwrap_or_else(|d| panic!("{order:?}: {d}"));
}

/// The history `steps` given whole to fresh nodes: as made, reversed, as a first sync fetches it
/// (what judging needs, then newest first: spec/sync-judgement.md §3), each commit with parts on
/// several aspects with one of them first and the rest late (either way round), and without what
/// its snapshots cover (`covered_away`).
fn check(steps: &[Step]) {
    let played = &play(steps);
    let made: Vec<usize> = (0..played.packs.len()).collect();
    let o = oracle(played, &made);
    let mut fetched = made.clone();
    fetched.sort_by_cached_key(|&i| {
        let r = osis_commit::CommitBlob::decode_stored(&played.packs[i].bytes).map_or(0, |b| osis_engine::per_unit::fetch_order(&b.header));
        (r != 0, std::cmp::Reverse(r))
    });
    for order in [&made, &made.iter().rev().copied().collect(), &fetched] {
        judged(played, &o, order);
    }
    for last in [false, true] {
        let mut early = played.packs.clone();
        let mut late = Vec::new();
        let mut expires = played.expires.clone();
        for (pk, expire) in early.iter_mut().zip(&played.expires).skip(played.base) {
            let mut b = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
            let ais: BTreeSet<usize> = b.parts.iter().map(|x| x.ai).collect();
            if let (Some(&a), Some(&z)) = (ais.first(), ais.last())
                && a != z
            {
                b.parts.retain(|x| x.ai == if last { z } else { a });
                late.push(pk.clone());
                expires.push(*expire);
                pk.bytes = b.encode();
            }
        }
        if late.is_empty() {
            break;
        }
        let split = Played { packs: early.into_iter().chain(late).collect(), expires, ..played.clone() };
        let mut p = deliver(&split, &(0..split.packs.len()).collect::<Vec<_>>());
        node_checks(&mut p, played, &o).unwrap_or_else(|d| panic!("late parts ({last}): {d}"));
    }
    covered_away(played, &o).unwrap_or_else(|d| panic!("without what its snapshots cover: {d}"));
}

/// A node holding what peers keep once covered bodies go (spec/validity.md §1.7 List: a frontier
/// lists commit IDs; §2.6: a valid snapshot vouches for what it carries): every role commit and
/// snapshot whole, each other commit without the parts a held snapshot covers at the node keeping
/// every body, on the walk's side of each fork as every node checked (none of it when that leaves
/// no part), as made. `node_checks` it against `o`, the
/// whole set's keep-everything node.
fn covered_away(played: &Played, o: &Oracle) -> Result<(), String> {
    let mut full = fresh(played);
    full.engine.keep_bodies();
    for pk in &played.packs {
        received(&mut full, &pk.bytes, pk.blobs.clone());
    }
    full.reexamine().unwrap();
    crate::forks::walk_sides(&mut full);
    let snaps: Vec<(CommitId, Tid, Ak)> = full.engine.commit_ids().iter().filter_map(|c| full.engine.header(c).filter(|h| h.kind.is_compaction()).map(|h| h.aspects.iter().map(|a| (*c, a.tid, a.ak.clone())).collect::<Vec<_>>())).flatten().collect();
    if snaps.is_empty() {
        return Ok(());
    }
    let mut packs = played.packs.clone();
    let mut order = Vec::new();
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
        if had > 0 && b.parts.is_empty() {
            continue;
        }
        packs[i].bytes = b.encode();
        order.push(i);
    }
    let away = Played { packs, ..played.clone() };
    let mut p = deliver(&away, &order);
    node_checks(&mut p, played, o)
}

const FRESH: u64 = 0x5eed_f00d;

/// What a judged node does after every ingest: takes the walk's side in each
/// fork it detected (`forks::walk_sides`), so its trust set is empty wherever it is judged
/// (spec/validity.md §5.1 Trust set), and runs sync's covered drops (`drop_covered`).
fn settle(p: &mut Peer) {
    crate::forks::walk_sides(p);
    drop_covered(p);
}

/// A fresh node given `played`'s packs in `order` (`give`), settling after each (`settle`), then
/// what is due runs and the pass ends (`upkeep`), as a node runs it before every read.
fn deliver(played: &Played, order: &[usize]) -> Peer {
    deliver_with(played, order, &mut |_| {})
}

/// `deliver`, calling `each` after each pack.
fn deliver_with(played: &Played, order: &[usize], each: &mut dyn FnMut(&mut Peer)) -> Peer {
    // the node that took the setup's commits as made is made once
    let after_setup = order.iter().take(played.base).copied().eq(0..played.base);
    let mut p = if after_setup {
        let mut kept = played.after_setup.lock().unwrap_or_else(|e| e.into_inner());
        kept.get_or_insert_with(|| {
            let mut p = fresh(played);
            for pk in &played.packs[..played.base] {
                give(played, &mut p, &pk.bytes, pk.blobs.clone());
                settle(&mut p);
            }
            p
        }).copy().unwrap()
    } else {
        fresh(played)
    };
    for &i in &order[if after_setup { played.base } else { 0 }..] {
        let pk = &played.packs[i];
        give(played, &mut p, &pk.bytes, pk.blobs.clone());
        settle(&mut p);
        each(&mut p);
    }
    p.tick().unwrap();
    upkeep(&mut p);
    p
}

/// Covered drops (`crate::covered::drop_all_covered`), run where a node would drop: after each ingest and each tick, so the judged nodes drop what the snapshots and
/// own replaces they hold let them.
fn drop_covered(p: &mut Peer) {
    crate::covered::drop_all_covered(&mut p.engine).unwrap();
}

// spec/validity.md §2.6, spec/crdt.md §4.6: 2's snapshot, invalid once 0 lowers 2 to read,
// gave 1's text creations (1's put not held); stripping them leaves no record of them, as at a
// node that never joined the snapshot.
#[test]
fn seq_stripped_copies_leave_no_records() {
    use Step::*;
    let h = vec![Nested { by: 1, other: 2, t: 0, k: 1, text: true, compact: true, also: false }, SetGrant { by: 0, t: 0, holder: 2, role: Some(Role::Read) }];
    let played = play(&h);
    // without 1's put: the entry's creation is held only through 2's snapshot
    let held: Vec<usize> = (0..played.packs.len()).filter(|i| *i != played.base).collect();
    let state = |order: &[usize]| {
        let p = deliver(&played, order);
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
    let played = play(&h);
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
    let played = play(&h);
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
    let played = play(&h);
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

/// The pack of the setup's grant on G to peer `to` (0's grant naming `to`'s account; `to` authors
/// a commit in the history).
fn setup_grant(played: &Played, to: usize) -> usize {
    let decode = |i: usize| osis_commit::CommitBlob::decode(&played.packs[i].bytes).unwrap();
    let account = played.authors.iter().position(|a| *a == to).map(|i| decode(i).header.author).unwrap();
    (0..played.base)
        .find(|&i| played.authors[i] == 0 && decode(i).header.aspects.iter().any(|a| a.tid == played.things[0] && a.ak.as_str() == "roles.0") && played.packs[i].bytes.windows(15).any(|w| w == account.as_bytes()))
        .unwrap()
}

// spec/commits.md §4 Outside the node closure: a chain of things, each minted with the one before as
// admin, given in any order: the wake for things entering the node closure takes in a thing per
// round, within its bound (`Engine::run`'s loop guard).
#[test]
fn wake_for_a_chain_entering_the_node_closure_stays_in_bound() {
    use Step::*;
    check(&[New { by: 0, admin: 0, write: false }, New { by: 0, admin: 1, write: false }, New { by: 0, admin: 2, write: false }, New { by: 0, admin: 3, write: true }]);
}

#[test]
fn undelete_with_snapshot_of_deleted() {
    use Step::*;
    let tick = Advance { who: None, ms: 1 };
    let h = vec![Typed { by: 0, t: 0, op: 23, k: 0, v: 5 }, tick.clone(), Typed { by: 0, t: 0, op: 24, k: 0, v: 1 }, Sync { from: 0, to: 1 }, tick.clone(), Compact { by: 1, t: 0, op: 24 }, tick, Undo { by: 0, back: 0 }];
    let played = play(&h);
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
    let played = play(&h);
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
    let w = |k, v| Typed { by: 0, t: 0, op: 19, k, v };
    check(&[w(0, 0), w(0, 1)]);
}

// spec/crdt.md §4.7-4.8 (Revival): a purged register write is gone and supersedes nothing, so the
// write before it dies at the next valid write, not at the purged one.
#[test]
fn register_death_skips_a_purged_killer() {
    let mut lp = local_peer_off(1, T0);
    let me = lp.peers[0].engine.tid();
    let mut m = Mutation::new();
    let t = lp.peers[0].engine.new_thing(&mut m, me);
    m.set(t, &REG, &s("g")).unwrap();
    m.set(t, &osis_schema::core_types::RETENTION, &base_setting(lp.peers[0].engine.wall(), false)).unwrap();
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
    let mut p = fresh_holding(lp.peers[0].engine.wall(), t, &told);
    p.engine.keep_bodies();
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
    let played = play(&h);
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
    let played = play(&h);
    // past the setting
    let b = played.base + 1;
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
// 1's write kills 0's purge-on-replace write (and so 0's snapshot of it) where it arrives before
// 1's lowering, which makes it invalid; the snapshot dropped there leaves the snapshot indexes
// until a copy arrives again and joins.
#[test]
fn snapshot_dropped_before_flip_joins_again() {
    use Step::*;
    let h = [Write { by: 0, t: 0, op: 18, k: 0, v: 2 }, Compact { by: 0, t: 0, op: 18 }, Advance { who: None, ms: 10 }, Lower { by: 0, t: 0, holder: 1, at: 0, to_read: false }, Write { by: 1, t: 0, op: 18, k: 2, v: 5 }];
    check(&h);
    // the lowering after the write it makes invalid
    let played = play(&h);
    let n = played.packs.len();
    let author = |i: &usize| played.authors[*i] == 1;
    let last: Vec<usize> = (played.base..n).filter(author).collect();
    assert_eq!(last.len(), 1, "1's write");
    let lowering = played.base + 2;
    order_checks(&played, &(0..n).filter(|i| *i != lowering).chain([lowering]).collect::<Vec<_>>());
}

// spec/history.md §1 (when a body was replaced), §10 (one arriving joins as a late part): a
// snapshot's carried write killed by a lower-stamped write dies for it at its `ts`, and a copy of a
// body dropped for its keep bounds joins again: 0's purge-on-replace snapshot carries 1's entry,
// which 1's removal (stamped before the snapshot, unseen by 0) killed; 0's lowering of 1 then makes
// the removal invalid. Held after the removal, the snapshot drops; with the lowering first, it stays.
#[test]
fn snapshot_dropped_by_earlier_stamped_kill_joins_again() {
    use Step::*;
    check(&[Write { by: 1, t: 0, op: 19, k: 0, v: 1 }, Sync { from: 1, to: 0 }, Advance { who: None, ms: 10 }, Write { by: 1, t: 0, op: 20, k: 0, v: 0 }, Advance { who: None, ms: 10 }, Compact { by: 0, t: 0, op: 20 }, Lower { by: 0, t: 0, holder: 1, at: 1, to_read: false }]);
}

// spec/crdt.md §4.6 Un-merge, §4.7 (gone writes), spec/history.md §8 (purge): a purged delta whose
// body was dropped as covered is gone from the coverer's copies too, and a later write that
// superseded it and is un-merged changes nothing of that: the older write the cover never held
// reads in either order of the lowering and the rest.
#[test]
fn purged_covered_write_reads_alike_through_unmerge() {
    let mut lp = local_peer_off(3, T0);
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
        let at = lp.peers[0].engine.wall();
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
    let now = lp.peers.iter().map(|p| p.engine.wall()).max().unwrap();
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
    let mut lp = local_peer_off(3, T0);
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
    let now = lp.peers.iter().map(|p| p.engine.wall()).max().unwrap();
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
    let mut lp = local_peer_off(2, T0);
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
    let now = lp.peers[0].engine.wall();
    m.set(g, &REG, &s("brief")).unwrap();
    m.expires(g, &REG, Time(now.0 + 1000)).unwrap();
    m.set(g, &KEPT, &s("k")).unwrap();
    m.expires(g, &KEPT, Time(now.0 + 1000)).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    lp.sync_all().unwrap();
    lp.advance(2000);
    let packs: Vec<Package> = lp.peers[0].engine.commit_ids().iter().map(|id| lp.peers[0].engine.package(id).unwrap().unwrap()).collect();
    let now = lp.peers.iter().map(|p| p.engine.wall()).max().unwrap();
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

// A snapshot carries another's writes nested in an expiring put's entry in the entry's
// key-erased record (spec/crdt.md §4.7), their own delta keyed. When the snapshot turns invalid
// (its author removed) its copies go though their own delta is held, so the state is the keyed
// record alone, as when the snapshot was invalid on arrival.
#[test]
fn invalid_snapshot_key_erased_copies_go() {
    use Step::*;
    let h = [Write { by: 0, t: 0, op: 28, k: 1, v: 0 }, Sync { from: 0, to: 2 }, Write { by: 2, t: 0, op: 4, k: 1, v: 7 }, Sync { from: 0, to: 1 }, Sync { from: 2, to: 1 }, Advance { who: Some(1), ms: 2000 }, Compact { by: 1, t: 0, op: 3 }, SetGrant { by: 0, t: 0, holder: 1, role: None }];
    let played = play(&h);
    // without the put
    let held: Vec<usize> = (0..played.packs.len()).filter(|i| *i != played.base).collect();
    let map = |order: &[usize]| deliver(&played, order).engine.state(&played.things[0], &ak("t:map.0")).unwrap();
    let (made, rev) = (map(&held), map(&held.iter().rev().copied().collect::<Vec<_>>()));
    assert!(format!("{made:?}").contains("k1"), "the nested write's own delta keeps it keyed");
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
    let played = play(&h);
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
    let played = play(&h);
    let n = played.packs.len();
    let (t, a) = (played.things[0], ak("t:reg.0"));
    // the steps' commits, besides the covers writers owe under the setting and the purger's re-snapshot
    let plain: Vec<usize> = (played.base..n).filter(|i| !osis_commit::CommitBlob::decode(&played.packs[*i].bytes).unwrap().header.kind.is_compaction()).collect();
    assert_eq!(plain.len(), 3);
    let (w, r) = (plain[1], plain[2]);
    let (write, purge) = (played.packs[w].id, played.packs[r].id);
    let made: Vec<usize> = (0..n).collect();
    let request_first: Vec<usize> = (0..r).filter(|i| *i != w).chain([r, w]).chain(r + 1..n).collect();
    for order in [made, request_first] {
        let p = deliver(&played, &order);
        assert_eq!(p.engine.get(&t, &a).unwrap(), Some(s("p2")), "the request's write killed it");
        assert!(p.engine.purge_stands(&purge, &write, &t, &a), "the request names the write and stands");
        let m = p.engine.core.ix.commits.get(&write).unwrap();
        let ai = m.header.aspects.iter().position(|x| x.tid == t && x.ak == a).unwrap();
        assert!(m.is_dropped(ai) && !m.stripped(ai), "order {order:?}: dropped: dropped {:?} stripped {:?}", m.dropped(ai), m.stripped(ai));
    }
}

// spec/history.md §10 Invalid: 0 lowers 1 to read, 2 (having seen it) grants 1 write again, 1
// writes G's register, then 0 lowers 2 and itself to read, and 1 compacts last. A node given 2's own admin grant
// after all of it drops 1's write and 1's compactions as invalid, and once they count
// reads "g" until it fetches them again; given the grant before the compactions it reads 1's
// value, as the node keeping every body does.
#[test]
fn compaction_dropped_while_invalid_repairs_nothing() {
    use Step::*;
    let mut h = vec![
        Lower { by: 0, t: 0, holder: 1, at: 9, to_read: true },
        Sync { from: 0, to: 2 },
        SetGrant { by: 2, t: 0, holder: 1, role: Some(Role::Write) },
        Write { by: 1, t: 0, op: 0, k: 0, v: 1 },
        Sync { from: 1, to: 0 },
        Sync { from: 2, to: 0 },
        Lower { by: 0, t: 0, holder: 2, at: 9, to_read: true },
        Lower { by: 0, t: 0, holder: 0, at: 9, to_read: true },
        Sync { from: 0, to: 1 },
    ];
    let f = play(&h).packs.len();
    h.push(Compact { by: 1, t: 0, op: 0 });
    let played = play(&h);
    let g = (format!("{:?}", played.things[0]), "t:reg.0".to_string());
    let n = played.packs.len();
    let o = oracle(&played, &(0..n).collect::<Vec<_>>());
    let grant = setup_grant(&played, 2);
    let without = || (0..n).filter(move |&i| i != grant);
    let read = |order: Vec<usize>| shown(&mut deliver(&played, &order), &played.things)[&g].clone();
    assert_eq!(read(without().chain([grant]).collect()), "Ok(Some(Str(\"g\")))", "1's write and compactions dropped while invalid");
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
    let mut h = vec![SetGrant { by: 0, t: 0, holder: 2, role: Some(Role::Read) }, SetGrant { by: 0, t: 0, holder: 2, role: Some(Role::Write) }, New { by: 2, admin: 0, write: false }, Typed { by: 2, t: 1, op: 26, k: 2, v: 4 }, Sync { from: 2, to: 0 }];
    let f = play(&h).packs.len();
    h.extend([CompactHolds { by: 0, t: 0 }, Compact { by: 0, t: 1, op: 26 }]);
    let played = play(&h);
    let docs = (format!("{:?}", played.things[1]), "t:docs.0".to_string());
    let n = played.packs.len();
    let o = oracle(&played, &(0..n).collect::<Vec<_>>());
    assert_eq!(o.now[&docs], "Ok(Some(Map({Str(\"k2\"): Str(\"v4\")})))");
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
    let h = vec![New { by: 2, admin: 0, write: false }, Typed { by: 2, t: 1, op: 26, k: 2, v: 4 }, SetGrant { by: 0, t: 0, holder: 2, role: Some(Role::Write) }];
    let played = play(&h);
    let docs = (format!("{:?}", played.things[1]), "t:docs.0".to_string());
    let n = played.packs.len();
    let o = oracle(&played, &(0..n).collect::<Vec<_>>());
    assert_eq!(o.now[&docs], "Ok(Some(Map({Str(\"k2\"): Str(\"v4\")})))");
    let (grant, f) = (setup_grant(&played, 2), n);
    let aspects = |i: usize| osis_commit::CommitBlob::decode_stored(&played.packs[i].bytes).map(|b| b.header.aspects.iter().map(|a| (a.tid, a.ak.as_str().to_string())).collect::<Vec<_>>()).unwrap_or_default();
    let making = (played.base..f).find(|&i| aspects(i).iter().any(|a| a.1 == "holds.0")).unwrap();
    let lower = (played.base..f).rfind(|&i| played.authors[i] == 0 && aspects(i).contains(&(played.things[0], "roles.0".to_string()))).unwrap();
    let ahead: Vec<usize> = (0..played.base).filter(|&i| i != grant).chain([lower]).chain((played.base..f).filter(|&i| i != lower)).chain([grant]).collect();
    let read = |p: &mut Peer| shown(p, &played.things).get(&docs).cloned().unwrap_or(NOTHING);
    let mut p = deliver(&played, &ahead);
    assert!(!p.engine.commit_parts_missing().into_iter().any(|(c, m)| c == played.packs[making].id && !m.is_empty()), "the strong is never dropped");
    assert_eq!(read(&mut p), o.now[&docs]);
}

// spec/keys.md §15 Lost access, No secret taken back: 0 makes T with admin G, takes admin there
// and removes G's record grant, grants G read (T is given random epochs, its secrets boxed to G), writes T's
// `t:docs.0`, then removes G. A reader of G given that as made takes T's read secrets with the
// grant and keeps them past the removal until a pass begun after the loss ends (When it learns
// it); one given T's creation last applies the rest at once, where its roles give no secret, and
// never takes them. So a pass end runs the lost-access drop (`upkeep`): then both read T as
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
    let played = play(&h);
    let (n, base) = (played.packs.len(), played.base);
    let docs = (format!("{:?}", played.things[1]), "t:docs.0".to_string());
    let read = |p: &mut Peer| shown(p, &played.things).get(&docs).cloned().unwrap_or(NOTHING);
    let o = oracle(&played, &(0..n).collect::<Vec<_>>());
    assert_eq!(o.now.get(&docs).cloned().unwrap_or(NOTHING), NOTHING);
    let mut read_t = false;
    let mut p = deliver_with(&played, &(0..n).collect::<Vec<_>>(), &mut |p| read_t |= read(p) != NOTHING);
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
    let played = play(&[NewTop { by: 0 }, Write { by: 0, t: 1, op: 0, k: 0, v: 1 }]);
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
    let played = play(h);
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

// spec/crdt.md §4.7 (gone writes), spec/commits.md §4 Unjudgeable: 0
// makes a thing reading "n", then writes G and the thing's register in one commit expiring in a
// second. A node given that commit past its expiry before the thing's record throws the thing's
// part out, and once the record comes the part counts as never received; a node given the record
// first holds the part until it expires. Both read "n".
#[test]
fn expired_part_given_before_its_record_reads_what_came_before() {
    use Step::*;
    let h = vec![New { by: 0, admin: 0, write: true }, Forged { by: 0, a: 1, b: 0, how: 1, op: 27, k: 2, v: 4 }, Advance { who: None, ms: 2_000 }];
    let played = play(&h);
    let n = played.packs.len();
    let read = |order: Vec<usize>| {
        let mut p = deliver(&played, &order);
        fetch_missing(&mut p, &played, &order);
        shown(&mut p, &played.things)
    };
    let k = (format!("{:?}", played.things[1]), "t:reg.0".to_string());
    assert_eq!(read((0..n).collect())[&k], "Ok(Some(Str(\"n\")))");
    assert_eq!(read((0..n).rev().collect())[&k], "Ok(Some(Str(\"n\")))");
    check(&h);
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
    let played = play(&h);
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
    order_checks(&played, &whole);
    order_checks(&played, &late);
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
    let played = play(&h);
    let n = played.packs.len();
    // the removal, not the rotation 0's later write makes first
    let role = |i: &usize| osis_commit::CommitBlob::decode(&played.packs[*i].bytes).is_ok_and(|b| b.header.kind.is_role() && b.header.aspects.iter().any(|a| a.ak.as_str() == "roles.0"));
    let lower: Vec<usize> = (played.base..n).filter(role).collect();
    assert_eq!(lower.len(), 1);
    let order: Vec<usize> = (0..n).filter(|i| !lower.contains(i)).chain(lower.iter().copied()).collect();
    order_checks(&played, &order);
}

// spec/history.md §3 The setting (an aspect turning dated has every held part dated): a purge-on-
// replace write to G's register, then a setting keeping every aspect's history whose commit also
// writes the register: at the node applying the setting the register turns dated in the same
// transaction its earlier body is replaced, and that body is dated (the rows debug check).
#[test]
fn a_register_turning_dated_beside_its_replacing_write_dates_its_bodies() {
    use Step::*;
    check(&[PurgeSet { by: 0, t: 0, op: 11, v: 1, fits: false }, Setting { by: 2, t: 0, op: 22, rule: 3 }]);
}

// spec/history.md §1 Bodies and deaths: 0's setting (beside a register write) and 1's
// purge-on-replace write, given with late parts: one transaction takes the setting's late part
// (dated at the end's first pass) and drops it under purge on replace before its last pass,
// which dates it again from what the first pass dated (the rows debug check).
#[test]
fn a_part_held_and_dropped_in_one_transaction_is_dated_out() {
    use Step::*;
    check(&[Setting { by: 0, t: 0, op: 30, rule: 3 }, PurgeSet { by: 1, t: 0, op: 30, v: 1, fits: false }]);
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
// m8 invalid under 0's backdated lowering of 2 and drops it; walking 2's side of the fork (2
// removed 0) turns it valid and 2's purge of it standing at once, so it is missing when purged:
// never received, not fetched again. It reads 1's m4, as a node that held m8 and removed it does.
#[test]
fn purge_of_a_part_dropped_while_invalid_reads_alike() {
    use Step::*;
    let h = vec![Message { by: 1, t: 0, v: 4 }, Lower { by: 0, t: 0, holder: 2, at: 0, to_read: true }, RemoveFlow { by: 2, t: 0, holder: 0, lower: false }, Message { by: 2, t: 0, v: 8 }, PurgeNamed { by: 2, t: 0, of: 2, back: 0, v: 1 }];
    let played = play(&h);
    let whole: Vec<usize> = (0..played.packs.len()).collect();
    order_checks(&played, &whole);
    order_checks(&played, &whole.iter().rev().copied().collect::<Vec<_>>());
}

// spec/validity.md §1.5: 0 grants G admin on its thing t and lowers its own record grant
// there to write, so 0 is t's admin through G alone; 2 then removes 0 from G with a frontier
// listing none of those writes. 0's class on t falls with it (t is reached from G by G's grant,
// not by a record chain), so the grant and the lowering go to D and t reads its record grant
// alone, as roles-model's joint walk judges it.
#[test]
fn a_removal_from_a_holder_audits_what_the_holders_grants_reach() {
    use Step::*;
    check(&[NewTop { by: 0 }, GrantFlow { by: 0, t: 1, holder: 3, role: Role::Admin }, RemoveFlow { by: 0, t: 1, holder: 0, lower: true }, Sync { from: 0, to: 2 }, RemoveFlow { by: 2, t: 0, holder: 0, lower: false }]);
}

// spec/history.md §1 Bodies and deaths: 2 types into a text, then undoes it twice: the first
// undo resets the text above the insert, the second deletes its element, whose record outlives the
// reset for that later flag. The insert's creation is pruned by the reset, so its body is replaced
// at the reset and, out of history hours later, a node drops it under a writer's snapshot, every node
// alike.
#[test]
fn a_creation_pruned_under_a_later_delete_is_replaced() {
    use Step::*;
    check(&[Typed { by: 2, t: 0, op: 11, k: 1, v: 0 }, Undo { by: 2, back: 0 }, Undo { by: 2, back: 1 }, Advance { who: None, ms: 2 * HOUR }, Compact { by: 2, t: 0, op: 23 }]);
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
    check(&h);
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
    check(&h);
}

// spec/wire.md §4 Split (a reader opens an entry with a key a part carries, else with the roles
// secrets up the thing's record chain), notes/principles.md (a fresh load and the live node agree):
// 1 writes two things in one split commit; a node given it with one thing's parts alone opens the
// other's entry up that thing's record chain, then releases that thing with its record. Its entry
// opens nowhere then, so its path waits, live as after a reload.
#[test]
fn a_path_opened_up_a_released_things_record_chain_waits() {
    use Step::*;
    check(&[SetGrant { by: 0, t: 0, holder: 2, role: None }, RecordOnly { by: 2, admin: Some(0) }, New { by: 0, admin: 0, write: false }, Forged { by: 1, a: 1, b: 2, how: 1, op: 28, k: 2, v: 5 }, Sync { from: 1, to: 0 }]);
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
    let played = play(&[Setting { by: 0, t: 0, op: 16, rule: 3 }, Setting { by: 2, t: 0, op: 16, rule: 2 }, Purge { by: 2, t: 0, of: 1, back: 3, v: 7 }, Lower { by: 0, t: 0, holder: 2, at: 2, to_read: false }]);
    let b = played.base;
    assert_eq!(played.packs.len(), b + 4);
    // a node that took the purge before 0's setting and its compaction
    for after in [[1, 2, 0, 3], [1, 2, 3, 0], [1, 3, 0, 2], [1, 3, 2, 0]] {
        order_checks(&played, &(0..b).chain(after.map(|i| b + i)).collect::<Vec<_>>());
    }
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
    let played = play(&h);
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
    let played = play(&h);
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

// spec/commits.md §4 Apply (a write is taken in only with the epoch it names), spec/overview.md
// Determinism: peer 2 removes peer 1 from G, rotating it; peer 2 writes a signal under the new
// epoch; peer 0 sets G's history setting, which keeps no signal. A node holding all but the removal
// holds the new epoch waiting. Rotation first, the signal waits for it; setting and signal first,
// the signal joins, the setting drops it as out of history, and once the rotation comes the
// dropped part waits nowhere: what pends differs by arrival order.
#[test]
#[ignore = "issues/rotations-first-or-last-pends.md"]
fn a_signal_dropped_out_of_history_pends_alike_in_either_order() {
    use Step::*;
    let played = play(&[SetGrant { by: 2, t: 0, holder: 1, role: None }, Signal { by: 2, t: 0, v: 0 }, Setting { by: 0, t: 0, op: 13, rule: 3 }]);
    let b = played.base;
    assert_eq!(played.packs.len(), b + 4, "the removal, its rotation, the signal, the setting");
    let held: Vec<usize> = (0..b).chain(b + 1..b + 4).collect();
    let pending = |order: &[usize]| {
        let mut p = deliver(&played, order);
        fetch_missing(&mut p, &played, &held);
        p.engine.pending()
    };
    assert_eq!(pending(&held), pending(&(0..b).chain([b + 3, b + 2, b + 1]).collect::<Vec<_>>()), "rotation first, then last");
}
