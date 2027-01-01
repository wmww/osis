//! The references of held bodies (notes/engine-refs.md, Bodies). A body counts while it is held and valid: a durable
//! signal's as what is there now, as it has no state, and any body the setting governs as history, on a thing whose newest
//! held valid setting has `history_holds_targets` (spec/data-model.md §8 Held history).
//!
//! Which bodies count is a verdict per commit (`judge`), and `Bodies` keeps what each one counted holds: the one record of
//! what the index was given for it, so it is taken off again whatever became of the body. `settle` brings both to the
//! verdict.

use super::{Delta, Side, note};
use crate::engine::facts::{Fact, Facts};
use crate::engine::judge::Judge;
use crate::engine::maps::JMap;
use crate::engine::reads::Reads;
use crate::engine::rec::rec;
use crate::engine::{State, Tx, records};
use crate::error::{Error, Result};
use osis_base::memo::{Cutoff, Verdicts};
use osis_base::{Ak, CommitId, Tid, Value};
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::sync::Arc;

/// Per commit, its bodies counted. Their links' keys go shredded with them.
pub struct Bodies(());

impl Fact for Bodies {
    const PREFIX: &'static [u8] = b"br/";
    type Map = JMap<CommitId, Arc<Vec<Body>>>;
    type By = ();
    const SHRED: bool = true;
}

/// A counted body: part `ai` of its commit, and each reference and link it holds as written, with how often.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Body {
    tid: Tid,
    ak: Ak,
    at: Counted,
    refs: Vec<(Value, u64)>,
}
rec!(Body { tid, ak, at, refs });

/// Which body counts, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counted {
    ai: usize,
    /// The hash of the leftover the part is held as, if it is: what a body holds changes in no other way.
    leftover: Option<[u8; 32]>,
    /// Whether it counts as history too.
    history: bool,
}
rec!(Counted { ai, leftover, history });

impl Body {
    fn sides(&self) -> impl Iterator<Item = Side> + use<> {
        [(self.ak.signal(), Side::Now), (self.at.history, Side::History)].into_iter().filter_map(|(on, side)| on.then_some(side))
    }
}

/// Whether `tid`'s newest held valid setting says its history holds its references' targets.
fn holds_history(st: &State, tid: &Tid) -> std::result::Result<bool, Infallible> {
    Ok(st.ix.retention.get(tid).is_some() && crate::apply::validity::setting_now(st, tid).is_some_and(|s| s.history_holds_targets))
}

/// The table's place in the fixed order (`memo::Verdicts`).
const STRATUM: u8 = 5;

/// The counted bodies table (`Tables::ref_bodies`).
pub(crate) type Table = Verdicts<CommitId, std::result::Result<Vec<Counted>, String>>;

/// A new table, its subjects the held commits and those with bodies counted.
pub(crate) fn table(commits: &crate::engine::commits::Commits, bodies: &Facts<Bodies>) -> Table {
    Verdicts::new("counted bodies", STRATUM, commits.feed(), commits.removals()).also(bodies.feed(), bodies.removals())
}

/// The bodies of commit `c` that count. No body is read: an open judges every commit.
fn judge(j: &mut Judge<'_, '_>, c: &CommitId) -> Result<Vec<Counted>> {
    let st = j.st();
    let mut out = Vec::new();
    let Some(m) = st.ix.commits.get(c) else { return Ok(out) };
    for (ai, a) in m.view.aspects.iter().enumerate() {
        if a.ak.ephemeral() || !m.holds(ai) || !m.valid_at(ai) {
            continue;
        }
        let governed = osis_commit::retention::fixed_purge_by(a.ak.as_str()).is_none();
        let Ok(holds) = Cutoff::get_in(&mut &*st, |s| &s.history_holds, &a.tid, |s, t| holds_history(s, t));
        let history = governed && holds;
        if history || a.ak.signal() {
            let leftover = if m.stripped(ai) { j.local(&records::leftover_key(&a.tid, &a.ak, c, ai))?.map(|b| osis_base::hash::hash(&b)) } else { None };
            out.push(Counted { ai, leftover, history });
        }
    }
    Ok(out)
}

/// What body `ai` of `c` holds, as written: a piece alone does not say all that a read asks (an enum's case).
fn read(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<Vec<(Value, u64)>> {
    // scale checks: read once
    osis_base::costs::count("counted bodies: read", 1);
    let mut refs: BTreeMap<Value, u64> = BTreeMap::new();
    crate::apply::each_held_piece(tx, c, ai, &mut |_, f| {
        f.each_value(&mut |v| v.each_reference_or_link(&mut |r| *refs.entry(r.clone()).or_default() += 1));
        Ok(())
    })?;
    Ok(refs.into_iter().collect())
}

/// Brings what is counted of every commit to its verdict.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    // the things whose setting moved, so only a flip moves a commit's verdict
    let Ok(_) = Cutoff::refresh_in(&mut &tx.core.st, |s| &s.history_holds, |s, t| holds_history(s, t));
    let due = crate::engine::tables::judged(
        tx,
        |c| &mut c.tables.ref_bodies,
        |tx, c| tx.core.ix.commits.contains_key(c) || tx.core.ix.ref_bodies.contains_key(c),
        |tx, c| judge(&mut Judge::of(tx), c).map_err(|e| e.to_string()),
        |tx, c, v| v.as_ref().is_ok_and(|v| tx.core.ix.ref_bodies.get(c).into_iter().flat_map(|b| b.iter()).map(|b| &b.at).eq(v)),
    );
    for (c, v) in due {
        act(tx, &c, v.map_err(|_| Error::Corrupt("which bodies count"))?)?;
    }
    Ok(())
}

/// Counts the bodies `now` of commit `c`, and no other of it.
fn act(tx: &mut Tx<'_>, c: &CommitId, now: Vec<Counted>) -> Result<()> {
    let old = tx.core.ix.ref_bodies.get(c).cloned().unwrap_or_default();
    let mut new = Vec::new();
    for at in now {
        let refs = match old.iter().find(|b| b.at.ai == at.ai && b.at.leftover == at.leftover) {
            Some(b) => b.refs.clone(),
            None => read(tx, c, at.ai)?,
        };
        let Some((tid, ak)) = tx.core.ix.commits.get(c).and_then(|m| m.view.aspects.get(at.ai)).map(|a| (a.tid, a.ak.clone())) else { continue };
        new.push(Body { tid, ak, at, refs });
    }
    let mut moved: BTreeMap<(Side, Tid, Ak), Delta> = BTreeMap::new();
    for (b, sign) in old.iter().map(|b| (b, -1)).chain(new.iter().map(|b| (b, 1))) {
        for side in b.sides() {
            let d = moved.entry((side, b.tid, b.ak.clone())).or_default();
            b.refs.iter().for_each(|(r, n)| d.count(r, sign * *n as i64));
        }
    }
    for ((side, t, ak), d) in moved {
        note(tx, side, &t, &ak, d)?;
    }
    if new.is_empty() {
        tx.core.ix.ref_bodies.take(Bodies(()), c);
    } else {
        tx.core.ix.ref_bodies.put(Bodies(()), *c, Arc::new(new));
    }
    Ok(())
}

/// Forgets every body counted, the index dropped: `settle` counts them anew.
pub(super) fn forget_all(tx: &mut Tx<'_>) {
    for c in tx.core.ix.ref_bodies.keys().copied().collect::<Vec<_>>() {
        tx.core.ix.ref_bodies.take(Bodies(()), &c);
    }
}

/// Debug: what the held bodies of `(source, ak)` give each side, each read anew, as `Bodies` has it.
#[cfg(debug_assertions)]
pub(super) fn read_anew(tx: &mut Tx<'_>, source: &Tid, ak: &Ak) -> Result<[Delta; 2]> {
    let mut out = [Delta::default(), Delta::default()];
    let on: Vec<CommitId> = tx.core.ix.by_aspect.get(&(*source, ak.clone())).into_iter().flatten().map(|x| x.1).collect();
    for c in on {
        for at in judge(&mut Judge::of(tx), &c)? {
            if tx.core.ix.commits.get(&c).and_then(|m| m.aspect(source, ak)) != Some(at.ai) {
                continue;
            }
            let b = Body { tid: *source, ak: ak.clone(), refs: read(tx, &c, at.ai)?, at };
            debug_assert!(tx.core.ix.ref_bodies.get(&c).is_some_and(|x| x.contains(&b)), "{c:?} holds {b:?}, counted as {:?}", tx.core.ix.ref_bodies.get(&c));
            for side in b.sides() {
                b.refs.iter().for_each(|(r, n)| side.of(&mut out).count(r, *n as i64));
            }
        }
    }
    Ok(out)
}
