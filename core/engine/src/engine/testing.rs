//! Test hooks: `#[doc(hidden)] pub` because the crate's `tests/it` calls them.

use super::index::*;
use super::maps::{Indexed, Table};
use super::Engine;
use crate::error::{Error, Result};
use osis_base::{Ak, CommitId, Tid};
use osis_store::Shred;
use std::collections::{BTreeMap, BTreeSet};

/// One row of `Engine::body_page`.
#[doc(hidden)]
pub struct HeldBody {
    pub id: CommitId,
    pub valid: bool,
    pub value: Option<osis_base::Value>,
}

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
                blob_seq: self.blob_seq,
                depth: 0,
                shut: self.shut,
                store_rng: self.store_rng.test_copy(),
                rng: self.rng.test_copy(),
                core,
                eph: self.eph.clone(),
                clock,
                cfg: self.cfg.clone(),
                #[cfg(debug_assertions)]
                checks: self.checks.copied(whole),
            })
        })
    }

    /// Per held snapshot of `(tid, ak)`, the runs of counters of the writes it carries
    /// (`retention::snapshot::Carried`).
    #[doc(hidden)]
    pub fn carried_bounds(&self, tid: &Tid, ak: &Ak) -> Vec<usize> {
        self.core.held_snapshots(&(*tid, ak.clone())).map(|s| s.4.len()).collect()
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

    /// Commit `id` as sent, built while `skip_writer_rules` or `forge_bad` was set (tests: what
    /// this node's own copy may have dropped of it); since the last `commit_hostile` began.
    #[doc(hidden)]
    pub fn take_forged(&mut self, id: &CommitId) -> Option<Vec<u8>> {
        self.core.faults.forged.remove(id)
    }

    /// `commit_hostile` with every delta on the aspects `bad` replaced by bytes that do not decode
    /// (the header hashing them), and the blob as sent: this node's own copy drops them.
    #[doc(hidden)]
    pub fn commit_forged(&mut self, m: crate::Mutation, bad: std::collections::BTreeSet<(osis_base::Tid, osis_base::Ak)>) -> Result<Option<(CommitId, Vec<u8>)>> {
        self.core.faults.forge_bad = bad;
        let r = self.commit_hostile(m);
        self.core.faults.forge_bad = Default::default();
        Ok(r?.and_then(|id| Some((id, self.take_forged(&id)?))))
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
    /// a rotation, and how many boxes it may add.
    #[doc(hidden)]
    pub fn keys_stand(&self, t: &Tid) -> (usize, usize, bool, usize) {
        self.judged(|st| {
            let now = st.thing_keys(t).current();
            (now.len(), now.iter().filter(|k| st.read_key(t, k).is_some()).count(), st.writes_keys(t) && st.rotation_why(t).is_some(), st.boxes_missing(t).len())
        })
    }

    /// Rotates `t` as a hostile writer would: the new key boxed to those of `boxed` alone.
    #[doc(hidden)]
    pub fn rotate_boxing_only(&mut self, t: &Tid, boxed: &[osis_base::Actor]) -> Result<()> {
        let (t, boxed) = (*t, boxed.to_vec());
        self.run(|tx| {
            let mut w = crate::keys::act::KeyWrite::new(&tx.core.st, t, |r| r.retain(|a, _| boxed.contains(a)));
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

    /// Rotates `t`, whether or not that is due.
    #[doc(hidden)]
    pub fn rotate_now(&mut self, t: &Tid) -> Result<()> {
        self.run(|tx| crate::keys::act::rotate(tx, *t, &mut crate::flows::Done::default()))
    }

    /// How many boxes are missing at `t`'s keys that this node may add.
    #[doc(hidden)]
    pub fn boxes_owed(&self, t: &Tid) -> usize {
        self.core.boxes_missing(t).len()
    }

    /// Rotates `t` in a commit whose basis names `c` too, as a hostile writer would.
    #[doc(hidden)]
    pub fn rotate_naming(&mut self, t: &Tid, c: CommitId) -> Result<()> {
        let t = *t;
        let was = std::mem::replace(&mut self.core.faults.skip_writer_rules, true);
        let r = self.run(|tx| {
            let mut w = crate::keys::act::KeyWrite::new(&tx.core.st, t, |_| ());
            w.rotate(tx, false)?;
            let mut head = tx.core.role_head(&t);
            head.basis.push(c);
            let m = crate::Mutation { head: Some(head), unchecked: true, ..crate::Mutation::new() };
            crate::keys::act::commit(tx, m, w, &mut crate::flows::Done::default())
        });
        self.core.faults.skip_writer_rules = was;
        r
    }

    /// Grants as thing `author`, by a key held for it (a link's), which no flow does with a grant of its choosing.
    #[doc(hidden)]
    pub fn grant_as(&mut self, author: Tid, target: Tid, actor: osis_base::Actor, grant: &osis_schema::core_types::Grant) -> Result<crate::flows::Done> {
        self.grant_signed_then(Some(author), target, actor, grant, crate::flows::grants::History::All, |_| Ok(()))
    }

    /// Signs a role commit on `t` as a hostile node would: its header names `ends`, with an empty
    /// list where `list`, and what `head` makes of it; its `roles.0` writes `grants`, a removal ending an entry no
    /// commit made.
    #[doc(hidden)]
    pub fn sign_role(&mut self, t: &Tid, ends: &[osis_base::Actor], list: bool, grants: &[(osis_base::Actor, Option<osis_schema::core_types::Grant>)], head: impl FnOnce(&mut Vec<(osis_base::Actor, [u8; 32])>, &mut Option<osis_commit::Opens>)) -> Result<Option<CommitId>> {
        let mut m = crate::Mutation::new();
        let dot = osis_crdt::Dot::new(osis_crdt::Source::commit(CommitId([9; 32])), 1);
        for (a, g) in grants {
            match g {
                Some(g) => self.run(|tx| crate::flows::put_grant(tx, &mut m, *t, *a, g))?,
                None => m.dead_resets.entry((*t, crate::flows::ak("roles.0")?)).or_default().push((dot.clone(), crate::apply::validity::actor_key(a))),
            }
        }
        m.ends = ends.to_vec();
        head(&mut m.puts, &mut m.opens);
        if list {
            m.frontier(osis_perm::Frontier::default());
        }
        self.commit_hostile(m)
    }

    /// Signs a role commit on `t` granting `actor` `grant` along `path`, whatever gives it, as a hostile writer.
    #[doc(hidden)]
    pub fn grant_along(&mut self, t: &Tid, actor: osis_base::Actor, grant: &osis_schema::core_types::Grant, path: osis_commit::Path) -> Result<Option<CommitId>> {
        let mut m = crate::Mutation::new();
        self.run(|tx| crate::flows::put_grant(tx, &mut m, *t, actor, grant))?;
        m.path = Some(path);
        self.commit_hostile(m)
    }

    /// Whether the path held commit `c` states for `t` gives nothing on the way there (`State::path_ends`).
    #[doc(hidden)]
    pub fn path_ends(&self, c: &CommitId, t: &Tid) -> bool {
        self.core.st.path_ends(c, t)
    }

    /// The secrets held here of `actor`'s grant on `t`.
    #[doc(hidden)]
    pub fn grant_secrets(&self, t: &Tid, actor: &osis_base::Actor) -> Vec<[u8; 32]> {
        self.core.ix.held.secrets_of(t, actor).collect()
    }

    /// The keys of `t` that can not be judged here yet (spec/keys.md §1 Frozen).
    #[doc(hidden)]
    pub fn frozen(&self, t: &Tid) -> BTreeSet<osis_base::KeyId> {
        self.core.thing_keys(t).frozen.iter().copied().collect()
    }

    /// The header of a leave from `t` by key actor `by`, opening `opens`, whatever it holds there, naming
    /// `names` too; held nowhere.
    #[doc(hidden)]
    pub fn sign_leave(&mut self, t: &Tid, by: &osis_crypto::KeyActor, opens: osis_commit::Opens, names: &[CommitId]) -> Result<crate::peer::Package> {
        use osis_commit::{AspectWrite, CommitBuilder, Form, Kind, Path, RoleHead};
        let ts = self.core.peek_ts();
        let mut b = CommitBuilder::new(Kind::Role, ts, *t, Path::default(), Form::Commit);
        b.key = Some(by.id());
        let actor = osis_base::Actor::Key(by.id());
        // nobody is handed the part: its header stands alone
        let mut a = AspectWrite::new(*t, crate::flows::ak("roles.0")?, 1, 2, vec![0x80]);
        a.purge_by = osis_commit::retention::ROLE_PURGE_BY;
        b.aspects.push(a);
        b.role = Some(RoleHead { ends: vec![actor], opens: Some(opens), ..self.core.role_head(t) });
        b.role.iter_mut().for_each(|r| {
            r.beside.retain(|c| !names.contains(c));
            r.basis.extend(names);
            r.sort();
        });
        let dedup = self.core.dedup(t).ok_or(Error::UnknownThing(*t))?;
        let mut rng = osis_crypto::SeededRng::from_u64(ts.to_u64());
        let built = b.build(by.sign(), &|_| Some(dedup.clone()), &mut osis_commit::MemoryBlobs::default(), &mut rng)?.commit;
        let built = osis_commit::CommitBlob { parts: Vec::new(), ..built };
        self.core.hlc.observe(ts);
        Ok(crate::peer::Package { id: built.id(), bytes: built.encode(), blobs: Vec::new(), under: Default::default() })
    }

    /// `(tid, ak)`'s state encoded as a snapshot fragment with its pages (empty: no state):
    /// nodes holding the same bodies hold the same bytes (tests comparing nodes' states).
    #[doc(hidden)]
    pub fn state_bytes(&mut self, tid: &Tid, ak: &Ak) -> Result<Vec<u8>> {
        Ok(self.read(|tx| tx.state(tid, ak)?.map(crate::engine::state::encode).transpose())?.unwrap_or_default())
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


    /// What the store holds, decrypted (`Store::dump`): tests compare two nodes' stores.
    #[doc(hidden)]
    pub fn store_dump(&mut self) -> Result<Vec<(String, Vec<u8>)>> {
        Ok(self.store.dump()?)
    }

    /// What an attacker holding this node's device recovers from everything `backend` (the
    /// engine's store) and `blobs` (its ciphertext store's) recorded (`osis_store::attack`): the
    /// current tree's keys, the unit read secrets this node's code computes now, blobs and wraps
    /// opened as osis-blob does. Shredding tests.
    #[doc(hidden)]
    pub fn forensic(&mut self, backend: &osis_store::MemoryBackend, blobs: &osis_store::MemoryBackend) -> Result<Vec<osis_store::Recovered>> {
        // the one store: the engine's and its ciphertext store's (the hub's, its entry rows)
        let mut keys = self.store.forensic_keys()?;
        keys.extend(self.blobs.begin().forensic_keys()?);
        let mut ev = osis_store::Evidence::of(keys, backend);
        ev.rows.extend(blobs.history());
        ev.blobs.extend(blobs.blob_history());
        ev.sealed.extend(blobs.sealed());
        let tids: std::collections::BTreeSet<Tid> = self.all_aspects()?.into_iter().map(|(t, _)| t).collect();
        for t in tids {
            ev.secrets.extend(self.core.read_keys_of(&t).iter().map(|(_, k)| *k.secret().expose()));
            ev.secrets.extend(self.core.roles_secrets(&t).iter().map(|s| *s.expose()));
        }
        Ok(osis_store::attack(&ev, Some(&FORENSIC_CIPHERS)))
    }

    /// How many parts of commit `id` are gone while they wait (`retention::strip_purged`).
    #[doc(hidden)]
    pub fn stripped_count(&mut self, id: &osis_base::CommitId) -> Result<usize> {
        let id = *id;
        self.read(|tx| {
            let Some(b) = tx.txn.get_pending(&id)?.and_then(|p| osis_commit::CommitBlob::decode_stored(&p.bytes).ok()) else { return Ok(0) };
            let mut n = 0;
            for ai in 0..b.header.aspects.len() {
                if crate::retention::waiting_stripped(tx, &b, &id, ai)? {
                    n += 1;
                }
            }
            Ok(n)
        })
    }

    /// Keeps every body: no purge-on-replace cover or drop, its table gone until a reload
    /// (tests: an oracle for the earliest superseder of each write, spec/crdt.md §4.8).
    #[doc(hidden)]
    pub fn keep_bodies(&mut self) {
        self.core.tables.none = None;
    }

    /// Whether this node answers removals with addenda (spec/validity.md §2.4 Writing addenda): off for an
    /// oracle checking that reads are a function of the received commits alone (a witness's
    /// addendum depends on what it had received when the removal came).
    #[doc(hidden)]
    pub fn write_addenda(&mut self, on: bool) {
        self.core.faults.no_addenda = !on;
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

    /// The (target, AK) of each reference of `kind` `source`'s held history holds (`refs::kept`;
    /// tests: the reference index property).
    #[doc(hidden)]
    pub fn history_refs_from(&mut self, source: &Tid, kind: osis_base::RefKind) -> Result<Vec<(Tid, Ak)>> {
        let s = *source;
        self.read(|tx| Ok(super::refs::kept::from(tx, &s)?.into_iter().filter(|r| r.1 == kind).map(|r| (r.0, r.2)).collect()))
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

    /// A page of `n` held bodies of `(tid, ak)` by `(ts, ID)`, read as a history read would:
    /// `skip` from the newest or the oldest end, each with its validity and value (tests).
    #[doc(hidden)]
    pub fn body_page(&mut self, tid: &Tid, ak: &Ak, newest: bool, skip: usize, n: usize) -> Result<Vec<HeldBody>> {
        let k = (*tid, ak.clone());
        let set = self.core.ix.by_aspect.get(&k);
        let page: Vec<CommitId> = match set {
            Some(s) if newest => s.iter().rev().skip(skip).take(n).map(|(_, c)| *c).collect(),
            Some(s) => s.iter().skip(skip).take(n).map(|(_, c)| *c).collect(),
            None => Vec::new(),
        };
        let (tid, ak) = (*tid, ak.clone());
        self.run(|tx| {
            let mut out = Vec::new();
            for c in &page {
                let Some(m) = tx.core.ix.commits.get(c) else { continue };
                let Some(ai) = m.aspect(&tid, &ak) else { continue };
                let valid = m.valid_at(ai);
                let mut v = None;
                crate::apply::each_held_piece(tx, c, ai, &mut |_, f| {
                    v = f.read();
                    Ok(())
                })?;
                out.push(HeldBody { id: *c, valid, value: v });
            }
            Ok(out)
        })
    }

    /// The held body of `c` on `(tid, ak)`, its pieces joined (diagnosis: what a commit carries,
    /// gone writes and copies included, where `body_page` gives only its read).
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
                        Reason::Basis(_) | Reason::MissingChain(_) | Reason::UnknownCreated(_) | Reason::WaitBlobs | Reason::Unexamined => false,
                    };
                    let carried = j.st().ix.carriers.contains_key(c) || crate::apply::carriers::in_memory_lane(&mut j, c);
                    !(local && carried)
                })
                .collect())
        })
    }

    /// The part indexes of the parts waiting commit `c`'s stored copy holds, gone ones
    /// included (`None`: not waiting).
    #[doc(hidden)]
    pub fn pending_parts(&mut self, c: &CommitId) -> Result<Option<std::collections::BTreeSet<usize>>> {
        let c = *c;
        self.read(|tx| {
            let Some(osis_store::Pending { bytes, .. }) = tx.txn.get_pending(&c)? else { return Ok(None) };
            let Ok(blob) = osis_commit::CommitBlob::decode_stored(&bytes) else { return Ok(None) };
            Ok(Some(blob.parts.iter().map(|p| p.ai).collect()))
        })
    }

    /// A part of waiting commit `c` whose stored copy still holds a value past its expiry at `now`,
    /// or that a held purge request drops, its thing's record held so it could be stripped (spec/history.md §8).
    #[doc(hidden)]
    pub fn pending_value_past_end(&mut self, c: &CommitId, now: osis_base::Time) -> Result<Option<String>> {
        let c = *c;
        self.read(|tx| {
            let Some(osis_store::Pending { bytes, .. }) = tx.txn.get_pending(&c)? else { return Ok(None) };
            let Ok(blob) = osis_commit::CommitBlob::decode_stored(&bytes) else { return Ok(None) };
            let emptied = crate::retention::emptied();
            for p in blob.parts.iter().filter(|p| p.delta != emptied) {
                let Some(a) = blob.header.aspects.get(p.ai) else { continue };
                if a.expires.is_some_and(|t| t <= now.0) {
                    return Ok(Some(format!("part {} on {:?} {} past its expiry", p.ai, a.tid, a.ak.as_str())));
                }
                if tx.core.dedup(&a.tid).is_some() && crate::retention::known_purged(&mut crate::engine::judge::Judge::of(tx), &blob.header, &c, p.ai)? {
                    return Ok(Some(format!("part {} on {:?} {} purged", p.ai, a.tid, a.ak.as_str())));
                }
            }
            Ok(None)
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
    /// same store must come to as well. Every index but those declared this run's alone (`group::indexes`,
    /// `= session`), every table's verdicts, and what sync is asked for. Empty transactions settle it first.
    #[doc(hidden)]
    pub fn standing(&mut self) -> Result<BTreeMap<&'static str, BTreeMap<String, String>>> {
        self.reexamine()?;
        self.run(|_| Ok(()))?;
        Ok(self.core.standing())
    }

    /// Damages the persisted index (tests): `garble` a commit's parts row, else mislabel its tag.
    #[doc(hidden)]
    pub fn damage_index(&mut self, garble: bool) -> Result<()> {
        if !garble {
            // another build's rules judged differently: every part valid, and the states
            // joined so
            return self.run(|tx| {
                #[cfg(debug_assertions)]
                {
                    tx.core.work.unchecked = true;
                }
                let aspects: Vec<(Tid, osis_base::Ak)> = tx.core.ix.invalid.keys().cloned().collect();
                for (tid, ak) in aspects {
                    let held: Vec<CommitId> = tx.core.ix.by_aspect.get(&(tid, ak.clone())).into_iter().flatten().map(|x| x.1).collect();
                    let mut st = osis_crdt::Fragment::default();
                    for c in held {
                        let Some(ai) = tx.core.ix.commits.get(&c).and_then(|m| m.aspect(&tid, &ak)) else { continue };
                        crate::apply::each_held_piece(tx, &c, ai, &mut |_, f| {
                            st.join(f);
                            Ok(())
                        })?;
                    }
                    tx.set_state(&tid, &ak, (!st.is_empty()).then_some(st), Shred::No)?;
                }
                let t = tx.txn.index(METAS)?;
                let rows: Vec<(CommitId, Vec<u8>)> = tx.core.ix.commits.iter().map(|(id, m)| {
                    let mut row = meta_row(tx.core, id, m);
                    // every part valid, nothing else needed
                    row.iter_mut().skip(4).take(m.parts()).for_each(|p| *p = 1);
                    (*id, row)
                }).collect();
                for (id, row) in rows {
                    tx.txn.table_put(t, &id.0, row, Shred::No)?;
                }
                tx.txn.put_local(VERSION_KEY, b"another build", Shred::No).map_err(Error::from)
            });
        }
        self.run(|tx| {
            let Some(id) = tx.core.ix.commits.keys().next().copied() else { return Ok(()) };
            let t = tx.txn.index(METAS)?;
            tx.txn.table_put(t, &id.0, vec![1; 300], Shred::No)?;
            Ok(())
        })
    }

    /// The role timelines' verdicts per thing (rosters, applied and dropped grant writes): of the components as held (`false`) or of one from-scratch
    /// evaluation of the held set (tests: restored walks equal a from-scratch evaluation).
    #[doc(hidden)]
    pub fn perm_digest(&self, from_scratch: bool) -> String {
        self.core.perm_digest(from_scratch)
    }

    /// Whether a grant write of commit `c` on `t` applies in the settled walk (tests).
    #[doc(hidden)]
    pub fn grant_write_applied(&self, t: &Tid, c: &CommitId) -> bool {
        self.core.timelines().get(t).is_some_and(|tl| tl.held_on(t).any(|(w, mc, _)| mc.id == *c && tl.is_applied(&w)))
    }

    /// Damages the role commits' `PERM_PARTS` rows (tests): 0 truncates one, 1 garbles one,
    /// 2 removes one. Returns how many rows there were.
    #[doc(hidden)]
    pub fn damage_perm_rows(&mut self, how: u8) -> Result<usize> {
        self.run(|tx| {
            let t = tx.txn.index(PERM_PARTS)?;
            let rows = tx.txn.table_range(t, &[], None, 1 << 20)?;
            if let Some((k, v)) = rows.iter().max_by_key(|(_, v)| v.len()) {
                match how {
                    0 => tx.txn.table_put(t, k, v.get(..v.len() / 2).unwrap_or_default().to_vec(), Shred::No).map(|_| ())?,
                    1 => tx.txn.table_put(t, k, vec![0xff; v.len()], Shred::No).map(|_| ())?,
                    _ => tx.txn.table_remove(t, k, Shred::No).map(|_| ())?,
                }
            }
            Ok(rows.len())
        })
    }

    /// The `PERM_PARTS` rows as stored (tests: what a rebuild writes equals what the writes kept).
    #[doc(hidden)]
    pub fn perm_rows(&mut self) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
        self.read(|tx| {
            let t = tx.txn.index(PERM_PARTS)?;
            Ok(tx.txn.table_range(t, &[], None, 1 << 20)?)
        })
    }

    /// The first held commit whose flags differ from what judging it now gives (tests: after an
    /// open from the persisted index, every judgment input a body gave is there). Decodes every
    /// header.
    #[doc(hidden)]
    pub fn misjudged(&self) -> Option<String> {
        crate::apply::validity::misjudged(&self.core)
    }

    /// Whether the persisted index is tagged as this build's (tests).
    #[doc(hidden)]
    pub fn index_current(&mut self) -> Result<bool> {
        self.run(current)
    }

    /// Rebuilds the state of `(tid, ak)` from its held bodies and current state, as a validity
    /// flip does (tests: equals the state kept incrementally).
    #[doc(hidden)]
    pub fn rebuild_state(&mut self, tid: &Tid, ak: &Ak) -> Result<()> {
        self.run(|tx| crate::apply::rebuild(tx, tid, ak))
    }

    /// Rebuilds the in-memory indexes from the commit records (and the persisted index), as a
    /// store written by another build would (tests).
    #[doc(hidden)]
    pub fn rebuild_index(&mut self) -> Result<()> {
        self.run(invalidate)?;
        self.reload()
    }
}

/// The indexes `IndexDigest::tables` holds as entries, by name (`group::indexes`).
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

/// The role timelines' verdicts `Core::perm_digest` shows: per held thing its roster (`None`: no
/// timeline), then every applied grant write and every held one not applied, and the keyless
/// grants.
type PermParts = (Vec<(Tid, Option<BTreeMap<osis_base::Actor, osis_perm::Grant>>)>, BTreeMap<osis_perm::WriteId, osis_perm::paths::Applied>, BTreeSet<osis_perm::WriteId>);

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
            hlc: _, mono: _, place: _, session: _, expiring: _, later_sessions: _, took: _, batch: _, alone: _, detect: _,
            // caches of the store and of what is compared here
            states: _, store_rows: _, pages: _, decoded: _, touches: _, bounds: _, tree_roots: _, units: _, facade: _, closure: _,
            // a transaction's work, empty between them
            work: _, own_owed: _, own_partway: _,
            // who listens, and what a read of this run missed
            events: _, listeners: _, refs_watched: _, missed: _, fell: _,
            // what faulted, tried again at an open
            drops_aside: _, covers_aside: _,
            // each with memos, and waits of this run's passes
            flows: _, asked: _, applying: _, addenda_owed: _, compaction: _,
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
        put("sides", vec![(String::new(), osis_base::hex::encode(&st.sides.encode()))]);
        put("schemas", st.schemas.iter().map(|(k, _)| (k.clone(), String::new())).collect());
        out
    }

    /// `IndexDigest::held`.
    fn held_digest(&self) -> BTreeMap<Tid, (Vec<CommitId>, bool)> {
        let ix = &self.ix;
        ix.held.all_things().into_iter().map(|t| {
            // sorted: the held set keeps arrival order, which nothing it answers depends on
            let mut cs: Vec<CommitId> = ix.held.grant_commits(&t).iter().map(|x| x.id).collect();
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
            let mut tl = self.timelines().emptied();
            let commits: BTreeSet<CommitId> = self.ix.commits.keys().copied().collect();
            let things: BTreeSet<Tid> = held.all_things().into_iter().collect();
            tl.update(self, &commits, &things);
            tl
        });
        let get = |t: &Tid| full.as_ref().or_else(|| self.timelines().get(t));
        let (mut rosters, mut applied, mut dropped) = (Vec::new(), BTreeMap::new(), BTreeSet::new());
        for t in held.all_things() {
            let Some(tl) = get(&t) else {
                rosters.push((t, None));
                continue;
            };
            rosters.push((t, Some(tl.roster(&t, osis_perm::At::END))));
            for (w, _, _) in tl.held_on(&t) {
                match tl.applied(&w) {
                    Some(a) => drop(applied.insert(w, a)),
                    None => drop(dropped.insert(w)),
                }
            }
        }
        (rosters, applied, dropped)
    }

    /// `Engine::perm_digest`.
    pub(crate) fn perm_digest(&self, from_scratch: bool) -> String {
        use std::fmt::Write;
        let (rosters, applied, dropped) = self.perm_parts(from_scratch);
        let mut out = String::new();
        for (t, r) in rosters {
            let _ = match r {
                Some(r) => writeln!(out, "{t:?} {r:?}"),
                None => writeln!(out, "{t:?} no timeline"),
            };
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

    /// Without the held set (`held`): what validity tests compare.
    pub fn without_held(mut self) -> Self {
        self.held.clear();
        self
    }
}

/// How blobs, wraps and sections open, as osis-blob and osis-commit open them (`Engine::forensic`).
const FORENSIC_CIPHERS: osis_store::Ciphers = osis_store::Ciphers {
    prefix: |blob| osis_blob::blob::Prefix::parse(blob).ok().map(|p| p.len()),
    open: |blob, key| osis_blob::open(blob, &osis_crypto::Secret32::from_bytes(*key)).ok().map(|(_, p)| p),
    sections: |plain| {
        let Ok(env) = osis_commit::Envelope::decode(plain) else { return Vec::new() };
        let id = env.id();
        env.sections.into_iter().map(|s| Box::new(ForensicSection { bytes: [&id.0[..], &s.nonce, &s.ciphertext].concat(), id, s }) as Box<dyn osis_store::Section>).collect()
    },
};

/// A section of a commit blob as the forensic attack tries it (`osis_store::Section`): its
/// bytes are the commit ID, the nonce and the ciphertext, all `open` reads (the ID and the nonce
/// of fixed length, `Envelope::decode` checks, so no two sections join to the same bytes).
struct ForensicSection {
    id: CommitId,
    s: osis_commit::Section,
    bytes: Vec<u8>,
}

impl osis_store::Section for ForensicSection {
    fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    // as its read secret or as the key itself, each key only if its first plaintext bytes can
    // begin a section (either `Contents` form: a commit stating one path, or the split form)
    fn open(&self, t: &osis_crypto::Trial) -> Option<Vec<u8>> {
        let may = |z: &osis_crypto::aead::Keystream| self.s.may_open_with(z, false) || self.s.may_open_with(z, true);
        let open = |k: &osis_crypto::Secret32| osis_crypto::open_section(&self.id, k, &self.s.ciphertext).ok();
        let derived = t.section_key(&self.id, &self.s.nonce);
        let dz = osis_crypto::aead::Keystream::zero(derived.expose());
        may(&dz).then(|| open(&derived)).flatten().or_else(|| may(t.zero()).then(|| open(t.key())).flatten())
    }
}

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
