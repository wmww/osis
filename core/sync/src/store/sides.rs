//! The room of a unit in a fork of its writers' keys (spec/sync-store.md §5 Sides): what each side uses, and which gives way.
//!
//! Invariant: whoever holds the keys of one side alone makes no more room by any number of successions or actors of its own. What it
//! stamps counts to its sides, these come after each side that was there, and each side is let half of what those before it leave.
//! What counts to none gives way to no side.

use super::entries::{self, Removal};
use super::rows::{self, Usage};
use super::Env;
use crate::types::{Result, Unit};
use osis_base::{SignedBy, Tid};
use osis_engine::Engine;
use osis_engine::sync::{KeySide, StampKey};
use osis_store::Transaction;
use std::collections::BTreeMap;

/// What the store asks of the engine of who stamped.
pub trait Sides {
    /// The key of a stamp taken now that what it vouches for counts to.
    fn stamp_key(&self, _by: &SignedBy) -> Option<StampKey> {
        None
    }
    /// The side of a fork each of `of` stamps thing `t` on, if any.
    fn sides(&self, _t: &Tid, of: &[StampKey]) -> Vec<Option<KeySide>> {
        vec![None; of.len()]
    }
}

impl Sides for Engine {
    fn stamp_key(&self, by: &SignedBy) -> Option<StampKey> {
        self.stamp_key(by)
    }
    fn sides(&self, t: &Tid, of: &[StampKey]) -> Vec<Option<KeySide>> {
        self.sides_of(t, of)
    }
}

/// The side `by` stamps S on.
pub(super) fn of(s: &Unit, by: &StampKey, says: &dyn Sides) -> Option<KeySide> {
    says.sides(&s.tid()?, &[*by]).into_iter().next().flatten()
}

/// One of the two a cap is on.
type Of = fn(&Usage) -> u64;

#[derive(Default)]
struct Share {
    used: Usage,
    by: Vec<StampKey>,
}

/// What each side uses of S, in the order the sides came. O(the keys that stamped S here).
fn shares(t: &mut Transaction<'_>, s: &Unit, says: &dyn Sides) -> Result<BTreeMap<KeySide, Share>> {
    let mut out = BTreeMap::<KeySide, Share>::new();
    let Some(tid) = s.tid() else { return Ok(out) };
    let (mut by, mut used) = (Vec::new(), Vec::new());
    for (k, v) in t.scan_local(&[rows::CHARGED, &s.to_bytes()].concat(), b"", usize::MAX)? {
        by.push(rows::tail_stamp_key(&k)?);
        used.push(Usage::decode(&v)?);
    }
    for ((side, by), u) in says.sides(&tid, &by).into_iter().zip(by).zip(used) {
        if let Some(side) = side {
            let x = out.entry(side).or_default();
            x.used.add(&u);
            x.by.push(by);
        }
    }
    Ok(out)
}

/// Of S's usage `u`, what counts to no side.
pub(super) fn shared(t: &mut Transaction<'_>, s: &Unit, mut u: Usage, says: &dyn Sides) -> Result<Usage> {
    shares(t, s, says)?.values().for_each(|x| u.take(&x.used));
    Ok(u)
}

/// The most that side `i` of those using `used` may use of `room`: what the sides before it leave, each let half of what it finds, less
/// what those after it use, up to half.
fn share(used: &[u64], i: usize, room: u64) -> u64 {
    let left = used.iter().take(i).fold(room, |r, u| r - (*u).min(r - r / 2));
    let after = used.iter().skip(i + 1).fold(0u64, |n, u| n.saturating_add(*u));
    left - after.min(left / 2)
}

/// The first side past its share of `room`: there is one where they use more than that together.
fn past(used: &[u64], room: u64) -> Option<usize> {
    let (mut left, mut after) = (room, used.iter().fold(0u64, |n, u| n.saturating_add(*u)));
    used.iter().position(|&u| {
        after = after.saturating_sub(u);
        let over = u > left - after.min(left / 2);
        left = left.saturating_sub(u);
        over
    })
}

/// Room within `caps` for an entry of S of `add` bytes stamped by `by`: sides past their share give way, never its own. Whether there is.
pub(super) fn push(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit, caps: (u64, u64), add: u64, by: Option<&StampKey>, says: &dyn Sides) -> Result<bool> {
    let mut all = shares(t, s, says)?;
    let mut rest = entries::usage(t, s)?;
    all.values().for_each(|x| rest.take(&x.used));
    let new = Usage { entries: 1, bytes: add, entry_bytes: add };
    let own = by.and_then(|by| of(s, by, says));
    match own {
        Some(k) => all.entry(k).or_default().used.add(&new),
        None => rest.add(&new),
    }
    if rest.entries > caps.0 || rest.bytes > caps.1 {
        return Ok(false);
    }
    let kinds: [(Of, u64); 2] = [(|u| u.entries, caps.0 - rest.entries), (|u| u.bytes, caps.1 - rest.bytes)];
    let used = |all: &BTreeMap<KeySide, Share>, of: Of| all.values().map(|x| of(&x.used)).collect::<Vec<_>>();
    let i = own.and_then(|k| all.keys().position(|x| *x == k));
    for (of, room) in kinds {
        let used = used(&all, of);
        if i.is_some_and(|i| used.get(i).is_some_and(|u| *u > share(&used, i, room))) {
            return Ok(false);
        }
    }
    for (of, room) in kinds {
        while let Some(i) = past(&used(&all, of), room) {
            let Some((k, x)) = all.iter_mut().nth(i) else { break };
            if Some(*k) == own || !oldest_goes(t, env, s, x)? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// The sides of S give way by `need` bytes, or all they use, each beyond its share of what is left them. Whether anything went.
pub(super) fn shrink(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit, need: u64, says: &dyn Sides) -> Result<bool> {
    let mut all = shares(t, s, says)?;
    let used = |all: &BTreeMap<KeySide, Share>| all.values().map(|x| x.used.bytes).collect::<Vec<_>>();
    let room = used(&all).iter().fold(0u64, |n, u| n.saturating_add(*u)).saturating_sub(need);
    let mut acted = false;
    while let Some(i) = past(&used(&all), room) {
        let Some(x) = all.values_mut().nth(i) else { break };
        if !oldest_goes(t, env, s, x)? {
            break;
        }
        acted = true;
    }
    Ok(acted)
}

/// The oldest entry of S that counts to `x` goes, with no tombstone, or the tombstone it left. Whether there was one.
fn oldest_goes(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit, x: &mut Share) -> Result<bool> {
    let mut first = None;
    for by in &x.by {
        let k = [rows::BY_CHARGE, &s.to_bytes(), by.0.as_bytes(), &by.1.0].concat();
        if let Some((row, _)) = t.scan_local(&k, b"", 1)?.into_iter().next() {
            let at = row.get(k.len()..).unwrap_or_default().to_vec();
            first = first.into_iter().chain([(at, *by)]).min();
        }
    }
    let Some((at, by)) = first else { return Ok(false) };
    let b = osis_base::BlobId(at.get(8..).and_then(|b| b.try_into().ok()).ok_or(crate::types::Error::Store(osis_store::Error::Corrupt("sync store charge row")))?);
    let was = entries::charged(t, s, &by)?;
    if !entries::remove(t, env, s, &b, Removal::Untombed)? {
        entries::lift(t, env, s, &b)?;
    }
    let mut gone = was;
    gone.take(&entries::charged(t, s, &by)?);
    x.used.take(&gone);
    Ok(gone != Usage::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec/sync-store.md §5 Sides: by taking of whoever is past its share, a side that was there first keeps half, one second a
    // quarter, whatever number come after and whatever they use
    #[test]
    fn what_a_side_keeps_is_no_matter_of_how_many_come_after() {
        for (n, others) in [(1, 1), (3, 40), (50, 7), (50, 1000)] {
            for first in 0..2usize {
                let mut used: Vec<u64> = std::iter::repeat_n(others, first).chain([500]).chain(std::iter::repeat_n(others, n)).collect();
                while let Some(i) = past(&used, 1000) {
                    used[i] -= 1;
                }
                assert!(used.iter().sum::<u64>() <= 1000);
                assert!(used[first] >= 500 >> first, "{n} of {others} after, {first} before: it keeps {}", used[first]);
                assert_eq!(past(&used, used.iter().sum()), None, "what fits is past no share");
            }
        }
    }
}
