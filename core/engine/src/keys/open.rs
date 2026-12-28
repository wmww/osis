//! Opening what the seals and history entries held give (spec/keys.md §3, §7, §12): of every held role
//! commit, whatever its verdict, as a key that does not count still opens what was written under it.
//! Followed per thing: one is looked at again as a commit on it arrives, an actor's key comes to be held
//! or the node comes to read it.

use super::act::Duties;
use super::{Founds, Opened, Secret};
use crate::engine::{State, Tx};
use crate::error::Result;
use osis_base::{Actor, CommitId, KeyId, Role, Tid};
use osis_keys::Ring;
use osis_schema::core_types::{Keys, Secrets};
use std::collections::{BTreeMap, BTreeSet};

impl State {
    /// The held role commits on `t` with a seal or history entry not opened yet that the keys held here may
    /// open: none where its role gives it no key.
    fn may_open(&self, t: &Tid) -> Vec<CommitId> {
        if self.role_here(t) < Some(Role::Read) {
            return Vec::new();
        }
        let opens = |c: &&CommitId| {
            let Some(p) = self.ix.said.get(c) else { return false };
            let found = self.ix.found.get(c);
            let sealed = p.seals.iter().filter(|b| !found.is_some_and(|f| f.seals.contains_key(b))).any(|b| match b.actor {
                a if a == Actor::PUBLIC => true,
                Actor::Key(_) => self.acts_as(&b.actor),
                Actor::Thing(m) => p.keys.sealed_to.get(b).is_some_and(|to| !to.is_empty() && to.iter().all(|k| self.read_key(&m, k).is_some())),
            });
            sealed || p.history.iter().any(|at| !found.is_some_and(|f| f.history.contains_key(at)) && self.read_key(t, at).is_some())
        };
        // one that pends is as if it had not come
        self.ix.said.by().get(t).into_iter().flatten().filter(|c| self.ix.commits.contains_key(c)).filter(opens).copied().collect()
    }

    /// The keys this node holds that open what is on `t`: `t`'s own, and those its seals are sealed to.
    pub(crate) fn ring_for(&self, t: &Tid) -> Ring {
        let mut ring = Ring::default();
        self.key_actors().for_each(|a| ring.act_as(a.clone()));
        let mut take = |x: &Tid| {
            for (id, s) in self.opened(x) {
                match s {
                    Secret::Key(k, rest) => drop(ring.take(x, &id, k.clone(), *rest)),
                    // no other thing's: what it holds of roles secrets is `t`'s
                    Secret::Roles(s, rest) if x == t => drop(ring.take_roles(x, &id, s.clone(), *rest)),
                    Secret::Roles(..) => {}
                }
            }
        };
        let actors: BTreeSet<Tid> = self.ix.said.by().get(t).into_iter().flatten().filter_map(|c| self.ix.said.get(c)).flat_map(|p| p.keys.sealed_to.keys()).filter_map(|b| b.actor.thing()).collect();
        actors.iter().chain([t]).for_each(&mut take);
        if let Some(m) = self.mint_admin(t) {
            take(&m);
            for (base, _) in self.derived_keys(t).values() {
                ring.derive(t, &m, base);
            }
        }
        ring
    }
}

/// Opens what may open now, of every thing whose inputs moved, until nothing more does. Whether
/// anything did.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<bool> {
    let mut any = false;
    let mut guard = osis_base::loop_guard::LoopGuard::new("keys::open::settle");
    loop {
        let new: Vec<Tid> = match &mut tx.core.duties.keyed {
            Some(f) => f.added(),
            None => {
                tx.core.duties.keyed = Some(tx.core.ix.said.by().feed());
                tx.core.ix.said.by().keys().copied().collect()
            }
        };
        new.into_iter().for_each(|t| tx.core.duties.opens.want(t));
        let due = tx.core.duties.opens.due();
        if due.is_empty() {
            return Ok(any);
        }
        // each round past the first follows a seal or an entry opened, each once, or a role that came by one
        guard.round(due.len(), || {
            let said = tx.core.ix.said.iter();
            let n = said.map(|(_, p)| 2 + p.seals.len() + p.history.len()).sum::<usize>() as u64;
            (n + 4, format!("{n} seals and entries"))
        })?;
        for t in due {
            let mut fx = std::mem::replace(&mut tx.core.duties.opens, Duties::opens());
            // the same commits as before may open more than they did: a key came since
            fx.settle(&t, || tx.core.st.may_open(&t));
            let commits = fx.value(&t).unwrap_or_default();
            tx.core.duties.opens = fx;
            if !commits.is_empty() {
                any |= open(tx, &t, &commits)?;
            }
        }
    }
}

/// The parts of role commit `id` on keys, each it has held.
fn parts(tx: &mut Tx<'_>, id: &CommitId, t: &Tid) -> Result<Option<(Keys, Secrets)>> {
    let Some(keys) = tx.core.ix.said.get(id).map(|p| p.keys.clone()) else { return Ok(None) };
    let whole = |m: &&crate::engine::Meta| m.view.aspect(t, "keys.0").is_none_or(|ai| m.holds(ai));
    let ai = tx.core.ix.commits.get(id).filter(whole).and_then(|m| m.view.aspect(t, "secrets.0").filter(|ai| m.holds(*ai)));
    let Some(ai) = ai else { return Ok(None) };
    let secrets = crate::apply::held_part(tx, id, ai)?.and_then(|d| super::secrets_body(d.fragment()));
    Ok(secrets.map(|s| (keys, s)))
}

fn open(tx: &mut Tx<'_>, t: &Tid, commits: &[CommitId]) -> Result<bool> {
    let mut held = Vec::new();
    for c in commits {
        if let Some((k, s)) = parts(tx, c, t)? {
            held.push((*c, k, s, tx.core.ix.found.get(c).cloned().unwrap_or_default()));
        }
    }
    let rests: BTreeMap<KeyId, [u8; 32]> = tx.core.ix.said.by().get(t).into_iter().flatten().filter_map(|c| tx.core.ix.said.get(c)).flat_map(|p| &p.keys.records).map(|(id, r)| (*id, osis_keys::rest(t, r))).collect();
    let mut ring = tx.core.ring_for(t);
    while held.iter_mut().any(|(_, k, s, f)| ring.open(t, k, s, |id| rests.get(id).copied(), f)) {}
    for (c, _, _, f) in held {
        tx.core.ix.found.put(Founds(()), c, f);
    }
    Ok(hold(tx, t, &ring))
}

/// Keeps what `ring` holds of `t` that this node does not: whether there was any.
pub(crate) fn hold(tx: &mut Tx<'_>, t: &Tid, ring: &Ring) -> bool {
    let derived = tx.core.derived_keys(t);
    // none a writer's ring drew or derived and no commit names
    let names: BTreeSet<KeyId> = tx.core.ix.said.by().get(t).into_iter().flatten().filter_map(|c| tx.core.ix.said.get(c)).flat_map(|p| p.keys.records.keys().copied().chain(p.keys.carries.values().flatten().copied()).chain(p.at())).collect();
    let mut new = false;
    for (id, k, rest) in ring.keys(t).filter(|(id, ..)| names.contains(*id) && !derived.contains_key(*id)) {
        new |= tx.core.ix.opened.put(Opened(()), (*t, *id), Secret::Key(k.clone(), *rest));
    }
    for (id, s, rest) in ring.roles_alone(t) {
        if !matches!(tx.core.ix.opened.get(&(*t, *id)), Some(Secret::Key(..))) {
            new |= tx.core.ix.opened.put(Opened(()), (*t, *id), Secret::Roles(s.clone(), *rest));
        }
    }
    new
}
