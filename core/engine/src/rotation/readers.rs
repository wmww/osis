//! Reader boxes (spec/keys.md §4 Reader boxes): the boxes of `secrets.0`'s `readers` map, which
//! any holder of an epoch may put (a reader's re-seal or tip add), and which of them count as
//! the thing's boxes.
//!
//! Invariant: a reader box forces no rotation that the boxes of nodes that may rotate would not,
//! but at a key those leave empty. Who writes the input: any holder of the box's role, a
//! hostile reader among them, to any party, at any keyset, stamped at any point. Each limit
//! stops one way its box could make a rotation due:
//! - its holder holds its role for keys as its commit leaves it, and the commit is not before
//!   the epoch's rotation commit: a box to a non-holder, or to a party the epoch's rotation
//!   names removed (backdated or not), makes no box departure; a holder without key access
//!   takes none, so no taint either;
//! - nothing is at its key in the `boxes` map: a stale reader box beside a good box is no
//!   stale box;
//! - its holder is not left out of its role at a current keyset of its own
//!   (`members::out_at_current`): a rotation leaving a holder out leaves its key empty again,
//!   so a box there at the left-out keyset, or a stale one, would force a rotation per box.
//!
//! So a reader's boxes force at most one rotation per key the rotators' boxes leave empty, and
//! a left-out holder's key one per re-key of it (once its new keyset is current, a stale box
//! counts until the rotation it forces boxes the holder). Every live reader box counting at a
//! key is one of the thing's boxes there: a junk one beside a good one hides nothing, and its
//! holder tries each (`osis_keys::Alts`).

use crate::engine::{Core, Tx};
use crate::error::Result;
use osis_base::{Ak, Tid};
use osis_schema::core_types::{BoxKey, SecretBox};
use std::collections::{BTreeMap, BTreeSet};

/// The reader boxes of `a`'s `secrets.0` state that count, by key: each live one within the
/// limits above. O(the reader boxes), each judged by its commit's point, and a left-out check
/// per holder and role holding one. The left-out check reads no boxes (whether a cause is in force reads grant
/// departures alone), so nothing it reads reads this.
pub(crate) fn counted(tx: &mut Tx<'_>, a: &Tid) -> Result<BTreeMap<BoxKey, Vec<SecretBox>>> {
    let k = (*a, crate::flows::ak("secrets.0")?);
    tx.state(&k.0, &k.1)?;
    let mut out = tx.core.states.get(&k).and_then(Option::as_ref).map(|st| within_limits(tx.core, a, st)).unwrap_or_default();
    // once per holder and role, not per key: a reader may box one holder at many epochs
    let mut out_of = BTreeSet::new();
    for (h, r) in out.keys().map(|bk| (bk.holder.0, bk.role)).collect::<BTreeSet<_>>() {
        if !h.is_public() && super::members::out_at_current(tx, a, &h, r)? {
            out_of.insert((h, r));
        }
    }
    out.retain(|bk, _| !out_of.contains(&(bk.holder.0, bk.role)));
    Ok(out)
}

/// The live reader boxes of state `st` within the first two limits, by key.
fn within_limits(core: &Core, a: &Tid, st: &osis_crdt::Fragment) -> BTreeMap<BoxKey, Vec<SecretBox>> {
    let mut out: BTreeMap<BoxKey, Vec<SecretBox>> = BTreeMap::new();
    let Some(m) = crate::engine::secrets::field_map(st, crate::flows::READERS) else { return out };
    let boxes = crate::engine::secrets::field_map(st, 0);
    let Ok(ak) = Ak::new("secrets.0") else { return out };
    let Some(on) = core.timelines().on(a) else { return out };
    let keys: BTreeSet<&osis_base::Value> = m.entries().filter_map(|(_, _, k, _)| k).collect();
    for k in keys {
        if boxes.is_some_and(|b| !b.live(k).is_empty()) {
            continue;
        }
        let Some(bk) = crate::engine::secrets::typed_as::<BoxKey>(k, "box_key") else { continue };
        let Ok(e) = osis_keys::aspects::from_schema(&bk.epoch) else { continue };
        let Some(intro) = core.ix.epoch_intro.get(&(*a, bk.role, e)).map(|i| i.commit) else { continue };
        // the rotation commit's `ts`: its header's, else its record's creation stamp
        let Some(intro_ts) = core.ix.commits.get(&intro).map(|m| m.header.ts).or_else(|| core.ix.epoch_intro.get(&(*a, bk.role, e)).and_then(|i| i.ts)) else { continue };
        let holder = bk.holder.0;
        if !holder.is_public() && !super::members::keyed(core, a, &holder) {
            continue;
        }
        for (id, f) in m.live(k) {
            let Some(c) = core.commit_of(a, &ak, &id.dot) else { continue };
            let Some(meta) = core.ix.commits.get(&c) else { continue };
            let ts = meta.header.ts;
            if ts < intro_ts || ts == intro_ts && c != intro {
                continue;
            }
            let point = osis_perm::Point { ts, node: meta.view.author, commit: c };
            if !on.grant_after(&holder, point).is_some_and(|g| !g.says_retain() && g.role >= bk.role) {
                continue;
            }
            if let Some(b) = f.read().and_then(|v| crate::engine::secrets::typed_as::<SecretBox>(&v, "box")) {
                out.entry(bk.clone()).or_default().push(b);
            }
        }
    }
    out
}
