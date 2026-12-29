//! Ephemeral data (notes/ephemeral.md Local engine): aspects whose key is marked `+`, values or
//! signals, always on durable things. Their commits, bodies and every row derived from them live
//! in Core's memory class (the store's overlay), forgotten at restart; everything else is as for
//! durable data. `Engine::write` judges a `Mutation` by its keys: a commit, durable or memory, or
//! `Clash` when it asks for both. A `delete` drops its things' ephemeral state here beside its
//! durable commit (if any), writing none. Ephemeral signal writes go as relay-only commits (`signal`). Reads come
//! from Core as for any aspect, and an ephemeral commit is undone as a durable one is (`undo`). This
//! module keeps only what belongs to the local write path: unsent and delivered relay-only commits.

mod signal;

pub use crate::undo::Reverted;
pub use signal::{EphCommit, MAX_DELIVERED};

use crate::engine::write::{AspectMut, check_authority, commit_in};
use crate::engine::{Engine, Mutation};
use crate::error::{Error, Result};
use osis_base::{ActorId, Ak, CommitId, Role, Tid, Ts};
use std::collections::{BTreeMap, BTreeSet};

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
        osis_commit::Form::Session(self.core.session.nonce)
    }

    /// Writes `m` as one commit, durable or memory. `Clash` when the ops ask for both (a new
    /// thing's record is durable, so a `+` write on a thing created in the same mutation is one), or
    /// signals beside either. Its writes on the node root beside others go in a commit of
    /// their own in the same transaction (spec/sync-set.md §1), so a thing the node holds from
    /// its node root is made in one transaction with its strong. When the
    /// commit or any op fails, nothing applies. `None` when no commit is written.
    pub fn write(&mut self, mut m: Mutation) -> Result<Option<Written>> {
        let node = self.core.root();
        if let Some(client) = m.confined {
            self.check_confined(&m, &client)?;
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
            let id = self.run(|tx| commit_in(tx, m))?;
            return Ok(id.map(|id| self.written(id)));
        }
        // a memory commit's writes and a durable commit's are not one (spec/commits.md §2)
        // a purge request is durable whatever it names (its `purge.0` delta is no write of the app's)
        let durable = (!m.purge.is_empty()).then(|| "a purge".to_string());
        let durable = durable.or_else(|| m.aspects.keys().next().map(|(t, k)| format!("{t} {k}"))).or_else(|| m.creates.keys().copied().next().map(|t| format!("the creation of {t}")));
        let durable = durable.or_else(|| (!(m.dead_resets.is_empty() && m.fresh_resets.is_empty() && m.undoes.is_none())).then(|| "the rest".to_string()));
        if let (Some(d), Some((t, k, _))) = (&durable, eph_ops.first()) {
            return Err(Error::Clash(format!("a commit is durable or ephemeral, and this write is both: {t} {k} is ephemeral, {d} is not. Write them as separate commits")));
        }
        // the rotations the write is due first are durable role commits, made before
        // it is stamped (spec/keys.md §5 When)
        let things: std::collections::BTreeSet<Tid> = eph_ops.iter().map(|x| x.0).filter(|t| self.core.exists(t)).collect();
        self.run(|tx| crate::engine::write::ready_to_write(tx, &crate::engine::write::Creates::new(), &things))?;
        let ts = self.core.next_ts();
        let now = self.core.now();
        // on the node root beside others: a relay-only commit of their own (spec/sync-set.md §1)
        let author = |own: bool| -> Result<ActorId> {
            let on: Vec<&(Tid, Ak, AspectMut)> = eph_ops.iter().filter(|x| (x.0 == node) == own).collect();
            let level = on.iter().map(|x| crate::engine::write::required_role(x.1.as_str())).max().unwrap_or(Role::Write);
            let things: Vec<(Tid, Role)> = on.iter().map(|x| (x.0, level)).collect();
            let among = m.confined.map(|c| self.core.behind([(c, Role::Admin)]));
            m.author.or_else(|| self.core.writer(&things, among.as_ref())).ok_or(Error::Permission { tid: things.first().map_or(node, |x| x.0), needs: level })
        };
        let owns: BTreeSet<bool> = eph_ops.iter().map(|x| x.0 == node).collect();
        let authors = owns.into_iter().map(|own| Ok((own, author(own)?))).collect::<Result<BTreeMap<bool, ActorId>>>()?;
        let me = self.core.me();
        let author = |t: &Tid| authors.get(&(*t == node)).copied().unwrap_or(me);
        let mut signals = Vec::new();
        for (tid, ak, am) in &eph_ops {
            if !self.core.exists(tid) {
                return Err(Error::UnknownThing(*tid));
            }
            check_authority(&self.core, author(tid), &|_| None, tid, ak.as_str())?;
            if am.purge_by.is_some_and(|r| r != osis_base::PurgeBy::Writer) {
                return Err(Error::Misuse("an ephemeral write's purge-by is `writer`"));
            }
            if ak.signal() {
                if am.expires.flatten().is_some() {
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
            // both built before either fires, so a failure fires neither
            let (own, others): (Vec<_>, Vec<_>) = signals.into_iter().partition(|s| s.0 == node);
            let mut fires = Vec::new();
            for part in [own, others] {
                let Some(first) = part.first() else { continue };
                let by = author(&first.0);
                let ts = if fires.is_empty() { ts } else { self.core.next_ts() };
                let built = self.relay(&part, ts, by)?;
                fires.push((part, ts, by, built));
            }
            let mut last = None;
            for (part, ts, by, built) in fires {
                last = Some(self.fire(part, ts, by, built));
            }
            return Ok(last);
        }
        // one memory commit (spec/sync-compaction.md §2)
        let mut x = Mutation::new();
        (x.author, x.confined) = (m.author, m.confined);
        x.ts = Some(ts);
        for (tid, ak, am) in eph_ops {
            if am.expires.flatten().is_some_and(|t| t <= now.0) {
                return Err(Error::Misuse("an expiry must be in the future"));
            }
            x.aspects.insert((tid, ak), am);
        }
        let id = self.run(|tx| {
            // a delta past what one unpaged delta may hold is refused (spec/commits.md §2)
            tx.in_class(true, |tx| commit_in(tx, x)).map_err(|e| match e {
                Error::Data(osis_commit::Error::Delta(_)) => Error::Misuse("an ephemeral delta does not fit a blob"),
                e => e,
            })
        })?;
        Ok(id.map(|id| self.written(id)))
    }

    /// Commit `id` as written here: its ID and stamp.
    pub(crate) fn written(&self, id: CommitId) -> Written {
        Written { id, ts: self.core.ix.commits.get(&id).map(|c| c.view.ts).unwrap_or_default() }
    }

}
