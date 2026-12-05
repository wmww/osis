//! Step secrets, claim keys and claims' W (spec/sync-store.md §3, spec/wire.md §5 Claim blocks, §8).

use crate::kdf::{self, kdf};
use crate::{Domain, Error, KemPublicKey, KemSecret, SEALED_OVERHEAD, Secret32, Signature, SigningSecret, VerifyingKey, X25519Secret, open_sealed, seal};
use osis_base::Tid;
use rand_core::CryptoRngCore;
use zeroize::Zeroizing;

/// A claim's W payload: 64 bytes (spec/wire.md §5).
pub const W_PAYLOAD_LEN: usize = 64;
/// A claim's W: a sealed box of the payload, the public's payload padded alike, or a dummy's
/// random bytes.
pub const W_LEN: usize = SEALED_OVERHEAD + W_PAYLOAD_LEN;
/// AD prefix of a W (spec/wire.md §5).
const CLAIM_AD: &[u8] = b"osis v1 claim";

/// What a claim hands its holder (spec/sync-store.md §3 Claims): the blob key and the key of the
/// section holding the commit's role parts on the claim's thing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WPayload {
    pub blob_key: Secret32,
    pub section_key: Secret32,
}

impl WPayload {
    fn to_bytes(&self) -> Zeroizing<[u8; W_PAYLOAD_LEN]> {
        let mut b = Zeroizing::new([0u8; W_PAYLOAD_LEN]);
        let (k, s) = b.split_at_mut(32);
        k.copy_from_slice(self.blob_key.expose());
        s.copy_from_slice(self.section_key.expose());
        b
    }

    fn from_bytes(b: &[u8]) -> Option<WPayload> {
        let (k, s) = (b.get(..32)?, b.get(32..)?);
        (b.len() == W_PAYLOAD_LEN).then_some(())?;
        Some(WPayload { blob_key: Secret32::from_bytes(k.try_into().ok()?), section_key: Secret32::from_bytes(s.try_into().ok()?) })
    }
}

/// The step secret of a sync epoch: X25519 private key `kdf("step key", sync secret, roles secret)`,
/// the roles secret that of the sync keyset's claim epoch (spec/wire.md §8).
pub fn step_secret(sync_secret: &Secret32, roles_secret: &Secret32) -> X25519Secret {
    X25519Secret::from_secret(&kdf(kdf::STEP_KEY, sync_secret.expose(), roles_secret.expose()))
}

/// The step secret of a derived sync epoch of `tid` under `salt`: `kdf("thing step", step secret
/// of its epoch of the mint admin, tid || salt)` (spec/sync-store.md §3).
pub fn derived_step_secret(of_mint_admin: &X25519Secret, tid: &Tid, salt: &[u8; 16]) -> X25519Secret {
    X25519Secret::from_secret(&kdf(kdf::THING_STEP, &of_mint_admin.to_bytes()[..], &crate::sign::tid_salt(tid, salt)))
}

/// A holder's claim key: seed `kdf("claim key", DH(own, their), unit_tid || step_key)`. A writer passes
/// the step secret and the holder's X25519 key; the holder its X25519 private key and the step key.
/// A non-contributory DH gives none.
pub fn claim_key(own: &X25519Secret, their: &[u8; 32], unit_tid: &Tid, step_key: &[u8; 32]) -> Result<SigningSecret, Error> {
    let dh = own.dh(their)?;
    let mut input = Vec::with_capacity(48);
    input.extend_from_slice(unit_tid.as_bytes());
    input.extend_from_slice(step_key);
    Ok(SigningSecret::from_seed(&kdf(kdf::CLAIM_KEY, dh.expose(), &input)))
}

/// The public's claim key: seed `kdf("public claim key", unit_tid, step_key)`: anyone holding a step of the
/// epoch computes it.
pub fn public_claim_key(unit_tid: &Tid, step_key: &[u8; 32]) -> SigningSecret {
    SigningSecret::from_seed(&kdf(kdf::PUBLIC_CLAIM_KEY, unit_tid.as_bytes(), step_key))
}

fn claim_ad(unit_tid: &Tid, claim_key: &[u8; 32]) -> Vec<u8> {
    let mut ad = Vec::with_capacity(CLAIM_AD.len() + 48);
    ad.extend_from_slice(CLAIM_AD);
    ad.extend_from_slice(unit_tid.as_bytes());
    ad.extend_from_slice(claim_key);
    ad
}

/// W for a holder: `keys` sealed to its read KEM key, bound to the unit and its claim key.
pub fn seal_w(pk: &KemPublicKey, unit_tid: &Tid, claim_key: &[u8; 32], keys: &WPayload, rng: &mut dyn CryptoRngCore) -> Result<Vec<u8>, Error> {
    seal(pk, &claim_ad(unit_tid, claim_key), &keys.to_bytes()[..], rng)
}

/// Opens a holder's W; `None` when it does not open or holds another payload.
pub fn open_w(sk: &KemSecret, unit_tid: &Tid, claim_key: &[u8; 32], w: &[u8]) -> Option<WPayload> {
    WPayload::from_bytes(&open_sealed(sk, &claim_ad(unit_tid, claim_key), w).ok()?)
}

/// The public's W: the payload in clear, then zeros to `W_LEN`.
pub fn public_w(keys: &WPayload) -> Vec<u8> {
    let mut w = keys.to_bytes().to_vec();
    w.resize(W_LEN, 0);
    w
}

/// Reads the public's W; `None` unless it is a payload followed by zeros.
pub fn read_public_w(w: &[u8]) -> Option<WPayload> {
    let (payload, pad) = (w.get(..W_PAYLOAD_LEN)?, w.get(W_PAYLOAD_LEN..)?);
    (w.len() == W_LEN && pad.iter().all(|x| *x == 0)).then_some(())?;
    WPayload::from_bytes(payload)
}

/// The digest a claim block's signature covers: BLAKE3(unit_tid || salt || the block's bytes
/// before its signature) (spec/wire.md §5).
pub fn claim_block_digest(unit_tid: &Tid, salt: &[u8; 16], unsigned: &[u8]) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    h.update(unit_tid.as_bytes()).update(salt).update(unsigned);
    *h.finalize().as_bytes()
}

/// Signs a claim block by its sync key.
pub fn sign_claim_block(sync_key: &SigningSecret, unit_tid: &Tid, salt: &[u8; 16], unsigned: &[u8]) -> Signature {
    sync_key.sign(Domain::ClaimBlock, &claim_block_digest(unit_tid, salt, unsigned))
}

/// Verifies a claim block's signature under the sync key it names, for the unit it is read
/// under.
pub fn verify_claim_block(sync_pk: &VerifyingKey, unit_tid: &Tid, salt: &[u8; 16], unsigned: &[u8], sig: &Signature) -> Result<(), Error> {
    sync_pk.verify(Domain::ClaimBlock, &claim_block_digest(unit_tid, salt, unsigned), sig)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SeededRng, roles_secret};

    // spec/sync-store.md §3 Step key: a derived step secret is a function of the mint admin's
    // step secret, tid and salt, distinct per each
    #[test]
    fn derived_step_secrets() {
        let m = step_secret(&Secret32::from_bytes([1; 32]), &Secret32::from_bytes([2; 32]));
        let (t1, t2) = (Tid::from_bytes([1; 15]), Tid::from_bytes([2; 15]));
        let a = derived_step_secret(&m, &t1, &[0; 16]).public();
        let want = X25519Secret::from_secret(&kdf("thing step", &m.to_bytes()[..], &[[1u8; 15].as_slice(), &[0u8; 16]].concat())).public();
        assert_eq!(a, want);
        assert_eq!(a, derived_step_secret(&m, &t1, &[0; 16]).public());
        let others = [derived_step_secret(&m, &t2, &[0; 16]).public(), derived_step_secret(&m, &t1, &[1; 16]).public(), m.public()];
        assert!(others.iter().all(|o| *o != a));
    }

    // spec/sync-store.md §3: a writer holding the step secret and the holder holding its KEM key derive
    // the same claim key; another unit, step key or holder another; a non-contributory DH none
    #[test]
    fn a_claim_key_agrees_at_both_sides_spec_sync_store_3() {
        let ss = step_secret(&Secret32::from_bytes([1; 32]), &roles_secret(&Secret32::from_bytes([2; 32])));
        let step_key = ss.public();
        let m = KemSecret::derive(&Secret32::from_bytes([6; 32]));
        let s = Tid::from_bytes([7; 15]);
        let by_writer = claim_key(&ss, &m.public().x25519(), &s, &step_key).unwrap().verifying_key();
        let by_holder = claim_key(m.x25519(), &step_key, &s, &step_key).unwrap().verifying_key();
        assert_eq!(by_writer, by_holder);
        assert_ne!(claim_key(&ss, &m.public().x25519(), &Tid::from_bytes([8; 15]), &step_key).unwrap().verifying_key(), by_holder);
        let other = KemSecret::derive(&Secret32::from_bytes([5; 32]));
        assert_ne!(claim_key(&ss, &other.public().x25519(), &s, &step_key).unwrap().verifying_key(), by_holder);
        // the step secret takes the roles secret: the sync secret alone (a store's) gives another
        let store = step_secret(&Secret32::from_bytes([1; 32]), &Secret32::from_bytes([0; 32]));
        assert_ne!(store.public(), step_key);
        assert_eq!(claim_key(&ss, &[0; 32], &s, &step_key).err(), Some(Error::NonContributory));
        assert_ne!(public_claim_key(&s, &step_key).verifying_key(), public_claim_key(&Tid::from_bytes([8; 15]), &step_key).verifying_key());
    }

    // spec/wire.md §5: W opens only for its holder, under its unit and claim key; the public's
    // only as its payload followed by zeros
    #[test]
    fn w_opens_only_for_its_holder_spec_wire_5() {
        let mut rng = SeededRng::from_u64(0);
        let m = KemSecret::derive(&Secret32::from_bytes([6; 32]));
        let (s, c) = (Tid::from_bytes([7; 15]), [3; 32]);
        let keys = WPayload { blob_key: Secret32::from_bytes([1; 32]), section_key: Secret32::from_bytes([2; 32]) };
        let w = seal_w(m.public(), &s, &c, &keys, &mut rng).unwrap();
        assert_eq!(w.len(), W_LEN);
        assert_eq!(open_w(&m, &s, &c, &w), Some(keys.clone()));
        assert_eq!(open_w(&KemSecret::derive(&Secret32::from_bytes([5; 32])), &s, &c, &w), None);
        assert_eq!(open_w(&m, &Tid::from_bytes([8; 15]), &c, &w), None);
        assert_eq!(open_w(&m, &s, &[4; 32], &w), None);
        let mut p = public_w(&keys);
        assert_eq!(p.len(), W_LEN);
        assert_eq!(read_public_w(&p), Some(keys));
        p[W_PAYLOAD_LEN] = 1;
        assert_eq!(read_public_w(&p), None);
    }

    // spec/wire.md §5: a claim block verifies only under its unit, salt and sync key
    #[test]
    fn a_block_verifies_only_under_its_unit_and_key_spec_wire_5() {
        let k = SigningSecret::from_seed(&Secret32::from_bytes([1; 32]));
        let (s, salt, bytes) = (Tid::from_bytes([7; 15]), [2; 16], b"block".as_slice());
        let sig = sign_claim_block(&k, &s, &salt, bytes);
        assert!(verify_claim_block(&k.verifying_key(), &s, &salt, bytes, &sig).is_ok());
        assert!(verify_claim_block(&k.verifying_key(), &Tid::from_bytes([8; 15]), &salt, bytes, &sig).is_err());
        assert!(verify_claim_block(&k.verifying_key(), &s, &[3; 16], bytes, &sig).is_err());
        assert!(verify_claim_block(&SigningSecret::from_seed(&Secret32::from_bytes([2; 32])).verifying_key(), &s, &salt, bytes, &sig).is_err());
        assert!(k.verifying_key().verify(Domain::SyncOpen, &claim_block_digest(&s, &salt, bytes), &sig).is_err());
    }
}
