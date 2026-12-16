//! Claims (spec/sync-store.md §3): the claim blocks an encryption of a commit boxing holders on a
//! thing carries, and the step secrets and claim keys they are found by.

use crate::sync::Unit;
use crate::engine::{Core, Engine};
use crate::error::Result;
use osis_base::{Role, Tid};
use osis_blob::{Claim, ClaimBlock};
use osis_commit::{CommitBlob, Header, SectionSeal};
use osis_crypto::{CryptoRngCore, WPayload, Epoch, KemPublicKey, RoleKey, Secret32, X25519Secret};
use std::collections::{BTreeMap, BTreeSet};

/// What an encryption of a commit holds of one thing its role parts are on: the thing, its sync
/// ID, the key of the section holding those parts (none where it went verbatim) and the boxes
/// they put, per holder the (role, epoch) of each with the holder's keyset it is to.
pub(crate) struct Boxing {
    pub(crate) thing: Tid,
    unit_tid: Tid,
    section: Option<Secret32>,
    pub(crate) boxes: BTreeMap<Tid, Vec<(Role, Epoch, Option<To>)>>,
}

/// The keyset of the holder a box is to (spec/keys.md §4 Boxes): a sealed box's keyset (a joint
/// box's last), or a symmetric box's epoch, whose KEM key the writer derives from the secret.
#[derive(Clone, Copy)]
pub(crate) enum To {
    Sealed(Epoch),
    Symmetric(Epoch),
}

impl To {
    fn of(b: &osis_schema::core_types::SecretBox) -> Option<To> {
        use osis_keys::aspects::from_schema;
        use osis_schema::core_types::SecretBox;
        match b {
            SecretBox::Sealed(x) => x.keyset.as_ref().and_then(|e| from_schema(e).ok()).map(To::Sealed),
            SecretBox::Joint(x) => x.keysets.iter().next_back().and_then(|e| from_schema(e).ok()).map(To::Sealed),
            SecretBox::Symmetric(x) => from_schema(&x.epoch).ok().map(To::Symmetric),
            SecretBox::Open(_) => None,
        }
    }
}

impl Core {
    /// The step secret of sync epoch `e` of `x` this node writes claims under (spec/sync-store.md
    /// §3 Step key): of the first step entry at `e` whose key it derives from `e`'s sync secret
    /// and that entry's claim epoch's roles secret. Readers alone; none for an epoch of a derived
    /// role, which boxes nobody, nor where no entry it derives is held (its commit puts its own,
    /// `own_step`).
    pub(crate) fn step_secret(&self, x: &Tid, e: &Epoch) -> Option<X25519Secret> {
        let epochs = self.epochs(x)?;
        let sync = epochs.sync.reading_secret(e)?;
        self.ix.steps.of(&(*x, *e)).iter().find_map(|(k, c)| {
            let roles = epochs.read.checked_roles(c).or_else(|| epochs.read.reading_secret(c).map(|s| osis_crypto::roles_secret(s.secret())))?;
            let ss = osis_crypto::step_secret(sync.secret(), &roles);
            (ss.public() == *k).then_some(ss)
        })
    }

    /// The step entry this node puts at sync epoch `e` of `x` where it holds none it derives
    /// (`step_secret`): its claim epoch the newest current read epoch whose roles secret it holds
    /// (spec/sync-store.md §3 Step key). None where it holds no secret of `e` or no such epoch,
    /// or holds one already.
    pub(crate) fn own_step(&self, x: &Tid, e: &Epoch) -> Option<([u8; 32], Epoch)> {
        if self.step_secret(x, e).is_some() {
            return None;
        }
        let epochs = self.epochs(x)?;
        let sync = epochs.sync.secret(e)?;
        let read = &epochs.read;
        let claim = osis_keys::newest_of(read.current().iter().filter(|c| read.checked_roles(c).is_some()))?;
        Some((osis_crypto::step_secret(sync.secret(), &read.checked_roles(&claim)?).public(), claim))
    }

    /// The step keys of sync epoch `e` of `x` known here (spec/sync-store.md §3 Step key): its
    /// step entries' (each put by a reader, checked by none but readers: a junk one leaves only its
    /// writer's claims unfound).
    pub(crate) fn step_keys(&self, x: &Tid, e: &Epoch) -> Vec<[u8; 32]> {
        self.ix.steps.of(&(*x, *e)).iter().map(|(k, _)| *k).collect()
    }

    /// The step keys of `x`'s current sync epochs known here (`step_keys`).
    pub(crate) fn current_step_keys(&self, x: &Tid) -> Vec<[u8; 32]> {
        let Some(es) = self.epochs(x) else { return Vec::new() };
        es.sync.current().iter().flat_map(|e| self.step_keys(x, e)).collect()
    }
}

impl Engine {
    /// What commit `c` (header `h`, its sections as `seals` keep them) boxes on each thing its
    /// held role parts are on, by its unit (spec/sync-store.md §2 Unit).
    pub(crate) fn boxing(&mut self, c: &CommitBlob, h: &Header, seals: &[SectionSeal]) -> Result<Vec<Boxing>> {
        let id = c.id();
        let mut by: BTreeMap<Tid, Vec<usize>> = BTreeMap::new();
        for p in &c.parts {
            if let Some(a) = h.aspects.get(p.ai).filter(|a| osis_schema::core_types::under_roles(a.ak.as_str())) {
                by.entry(a.tid).or_default().push(p.ai);
            }
        }
        let mut out = Vec::new();
        for (x, ais) in by {
            // its thing unit (spec/sync.md §1), named by its tid
            let unit_tid = x;
            let section = seals.iter().find_map(|s| match s {
                SectionSeal::Keyed { ais: sa, key, .. } if sa.iter().any(|a| ais.contains(a)) => Some(key.clone()),
                _ => None,
            });
            let secrets = ais.iter().copied().find(|ai| h.aspects.get(*ai).is_some_and(|a| a.ak.as_str() == "secrets.0"));
            let mut boxes: BTreeMap<Tid, Vec<(Role, Epoch, Option<To>)>> = BTreeMap::new();
            if let Some(si) = secrets
                && let Some(f) = self.read(|tx| crate::apply::held_fragment(tx, &id, si))?
            {
                // reader boxes too (spec/keys.md §4 Reader boxes): a left-out holder takes a
                // reader's re-seal by its claim
                let w = crate::apply::keys::secrets_write(&f);
                for (k, b) in w.boxes.into_iter().chain(w.readers) {
                    if let Ok(e) = osis_keys::aspects::from_schema(&k.epoch) {
                        boxes.entry(k.holder.0).or_default().push((k.role, e, To::of(&b)));
                    }
                }
            }
            out.push(Boxing { thing: x, unit_tid, section, boxes });
        }
        Ok(out)
    }

    /// The claim blocks of an encryption of blob key `blob_key` and salt `salt` (spec/sync-store.md
    /// §3 Claim block): per thing of `boxing`, per current sync epoch of it whose secret this node
    /// holds for its role, each holder's one claim, the blob key and the key of the section holding the
    /// commit's role parts on the thing, sealed to the KEM key of the keyset its newest read box is
    /// to, else its box at sync at that epoch's (one with no KEM key here left out), signed
    /// by that epoch's sync key; a block of dummies alone where this node holds no step secret of
    /// the epoch or no such section key; paged where they are more than a claim page holds
    /// (`frame` makes each page).
    pub(crate) fn claim_blocks(&mut self, boxing: &[Boxing], blob_key: &Secret32, salt: &[u8; 16], frame: &mut crate::per_unit::blobs::PageFrame<'_>, rng: &mut dyn CryptoRngCore) -> Result<Vec<ClaimBlock>> {
        let mut out = Vec::new();
        for b in boxing {
            let Some(epochs) = self.core.epochs(&b.thing) else { continue };
            for e in epochs.sync.current() {
                // signed only with a secret held for its role (spec/keys.md §9 Reading-only secrets)
                let Some(secret) = epochs.sync.secret(&e) else { continue };
                let sync_key = secret.key(RoleKey::Sync);
                let mut claims = Vec::new();
                if let Some(ss) = self.core.step_secret(&b.thing, &e)
                    && let Some(section) = &b.section
                {
                    let keys = WPayload { blob_key: blob_key.clone(), section_key: section.clone() };
                    for (m, at) in &b.boxes {
                        let newest = osis_keys::newest_of(at.iter().filter(|(r, _, _)| *r == Role::Read).map(|(_, x, _)| x));
                        let by = at.iter().find(|(r, x, _)| *r == Role::Read && Some(*x) == newest).or_else(|| at.iter().find(|(r, x, _)| *r == Role::Sync && *x == e));
                        if let Some((r, _, to)) = by
                            && let Some(claim) = self.claim_of(m, (*r, *to), &ss, &b.unit_tid, &keys, rng)?
                        {
                            claims.push(claim);
                        }
                    }
                }
                out.push(ClaimBlock::sign_paged(sync_key, &b.unit_tid, salt, claims, self.core.faults.claim_page.unwrap_or(osis_blob::CLAIM_PAGE), frame, rng)?.block);
            }
        }
        Ok(out)
    }

    /// Holder `m`'s claim under step secret `ss`, carrying `keys`, sealed to the KEM key of `m`'s
    /// keyset of role `to.0` its box is to: none where that key is not held here or the DH is
    /// non-contributory.
    fn claim_of(&mut self, m: &Tid, to: (Role, Option<To>), ss: &X25519Secret, unit_tid: &Tid, keys: &WPayload, rng: &mut dyn CryptoRngCore) -> Result<Option<Claim>> {
        let step_key = ss.public();
        if m.is_public() {
            let key = osis_crypto::public_claim_key(unit_tid, &step_key).verifying_key().to_bytes();
            return Ok(Some(Claim { key, w: osis_crypto::public_w(keys) }));
        }
        let (r, Some(to)) = to else { return Ok(None) };
        let Some(kem) = self.holder_kem_key(m, r, to)? else { return Ok(None) };
        let Ok(key) = osis_crypto::claim_key(ss, &kem.x25519(), unit_tid, &step_key) else { return Ok(None) };
        let key = key.verifying_key().to_bytes();
        let w = osis_crypto::seal_w(&kem, unit_tid, &key, keys, rng)?;
        Ok(Some(Claim { key, w }))
    }

    /// The KEM key of `m`'s keyset of role `r` a box is to: a sealed box's, read from the body
    /// noting it; a symmetric box's, derived from the held secret.
    fn holder_kem_key(&mut self, m: &Tid, r: Role, to: To) -> Result<Option<KemPublicKey>> {
        match to {
            To::Sealed(e) => self.read(|tx| crate::apply::keys::keyset_kem(tx, m, r, &e)),
            To::Symmetric(e) => Ok(self.core.epochs(m).and_then(|x| x.role(r).secret(&e).map(|s| s.kem().public().clone()))),
        }
    }
}

/// Step keys (spec/sync-store.md §3 Step key).
type StepKeys = BTreeSet<[u8; 32]>;

/// What a claim of a blob under S gives this node (spec/sync-store.md §3 Taking a claim): S's
/// thing, the blob key and the key of the section holding the commit's role parts on it.
pub(crate) type Took = Option<(Tid, Secret32, Secret32)>;

impl Engine {
    /// Takes the heads Head answers gave for `s` (`per_unit::Carried::heard`), one per source answering on a
    /// connection up now: the step keys this node computes claim keys at beside its own. The same
    /// again moves nothing; none forgets them.
    pub fn hear_heads(&mut self, s: &Unit, heads: Vec<osis_blob::WireHead>) {
        if heads.is_empty() {
            self.core.units.heard.remove(&s.tid);
            return;
        }
        if self.core.units.heard.get(&s.tid).is_some_and(|h| **h == heads) {
            return;
        }
        self.core.units.heard.insert(s.tid, std::sync::Arc::new(heads));
    }

    /// The step keys of `s` this node finds claims at: those of every sync keyset of `s`'s
    /// things `things` held and of their current sync epochs (`Core::current_step_keys`), the
    /// heard head's, and `more` (a store's head's); with those of a head sync epoch (its own
    /// heads', the heard one's, `more`).
    fn step_keys(&mut self, s: &Unit, t: &Tid, more: &[[u8; 32]]) -> Result<(StepKeys, StepKeys)> {
        let mut head: BTreeSet<[u8; 32]> = more.iter().copied().collect();
        head.extend(self.core.units.heard.get(&s.tid).iter().flat_map(|hs| hs.iter()).flat_map(|h| h.sync.iter()).flat_map(|(_, ss)| ss.iter().copied()));
        let mut all = head.clone();
        if let Some(o) = self.unit_head(t)? {
            head.extend(o.head.step_keys().copied());
        }
        all.extend(self.core.steps_noted(t).flat_map(|(_, ks)| ks.iter().map(|(k, _)| *k)));
        all.extend(self.core.current_step_keys(t));
        all.extend(head.iter().copied());
        Ok((all, head))
    }

    /// A claim of a holder this node reaches `s`'s thing through (`claimants`) in blob `bytes`
    /// under `s`, opened (spec/sync-store.md §3 Taking a claim): found by its claim key at a step
    /// key known here (`step_keys`; a block that does not verify under `s` counts for nothing);
    /// the public's, where this node holds `s` without reading it, only at a head step key.
    /// `head`: the step keys of a head of `s` known beside this node's own; `pages`: the bytes of
    /// the blob's claim pages held (spec/wire.md §5 Claim pages), a claim in a page not given not
    /// found.
    pub(crate) fn take_claims(&mut self, s: &Unit, bytes: &[u8], head: &[[u8; 32]], pages: &[Vec<u8>]) -> Result<Took> {
        let Ok(Some(prefix)) = osis_blob::clear_prefix(bytes) else { return Ok(None) };
        if prefix.blocks().is_empty() || osis_blob::is_claim_page(bytes) {
            return Ok(None);
        }
        // the claim pages at hand, by blob ID (spec/wire.md §5 Claim pages)
        let pages: BTreeMap<osis_base::BlobId, (ClaimBlock, [u8; 16])> = pages.iter().filter_map(|p| osis_blob::read_page(p)).map(|(id, b, salt)| (id, (b, salt))).collect();
        let Some(thing) = self.unit_thing(s)? else { return Ok(None) };
        let (steps, head) = self.step_keys(s, &thing, head)?;
        let claimants = self.claimants(Some(thing));
        // each claim key tried, as its public key, once for every block; the public's held
        // without reading S at the head alone
        let steps: Vec<[u8; 32]> = steps.into_iter().collect();
        let tried: Vec<(Option<&osis_crypto::RoleSecret>, [u8; 32])> = steps
            .iter()
            .zip(claimants.claim_keys(&mut self.core.units.claim_keys, s, &steps))
            .flat_map(|(sk, at)| {
                let public = claimants.public || (claimants.public_at_head && head.contains(sk));
                at.into_iter().filter(move |(k, _)| k.is_some() || public).map(|(k, x)| (k, x.verifying_key().to_bytes()))
            })
            .collect();
        for block in prefix.blocks() {
            if !block.verifies(&s.tid, prefix.salt()) {
                continue;
            }
            // its claims: inline, or those of each page it names that verifies under S by the
            // same sync key
            let paged = block.pages().iter().filter_map(|id| pages.get(id)).filter(|(b, salt)| b.sync_pk() == block.sync_pk() && b.verifies(&s.tid, salt));
            let claims: Vec<&osis_blob::Claim> = block.claims().iter().chain(paged.flat_map(|(b, _)| b.claims())).collect();
            for (k, key) in &tried {
                let Some(c) = claims.iter().find(|c| c.key == *key) else { continue };
                let keys = match k {
                    Some(r) => osis_crypto::open_w(r.kem(), &s.tid, &c.key, &c.w),
                    None => osis_crypto::read_public_w(&c.w),
                };
                if let Some(k) = keys {
                    return Ok(Some((thing, k.blob_key, k.section_key)));
                }
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::local_peer::LocalPeer;
    use crate::sync::Unit;
    use crate::{Engine, Mutation};
    use osis_base::Tid;

    // spec/sync-store.md §3 Claim key: a unit's claim keys are derived once while it is asked of
    // (those of its last two asks kept), per unit, and go when it stops being synced
    // (`Engine::shredding`)
    #[test]
    fn claim_keys_kept_while_asked_and_go_with_the_unit() {
        let mut lp = LocalPeer::new(1, 0, osis_base::Time(1_700_000_000_000)).unwrap();
        let e = &mut lp.peers[0].engine;
        let me = e.tid();
        let mut m = Mutation::new();
        let (t, u) = (e.new_thing(&mut m, me), e.new_thing(&mut m, me));
        e.commit(m).unwrap().unwrap();
        let step = |i: u8| osis_crypto::X25519Secret::from_secret(&osis_crypto::Secret32::from_bytes([i; 32])).public();
        let derived = |e: &mut Engine, x: Tid, sks: &[[u8; 32]]| {
            let c = e.claimants(Some(x));
            let _ = osis_base::costs::take();
            assert_eq!(c.claim_keys(&mut e.core.units.claim_keys, &Unit::thing(x), sks).len(), sks.len());
            osis_base::costs::take().into_iter().filter(|c| c.0 == "claim: key").map(|c| c.2).sum::<u64>()
        };
        let h = e.claimants(Some(t)).keys.len() as u64;
        assert!(h > 0);
        let (a, b, d) = ([step(4), step(5)], [step(5), step(6)], [step(7)]);
        assert_eq!(derived(e, t, &a), 2 * h);
        assert_eq!(derived(e, t, &b), h, "a step key asked before is kept");
        assert_eq!(derived(e, u, &a), 2 * h, "per unit");
        assert_eq!(derived(e, t, &d), h);
        assert_eq!(derived(e, t, &b), 0, "the ask before is kept");
        assert_eq!(derived(e, t, &a), h, "an older one is not");
        e.shredding(&Unit::thing(t), &[]).unwrap();
        assert_eq!(e.core.units.claim_keys.units(), 1, "a unit synced no more keeps none");
        assert_eq!(derived(e, t, &a), 2 * h);
    }

    // spec/sync-store.md §3 Claim key: the public's claim keys are kept while asked of, as a
    // holder's are
    #[test]
    fn public_claim_keys_kept_while_asked() {
        let mut lp = LocalPeer::new(1, 0, osis_base::Time(1_700_000_000_000)).unwrap();
        let e = &mut lp.peers[0].engine;
        let me = e.tid();
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, me);
        e.commit(m).unwrap().unwrap();
        let sks = [4u8, 5].map(|i| osis_crypto::X25519Secret::from_secret(&osis_crypto::Secret32::from_bytes([i; 32])).public());
        let mut c = e.claimants(Some(t));
        c.public = true;
        let mut derived = || {
            let _ = osis_base::costs::take();
            let _ = c.claim_keys(&mut e.core.units.claim_keys, &Unit::thing(t), &sks);
            osis_base::costs::take().into_iter().filter(|c| c.0 == "claim: public key").map(|c| c.2).sum::<u64>()
        };
        assert_eq!(derived(), 2);
        assert_eq!(derived(), 0, "kept");
    }

    // spec/sync-store.md §3 Claim key: an ask keeps the claim keys of the holders it reaches
    // alone; one dropped from the claimants is neither served nor kept, and a unit asked with
    // none keeps nothing
    #[test]
    fn claim_keys_of_a_holder_no_longer_reached_go() {
        use crate::sync::{ClaimKeys, Claimants};
        use osis_crypto::{RoleSecret, Secret32};
        let step = |i: u8| osis_crypto::X25519Secret::from_secret(&Secret32::from_bytes([i; 32])).public();
        let (a, b) = (RoleSecret::new(Secret32::from_bytes([1; 32])), RoleSecret::new(Secret32::from_bytes([2; 32])));
        let (s, mut kept) = (Unit::thing(Tid::from_bytes([3; 15])), ClaimKeys::default());
        let ask = |kept: &mut ClaimKeys, keys: &[&RoleSecret], sk: u8| {
            let c = Claimants { keys: keys.iter().map(|k| (*k).clone()).collect(), ..Default::default() };
            let _ = osis_base::costs::take();
            let got: Vec<usize> = c.claim_keys(kept, &s, &[step(sk)]).iter().map(Vec::len).collect();
            (got, osis_base::costs::take().into_iter().filter(|c| c.0 == "claim: key").map(|c| c.2).sum::<u64>())
        };
        assert_eq!(ask(&mut kept, &[&a, &b], 4), (vec![2], 2));
        assert_eq!(ask(&mut kept, &[&a], 5), (vec![1], 1), "b is not served");
        assert_eq!(ask(&mut kept, &[&a, &b], 4), (vec![2], 1), "a's ask before is kept, b's is not");
        assert_eq!(ask(&mut kept, &[], 4), (vec![0], 0));
        assert_eq!(kept.units(), 0, "a unit asked of no holder keeps nothing");
    }
}
