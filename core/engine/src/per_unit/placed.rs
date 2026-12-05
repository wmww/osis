//! The delete keys placed on a thing (spec/crypto.md §7 interim: Header list, Checked keys): a
//! write epoch's write key and an admin epoch's delete key, each placed by the earliest held
//! valid body of its keyset (`HeldKeyset::key`, `since`). Read off the held keysets (`Indexes::
//! keysets`), so a function of the thing's held valid `keys.0` bodies alone.
//!
//! Invariant (what the check rests on): a level-1 or level-3 key a header lists is taken as right
//! only where it is a key a valid keyset of a thing up the written thing's record chain bears,
//! that keyset's body ordered before the commit. Only a rotator of the role writes its keyset,
//! and no secret this node holds is read: every node holding the same bodies places the same
//! keys. A non-admin signer's own key is placed by no keyset, so a part listing it applies
//! nowhere (unjudgeable, `Core::miskeyed`).

use crate::engine::Core;
use osis_base::format::{DELETE_ADMIN, DELETE_AUTHOR, DELETE_WRITER};
use osis_base::{CommitId, Role, Tid, Ts};
use osis_commit::Header;
use std::collections::{BTreeMap, BTreeSet};

/// Per (level, key), the earliest stamp a keyset placing it is held from.
pub(crate) type Placed = BTreeMap<(u8, [u8; 32]), Ts>;

/// The level a keyset of role `r` places its key at.
fn level_of(r: Role) -> Option<u8> {
    match r {
        Role::Admin => Some(DELETE_ADMIN),
        Role::Write => Some(DELETE_WRITER),
        _ => None,
    }
}

impl Core {
    /// The keys `t`'s held keysets place (`Placed`). O(keysets of `t`).
    pub(crate) fn placed_keys(&self, t: &Tid) -> Placed {
        let mut out = Placed::new();
        for (r, _, k) in self.keysets_noted(t) {
            let (Some(level), Some(key), Some(since)) = (level_of(r), k.key, k.since) else { continue };
            out.entry((level, key)).and_modify(|s| *s = (*s).min(since.ts)).or_insert(since.ts);
        }
        out
    }

    /// `t`'s placed keys moved from `before` (`placed_keys` as it was) after its keysets were
    /// noted or rebuilt: what pends on a key is examined again (`Wake::Keys`), and every held
    /// part a moved key may judge differently is judged again (`rekey`).
    pub(crate) fn placed_moved(&mut self, t: &Tid, before: &Placed) {
        let after = self.placed_keys(t);
        if *before == after {
            return;
        }
        // keys only placed, or placed earlier: no key held as right turns wrong, but on a minting
        // of `t` read as listing its first epochs' keys (`first_keys`), which a key placed before
        // it turns to the check
        let grew = before.iter().all(|(k, since)| after.get(k).is_some_and(|s| s <= since));
        self.waits.keys_moved.insert(*t);
        let again: BTreeSet<CommitId> = match grew {
            // the usual move (a rotation): only a commit held as wrong may turn, O(those)
            true => self.ix.miskeyed.iter().filter(|(_, x)| self.record_chain(x).any(|s| s.thing() == Some(*t))).map(|(c, _)| *c).chain(self.mintings(t).map(|(c, _)| c)).collect(),
            // a keyset body fell or went: every commit on a thing under `t`, O(those)
            false => self.ix.held.below(&BTreeSet::from([*t])).iter().flat_map(|x| self.on_thing(x)).collect(),
        };
        for c in again {
            self.rekey(&c);
        }
    }

    /// The things for which header `h` lists a wrong key: each with a delta listing a level-1 or
    /// level-3 key that is not right (`key_right`). Level 2 is not checked (spec/crypto.md §7).
    /// A thing whose record chain is not known up to its top here is not judged: nothing
    /// written on it applies meanwhile (spec/commits.md §4 Unjudgeable), and a commit judged on
    /// missing evidence is never judged invalid for it. Nor is a thing whose first epochs the
    /// commit makes itself (`first_keys`).
    pub(crate) fn wrong_keys(&self, h: &Header) -> BTreeSet<Tid> {
        // a commit's deltas mostly share a thing and its keys: each (thing, key) checked once
        let mut seen: BTreeSet<(Tid, usize)> = BTreeSet::new();
        let mut out = BTreeSet::new();
        for a in &h.aspects {
            if out.contains(&a.tid) || self.first_keys(h, &a.tid) {
                continue;
            }
            let wrong = a.keys.iter().filter(|k| seen.insert((a.tid, **k))).filter_map(|k| h.keys.get(*k)).any(|k| k.level != DELETE_AUTHOR && !self.key_right(&a.tid, k.level, &k.key, h.ts));
            if wrong && matches!(self.record_chain(&a.tid).end(), osis_base::ChainStep::Key(_)) {
                out.insert(a.tid);
            }
        }
        out
    }

    /// Whether `h` lists `t`'s first epochs' keys (spec/crypto.md §7 Checked keys, First epochs):
    /// no key on `t`'s record chain is placed before it, and it is `t`'s minting by its record's
    /// key (it carries `t`'s `created.0`, `t`'s record holds a key, and it is signed by that key
    /// as `t`).
    ///
    /// Invariant: a key so taken is one `t`'s admin from the start listed. Only the record's key
    /// signs as `t` in the first form, and before any key is placed nothing ordered before the
    /// commit can have lowered it (every grant write on `t` is its admin's, after its minting).
    /// A later commit of that key, once lowered, carrying `created.0` again is checked as any.
    fn first_keys(&self, h: &Header, t: &Tid) -> bool {
        h.signer == *t
            && h.key.is_none()
            && h.aspects.iter().any(|x| x.tid == *t && x.ak.as_str() == osis_commit::retention::CREATED)
            && self.created(t).is_some_and(|r| r.key().is_some())
            && !self.record_chain(t).filter_map(|s| s.thing()).any(|x| self.placed_keys(&x).values().any(|since| *since < h.ts))
    }

    /// What the key check reads of header `h`, for a failing check's message: per delta listing
    /// a level-1 or level-3 key, its thing, the level, and the base bearing the key.
    pub(crate) fn explain_keys(&self, h: &Header) -> String {
        let per = |a: &osis_commit::AspectEntry| {
            let keys: Vec<String> = a.keys.iter().filter_map(|k| h.keys.get(*k)).filter(|k| k.level != DELETE_AUTHOR).map(|k| format!("{}:{:?}", k.level, self.key_base(&a.tid, k.level, &k.key, Some(h.ts)))).collect();
            let chain: Vec<String> = self.record_chain(&a.tid).map(|s| format!("{s:?} placed {:?} own unit {}", s.thing().map(|t| self.placed_keys(&t).values().copied().collect::<Vec<_>>()), s.thing().is_some_and(|t| self.own_unit(&t)))).collect();
            format!("{} {} [{}] chain {chain:?}", a.tid, a.ak.as_str(), keys.join(" "))
        };
        h.aspects.iter().map(per).collect::<Vec<_>>().join("; ")
    }

    /// Whether commit `id` lists a wrong key for `t`, as verdicts read it.
    pub(crate) fn miskeyed(&self, id: &CommitId, t: &Tid) -> bool {
        self.ix.miskeyed.contains(&(*id, *t))
    }

    /// Takes the key verdict of commit `id` about to apply, header `h` (`Indexes::miskeyed`).
    pub(crate) fn note_keys_of(&mut self, id: &CommitId, h: &Header) {
        let wrong = self.wrong_keys(h);
        for a in &h.aspects {
            match wrong.contains(&a.tid) {
                true => self.ix.miskeyed.insert((*id, a.tid)),
                false => self.ix.miskeyed.remove(&(*id, a.tid)),
            };
        }
    }

    /// Judges held commit `id`'s listed keys again. Where the verdict moved the commit is judged
    /// again whole, and a role commit's grant writes are read again (`Indexes::rekeyed`).
    pub(crate) fn rekey(&mut self, id: &CommitId) {
        let Some(m) = self.ix.commits.get(id) else { return };
        let h = m.header.clone();
        let role = m.view.kind.is_role();
        let wrong = self.wrong_keys(&h);
        if h.aspects.iter().all(|a| self.ix.miskeyed.contains(&(*id, a.tid)) == wrong.contains(&a.tid)) {
            return;
        }
        self.note_keys_of(id, &h);
        self.stale_commits.insert(*id);
        if role {
            self.ix.rekeyed.insert(*id);
        }
    }

    /// The admin and write delete keys a write lists for delete base `b` (spec/crypto.md §7 Header
    /// list): of each role, the key of its newest current epoch here whose keyset bears one
    /// (`memo`: every write on a thing of `b` lists them). `None` at a role: none known, and this
    /// node cannot write under `b`.
    pub(crate) fn listed_keys(&self, b: &Tid) -> [Option<osis_crypto::VerifyingKey>; 2] {
        self.listed_keys.get(b, || {
            let Some(e) = self.epochs(b) else { return [None, None] };
            [Role::Admin, Role::Write].map(|r| {
                let re = e.role(r);
                let mut cur: Vec<osis_crypto::Epoch> = re.current();
                cur.sort_by(|x, y| if osis_keys::is_newer(x, y) { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater });
                cur.iter().find_map(|x| self.ix.keysets.get(&(*b, r, *x))?.key).and_then(|k| osis_crypto::VerifyingKey::from_bytes(&k).ok())
            })
        })
    }

    /// Whether `key`, listed at level 1 or 3 by a commit stamped `ts` for a delta on `t`, is
    /// right (spec/crypto.md §7 Checked keys): a thing on `t`'s record chain, itself first,
    /// places it before `ts`.
    ///
    /// Any base up the chain, not the nearest alone: a write made while `t` derived its secrets
    /// lists its former base's key, and so does a writer that has not yet received the commit
    /// making `t` independent; no header says which the writer knew. A key so accepted is
    /// still one only an admin (level 1) or writer (level 3) of a thing up `t`'s record chain held.
    pub(crate) fn key_right(&self, t: &Tid, level: u8, key: &[u8; 32], ts: Ts) -> bool {
        self.key_base(t, level, key, Some(ts)).is_some()
    }

    /// The thing on `t`'s record chain whose keysets place `key` at `level` (before `ts`, when
    /// given).
    pub(crate) fn key_base(&self, t: &Tid, level: u8, key: &[u8; 32], ts: Option<Ts>) -> Option<Tid> {
        for step in self.record_chain(t) {
            let cur = step.thing()?;
            if self.placed_keys(&cur).get(&(level, *key)).is_some_and(|since| ts.is_none_or(|ts| *since < ts)) {
                return Some(cur);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::Mutation;
    use crate::local_peer::LocalPeer;
    use osis_base::{Role, Time};
    use osis_schema::core_types as ct;

    /// Alice's thing `g`, made independent by a grant to bob, and `t` minted with admin `g`
    /// (dependent: `g` is its delete base).
    fn world() -> (LocalPeer, Tid, Tid) {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (alice, bob) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
        let mut m = Mutation::new();
        let g = lp.peers[0].engine.new_thing(&mut m, alice);
        lp.peers[0].commit(m).unwrap();
        lp.hold(g);
        // random epochs: each rotation's keysets place its keys
        lp.peers[0].engine.set_actor(&g, true).unwrap();
        lp.peers[0].engine.grant(&g, &bob, &ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, g);
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        lp.sync_all().unwrap();
        (lp, g, t)
    }

    // spec/crypto.md §7 (Header list; Checked keys), spec/sync-store.md §2: a write lists the
    // delete and write keys of its base's newest current admin and write epochs, the role keys of
    // their secrets; a reader takes a key as right only from the stamp of the keyset body placing
    // it, for a thing whose record chain holds the base, at its own level; a writer holding no
    // admin secret lists the same level-1 key.
    #[test]
    fn a_write_lists_its_bases_newest_keys_and_a_reader_places_them_spec_crypto_7() {
        let (lp, g, t) = world();
        let listed = |i: usize| lp.peers[i].engine.core.listed_keys(&g).map(|k| k.expect("listed").to_bytes());
        let [delete, write] = listed(0);
        for p in &lp.peers {
            let core = &p.engine.core;
            let placed = core.placed_keys(&g);
            for (level, key) in [(DELETE_ADMIN, delete), (DELETE_WRITER, write)] {
                let since = *placed.get(&(level, key)).expect("placed");
                assert!(core.key_right(&t, level, &key, Ts::MAX), "a thing under g lists g's key");
                assert!(core.key_right(&g, level, &key, Ts::MAX));
                assert!(!core.key_right(&t, level, &key, since), "not before the body placing it");
                assert_eq!(core.key_base(&t, level, &key, None), Some(g));
            }
            // each key at its own level alone, and no other key
            assert!(!core.key_right(&t, DELETE_ADMIN, &write, Ts::MAX) && !core.key_right(&t, DELETE_WRITER, &delete, Ts::MAX));
            assert!(!core.key_right(&t, DELETE_ADMIN, &[7; 32], Ts::MAX));
            // a thing not under g finds nothing in g's keysets
            let me = core.tid();
            assert!(!core.key_right(&me, DELETE_ADMIN, &delete, Ts::MAX));
        }
        // the keys are the role keys of g's secrets (alice holds admin; bob, a writer, the write
        // secret alone)
        let e = lp.peers[0].engine.core.epochs(&g).unwrap();
        assert_eq!(delete, osis_crypto::DeleteSecret::admin(e.admin.newest_held().unwrap().1).verifying_key().to_bytes());
        assert_eq!(write, osis_crypto::DeleteSecret::write(e.write.newest_held().unwrap().1).verifying_key().to_bytes());
        assert_eq!(listed(1), [delete, write], "bob lists the same keys");
        assert!(lp.peers[1].engine.core.epochs(&g).unwrap().admin.newest_held().is_none());
    }

    // spec/crypto.md §7 (Checked keys): the commits a node writes by the flow list right keys
    // wherever they are held (`Indexes::miskeyed` empty), and a header listing another key for
    // a thing is wrong for that thing alone.
    #[test]
    fn written_commits_list_right_keys_and_a_made_up_key_is_wrong_for_its_thing_spec_crypto_7() {
        let (mut lp, _, t) = world();
        let x = osis_base::Ak::new("x:v.0").unwrap();
        let mut m = Mutation::new();
        m.set(t, &x, &osis_base::Value::Int(1)).unwrap();
        let c = lp.peers[1].commit(m).unwrap().unwrap();
        lp.sync_all().unwrap();
        for p in &lp.peers {
            assert!(p.engine.core.ix.miskeyed.is_empty(), "{:?}", p.engine.core.ix.miskeyed);
        }
        let core = &lp.peers[0].engine.core;
        let mut h = (*core.ix.commits.get(&c).unwrap().header).clone();
        assert!(core.wrong_keys(&h).is_empty());
        let listed = h.keys.iter().position(|k| k.level != DELETE_AUTHOR).unwrap();
        h.keys[listed].key = [7; 32];
        assert_eq!(core.wrong_keys(&h), BTreeSet::from([t]));
    }

    // spec/crypto.md §7 (Checked keys; First epochs): a thing minted with a key lists, in its
    // minting, keys nothing placed before, and they count there alone: the same header later (a
    // re-minting by its key, which may since be lowered), or signed by another key, is checked
    // as any, and a key no keyset places is wrong.
    #[test]
    fn only_a_things_first_keys_are_listed_unchecked_spec_crypto_7() {
        let (lp, _, _) = world();
        let core = &lp.peers[0].engine.core;
        let n = core.tid();
        assert!(core.created(&n).is_some_and(|r| r.key().is_some()), "the node thing is minted with a key");
        let (c, _) = core.mintings(&n).next().unwrap();
        let minting = (*core.ix.commits.get(&c).unwrap().header).clone();
        assert!(core.wrong_keys(&minting).is_empty(), "its minting lists its first epochs' keys");
        let listed = minting.keys.iter().position(|k| k.level != DELETE_AUTHOR).unwrap();
        let since = core.placed_keys(&n).values().copied().min().unwrap();
        assert_eq!(since, minting.ts, "its minting places its first keys");
        let mut later = minting.clone();
        later.ts = Ts::from_u64(minting.ts.to_u64() + 1).unwrap();
        assert!(core.wrong_keys(&later).is_empty(), "the keys it lists are placed before a later one");
        later.keys[listed].key = [7; 32];
        assert_eq!(core.wrong_keys(&later), BTreeSet::from([n]), "a re-minting after its first keys is checked");
        let mut other = minting.clone();
        other.keys[listed].key = [7; 32];
        assert!(core.wrong_keys(&other).is_empty(), "before any key is placed, the record's key lists unchecked");
        other.key = Some(osis_base::SignKey([3; 32]));
        assert_eq!(core.wrong_keys(&other), BTreeSet::from([n]), "another key signing as n is checked");
    }

    // spec/crypto.md §7 (Header list; Checked keys): a may-grant writer's grant lists g's placed
    // keys, right everywhere; listing instead a key of its own (g's write key at the admin level,
    // or a key its write secret derives for that level) is wrong for g.
    #[test]
    fn a_may_grant_writers_grant_listing_its_own_key_is_wrong_spec_crypto_7() {
        let (mut lp, g, _) = world();
        let bob = lp.peers[1].engine.tid();
        lp.peers[0].engine.grant(&g, &bob, &ct::Grant { role: Role::Write, until: None, may_grant: true, retain: false, floor: None }).unwrap();
        lp.sync_all().unwrap();
        let mut m = Mutation::new();
        let to = lp.peers[1].engine.new_thing(&mut m, bob);
        lp.peers[1].commit(m).unwrap();
        lp.peers[1].engine.set_actor(&to, true).unwrap();
        let before = lp.commit_ids(1);
        lp.peers[1].engine.grant(&g, &to, &ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        lp.sync_all().unwrap();
        let roles = osis_base::Ak::new("roles.0").unwrap();
        let core = &lp.peers[0].engine.core;
        let c = *lp.commit_ids(1).difference(&before).find(|c| core.ix.commits.get(c).is_some_and(|m| m.header.aspects.iter().any(|a| a.tid == g && a.ak == roles))).expect("the grant");
        for p in &lp.peers {
            assert!(p.engine.core.ix.miskeyed.is_empty(), "the flow's grant lists right keys");
        }
        let core = &lp.peers[0].engine.core;
        let h = (*core.ix.commits.get(&c).unwrap().header).clone();
        let listed_write = core.listed_keys(&g)[1].unwrap().to_bytes();
        let write = lp.peers[1].engine.core.epochs(&g).unwrap().write.newest_held().unwrap().1.clone();
        assert!(lp.peers[1].engine.core.epochs(&g).unwrap().admin.newest_held().is_none(), "bob holds no admin secret");
        let own = [listed_write, osis_crypto::DeleteSecret::admin(&write).verifying_key().to_bytes()];
        let on_g = h.aspects.iter().find(|a| a.tid == g).expect("the grant writes g");
        let at = on_g.keys.iter().copied().find(|k| h.keys[*k].level == DELETE_ADMIN).expect("its grant write lists the admin level");
        for key in own {
            let mut forged = h.clone();
            forged.keys[at].key = key;
            assert_eq!(core.wrong_keys(&forged), BTreeSet::from([g]), "bob's own key at the admin level");
        }
    }

    // spec/crypto.md §7 (Checked keys), spec/commits.md §4 (Unjudgeable): a write listing a key
    // whose placing keyset a reader does not hold pends there, and applies once the rotation
    // placing it arrives after it (`Wake::Keys`). Alice rotates g's admin and writes under it;
    // bob's node gets her write, and only then the rotation.
    #[test]
    fn a_write_applies_once_the_rotation_placing_its_key_arrives_after_it_spec_crypto_7() {
        let (mut lp, g, _) = world();
        let x = osis_base::Ak::new("x:v.0").unwrap();
        let rot = lp.peers[0].engine.rotate_leaving_out(&g, &[Role::Admin], &[]).unwrap().expect("rotated");
        lp.advance(1_000);
        let mut m = Mutation::new();
        m.set(g, &x, &osis_base::Value::Int(1)).unwrap();
        let c = lp.peers[0].commit(m).unwrap().unwrap();
        let listed = lp.peers[0].engine.core.listed_keys(&g)[0].unwrap().to_bytes();
        let pk = lp.peers[0].engine.package(&c).unwrap().unwrap();
        lp.deliver(1, &pk).unwrap();
        let e = &mut lp.peers[1].engine;
        assert!(!e.core.placed_keys(&g).contains_key(&(DELETE_ADMIN, listed)), "bob holds no keyset placing the key");
        assert!(e.pends(&c) && !e.holds_commit(&c), "unjudgeable while the rotation is not here: it pends");
        assert_ne!(e.get(&g, &x).unwrap(), Some(osis_base::Value::Int(1)));
        let pk = lp.peers[0].engine.package(&rot).unwrap().unwrap();
        lp.deliver(1, &pk).unwrap();
        let e = &mut lp.peers[1].engine;
        assert!(e.holds_commit(&c) && !e.core.miskeyed(&c, &g), "right once the key is placed");
        assert_eq!(e.get(&g, &x).unwrap(), Some(osis_base::Value::Int(1)));
    }

    // spec/commits.md §4 (Unjudgeable; Apply: a waiting part waits alone), spec/crypto.md §7
    // (Checked keys: the commit's deltas on other things are judged by their own keys): a commit
    // whose part on g lists a key bob holds no placing keyset of yet applies its part on h, whose
    // keys bob holds placed; the part on g waits, the commit pending for it, and applies once the
    // rotation arrives (`Wake::Keys` of an applied commit's waiting part), with no wake left for a
    // full scan, and bob opened again reads the same.
    #[test]
    fn a_part_listing_a_key_not_placed_here_waits_alone_spec_commits_4() {
        let (mut lp, g, _) = world();
        let (alice, bob) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
        let mut m = Mutation::new();
        let h = lp.peers[0].engine.new_thing(&mut m, alice);
        lp.peers[0].commit(m).unwrap();
        lp.hold(h);
        lp.peers[0].engine.grant(&h, &bob, &ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        lp.sync_all().unwrap();
        let x = osis_base::Ak::new("x:v.0").unwrap();
        let rot = lp.peers[0].engine.rotate_leaving_out(&g, &[Role::Admin], &[]).unwrap().expect("rotated");
        lp.advance(1_000);
        let mut m = Mutation::new();
        m.set(g, &x, &osis_base::Value::Int(1)).unwrap();
        m.set(h, &x, &osis_base::Value::Int(2)).unwrap();
        let c = lp.peers[0].commit(m).unwrap().unwrap();
        let pk = lp.peers[0].engine.package(&c).unwrap().unwrap();
        lp.deliver(1, &pk).unwrap();
        let e = &mut lp.peers[1].engine;
        assert!(e.holds_commit(&c) && e.pends(&c), "applied, its part on g waiting");
        assert_eq!(e.get(&h, &x).unwrap(), Some(osis_base::Value::Int(2)), "the part on h is judged by h's keys");
        assert_ne!(e.get(&g, &x).unwrap(), Some(osis_base::Value::Int(1)));
        let pk = lp.peers[0].engine.package(&rot).unwrap().unwrap();
        lp.deliver(1, &pk).unwrap();
        let e = &mut lp.peers[1].engine;
        assert_eq!(e.get(&g, &x).unwrap(), Some(osis_base::Value::Int(1)), "applies once the key is placed");
        assert!(!e.pends(&c) && !e.core.miskeyed(&c, &g));
        assert_eq!(e.lost_wakes().unwrap(), Vec::new());
        lp.peers[1].restart(7).unwrap();
        let e = &mut lp.peers[1].engine;
        assert_eq!((e.get(&g, &x).unwrap(), e.get(&h, &x).unwrap()), (Some(osis_base::Value::Int(1)), Some(osis_base::Value::Int(2))), "opened again alike");
        assert!(!e.pends(&c));
    }

}
