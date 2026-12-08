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
//!   stale box.
//!
//! So a reader's boxes force at most one rotation per key the rotators' boxes leave empty (but a
//! left-out holder's key stays empty across rotations: issues/reader-box-at-a-left-out-key.md). Every
//! live reader box counting at a key is one of the thing's boxes there: a junk one beside a good
//! one hides nothing, and its holder tries each (`osis_keys::Alts`).

use crate::engine::Core;
use osis_base::{Ak, Tid};
use osis_schema::core_types::{BoxKey, SecretBox};
use std::collections::{BTreeMap, BTreeSet};

/// The reader boxes of `a`'s `secrets.0` state `st` that count, by key: each live one within the
/// limits above. O(the reader boxes), each judged by its commit's point.
pub(crate) fn counted(core: &Core, a: &Tid, st: &osis_crdt::Fragment) -> BTreeMap<BoxKey, Vec<SecretBox>> {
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
        let Some((intro_ts, intro)) = core.ix.epoch_intro.get(&(*a, bk.role, e)).copied() else { continue };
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
            let point = osis_perm::Point { ts, node: meta.view.signer, commit: c };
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
