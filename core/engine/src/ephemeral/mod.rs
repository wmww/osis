//! Ephemeral data (notes/ephemeral.md Local engine): aspects whose key is marked `+`, values or
//! signals, always on durable things. Their commits, bodies and every row derived from them live
//! in Core's memory class (the store's overlay), forgotten at restart; everything else is as for
//! durable data. `Engine::write` splits a `Mutation` by key: a commit, durable or memory (plain
//! writes under this open's session, expiring ones under its second session, spec/crdt.md §2.1),
//! or `Clash` when it asks for both. A `delete` drops its things' ephemeral state here beside its
//! durable commit (if any), writing none. Ephemeral signal writes go as relay-only commits (`signal`). Reads come
//! from Core as for any aspect, and an ephemeral commit is undone as a durable one is (`undo`). This
//! module keeps only what belongs to the local write path: unsent and delivered relay-only commits.

mod signal;

pub use crate::undo::Reverted;
pub use signal::{EphCommit, MAX_DELIVERED};

use crate::engine::write::{AspectMut, check_authority, commit_in};
use crate::engine::{Engine, Mutation};
use crate::error::{Error, Result};
use osis_base::{Ak, CommitId, Tid, Ts};
use std::collections::BTreeMap;

/// The local ephemeral write path's own state (everything else is Core's).
#[derive(Clone, Default)]
pub struct Eph {
    /// Relay-only commits of own ephemeral signal writes not yet sent.
    signals: Vec<EphCommit>,
    /// Relay-only commits delivered (`signal`).
    relays: signal::Delivered,
}

/// A commit written by `Engine::write` or a revert.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub id: CommitId,
    pub ts: Ts,
}

impl Engine {
    /// The form this node's own session commits write under: for tests forging one.
    #[doc(hidden)]
    pub fn own_session_form(&self) -> osis_commit::Form {
        osis_commit::Form::Session(self.core.nonce_as(&self.tid(), self.core.session.nonce))
    }

    /// Writes `m` as one commit, durable or memory. `Clash` when the ops ask for both (a new
    /// thing's record is durable, so a `+` write on a thing created in the same mutation is one), or
    /// signals beside either. Its writes on the node root beside others go in a commit of their
    /// own in the same transaction (the root is local: under no unit, spec/sync-set.md §1), so
    /// a thing the node holds from its root is made in one transaction with its strong. When the
    /// commit or any op fails, nothing applies. `None` when no commit is written.
    pub fn write(&mut self, mut m: Mutation) -> Result<Option<Written>> {
        let node = self.core.tid();
        let acts_for = m.acts_for.unwrap_or(node);
        if m.confined {
            self.check_confined(&m, &acts_for)?;
        }
        if !m.unchecked {
            let ts = Ts::make(self.now(), 0).unwrap_or_default();
            crate::engine::write::check_acts(&self.core, node, &|t| m.creates.get(t), &acts_for, ts)?;
        }
        let mut eph_ops: Vec<(Tid, Ak, AspectMut)> = Vec::new();
        for ((tid, ak), a) in std::mem::take(&mut m.aspects) {
            if !ak.ephemeral() {
                m.aspects.insert((tid, ak), a);
            } else {
                eph_ops.push((tid, ak, a));
            }
        }
        if eph_ops.is_empty() {
            let local = self.core.node_root.and_then(|r| local_part(&mut m, r));
            let id = self.run(|tx| {
                let mut id = commit_in(tx, m)?;
                if let Some(p) = local {
                    let other = commit_in(tx, p)?;
                    id = id.or(other);
                }
                Ok(id)
            })?;
            return Ok(id.map(|id| self.written(id)));
        }
        // a memory commit's writes and a durable commit's are not one (spec/commits.md §2)
        // a purge request is durable whatever it names (its `purge.0` delta is no write of the app's)
        let durable = (!m.purge.is_empty()).then(|| "a purge".to_string());
        let durable = durable.or_else(|| m.aspects.keys().next().map(|(t, k)| format!("{t} {k}"))).or_else(|| m.creates.keys().copied().chain(m.actors.iter().map(|r| r.tid())).next().map(|t| format!("the creation of {t}")));
        let durable = durable.or_else(|| (!(m.dead_resets.is_empty() && m.fresh_resets.is_empty() && m.undoes.is_none())).then(|| "the rest".to_string()));
        if let (Some(d), Some((t, k, _))) = (&durable, eph_ops.first()) {
            return Err(Error::Clash(format!("a commit is durable or ephemeral, and this write is both: {t} {k} is ephemeral, {d} is not. Write them as separate commits")));
        }
        // the rotations and finalizes the write is due first are durable role commits, made before
        // it is stamped (spec/keys.md §11 Writing)
        let things: std::collections::BTreeSet<Tid> = eph_ops.iter().map(|x| x.0).filter(|t| self.core.writable(t)).collect();
        self.run(|tx| crate::engine::write::ready_to_write(tx, node, &crate::engine::write::Creates::new(), &things))?;
        let ts = self.core.hlc.next();
        let now = self.now();
        let mut signals = Vec::new();
        for (tid, ak, am) in &eph_ops {
            if !self.core.writable(tid) {
                return Err(Error::UnknownThing(*tid));
            }
            check_authority(&self.core, node, &|_| None, tid, ak.as_str(), ts)?;
            if am.purge_by.is_some_and(|r| r != osis_base::PurgeBy::Writer) {
                return Err(Error::Misuse("an ephemeral write's purge-by is `writer`"));
            }
            if ak.signal() {
                if am.expires.is_some() {
                    return Err(Error::Misuse("an ephemeral signal does not expire"));
                }
                match am.ops.as_slice() {
                    [op] if op.path.is_empty() => match &op.op {
                        osis_crdt::Op::Set(v) => signals.push((*tid, ak.clone(), v.clone())),
                        _ => return Err(Error::Misuse("a signal is fired once per commit: one set at the root")),
                    },
                    _ => return Err(Error::Misuse("a signal is fired once per commit: one set at the root")),
                }
            }
        }
        // an ephemeral signal is a relay-only commit of its own (spec/sync-compaction.md §2)
        if !signals.is_empty() {
            if let Some((t, k, _)) = eph_ops.iter().find(|(_, k, _)| !k.signal()) {
                return Err(Error::Clash(format!("an ephemeral signal is a commit of its own, and this write also writes {t} {k}. Write them as separate commits")));
            }
            return self.fire(signals, ts, acts_for).map(Some);
        }
        // one memory commit (spec/sync-compaction.md §2; spec/crdt.md §2.1: plain writes under this open's
        // session, expiring ones under its second session, so an expired commit leaves no gap in
        // the plain writes' counters)
        let mut by_expiry: BTreeMap<bool, Mutation> = BTreeMap::new();
        for (tid, ak, mut am) in eph_ops {
            let expires = am.expires.or_else(|| am.default_expiry.map(|d| ts.wall_ms().0.saturating_add(d)));
            if expires.is_some_and(|t| t <= now.0) {
                return Err(Error::Misuse("an expiry must be in the future"));
            }
            am.expires = expires;
            am.default_expiry = None;
            let target = by_expiry.entry(expires.is_some()).or_insert_with(|| {
                let mut x = Mutation::new();
                x.act_as(acts_for);
                x.ts = Some(ts);
                x
            });
            match target.aspects.get_mut(&(tid, ak.clone())) {
                Some(e) => e.ops.extend(am.ops),
                None => {
                    target.aspects.insert((tid, ak), am);
                }
            }
        }
        if let (Some(p), Some(x)) = (by_expiry.get(&false).and_then(|x| x.aspects.keys().next()), by_expiry.get(&true).and_then(|x| x.aspects.keys().next())) {
            return Err(Error::Clash(format!("a commit has one expiry, and this write has two: {} {} does not expire, {} {} does. Write them as separate commits", p.0, p.1, x.0, x.1)));
        }
        let id = self.run(|tx| {
            let mut memory = None;
            for x in by_expiry.into_values() {
                // a delta past what one unpaged delta may hold is refused (spec/commits.md §2)
                let c = tx.in_class(true, |tx| commit_in(tx, x)).map_err(|e| match e {
                    Error::Data(osis_commit::Error::Delta(_)) => Error::Misuse("an ephemeral delta does not fit a blob"),
                    e => e,
                })?;
                memory = memory.or(c);
            }
            Ok(memory)
        })?;
        Ok(id.map(|id| self.written(id)))
    }

    /// Commit `id` as written here: its ID and stamp.
    pub(crate) fn written(&self, id: CommitId) -> Written {
        Written { id, ts: self.core.ix.commits.get(&id).map(|c| c.view.ts).unwrap_or_default() }
    }

    /// Tests: an own memory commit of `m` (what `write` makes of an ephemeral write).
    #[cfg(test)]
    pub(crate) fn commit_in_memory(&mut self, m: Mutation) -> Result<Option<CommitId>> {
        self.run(|tx| {
            tx.set_memory();
            commit_in(tx, m)
        })
    }
}

/// The writes of `m` on node root `root`, taken out into a mutation of their own where `m` writes
/// anything else too (`Engine::write`).
fn local_part(m: &mut Mutation, root: Tid) -> Option<Mutation> {
    part(m, |k| k.0 == root)
}

/// The writes of `m` on the aspects `of` picks, taken out into a mutation of their own where `m`
/// writes anything else too.
fn part(m: &mut Mutation, of: impl Fn(&(Tid, Ak)) -> bool) -> Option<Mutation> {
    let others = !m.creates.is_empty() || !m.purge.is_empty() || m.aspects.keys().any(|k| !of(k));
    if !others || !m.aspects.keys().any(&of) {
        return None;
    }
    let mut l = Mutation::new();
    l.acts_for = m.acts_for;
    l.confined = m.confined;
    let picked: Vec<(Tid, Ak)> = m.aspects.keys().filter(|k| of(k)).cloned().collect();
    for k in picked {
        if let Some(a) = m.aspects.remove(&k) {
            l.aspects.insert(k, a);
        }
    }
    Some(l)
}
