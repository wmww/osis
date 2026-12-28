//! Test hooks: `#[doc(hidden)] pub` because the crate's `tests/it` calls them.

use super::maps::{Indexed, Table};
use super::Engine;
use crate::error::{Error, Result};
use osis_base::{Ak, CommitId, Tid};
use std::collections::{BTreeMap, BTreeSet};

/// What a node holds of a thing's secrets (`Engine::secrets_held`).
#[doc(hidden)]
#[derive(Default)]
pub struct SecretsHeld {
    pub keys: BTreeSet<osis_base::KeyId>,
    pub roles: BTreeSet<osis_base::KeyId>,
    /// Those that open content.
    pub reads: Vec<osis_crypto::Secret32>,
    pub opens: Vec<osis_crypto::Secret32>,
}

/// The family of local key `k`: up to its first `/`, else 3 bytes (`Engine::local_census`,
/// `Engine::rows`).
pub(crate) fn family(k: &[u8]) -> &[u8] {
    let end = k.iter().position(|b| *b == b'/').map_or(3.min(k.len()), |p| (p + 1).min(k.len()));
    k.get(..end).unwrap_or(k)
}

impl Engine {
    /// Tests only: actor `t` as the permissions units it reaches would bring it to one that holds nothing of it, each
    /// role commit after those it rests on (`take_shown`): `t`'s, those of whoever signed them or has a role there, and
    /// so on.
    #[doc(hidden)]
    pub fn reached_shown(&mut self, t: &Tid) -> Result<Vec<osis_blob::Certificates>> {
        let mut roles: Vec<_> = self.commit_ids().into_iter().filter_map(|c| Some((self.header(&c).filter(|h| h.kind.is_role())?, c))).collect();
        roles.sort_by_key(|(h, _)| h.ts);
        let (mut of, mut go) = (BTreeSet::new(), vec![*t]);
        while let Some(x) = go.pop() {
            if !of.insert(x) {
                continue;
            }
            go.extend(self.core.created(&x).and_then(|r| r.mint_admin()));
            go.extend(self.core.things_of(&x));
            go.extend(roles.iter().filter(|(h, _)| h.things().contains(&x)).map(|(h, _)| h.author()));
            go.extend(self.core.ix.held.actors_of(&x).copied());
        }
        let on = roles.into_iter().filter(|(h, _)| h.things().iter().any(|t| of.contains(t)));
        on.map(|(_, c)| self.shown(&[c].into())).collect()
    }

    /// Tests only: an exact copy of this engine as it stands, on `clock`, sharing no mutable
    /// state with it (notes/test-harnesses.md, Copied worlds): its store over test copies of the backend
    /// and root (`osis_store::Store::test_copy`), its indexes, caches and memos, its rngs
    /// continuing the same streams (`NodeRng::test_copy`). It goes on exactly as this one would.
    /// Not copied: event subscribers and commit listeners (their owner subscribes and listens
    /// again). Never in a product: the copy is the same node, its identity, session and rng
    /// stream twice, so the two would reuse nonces, counters and commit IDs. Called inside a
    /// world copy (`osis_base::copying`) to copy several nodes and what they share as one.
    #[doc(hidden)]
    pub fn test_copy(&self, clock: std::sync::Arc<dyn osis_base::Clock>) -> Result<Engine> {
        // the whole check, where owed, is a past the copies share (`Checks::copied`)
        #[cfg(debug_assertions)]
        let whole = self.own_whole_due();
        osis_base::copying::copying(|| {
            #[cfg(debug_assertions)]
            let mut core = self.core.test_copy();
            #[cfg(not(debug_assertions))]
            let core = self.core.test_copy();
            #[cfg(debug_assertions)]
            if whole {
                core.unchecked = Default::default();
            }
            Ok(Engine {
                instance: self.instance,
                store: self.store.test_copy()?,
                blobs: self.blobs.clone().test_copy(clock.clone())?,
                blob_stamps: self.blob_stamps.clone(),
                depth: 0,
                shut: self.shut,
                store_rng: self.store_rng.test_copy(),
                rng: self.rng.test_copy(),
                core,
                eph: self.eph.clone(),
                clock,
                #[cfg(debug_assertions)]
                checks: self.checks.copied(whole),
            })
        })
    }

    /// Commits `m` past the writer's rules, as a hostile node would: its role check, commit
    /// shape rules and refusal to emit a delta it judges invalid. A receiver's judgment of what
    /// no writer makes can be tested so.
    #[doc(hidden)]
    pub fn commit_hostile(&mut self, mut m: crate::Mutation) -> Result<Option<CommitId>> {
        m.unchecked();
        self.core.faults.forged.clear();
        let was = std::mem::replace(&mut self.core.faults.skip_writer_rules, true);
        let r = self.commit(m);
        self.core.faults.skip_writer_rules = was;
        r
    }

    /// Commit `id` as sent, built while `skip_writer_rules` was set (tests: what
    /// this node's own copy may have dropped of it); since the last `commit_hostile` began.
    #[doc(hidden)]
    pub fn take_forged(&mut self, id: &CommitId) -> Option<Vec<u8>> {
        self.core.faults.forged.remove(id)
    }

    /// Every read key and every other roles secret this node opened, of any thing (tests).
    #[doc(hidden)]
    pub fn all_secrets_held(&self) -> (Vec<osis_crypto::ReadKey>, Vec<osis_crypto::Secret32>) {
        let (mut keys, mut roles) = (Vec::new(), Vec::new());
        for (_, s) in self.core.ix.opened.iter() {
            match s {
                crate::keys::Secret::Key(k, _) => keys.push(k.clone()),
                crate::keys::Secret::Roles(s, _) => roles.push(s.clone()),
            }
        }
        (keys, roles)
    }

    /// The roles secret of the key this node writes `t` under, by which it seals the path it states
    /// (tests).
    #[doc(hidden)]
    pub fn path_secret(&self, t: &Tid) -> Option<osis_crypto::Secret32> {
        self.core.write_key(t).map(|k| k.1.roles_secret())
    }

    /// Whether key `k` of `t` is held.
    #[doc(hidden)]
    pub fn opens(&self, t: &Tid, k: &osis_base::KeyId) -> bool {
        self.judged(|st| st.read_key(t, k).is_some())
    }

    /// The keys of `t` this node holds a secret of, one it opens alone and one it has a roles secret of
    /// alone apart, and every secret a wrap under them opens by.
    #[doc(hidden)]
    pub fn secrets_held(&self, t: &Tid) -> SecretsHeld {
        use crate::keys::Secret;
        self.judged(|st| {
            let mut out = SecretsHeld::default();
            for (id, s) in st.opened(t) {
                match s {
                    Secret::Key(k, _) => {
                        out.keys.insert(id);
                        out.reads.push(k.secret().clone());
                        out.opens.extend([k.secret().clone(), k.roles_secret()]);
                    }
                    Secret::Roles(r, _) => {
                        out.roles.insert(id);
                        out.opens.push(r.clone());
                    }
                }
            }
            for (id, (_, k)) in st.derived_keys(t).iter() {
                if out.keys.insert(*id) {
                    out.reads.push(k.secret().clone());
                    out.opens.extend([k.secret().clone(), k.roles_secret()]);
                }
            }
            out
        })
    }

    /// How this node stands to `t`'s keys: how many are current, how many of those it opens, whether it owes
    /// a rotation, and how many seals it may add.
    #[doc(hidden)]
    pub fn keys_stand(&self, t: &Tid) -> (usize, usize, bool, usize) {
        self.judged(|st| {
            let now = st.thing_keys(t).current();
            (now.len(), now.iter().filter(|k| st.read_key(t, k).is_some()).count(), st.writes_keys(t) && st.rotation_why(t).is_some(), st.seals_owed(t).len())
        })
    }

    /// Rotates `t` as a hostile writer would: the new key sealed to those of `sealed` alone.
    #[doc(hidden)]
    pub fn rotate_sealing_only(&mut self, t: &Tid, sealed: &[osis_base::Tid]) -> Result<()> {
        let (t, sealed) = (*t, sealed.to_vec());
        self.run(|tx| {
            let mut w = crate::keys::act::KeyWrite::new(&tx.core.st, t, |r| r.retain(|a, _| sealed.contains(a)));
            w.rotate(tx, false)?;
            crate::keys::act::commit(tx, crate::Mutation::new(), w, &mut crate::flows::Done::default())
        })
    }

    /// Rotates `t` as a hostile writer would, `lies` made of what it writes at the new key, which is given.
    #[doc(hidden)]
    pub fn rotate_lying(&mut self, t: &Tid, lies: impl FnOnce(&osis_base::KeyId, &mut osis_schema::core_types::Keys, &mut osis_schema::core_types::Secrets)) -> Result<osis_base::KeyId> {
        let t = *t;
        let (k, m) = self.run(|tx| {
            let mut w = crate::keys::act::KeyWrite::new(&tx.core.st, t, |_| ());
            w.rotate(tx, false)?;
            let k = w.made.keys.records.keys().next().copied().ok_or(Error::Misuse("no key made"))?;
            lies(&k, &mut w.made.keys, &mut w.made.secrets);
            let mut m = crate::Mutation::new();
            w.put(&mut m)?;
            Ok((k, m))
        })?;
        self.commit_hostile(m).map(|_| k)
    }

    /// The current keys of `t` in this node's reading.
    #[doc(hidden)]
    pub fn current_keys(&self, t: &Tid) -> BTreeSet<osis_base::KeyId> {
        self.core.thing_keys(t).current()
    }

    /// Whether held commit `c` made a key.
    #[doc(hidden)]
    pub fn makes_key(&self, c: &CommitId) -> bool {
        self.core.ix.said.get(c).is_some_and(|s| !s.keys.records.is_empty())
    }

    /// Whether an act is undecided with nothing trusted (spec/validity.md §5.3).
    #[doc(hidden)]
    pub fn unsettled(&self) -> bool {
        self.core.perm().unsettled().is_some()
    }

    /// `State::fork_pending`.
    #[doc(hidden)]
    pub fn pending_on_a_fork(&self, t: &Tid) -> bool {
        self.core.fork_pending(t)
    }

    /// How many held role commits lost a part.
    #[doc(hidden)]
    pub fn role_commits_dropped(&self) -> usize {
        self.core.ix.commits.iter().filter(|(_, m)| m.header.role.is_some() && m.dropped_parts().next().is_some()).count()
    }

    /// The keys of `t` whose parts are kept here (spec/keys.md §9).
    #[doc(hidden)]
    pub fn unspent_keys(&self, t: &Tid) -> BTreeSet<osis_base::KeyId> {
        self.core.unspent(t).keys.clone()
    }

    /// The keys of `t` this node's own reading alone keeps.
    #[doc(hidden)]
    pub fn unspent_here(&self, t: &Tid) -> BTreeSet<osis_base::KeyId> {
        self.core.read_unspent(&self.core.thing_keys(t)).keys
    }

    /// The keys whose histories hold `k` of `t`.
    #[doc(hidden)]
    pub fn carriers_of(&self, t: &Tid, k: &osis_base::KeyId) -> BTreeSet<osis_base::KeyId> {
        self.core.thing_keys(t).carries.iter().filter(|x| x.1.contains(k)).map(|x| *x.0).collect()
    }

    /// Whether `actor` has write on `t` in this node's own reading.
    #[doc(hidden)]
    pub fn writes_by(&self, t: &Tid, actor: &Tid) -> bool {
        self.core.role_now(actor, t) >= Some(osis_base::Role::Write)
    }

    /// Everything it keeps of keys that no outsider may have: the actors behind a thing, seeds and inner authors (tests plant and look for it).
    #[doc(hidden)]
    pub fn behind_kept(&self) -> String {
        format!("{:?} {:?} {:?}", self.core.ix.hidden.iter().collect::<Vec<_>>(), self.core.ix.held_seeds.iter().map(|x| *x.0).collect::<Vec<_>>(), self.core.ix.inner_authors.iter().collect::<Vec<_>>())
    }

    /// Whether key `k` of `t` counts in this node's reading, or is derived.
    #[doc(hidden)]
    pub fn key_counts(&self, t: &Tid, k: &osis_base::KeyId) -> bool {
        self.core.key_counts(t, k)
    }

    /// Rotates `t`, whether or not that is due.
    #[doc(hidden)]
    pub fn rotate_now(&mut self, t: &Tid) -> Result<()> {
        self.run(|tx| crate::keys::act::rotate(tx, *t, &mut crate::flows::Done::default()))
    }

    /// How many seals are missing at `t`'s keys that this node may add.
    #[doc(hidden)]
    pub fn seals_owed(&self, t: &Tid) -> usize {
        self.core.seals_owed(t).len()
    }

    /// Grants as thing `author`, by a key held for it (a link's), which no flow does with a grant of its choosing.
    #[doc(hidden)]
    pub fn grant_as(&mut self, author: Tid, target: Tid, actor: osis_base::Tid, grant: &osis_schema::core_types::Grant) -> Result<crate::flows::Done> {
        self.grant_signed_then(Some(author), target, actor, grant, crate::flows::grants::History::All, |_| Ok(()))
    }

    /// Revokes the grants of `actors` on `t`, all in one commit.
    #[doc(hidden)]
    pub fn revoke_all(&mut self, t: &Tid, actors: &[osis_base::Tid]) -> Result<crate::flows::Done> {
        let (first, others) = actors.split_first().ok_or(Error::Misuse("nobody"))?;
        self.revoke_signed_then(None, t, &crate::flows::grants::Lowering { actor: *first, new: None, retain: None }, others, |_| Ok(()))
    }

    /// Signs a role commit on `t` as a hostile node would, with the list `list` where it has one: its `roles.0` writes `grants`,
    /// a revoke ending an entry no commit made, and its header says `retains` retain.
    #[doc(hidden)]
    pub fn sign_role(&mut self, t: &Tid, list: Option<&[CommitId]>, grants: &[(osis_base::Tid, Option<osis_schema::core_types::Grant>)], retains: &[osis_base::Tid]) -> Result<Option<CommitId>> {
        let mut m = crate::Mutation::new();
        let dot = osis_crdt::Dot::new(osis_crdt::Source::commit(CommitId([9; 32])), 1);
        for (a, g) in grants {
            match g {
                Some(g) => crate::flows::put_grant(&mut m, *t, *a, g)?,
                None => m.dead_resets.entry((*t, crate::flows::ak("roles.0")?)).or_default().push((dot.clone(), crate::apply::validity::entry_key(a))),
            }
        }
        m.retains = retains.to_vec();
        if let Some(l) = list {
            m.list(osis_perm::CommitList::new(l.iter().copied()));
        }
        self.commit_hostile(m)
    }

    /// Signs a role commit on `t` granting `actor` `grant` as `author`, whatever gives it, as a hostile writer.
    #[doc(hidden)]
    pub fn grant_by(&mut self, t: &Tid, actor: osis_base::Tid, grant: &osis_schema::core_types::Grant, author: Tid) -> Result<Option<CommitId>> {
        let mut m = crate::Mutation::new();
        crate::flows::put_grant(&mut m, *t, actor, grant)?;
        m.author(author);
        self.commit_hostile(m)
    }

    /// Signs a succession of `f` naming `names`, as a hostile writer: a lower one, or a whole one. The commit, whatever this node makes
    /// of it.
    #[doc(hidden)]
    pub fn succeed_naming(&mut self, f: Tid, names: &[CommitId], lower: bool) -> Result<Vec<u8>> {
        use osis_schema::core_types::{Gives, SUCCESSION, Succession};
        let level = if lower { osis_base::Role::Write } else { osis_base::Role::Admin };
        let by = self.core.acting_keys(&f, level).ok_or(Error::NotActor(f))?;
        let key = self.run(|tx| Ok(osis_crypto::ActorSecret::from_seed(&osis_crypto::Secret32::random(&mut *tx.rng)).key().clone()))?;
        let gives = if lower { Gives::Lower { write: key, read: None } } else { Gives::Whole(osis_base::LevelKeys { admin: key, write: None, read: None }) };
        let mut m = crate::Mutation::new();
        m.set(f, &SUCCESSION, &Succession::new(gives, None))?;
        m.head = Some(osis_commit::RoleHead { basis: names.to_vec(), ..Default::default() });
        m.author(f);
        m.signed(by, level);
        let r = self.commit_hostile(m);
        self.core.faults.forged.pop_last().map(|x| x.1).ok_or(()).or_else(|()| r.and(Err(Error::Misuse("nothing was signed"))))
    }

    /// Names `f`, an actor of `a`, on `x` as if it were one of that one, as a hostile admin of `x` would.
    #[doc(hidden)]
    pub fn claim_actor(&mut self, a: &Tid, x: &Tid, f: Tid) -> Result<()> {
        self.run(|tx| {
            let opener = tx.core.ix.hidden.iter().filter(|(_, p)| p.thing == *a).find_map(|(_, p)| p.actors.get(&osis_base::Weak(f)).copied()).ok_or(Error::NotActor(f))?;
            crate::keys::act::name_actor(tx, x, f, opener)
        })
    }

    /// The actors that `t`'s `actor.0` names, truly or not.
    #[doc(hidden)]
    pub fn claims(&self, t: &Tid) -> BTreeSet<Tid> {
        self.core.actors_claimed(t).collect()
    }

    /// Signs a vouch on `t` naming `names` against `against`, as a hostile writer.
    #[doc(hidden)]
    pub fn sign_words(&mut self, t: &Tid, names: &[CommitId], against: &[CommitId]) -> Result<Option<CommitId>> {
        let mut m = crate::Mutation::new();
        m.set(*t, &osis_schema::core_types::VOUCHES, &self.wall())?;
        m.list(osis_perm::CommitList::new(names.iter().copied()));
        m.against = against.to_vec();
        m.level = self.core.node_role(t).filter(|r| *r >= osis_base::Role::Write);
        self.commit_hostile(m)
    }

    /// The keys of `t` that can not be judged here yet (spec/keys.md §1 Frozen).
    #[doc(hidden)]
    pub fn frozen(&self, t: &Tid) -> BTreeSet<osis_base::KeyId> {
        self.core.thing_keys(t).frozen.iter().copied().collect()
    }

    /// The latest `ts` this node made or applied: no commit it made or took since is at or before it (tests
    /// telling what a node had heard when it sent something).
    #[doc(hidden)]
    pub fn clock_last(&self) -> osis_base::Ts {
        self.core.hlc.last()
    }

    /// Commits this node made itself among those it holds (tests capping a node's own writes:
    /// a loop of duties writing without end).
    #[doc(hidden)]
    pub fn own_commit_count(&self) -> usize {
        self.core.ix.commits.values().filter(|m| m.origin == crate::events::Origin::Local).count()
    }

    /// The store's local rows and blobs by kind (a row's key up to its first `/`, else 3 bytes;
    /// node sync's `y/` rows by their next byte too): count and key plus value bytes. Tests
    /// counting what grows (notes/growth.md).
    #[doc(hidden)]
    pub fn local_census(&mut self) -> Result<std::collections::BTreeMap<String, (usize, usize)>> {
        let rows = self.read(|tx| Ok(tx.txn.scan_local(b"", b"", usize::MAX)?))?;
        let mut out = std::collections::BTreeMap::<String, (usize, usize)>::new();
        for (k, v) in rows {
            let e = out.entry(String::from_utf8_lossy(family(&k)).into_owned()).or_default();
            e.0 += 1;
            e.1 += k.len() + v.len();
        }
        Ok(out)
    }

    /// Every logical store row by family (`Transaction::census`): count and key plus value
    /// bytes. Tests counting what a thing costs (notes/thing-cost.md).
    #[doc(hidden)]
    pub fn census(&mut self) -> Result<std::collections::BTreeMap<String, (usize, usize)>> {
        self.read(|tx| Ok(tx.txn.census()?))
    }


    /// What an attacker holding this node's device recovers from everything `backend` recorded
    /// (`osis_store::attack`): the
    /// current tree's keys, the unit read secrets this node's code computes now, blobs and wraps
    /// opened as osis-blob does. Shredding tests.
    #[doc(hidden)]
    pub fn forensic(&mut self, backend: &osis_store::MemoryBackend) -> Result<Vec<osis_store::Recovered>> {
        let mut keys = self.store.forensic_keys()?;
        keys.extend(self.blobs.begin().forensic_keys()?);
        let mut ev = osis_store::Evidence::of(keys, backend);
        let tids: std::collections::BTreeSet<Tid> = self.all_aspects()?.into_iter().map(|(t, _)| t).collect();
        for t in tids {
            ev.secrets.extend(self.core.read_keys_of(&t).iter().map(|(_, k)| *k.secret().expose()));
            ev.secrets.extend(self.core.roles_secrets(&t).iter().map(|s| *s.expose()));
        }
        Ok(osis_store::attack(&ev, Some(&FORENSIC_CIPHERS)))
    }

    /// Keeps every body: no purge-on-replace cover or drop, its table gone until a reload
    /// (tests: an oracle for the earliest superseder of each write, spec/crdt.md §4.8).
    #[doc(hidden)]
    pub fn keep_bodies(&mut self) {
        self.core.tables.none = None;
    }


    /// Drops nothing until a reload, spent keys among it (tests: what an oracle of what is needed holds).
    #[doc(hidden)]
    pub fn keep_all(&mut self) {
        self.core.tables.drops = None;
    }

    /// Whether the delta of `(tid, ak)` in `c` is valid here (`None`: no such delta). Tests: the
    /// order harness reads an invalid body's facts.
    #[doc(hidden)]
    pub fn body_valid(&self, c: &CommitId, tid: &Tid, ak: &Ak) -> Option<bool> {
        let m = self.core.ix.commits.get(c)?;
        let ai = m.aspect(tid, ak)?;
        self.part_valid(c, ai)
    }

    /// Whether part `ai` of `c` is valid here.
    #[doc(hidden)]
    pub fn part_valid(&self, c: &CommitId, ai: usize) -> Option<bool> {
        let m = self.core.ix.commits.get(c)?;
        Some(m.valid().get(ai).copied().unwrap_or(true))
    }

    /// How many bodies of `(tid, ak)` are held.
    #[doc(hidden)]
    pub fn held_bodies(&self, tid: &Tid, ak: &Ak) -> usize {
        self.held_body_ids(tid, ak).len()
    }

    /// The commits whose body of `(tid, ak)` is held.
    #[doc(hidden)]
    pub fn held_body_ids(&self, tid: &Tid, ak: &Ak) -> Vec<CommitId> {
        self.core.ix.by_aspect.get(&(*tid, ak.clone())).into_iter().flatten().map(|(_, c)| *c).filter(|c| crate::retention::held_part(&self.core, c, tid, ak).is_some()).collect()
    }

    /// The held body of `c` on `(tid, ak)`, its pieces joined (diagnosis: what a commit carries,
    /// gone writes and copies included).
    #[doc(hidden)]
    pub fn body_fragment(&mut self, c: &CommitId, tid: &Tid, ak: &Ak) -> Result<Option<osis_crdt::Fragment>> {
        let (c, tid, ak) = (*c, *tid, ak.clone());
        self.read(|tx| {
            let Some(ai) = tx.core.ix.commits.get(&c).and_then(|m| m.aspect(&tid, &ak)) else { return Ok(None) };
            let mut out: Option<osis_crdt::Fragment> = None;
            crate::apply::each_held_piece(tx, &c, ai, &mut |_, f| {
                match &mut out {
                    Some(o) => {
                        o.join(f);
                    }
                    None => out = Some(f),
                }
                Ok(())
            })?;
            Ok(out)
        })
    }

    /// Where a value the delta of `c` on `(tid, ak)` wrote is still held, in the state or in a held
    /// body of the aspect, as a word for a message.
    #[doc(hidden)]
    pub fn value_held_of(&mut self, c: &CommitId, tid: &Tid, ak: &Ak) -> Result<Option<String>> {
        let Some((h, ai)) = self.core.ix.commits.get(c).and_then(|m| Some((m.header.clone(), m.aspect(tid, ak)?))) else { return Ok(None) };
        let owned = crate::retention::writes_of(&h, c, ai);
        let carries = |f: &osis_crdt::Fragment| {
            let mut g = f.clone();
            g.remove_gone(&|d| owned.iter().any(|o| o.owns(d)));
            g != *f
        };
        if self.state(tid, ak)?.is_some_and(|f| carries(&f)) {
            return Ok(Some("the state".into()));
        }
        let bodies: Vec<CommitId> = self.core.ix.by_aspect.get(&(*tid, ak.clone())).into_iter().flatten().map(|x| x.1).collect();
        for b in bodies {
            if self.body_fragment(&b, tid, ak)?.is_some_and(|f| carries(&f)) {
                return Ok(Some(format!("body {b:?}")));
            }
        }
        Ok(None)
    }

    /// The commits this node pends that it may not pend at quiet, and why (the quiet checks of
    /// the osis world and the osis-sync harness; notes/pending.md, The rule): at quiet a node
    /// pends a commit only on a local input not in hand (`Drift`, `Fault`, `Parked`, `Outside`,
    /// or a `Basis` nobody holds), and
    /// only while something carries it (`apply::carriers`: a carrier row or the memory lane).
    /// What sources serve has come at quiet.
    #[doc(hidden)]
    pub fn pends_at_quiet(&mut self) -> Result<Vec<(CommitId, crate::Reason)>> {
        use crate::Reason;
        let pending = self.pending();
        self.read(|tx| {
            let mut j = crate::engine::judge::Judge::of(tx);
            Ok(pending
                .into_iter()
                .filter(|(c, r)| {
                    let local = match r {
                        Reason::Drift | Reason::Fault | Reason::Parked | Reason::Outside(_) => true,
                        Reason::MissingKey(_) | Reason::Unauthored(_) => false,
                        Reason::Basis { .. } | Reason::Ungranted(_) | Reason::MissingChain(_) | Reason::UnknownCreated(_) | Reason::WaitBlobs | Reason::Unexamined => false,
                    };
                    let carried = j.st().ix.carriers.contains_key(c) || crate::apply::carriers::in_memory_lane(&mut j, c);
                    !(local && carried)
                })
                .collect())
        })
    }


    /// Drops the cached state of `(tid, ak)` and its loaded pages: a new session holds neither.
    /// Tests of what an operation loads, each in a new session without a restart (each restart
    /// is an end of history, checked whole).
    #[doc(hidden)]
    pub fn forget_cached(&mut self, tid: &Tid, ak: &Ak) {
        let k = (*tid, ak.clone());
        self.core.states.remove(&k);
        self.core.pages.remove(&k);
    }


    /// Aspect rebuilds run so far. Tests: a validity change on a signal rebuilds nothing.
    #[doc(hidden)]
    pub fn rebuilds(&self) -> u64 {
        self.core.faults.rebuilds
    }

    /// Every applied commit with its parts not received here (`commit_ids` with
    /// `Hold::Missing`): two nodes holding one commit may hold different parts of it.
    #[doc(hidden)]
    pub fn commit_parts_missing(&self) -> BTreeMap<CommitId, std::collections::BTreeSet<usize>> {
        self.core.ix.commits.iter().map(|(id, m)| (*id, m.missing_parts().collect())).collect()
    }

    /// The indexes open rebuilds, field by field (tests: a load from the persisted index equals a
    /// rebuild from the commit records; harnesses compare with `IndexDigest::diff`).
    #[doc(hidden)]
    pub fn index_digest(&self) -> IndexDigest {
        self.core.index_digest()
    }

    /// What this node derives and what it owes, by kind and then by key, as text: what a node opened again over the
    /// same store must come to as well. Every index but those declared this run's alone (`declare::indexes`,
    /// `= session`), every table's verdicts, and what sync is asked for. Empty transactions settle it first.
    #[doc(hidden)]
    pub fn standing(&mut self) -> Result<BTreeMap<&'static str, BTreeMap<String, String>>> {
        self.reexamine()?;
        self.run(|_| Ok(()))?;
        Ok(self.core.standing())
    }

    /// The role timelines' verdicts per thing (grants, applied and dropped grant writes): of the components as held (`false`) or of one from-scratch
    /// evaluation of the held set (tests: restored walks equal a from-scratch evaluation).
    #[doc(hidden)]
    pub fn perm_digest(&self, from_scratch: bool) -> String {
        self.core.perm_digest(from_scratch)
    }

    /// Whether a grant write of commit `c` on `t` applies in the settled walk (tests).
    #[doc(hidden)]
    pub fn grant_write_applied(&self, t: &Tid, c: &CommitId) -> bool {
        self.core.writes_of(c).iter().any(|(w, _)| self.core.perm().on(t).applies(w) == Some(true))
    }

    /// The first held commit whose flags differ from what judging it now gives (tests: after an
    /// open from the persisted index, every judgment input a body gave is there). Decodes every
    /// header.
    #[doc(hidden)]
    pub fn misjudged(&self) -> Option<String> {
        crate::apply::validity::misjudged(&self.core)
    }
}

/// The indexes `IndexDigest::tables` holds as entries, by name (`declare::indexes`).
fn tables(ix: &super::Indexes) -> Vec<(&'static str, &dyn Table)> {
    let mut out = Vec::new();
    ix.tables("", &mut out);
    out
}

/// A commit's `CommitDigest`, its `rest` empty, and what `rest` shows.
fn commit_digest(m: &super::Meta) -> (CommitDigest, (&osis_base::Time, &crate::events::Origin, &super::View)) {
    let n = m.parts();
    let d = CommitDigest { kind: m.view.kind, valid: m.valid().to_vec(), dropped: m.dropped_parts().map(|x| x.0).collect(), stripped: m.stripped_parts().collect(), own_live: (0..n).filter(|ai| m.own_live(*ai)).collect(), missing: m.missing_parts().collect(), rest: String::new() };
    (d, (&m.received, &m.origin, &*m.view))
}

/// The role timelines' verdicts `Core::perm_digest` shows: per held thing its grants (`None`: no
/// timeline), then every applied grant write and every held one not applied, and the keyless
/// grants.
type PermParts = (Vec<(Tid, BTreeMap<Tid, osis_perm::Values>)>, BTreeSet<osis_perm::WriteId>, BTreeSet<osis_perm::WriteId>);

impl super::Core {
    /// `Engine::index_digest`.
    pub(crate) fn index_digest(&self) -> IndexDigest {
        let ix = &self.ix;
        let commits = ix.commits.iter().map(|(id, m)| {
            let (mut d, rest) = commit_digest(m);
            d.rest = format!("{:?} {:?} {:?}", rest.0, rest.1, rest.2);
            (*id, d)
        }).collect();
        let mut snapshots: BTreeMap<CommitId, Vec<(Tid, Ak, String)>> = BTreeMap::new();
        for ((t, a), v) in ix.snapshots.iter() {
            for s in v.values() {
                snapshots.entry(s.1).or_default().push((*t, a.clone(), format!("{s:?}")));
            }
        }
        let tables: BTreeMap<&'static str, Vec<(String, String)>> = tables(ix).into_iter().map(|(n, t)| (n, t.entries())).collect();
        IndexDigest { commits, held: self.held_digest(), snapshots, tables }
    }

    /// `Engine::standing`.
    fn standing(&self) -> BTreeMap<&'static str, BTreeMap<String, String>> {
        let d = self.index_digest();
        let mut out: BTreeMap<&'static str, BTreeMap<String, String>> = BTreeMap::new();
        let mut put = |n: &'static str, of: Vec<(String, String)>| out.entry(n).or_default().extend(of);
        put("commits", d.commits.iter().map(|(c, x)| (format!("{c:?}"), format!("{x:?}"))).collect());
        put("held", d.held.iter().map(|(t, x)| (format!("{t:?}"), format!("{x:?}"))).collect());
        put("snapshots", d.snapshots.iter().map(|(c, x)| (format!("{c:?}"), format!("{x:?}"))).collect());
        put("grants", self.perm_digest(false).lines().map(|l| (l.to_string(), String::new())).collect());
        d.tables.into_iter().for_each(|(n, of)| put(n, of));
        let mut apart = Vec::new();
        self.ix.apart(&mut apart);
        apart.into_iter().for_each(|(n, t)| put(n, t.entries()));
        // destructured: a new field fails to compile until it is compared, or said here to be none of this
        let super::Core {
            st,
            tables,
            pend,
            duties,
            // the clock, and who this run is
            hlc: _, mono: _, place: _, session: _, expiring: _, later_sessions: _, batch: _, alone: _,
            // its record is compared as the timeline's answers
            trusted: _,
            // caches of the store and of what is compared here
            states: _, store_rows: _, pages: _, decoded: _, touches: _, bounds: _, tree_roots: _, units: _, facade: _, closure: _,
            // a transaction's work, empty between them
            work: _, own_owed: _, own_partway: _,
            // who listens, and what a read of this run missed
            events: _, listeners: _, refs_watched: _, missed: _, fell: _,
            // what faulted, tried again at an open
            drops_aside: _, covers_aside: _,
            // each with memos, and waits of this run's passes
            flows: _, asked: _, applying: _, vouches: _, compaction: _,
            faults: _,
            #[cfg(debug_assertions)]
            unchecked: _,
        } = self;
        // the redelivery table says what is still to be named again, and an open names it all
        // (issues/redeliver-reopens-at-every-open.md)
        // one that stays calls for nothing: a row of a thing gone may stand until the needed table is next moved
        let acts = |n: &str, v: &str| n != "needed" || v != "Some(Stays)";
        tables.standing().into_iter().filter(|(n, _)| *n != "redeliver").for_each(|(n, of)| put(n, of.into_iter().filter(|x| acts(n, &x.1)).collect()));
        put("pend", pend.as_ref().map(|t| t.standing()).unwrap_or_default());
        put("keys owed", duties.standing());
        put("trusted", vec![(format!("{:?}", st.perm.peek().kept()), String::new())]);
        put("schemas", st.schemas.iter().map(|(k, _)| (k.clone(), String::new())).collect());
        out
    }

    /// `IndexDigest::held`.
    fn held_digest(&self) -> BTreeMap<Tid, (Vec<CommitId>, bool)> {
        let ix = &self.ix;
        ix.held.all_things().into_iter().map(|t| {
            // sorted: the held set keeps arrival order, which nothing it answers depends on
            let mut cs: Vec<CommitId> = ix.held.grants_on(&t).map(|x| x.id).chain(ix.held.successions(&t).map(|s| s.it.id)).collect();
            cs.sort();
            (t, (cs, ix.held.created(&t).is_some()))
        }).collect()
    }

    /// Whether `index_digest` and `perm_digest(false)` of `self` and `o` are equal, compared
    /// without text (`Engine::check_index`; its failure message shows the digests). At least as
    /// strict as the digests: snapshots compared in their held order.
    pub(crate) fn same_index(&self, o: &Self) -> bool {
        let (a, b) = (&self.ix, &o.ix);
        a.commits.len() == b.commits.len()
            && a.commits.iter().zip(b.commits.iter()).all(|((x, m), (y, n))| x == y && commit_digest(m) == commit_digest(n))
            && self.held_digest() == o.held_digest()
            && a.snapshots.entries() == b.snapshots.entries()
            && tables(a).iter().zip(tables(b).iter()).all(|((_, x), (_, y))| x.same(*y))
            && self.perm_parts(false) == o.perm_parts(false)
    }

    /// `PermParts` of the components as held (`false`) or of one from-scratch evaluation.
    fn perm_parts(&self, from_scratch: bool) -> PermParts {
        let held = &self.ix.held;
        // from scratch: one update over every held commit and record, under the same trust set
        let full = from_scratch.then(|| {
            let mut p = osis_perm::Perm::default();
            p.resume(self.perm().kept());
            let things = held.all_things();
            let records: Vec<_> = things.iter().filter_map(|t| Some((*t, Some(held.created(t)?.mint_admin().unwrap_or(*t))))).collect();
            let actors: Vec<_> = things.iter().filter_map(|t| Some((*t, Some(osis_perm::Keys::of(held.created(t)?.keys()?))))).collect();
            let commits: Vec<_> = self.ix.commits.keys().filter_map(|c| crate::apply::validity::reading(self, c)).collect();
            let successions: Vec<_> = self.ix.commits.keys().filter_map(|c| self.succession(c)).collect();
            let carriers = self.ix.commits.keys().map(|c| (*c, self.carriers(c))).collect();
            p.sync(&osis_perm::Moves { records: &records, actors: &actors, gone: &[], commits: &commits, successions: &successions }, &carriers);
            p
        });
        let perm: &osis_perm::Perm = full.as_ref().unwrap_or_else(|| self.perm());
        let (mut grants, mut applied, mut dropped) = (Vec::new(), BTreeSet::new(), BTreeSet::new());
        for t in held.all_things() {
            grants.push((t, perm.grants(&t, osis_perm::Side::Own)));
            for g in held.grants_on(&t) {
                for (i, _) in &g.ops {
                    let w = osis_perm::WriteId(g.id, *i);
                    if perm.applies(&w) == Some(true) { &mut applied } else { &mut dropped }.insert(w);
                }
            }
        }
        (grants, applied, dropped)
    }

    /// `Engine::perm_digest`.
    pub(crate) fn perm_digest(&self, from_scratch: bool) -> String {
        use std::fmt::Write;
        let (grants, applied, dropped) = self.perm_parts(from_scratch);
        let mut out = String::new();
        for (t, r) in grants {
            let _ = writeln!(out, "{t:?} {r:?}");
        }
        let _ = writeln!(out, "applied {applied:?}\nnot applied {dropped:?}");
        out
    }
}

/// The indexes open rebuilds (`Engine::index_digest`): the parts harnesses tell apart typed,
/// keyed by commit, snapshot or thing; every other index by name, as its entries in key order
/// (each its key's and its value's `Debug` text, `Table::entries`).
#[doc(hidden)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexDigest {
    pub commits: BTreeMap<CommitId, CommitDigest>,
    /// Per thing perm's held set reads: its grant commits, sorted, and whether its creation record
    /// is held.
    pub held: BTreeMap<Tid, (Vec<CommitId>, bool)>,
    /// Per snapshot: its `snapshots` entries, with their aspect.
    pub snapshots: BTreeMap<CommitId, Vec<(Tid, Ak, String)>>,
    pub tables: BTreeMap<&'static str, Vec<(String, String)>>,
}

/// One commit of `IndexDigest::commits`.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitDigest {
    pub kind: osis_commit::Kind,
    pub valid: Vec<bool>,
    /// Aspects whose deltas were all dropped.
    pub dropped: std::collections::BTreeSet<usize>,
    /// Aspects held as their leftover (`Hold::Leftover`), those none of whose own writes are gone (`Hold::Leftover::own_live`).
    pub stripped: std::collections::BTreeSet<usize>,
    pub own_live: std::collections::BTreeSet<usize>,
    pub missing: std::collections::BTreeSet<usize>,
    /// Received time, origin and view, as text.
    pub rest: String,
}

/// Where two `IndexDigest`s differ: one entry per commit, thing, snapshot, or key of a named
/// index (its `Debug` text).
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum IndexField {
    Commit(CommitId),
    Held(Tid),
    Snapshots(CommitId),
    Table(&'static str, String),
}

impl IndexDigest {
    /// Every field where `self` and `other` differ, in field order.
    pub fn diff(&self, other: &Self) -> Vec<IndexField> {
        // destructured: a new field fails to compile until it is compared
        let IndexDigest { commits, held, snapshots, tables } = self;
        let mut out = Vec::new();
        keyed(commits, &other.commits, IndexField::Commit, &mut out);
        keyed(held, &other.held, IndexField::Held, &mut out);
        keyed(snapshots, &other.snapshots, IndexField::Snapshots, &mut out);
        let names: BTreeSet<&'static str> = tables.keys().chain(other.tables.keys()).copied().collect();
        for n in names {
            let (a, b) = (table_entries(tables.get(n)), table_entries(other.tables.get(n)));
            keyed(&a, &b, |k: &str| IndexField::Table(n, k.to_string()), &mut out);
        }
        out
    }

    /// Field `f` of this digest as text (`None`: absent), for a failure message: a table's field
    /// is its key's whole entry.
    pub fn show(&self, f: &IndexField) -> Option<String> {
        let s = |x: Option<&dyn std::fmt::Debug>| x.map(|x| format!("{x:?}"));
        match f {
            IndexField::Commit(c) => s(self.commits.get(c).map(|x| x as _)),
            IndexField::Held(t) => s(self.held.get(t).map(|x| x as _)),
            IndexField::Snapshots(c) => s(self.snapshots.get(c).map(|x| x as _)),
            IndexField::Table(n, k) => table_entries(self.tables.get(n)).get(k.as_str()).map(|v| v.join(", ")),
        }
    }

    /// The first difference from `other` (`None`: equal), described: the field's whole entry on
    /// each side (a table's: its key's).
    pub fn first_diff(&self, other: &Self) -> Option<String> {
        let f = self.diff(other).into_iter().next()?;
        let (want, got) = (self.show(&f).unwrap_or("<none>".into()), other.show(&f).unwrap_or("<none>".into()));
        Some(format!("index {f:?}:\n  want {want}\n  got  {got}"))
    }
}

/// How blobs, wraps and sections open, as osis-blob and osis-commit open them (`Engine::forensic`).
const FORENSIC_CIPHERS: osis_store::Ciphers = osis_store::Ciphers {
    open: |blob, key| osis_blob::open(blob, &osis_crypto::Secret32::from_bytes(*key)).ok().map(|(_, p)| p),
    sections: |plain| {
        let Ok(env) = osis_commit::Envelope::decode(plain) else { return Vec::new() };
        let id = env.id();
        env.sections.into_iter().map(|s| (id, s.ciphertext)).collect()
    },
};

/// A table's entries by key text: the values of every key whose `Debug` reads alike (one,
/// unless two keys print alike), so a difference is found whatever the keys print.
fn table_entries(t: Option<&Vec<(String, String)>>) -> BTreeMap<&str, Vec<&str>> {
    let mut out: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (k, v) in t.into_iter().flatten() {
        out.entry(k.as_str()).or_default().push(v.as_str());
    }
    out
}

/// The keys of `a` and `b` whose values differ (or that one lacks), as fields.
fn keyed<K: Ord + Clone, V: PartialEq>(a: &BTreeMap<K, V>, b: &BTreeMap<K, V>, f: impl Fn(K) -> IndexField, out: &mut Vec<IndexField>) {
    let keys: std::collections::BTreeSet<&K> = a.keys().chain(b.keys()).collect();
    out.extend(keys.into_iter().filter(|k| a.get(*k) != b.get(*k)).map(|k| f(k.clone())));
}
