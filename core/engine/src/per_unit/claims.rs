//! Claims (spec/sync-store.md §3): the claim blocks an encryption of a commit boxing holders on an
//! independent thing carries, and the step secrets and claim keys they are found by.

use crate::sync::Unit;
use crate::engine::{Core, Engine};
use crate::error::Result;
use osis_base::{Role, Tid};
use osis_blob::{Claim, ClaimBlock};
use osis_commit::{CommitBlob, Header, SectionSeal};
use osis_crypto::{CryptoRngCore, WPayload, Epoch, KemPublicKey, RoleKey, Secret32, X25519Secret, role_key};
use std::collections::{BTreeMap, BTreeSet};

/// What an encryption of a commit holds of one thing its role parts are on: the thing, its sync
/// ID, the key of the section holding those parts (none where it went verbatim) and the boxes
/// they put, per holder the (role, epoch) of each with the holder's keyset it is to.
pub(crate) struct Boxing {
    thing: Tid,
    unit_tid: Tid,
    section: Option<Secret32>,
    boxes: BTreeMap<Tid, Vec<(Role, Epoch, Option<To>)>>,
}

/// The keyset of the holder a box is to (spec/crypto.md §4): a sealed box's keyset (a joint
/// box's last), or a symmetric box's epoch, whose KEM key the writer derives from the secret.
#[derive(Clone, Copy)]
enum To {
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
    /// The step secret of sync epoch `e` of `x` (spec/sync-store.md §3), where this node holds `e`'s
    /// sync secret and the roles secret of the read epoch `e`'s keyset names, or, `e` derived, the
    /// step secret of its epoch of the mint admin: readers alone.
    pub(crate) fn step_secret(&self, x: &Tid, e: &Epoch) -> Option<X25519Secret> {
        let epochs = self.epochs(x)?;
        if let Some(d) = epochs.sync.get(e).and_then(|i| i.derived) {
            let m = self.mint_admin(x)?;
            return Some(osis_crypto::derived_step_secret(&self.step_secret(&m, &d.base)?, x, &d.salt));
        }
        let sync = epochs.sync.reading_secret(e)?;
        let r = self.keyset(x, Role::Sync, e)?.claim?;
        let roles = epochs.read.checked_roles(&r).or_else(|| epochs.read.reading_secret(&r).map(|s| osis_crypto::roles_secret(s.secret())))?;
        Some(osis_crypto::step_secret(sync.secret(), &roles))
    }

    /// The step keys of sync epoch `e` of `x` known here (spec/sync-store.md §3 Step key): a
    /// random epoch's from its keyset; a derived one's (no keyset gives it one) from its step
    /// secret where held (a reader of its epoch of the mint admin), and the current `keys.0`
    /// `steps` entry where one is (`Indexes::steps`; written by a reader and unchecked: a junk
    /// one only denies claims at `e`).
    pub(crate) fn step_keys(&self, x: &Tid, e: &Epoch) -> Vec<[u8; 32]> {
        if let Some(k) = self.keyset(x, Role::Sync, e).and_then(|k| k.step_key) {
            return vec![k];
        }
        let mut out: Vec<[u8; 32]> = self.step_secret(x, e).map(|s| s.public()).into_iter().collect();
        out.extend(self.ix.steps.get(x).and_then(|s| s.get(e)).filter(|k| !out.contains(k)));
        out
    }

    /// The step keys of `x`'s current sync epochs known here (`step_keys`).
    pub(crate) fn current_step_keys(&self, x: &Tid) -> Vec<[u8; 32]> {
        let Some(es) = self.epochs(x) else { return Vec::new() };
        es.sync.current().iter().flat_map(|e| self.step_keys(x, e)).collect()
    }
}

impl Engine {
    /// What commit `c` (header `h`, its sections as `seals` keep them) boxes on each independent
    /// thing its held role parts are on, by its unit (spec/sync-store.md §2 Unit).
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
            let secrets: Vec<usize> = ais.iter().copied().filter(|ai| h.aspects.get(*ai).is_some_and(|a| a.ak.as_str() == "secrets.0")).collect();
            let mut boxes: BTreeMap<Tid, Vec<(Role, Epoch, Option<To>)>> = BTreeMap::new();
            if !secrets.is_empty()
                && let Some(f) = self.read(|tx| crate::apply::held_joined(tx, &id, secrets))?
            {
                for (k, b) in crate::apply::keys::secrets_write(&f).boxes {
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
    /// holds, each holder's one claim, the blob key and the key of the section holding the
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
                let Some(secret) = epochs.sync.reading_secret(&e) else { continue };
                let sync_key = role_key(RoleKey::Sync, secret.secret());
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
                out.push(ClaimBlock::sign_paged(&sync_key, &b.unit_tid, salt, claims, self.core.claim_page, frame, rng)?.block);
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
    /// Takes the heads Head answers gave for `s` (`Core::heard`), one per source answering on a
    /// connection up now: the step keys this node computes claim keys at beside its own. The same
    /// again moves nothing; none forgets them.
    pub fn hear_heads(&mut self, s: &Unit, heads: Vec<osis_blob::WireHead>) {
        if heads.is_empty() {
            self.core.heard.remove(&s.tid);
            return;
        }
        if self.core.heard.get(&s.tid).is_some_and(|h| **h == heads) {
            return;
        }
        self.core.heard.insert(s.tid, std::sync::Arc::new(heads));
    }

    /// The step keys of `s` this node finds claims at: those of every sync keyset of `s`'s
    /// things `things` held and of their current sync epochs (`Core::current_step_keys`), the
    /// heard head's, and `more` (a store's head's); with those of a head sync epoch (its own
    /// heads', the heard one's, `more`).
    fn step_keys(&mut self, s: &Unit, things: &[Tid], more: &[[u8; 32]]) -> Result<(StepKeys, StepKeys)> {
        let mut head: BTreeSet<[u8; 32]> = more.iter().copied().collect();
        head.extend(self.core.heard.get(&s.tid).iter().flat_map(|hs| hs.iter()).flat_map(|h| h.sync.iter()).flat_map(|(_, ss)| ss.iter().copied()));
        let mut all = head.clone();
        for t in things {
            if let Some(o) = self.owned_units(t)? {
                head.extend(o.head.step_keys().copied());
            }
            all.extend(self.core.keysets_noted(t).filter(|(r, _, _)| *r == osis_base::Role::Sync).filter_map(|(_, _, k)| k.step_key));
            all.extend(self.core.current_step_keys(t));
        }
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
        let things = self.sync_things_of(s)?;
        let Some(thing) = things.first().copied() else { return Ok(None) };
        let (steps, head) = self.step_keys(s, &things, head)?;
        let claimants = self.claimants(&things);
        for block in prefix.blocks() {
            if !block.verifies(&s.tid, prefix.salt()) {
                continue;
            }
            // its claims: inline, or those of each page it names that verifies under S by the
            // same sync key
            let paged = block.pages().iter().filter_map(|id| pages.get(id)).filter(|(b, salt)| b.sync_pk() == block.sync_pk() && b.verifies(&s.tid, salt));
            let claims: Vec<&osis_blob::Claim> = block.claims().iter().chain(paged.flat_map(|(b, _)| b.claims())).collect();
            for step_key in &steps {
                // the public's claim key held without reading S: at the head alone
                let public = claimants.public || (claimants.public_at_head && head.contains(step_key));
                for (_, k) in claimants.each().filter(|(_, k)| k.is_some() || public) {
                    let Some(key) = crate::sync::claim_key_at(k, &s.tid, step_key) else { continue };
                    let key = key.verifying_key().to_bytes();
                    let Some(c) = claims.iter().find(|c| c.key == key) else { continue };
                    let keys = match k {
                        Some(kem) => osis_crypto::open_w(kem, &s.tid, &c.key, &c.w),
                        None => osis_crypto::read_public_w(&c.w),
                    };
                    if let Some(k) = keys {
                        return Ok(Some((thing, k.blob_key, k.section_key)));
                    }
                }
            }
        }
        Ok(None)
    }
}
