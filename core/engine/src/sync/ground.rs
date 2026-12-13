//! Ground marks (spec/sync-judgement.md §5 Logged again once): per aspect, how many durable
//! transactions changed a held commit with a part on it (a part applied, dropped, fetched again,
//! turned valid or invalid, its purges judged again); per thing, how many changed one on its
//! role-class, setting, purge or addenda aspects (`counts_as_content` false). A body's mark sums
//! its aspects' and their things' (`Engine::ground_mark`), so it moves with any move of what its
//! verdict reads here, and never goes down while the body is held (an aspect's mark dropped as it
//! holds nothing passes to its thing's). Durable, so a stand of "logged again once" compares the mark it was taken
//! at with the mark now and a restart is no change of ground.
//! Invariant (convergence): an input of a body's verdict arriving or falling here after this node
//! logged it again lets it log once more (the Converge model's `GroundInputs`).

use crate::engine::{Engine, Tx, records};
use crate::error::{Error, Result};
use osis_base::{Ak, Tid};
use osis_store::Shred;
use std::collections::BTreeMap;

/// `gm/` + aspect key: the aspect's ground mark (u64, big-endian).
pub(crate) const ASPECT_MARKS: &[u8] = b"gm/";
/// `gt/` + thing: the thing's ground mark.
pub(crate) const THING_MARKS: &[u8] = b"gt/";

fn mark(v: &[u8]) -> Result<u64> {
    Ok(u64::from_be_bytes(v.try_into().map_err(|_| Error::Corrupt("ground mark"))?))
}

/// Loads the ground marks (an open or reload).
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    let aspects = tx.scan_rows(ASPECT_MARKS, |k, v| {
        let mut r = records::Rd::new(k);
        Ok(((r.tid()?, r.ak()?), mark(&v)?))
    })?;
    tx.core.ix.aspect_marks.extend(aspects);
    let things = tx.scan_rows(THING_MARKS, |k, v| Ok((records::Rd::new(k).tid()?, mark(&v)?)))?;
    tx.core.ix.thing_marks.extend(things);
    Ok(())
}

/// The running durable transaction's end: each durable aspect a changed commit has a part on
/// moves its mark once, and its thing's where it is no content, while a part there is held; one
/// holding none loses its mark. O(those aspects and the commits scanned to a held one).
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    // an ephemeral aspect's bodies are memory, never logged again, and no durable body's verdict
    // reads them
    let on: Vec<(Tid, Ak)> = tx.core.ix.commits.changed_aspects().filter(|(_, ak)| !ak.ephemeral()).cloned().collect();
    let mut things: BTreeMap<Tid, u64> = BTreeMap::new();
    for (t, ak) in on {
        // a mark is kept only while a part there is held: what holds nothing is no body's input
        // (newest first: a held aspect's latest commits hold their parts). Its count passes to its
        // thing's, so no body's mark goes down and comes back to a value a stand holds
        let core = &*tx.core;
        let holds = |c: &osis_base::CommitId| core.ix.commits.get(c).is_some_and(|m| m.aspect(&t, &ak).is_some_and(|ai| m.holds(ai)));
        if !core.ix.by_aspect.get(&(t, ak.clone())).into_iter().flatten().rev().any(|(_, c)| holds(c)) {
            if let Some(n) = tx.core.ix.aspect_marks.get(&(t, ak.clone())).copied() {
                forget(tx, &t, &ak)?;
                *things.entry(t).or_default() += n + 1;
            }
            continue;
        }
        let n = tx.core.ix.aspect_marks.get(&(t, ak.clone())).copied().unwrap_or(0) + 1;
        tx.txn.put_local(&records::aspect_key(ASPECT_MARKS, &t, &ak), &n.to_be_bytes(), Shred::No)?;
        tx.core.ix.aspect_marks.insert((t, ak.clone()), n);
        if !osis_schema::core_types::counts_as_content(ak.as_str()) {
            *things.entry(t).or_default() = things.get(&t).copied().unwrap_or(0).max(1);
        }
    }
    for (t, by) in things {
        let n = tx.core.ix.thing_marks.get(&t).copied().unwrap_or(0) + by;
        tx.txn.put_local(&[THING_MARKS, t.as_bytes()].concat(), &n.to_be_bytes(), Shred::No)?;
        tx.core.ix.thing_marks.insert(t, n);
    }
    Ok(())
}

/// `(t, ak)` is forgotten as on a node that never held a part of it: its mark goes
/// (`retention::destroy::forget_aspect_rows`).
pub(crate) fn forget(tx: &mut Tx<'_>, t: &Tid, ak: &Ak) -> Result<()> {
    if tx.core.ix.aspect_marks.remove(&(*t, ak.clone())).is_some() {
        tx.txn.remove_local(&records::aspect_key(ASPECT_MARKS, t, ak), Shred::No)?;
    }
    Ok(())
}

/// Thing `t` is forgotten whole: its mark goes (`sync::held::forget_thing`).
pub(crate) fn forget_thing(tx: &mut Tx<'_>, t: &Tid) -> Result<()> {
    if tx.core.ix.thing_marks.remove(t).is_some() {
        tx.txn.remove_local(&[THING_MARKS, t.as_bytes()].concat(), Shred::No)?;
    }
    Ok(())
}

impl Engine {
    /// The ground mark of `(t, ak)` and of `t`, summed; reads only their keys.
    pub fn ground_mark(&self, t: &Tid, ak: &Ak) -> u64 {
        let a = self.core.ix.aspect_marks.get(&(*t, ak.clone())).copied().unwrap_or(0);
        a.saturating_add(self.core.ix.thing_marks.get(t).copied().unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::Mutation;
    use crate::local_peer::LocalPeer;
    use osis_base::{Ak, Role, Value};
    use osis_schema::core_types as ct;

    // spec/sync-judgement.md §5 (a change of ground: any move of what the body's verdict reads
    // here): a body's ground mark moves with a write on its aspect and with a role commit on its
    // thing, which change no held part of its aspect, and not with a content write on another
    // aspect. Fails with falls alone counted.
    #[test]
    fn a_bodys_ground_mark_moves_with_its_inputs_alone() {
        let mut lp = LocalPeer::new(1, 0, osis_base::Time(1_700_000_000_000)).unwrap();
        let e = &mut lp.peers[0].engine;
        let me = e.tid();
        let (a, b) = (Ak::new("x:a.0").unwrap(), Ak::new("x:b.0").unwrap());
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, me);
        m.set(t, &a, &Value::Int(1)).unwrap();
        let c = e.commit(m).unwrap().unwrap();
        let write = |e: &mut crate::Engine, ak: &Ak| {
            let mut m = Mutation::new();
            m.set(t, ak, &Value::Int(2)).unwrap();
            e.commit(m).unwrap().unwrap();
        };
        let m0 = e.body_ground_mark(&c);
        write(e, &b);
        assert_eq!(e.body_ground_mark(&c), m0, "a write on another aspect");
        let mut m = Mutation::new();
        let x = e.new_thing(&mut m, me);
        e.commit(m).unwrap();
        e.set_actor(&x, true).unwrap();
        let m1 = e.body_ground_mark(&c);
        e.grant(&t, &x, &ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        assert!(e.body_ground_mark(&c) > m1, "a role commit on its thing");
        let m2 = e.body_ground_mark(&c);
        write(e, &a);
        assert!(e.body_ground_mark(&c) > m2, "a write on its aspect");
    }

    // A body's ground mark never goes back down (a stand taken at a value it reaches again would
    // miss the moves between): every part on one of its aspects purged, that aspect holding
    // nothing, the mark still rises. Fails with the aspect's count dropped with its mark.
    #[test]
    fn a_bodys_ground_mark_rises_as_an_aspect_comes_to_hold_nothing() {
        let mut lp = LocalPeer::new(1, 0, osis_base::Time(1_700_000_000_000)).unwrap();
        let e = &mut lp.peers[0].engine;
        let me = e.tid();
        let (a, b) = (Ak::new("x:a.0").unwrap(), Ak::new("x:b.0").unwrap());
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, me);
        m.set(t, &a, &Value::Int(1)).unwrap();
        m.set(t, &b, &Value::Int(1)).unwrap();
        let c = e.commit(m).unwrap().unwrap();
        let mut on_a = vec![c];
        for i in 0..5 {
            let mut m = Mutation::new();
            m.set(t, &a, &Value::Int(2 + i)).unwrap();
            on_a.push(e.commit(m).unwrap().unwrap());
        }
        let before = e.body_ground_mark(&c);
        let mut m = Mutation::new();
        m.set(t, &ct::PURGE, &e.wall()).unwrap();
        for x in &on_a {
            m.purge_commit(*x, t, a.clone());
        }
        e.commit(m).unwrap();
        assert!(e.header(&c).is_some(), "c held for its part on b");
        assert!(e.body_ground_mark(&c) > before, "{} after {before}", e.body_ground_mark(&c));
    }
}
