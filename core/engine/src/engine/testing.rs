//! Test hooks: `#[doc(hidden)] pub` because the crate's `tests/it` calls them.

use super::maps::{Indexed, Table};
use super::Engine;
use crate::error::{Error, Result};
use osis_base::{ActorId, Ak, BlobId, CommitId, Link, Tid};
use std::collections::{BTreeMap, BTreeSet};

/// The blobs of `h`'s linked lists, as far as `get` gives them.
fn list_blobs(h: &osis_commit::Header, get: &mut dyn FnMut(&BlobId) -> Option<Vec<u8>>) -> BTreeMap<BlobId, Vec<u8>> {
    struct Seen<'g>(&'g mut dyn FnMut(&BlobId) -> Option<Vec<u8>>, BTreeMap<BlobId, Vec<u8>>);
    impl osis_commit::BlobSource for Seen<'_> {
        fn get(&mut self, link: &Link) -> std::result::Result<Vec<u8>, osis_commit::Error> {
            let blob = (self.0)(&link.blob).ok_or(osis_commit::Error::Missing)?;
            let r = osis_blob::open(&blob, &osis_crypto::Secret32::from_bytes(link.key)).map(|x| x.1).map_err(|_| osis_commit::Error::Corrupt);
            self.1.insert(link.blob, blob);
            r
        }
    }
    let mut seen = Seen(get, BTreeMap::new());
    for l in osis_commit::ListField::ALL.iter().filter_map(|f| h.links.get(*f)) {
        let _ = osis_commit::read_list(l, &h.list_secret(), &mut seen, osis_commit::MAX_LIST_BYTES);
    }
    seen.1
}

/// Commit `c`, signed in `tx` and not applied, as it travels.
fn packed(tx: &mut super::Tx<'_>, c: &osis_commit::CommitBlob) -> Result<Package> {
    let mut trees = super::large::Trees::default();
    for p in &c.parts {
        if let Some(d) = c.header.aspects.get(p.ai).and_then(|a| tx.core.dedup(&a.tid)) {
            super::large::tree_blobs(tx, &d, &super::large::delta_roots(&p.delta), &mut trees)?;
        }
    }
    let mut blobs = list_blobs(&c.header, &mut |b| tx.blobs.get(b).ok().flatten().map(|x| x.to_vec()));
    for b in trees.blobs {
        blobs.extend(tx.blobs.get(&b)?.map(|x| (b, x.to_vec())));
    }
    let under = tx.core.ix.opened_under.get(&c.id()).cloned().unwrap_or_default();
    Ok(Package { id: c.id(), bytes: c.encode(), blobs: blobs.into_iter().collect(), under })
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

/// A commit as it travels: its plaintext blob, the blobs it references, and the key each content part is
/// sealed under, so floors and spent keys read as they would after a unit's blob.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub id: CommitId,
    pub bytes: Vec<u8>,
    pub blobs: Vec<(BlobId, Vec<u8>)>,
    pub under: crate::per_unit::opened::Under,
}

/// The family of local key `k`: up to its first `/`, else 3 bytes (`Engine::local_census`,
/// `Engine::rows`).
pub(crate) fn family(k: &[u8]) -> &[u8] {
    let end = k.iter().position(|b| *b == b'/').map_or(3.min(k.len()), |p| (p + 1).min(k.len()));
    k.get(..end).unwrap_or(k)
}

impl Engine {
    /// Takes a package as a unit's blob brings it, an ephemeral commit in memory.
    #[doc(hidden)]
    pub fn take_package(&mut self, pack: &Package) -> Result<crate::Ingested> {
        self.note_under(pack);
        match osis_commit::CommitBlob::decode(&pack.bytes) {
            Ok(b) if b.header.ephemeral.is_some() => {
                self.run(|tx| tx.in_class(true, |tx| tx.store_blobs(pack.blobs.clone())))?;
                self.ingest_memory(&pack.bytes)
            }
            _ => self.ingest(&pack.bytes, pack.blobs.clone()),
        }
    }

    /// Notes what the parts of `pack` came under, for the ingest that follows.
    fn note_under(&mut self, pack: &Package) {
        if !pack.under.is_empty() {
            self.core.units.came_under(pack.id, pack.under.clone());
        }
    }

    /// A held or pending commit with every blob it references that this node holds (pages, chunks and
    /// tree nodes its deltas link, header-list trees), for relaying.
    #[doc(hidden)]
    pub fn package(&mut self, id: &CommitId) -> Result<Option<Package>> {
        let id = *id;
        let held = self.read(|tx| match tx.get_commit(&id)? {
            Some(b) => Ok(Some(b.encode())),
            None => Ok(tx.txn.get_pending(&id)?.map(|p| p.bytes)),
        })?;
        let Some(bytes) = held else { return Ok(None) };
        let mut ids: BTreeSet<BlobId> = self.body_links_of(&osis_commit::CommitBlob::decode(&bytes)?)?.blobs;
        ids.extend(self.header_list_blobs(&id)?);
        let mut blobs = Vec::new();
        for b in ids {
            blobs.extend(self.blob(&b)?.map(|x| (b, x)));
        }
        Ok(Some(Package { id, bytes, blobs, under: self.core.ix.opened_under.get(&id).cloned().unwrap_or_default() }))
    }

    /// The blobs of a held commit's linked header lists that this node holds.
    #[doc(hidden)]
    pub fn header_list_blobs(&mut self, id: &CommitId) -> Result<BTreeSet<BlobId>> {
        let Some(h) = self.header(id) else { return Ok(BTreeSet::new()) };
        Ok(list_blobs(&h, &mut |b| self.blob(b).ok().flatten()).into_keys().collect())
    }

    /// Tests only: the key unit of `f` as one that holds nothing of it is shown it (`take_shown`).
    #[doc(hidden)]
    pub fn key_unit_shown(&mut self, f: &ActorId) -> Result<osis_blob::Certificates> {
        let of = self.core.key_unit(f);
        let records = of.iter().filter_map(|r| self.read(|tx| crate::actors::record(tx, r)).transpose()).collect::<Result<_>>()?;
        Ok(osis_blob::Certificates { records, ..Default::default() })
    }

    /// The records held of actors.
    #[doc(hidden)]
    pub fn actor_records(&self) -> Vec<osis_commit::RecordId> {
        self.core.ix.actors.keys().flat_map(|f| self.core.key_unit(f)).collect()
    }

    /// Held record `r`.
    #[doc(hidden)]
    pub fn record(&mut self, r: &osis_commit::RecordId) -> Result<Option<osis_commit::Record>> {
        self.read(|tx| crate::actors::record(tx, r))
    }

    /// Tests only: an exact copy of this engine as it stands, on `clock`, sharing no mutable
    /// state with it (notes/test-harnesses.md, Copied worlds): its store over test copies of the backend
    /// and root (`osis_store::Store::test_copy`), its indexes, caches and memos, its rngs
    /// continuing the same streams (`NodeRng::test_copy`). It goes on exactly as this one would.
    /// Not copied: event subscribers and whether fires are heard (their owner subscribes and hears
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
                fault: self.fault.clone(),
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

    /// Signs `m` as a hostile node would, past the writer's rules, and takes it as from a peer: its role check, and the
    /// refusal to emit a delta it judges invalid. A receiver's judgment of what no writer makes can be tested so. In commit
    /// form, as what is signed is made and undone, its session's counters with it.
    #[doc(hidden)]
    pub fn commit_hostile(&mut self, mut m: crate::Mutation) -> Result<Option<CommitId>> {
        m.unchecked();
        m.commit_form();
        let memory = !m.aspects.is_empty() && m.aspects.keys().all(|k| k.1.ephemeral());
        // a rotation due goes first, for good: under a key only made and undone nobody could open it
        let written = m.aspects.keys().filter(|k| !osis_schema::core_types::is_role_aspect(k.1.as_str())).map(|k| k.0);
        let purged = m.purge.iter().filter(|i| !i.destroys()).map(|i| *i.tid()).chain(m.purge_named.iter().map(|x| x.1));
        let things: BTreeSet<Tid> = written.chain(purged).filter(|t| self.core.exists(t)).collect();
        self.run(|tx| super::write::ready_to_write(tx, &Default::default(), &things))?;
        let mut made = Vec::new();
        let id = self.undone(|tx| {
            tx.in_class(memory, |tx| {
                super::write::commit_as(tx, m, &mut |tx, plan, deltas| {
                    let c = super::write::build(tx, plan, deltas)?.commit;
                    crate::per_unit::opened::note_own(tx, &c);
                    made.push(packed(tx, &c)?);
                    Ok(c.id())
                })
            })
        })?;
        for p in &made {
            match self.take_package(p) {
                Err(e) if e.is_store() => return Err(e),
                // one its own node refuses, as any may
                _ => {}
            }
        }
        self.core.faults.forged = made.into_iter().map(|p| (p.id, p)).collect();
        Ok(id)
    }

    /// Commit `id` as sent, whatever its own node made of it: of those the last `commit_hostile` signed.
    #[doc(hidden)]
    pub fn take_forged(&mut self, id: &CommitId) -> Option<Package> {
        self.core.faults.forged.remove(id)
    }

    /// Whether key `k` of `t` is held.
    #[doc(hidden)]
    pub fn opens(&self, t: &Tid, k: &osis_base::KeyId) -> bool {
        self.judged(|st| st.data_key(t, k).is_some())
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
            (now.len(), now.iter().filter(|k| st.data_key(t, k).is_some()).count(), st.writes_keys(t) && st.rotation_why(t).is_some(), st.seals_owed(t).len())
        })
    }

    /// Rotates `t` as a hostile writer would: the new key sealed to those of `sealed` alone.
    #[doc(hidden)]
    pub fn rotate_sealing_only(&mut self, t: &Tid, sealed: &[ActorId]) -> Result<()> {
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

    /// Everything it keeps of keys that no outsider may have: the actors behind a thing, seeds and inner authors (tests plant and look for it).
    #[doc(hidden)]
    pub fn behind_kept(&self) -> String {
        format!("{:?} {:?} {:?}", self.core.ix.hidden.iter().collect::<Vec<_>>(), self.core.ix.held_seeds.iter().map(|x| *x.0).collect::<Vec<_>>(), self.core.ix.inner_authors.iter().collect::<Vec<_>>())
    }

    /// Per key of `f`, to whom its seed is sealed and to which keys, by every seal that counts.
    #[doc(hidden)]
    pub fn seed_seals(&self, f: &ActorId) -> osis_keys::SealsOf {
        osis_keys::SealsOf::clone(&self.core.seals_of(f))
    }

    /// How many seeds of actors' keys it opened and holds.
    #[doc(hidden)]
    pub fn seeds_held(&self) -> usize {
        self.core.ix.held_seeds.len()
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
    pub fn grant_as(&mut self, author: ActorId, target: Tid, actor: ActorId, grant: &osis_schema::core_types::Grant) -> Result<crate::flows::Done> {
        self.grant_signed_then(Some(author), target, actor, grant, crate::flows::grants::History::All, |_| Ok(()))
    }

    /// Revokes the grants of `actors` on `t`, all in one commit.
    #[doc(hidden)]
    pub fn revoke_all(&mut self, t: &Tid, actors: &[ActorId]) -> Result<crate::flows::Done> {
        let (first, others) = actors.split_first().ok_or(Error::Misuse("nobody"))?;
        self.revoke_signed_then(None, t, &crate::flows::grants::Lowering { actor: *first, new: None, retain: None }, others, |_| Ok(()))
    }

    /// Signs a role commit on `t` as a hostile node would, with the list `list` where it has one: its `roles.0` writes `grants`,
    /// a revoke ending an entry no commit made, and its header says `retains` retain.
    #[doc(hidden)]
    pub fn sign_role(&mut self, t: &Tid, list: Option<&[CommitId]>, grants: &[(ActorId, Option<osis_schema::core_types::Grant>)], retains: &[ActorId]) -> Result<Option<CommitId>> {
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
    pub fn grant_by(&mut self, t: &Tid, actor: ActorId, grant: &osis_schema::core_types::Grant, author: ActorId) -> Result<Option<CommitId>> {
        let mut m = crate::Mutation::new();
        crate::flows::put_grant(&mut m, *t, actor, grant)?;
        m.author(author);
        self.commit_hostile(m)
    }

    /// Signs a succession of `f` naming `names`, as a hostile writer: a write succession, or an admin one. This node takes it for what it is.
    #[doc(hidden)]
    pub fn succeed_naming(&mut self, f: ActorId, names: &[osis_base::SuccessionId], write: bool) -> Result<osis_commit::Record> {
        use osis_base::Gives;
        let level = if write { osis_base::Role::Write } else { osis_base::Role::Admin };
        let by = self.core.acting_keys(&f, level).ok_or(Error::NotActing(f))?;
        self.run(|tx| {
            let key = osis_crypto::ActingSecret::from_seed(&osis_crypto::Secret32::random(&mut *tx.rng)).key().clone();
            let gives = if write { Gives::Write { write: key, read: None } } else { Gives::Admin(osis_base::ActingKeySet::one(key)) };
            let ts = tx.core.next_ts(f, []);
            let (s, _) = osis_commit::SignedSuccession::make(&by, names.iter().copied(), [], gives, ts, None, &mut *tx.rng)?;
            Ok(osis_commit::Record::Succession(std::sync::Arc::new(s)))
        })
    }

    /// Names `f`, an actor of `a`, on `x` as if it were one of that one, as a hostile admin of `x` would.
    #[doc(hidden)]
    pub fn claim_actor(&mut self, a: &Tid, x: &Tid, f: ActorId) -> Result<()> {
        self.run(|tx| {
            let opener = tx.core.ix.hidden.iter().filter(|(_, p)| p.thing == *a).find_map(|(_, p)| p.actors.get(&f).copied()).ok_or(Error::UnknownActor(f))?;
            crate::keys::act::name_actor(tx, x, f, opener)
        })
    }

    /// The actors that `t`'s `actor.0` names, truly or not.
    #[doc(hidden)]
    pub fn claims(&self, t: &Tid) -> BTreeSet<ActorId> {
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
    /// current tree's keys, the data keys and roles secrets this node's code computes now, blobs and wraps
    /// opened as osis-blob does. Shredding tests.
    #[doc(hidden)]
    pub fn forensic(&mut self, backend: &osis_store::MemoryBackend) -> Result<Vec<osis_store::Recovered>> {
        let mut keys = self.store.forensic_keys()?;
        keys.extend(self.blobs.begin().forensic_keys()?);
        let mut ev = osis_store::Evidence::of(keys, backend);
        let tids: std::collections::BTreeSet<Tid> = self.all_aspects()?.into_iter().map(|(t, _)| t).collect();
        for t in tids {
            ev.secrets.extend(self.core.data_keys_of(&t).iter().map(|(_, k)| *k.secret().expose()));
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
                        Reason::Basis { .. } | Reason::Ungranted(_) | Reason::MissingGrant(_) | Reason::UnknownCreated(_) | Reason::WaitBlobs | Reason::Unexamined => false,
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


    /// How many aspects' states are kept decoded, and about the bytes counted of them (`Core::trim_states`).
    #[doc(hidden)]
    pub fn states_kept(&mut self) -> (usize, &mut usize) {
        (self.core.states.len(), &mut self.core.states_moved)
    }

    /// The form this node's own session commits write under: for tests forging one.
    #[doc(hidden)]
    pub fn own_session_form(&self) -> osis_commit::Form {
        osis_commit::Form::Session(self.core.session.nonce)
    }

    /// The held memory commits.
    #[doc(hidden)]
    pub fn memory_commits(&self) -> Vec<CommitId> {
        self.core.ix.commits.iter().filter(|(_, m)| m.view.memory).map(|x| *x.0).collect()
    }

    /// Whether `c` is known with an aspect `(tid, ak)` whose body is neither dropped nor held as
    /// its leftover (`Meta::body_gone`): true for a missing part too.
    #[doc(hidden)]
    pub fn body_not_dropped(&self, c: &CommitId, tid: &Tid, ak: &Ak) -> bool {
        let Some(m) = self.core.ix.commits.get(c) else { return false };
        m.aspect(tid, ak).is_some_and(|ai| !m.body_gone(ai))
    }

    /// Whether `c`'s part on `(tid, ak)` drops as covered (compaction, spec/history.md §5;
    /// `retention::drops_as_covered`).
    #[doc(hidden)]
    pub fn droppable_if_covered(&self, c: &CommitId, tid: &Tid, ak: &Ak) -> bool {
        let Some(m) = self.core.ix.commits.get(c) else { return false };
        m.aspect(tid, ak).is_some_and(|ai| crate::retention::drops_as_covered(m, ai, self.core.now().0))
    }

    /// `get` with every link materialized (large values read whole).
    #[doc(hidden)]
    pub fn get_full(&mut self, tid: &Tid, ak: &Ak) -> Result<Option<osis_base::Value>> {
        let Some(v) = self.get(tid, ak)? else { return Ok(None) };
        Ok(Some(self.materialize(tid, v, 0)?))
    }

    /// `v`, read at depth `at`, with its links replaced (each within the levels left there).
    fn materialize(&mut self, tid: &Tid, v: osis_base::Value, at: usize) -> Result<osis_base::Value> {
        Ok(match v {
            osis_base::Value::Link(l) => self.read_large_max(tid, &l, super::large::MAX_READ, osis_base::format::MAX_VALUE_DEPTH.saturating_sub(at))?.0,
            osis_base::Value::List(l) => osis_base::Value::List(l.into_iter().map(|x| self.materialize(tid, x, at + 1)).collect::<Result<_>>()?),
            osis_base::Value::Set(s) => osis_base::Value::Set(s.into_iter().map(|x| self.materialize(tid, x, at + 2)).collect::<Result<_>>()?),
            osis_base::Value::Map(m) => osis_base::Value::Map(m.into_iter().map(|(k, x)| Ok((self.materialize(tid, k, at + 1)?, self.materialize(tid, x, at + 1)?))).collect::<Result<_>>()?),
            osis_base::Value::Enum(c, Some(p)) => osis_base::Value::Enum(c, Some(Box::new(self.materialize(tid, *p, at + 2)?))),
            v => v,
        })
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
type PermParts = (Vec<(Tid, BTreeMap<ActorId, osis_perm::Values>)>, BTreeSet<osis_perm::WriteId>, BTreeSet<osis_perm::WriteId>);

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
            duties,
            // the clock, and who this run is
            latest: _, mono: _, place: _, session: _, expiring: _, later_sessions: _, batch: _, alone: _,
            // its record is compared as the timeline's answers
            trusted: _,
            // caches of the store and of what is compared here
            states: _, states_moved: _, store_rows: _, pages: _, decoded: _, touches: _, bounds: _, tree_roots: _, units: _, facade: _, closure: _,
            // a transaction's work, empty between them
            work: _, own_owed: _, own_partway: _,
            // who listens, and what a read of this run missed
            events: _, fires_heard: _, missed: _, fell: _,
            // what faulted, tried again at an open
            drops_aside: _, covers_aside: _,
            // each with memos, and waits of this run's passes
            flows: _, asked: _, applying, vouches: _, compaction: _,
            faults: _,
            #[cfg(debug_assertions)]
            unchecked: _,
            erased: _,
        } = self;
        // the redelivery table says what is still to be named again, and an open names it all
        // (issues/memory-per-commit.md)
        // one that stays calls for nothing: a row of a thing gone may stand until the needed table is next moved
        let acts = |n: &str, v: &str| n != "needed" || v != "Some(Stays)";
        tables.standing().into_iter().filter(|(n, _)| *n != "redeliver").for_each(|(n, of)| put(n, of.into_iter().filter(|x| acts(n, &x.1)).collect()));
        put("pend", applying.pend.as_ref().map(|t| t.standing()).unwrap_or_default());
        put("keys owed", duties.standing());
        put("trusted", vec![(format!("{:?}", st.perm.peek().kept()), String::new())]);
        out
    }

    /// `IndexDigest::held`.
    fn held_digest(&self) -> BTreeMap<Tid, (Vec<CommitId>, bool)> {
        let ix = &self.ix;
        ix.held.all_things().into_iter().map(|t| {
            // sorted: the held set keeps arrival order, which nothing it answers depends on
            let mut cs: Vec<CommitId> = ix.held.grants_on(&t).map(|x| x.id).collect();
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
            let records: Vec<_> = things.iter().filter_map(|t| Some((*t, Some(held.created(t)?.admin)))).collect();
            let actors: Vec<_> = self.ix.actors.iter().map(|(f, r)| (*f, Some(osis_perm::Keys::of(&r.keys)))).collect();
            let commits: Vec<_> = self.ix.commits.keys().filter_map(|c| crate::apply::validity::reading(self, c)).collect();
            let successions: Vec<_> = self.ix.successions.keys().filter_map(|s| self.succession(s)).collect();
            let carriers = self.ix.commits.keys().map(|c| (*c, self.carriers(c))).collect();
            p.sync(&osis_perm::Moves { records: &records, actors: &actors, gone: &[], commits: &commits, gone_successions: &[], successions: &successions }, &carriers);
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
