//! `sign/`: ML-DSA-65 signatures of a digest in every signature domain, `rnd` their randomness, and connection
//! proofs (spec/crypto.md §2, spec/wire.md §11.2). Generated.

use super::{FixedRng, case, generated_header, s32};
use crate::file::VecFile;
use crate::hex;
use osis_base::{ActorId, ActingKeyId, SignedBy};
use osis_crypto::*;

const SPEC: &str = "spec/crypto.md §2";
const RND: [u8; 32] = [0x1a; 32];

pub fn signatures() -> VecFile {
    let mut cases = Vec::new();
    let sk = SigningSecret::from_seed(&s32(0x08));
    let pk = sk.verifying_key();
    let digest = [0x17u8; 32];
    for d in Domain::ALL {
        let sig = sk.sign(d, &digest, &mut FixedRng::new(&[&RND])).unwrap();
        assert_eq!(pk.verify(d, &digest, &sig), Ok(()));
        cases.push(
            case(d.as_str(), SPEC)
                .with("domain", d.as_str())
                .with("seed", hex(s32(0x08).expose()))
                .with("public", hex(pk.as_bytes()))
                .with("digest", hex(&digest))
                .with("rnd", hex(&RND))
                .with("signature", hex(sig.as_bytes())),
        );
    }
    let (c, s) = ([0x18u8; 32], [0x19u8; 32]);
    let (actor, key) = (ActorId::from_bytes([0x1b; 32]), ActingKeyId([0x1c; 32]));
    let by = SignedBy::new(actor, [key]).unwrap();
    for (name, by_listener) in [("proof by a dialer", false), ("proof by a listener", true)] {
        let digest = proof_digest(by_listener, &c, &s, &by);
        cases.push(
            case(name, "spec/wire.md §11.2")
                .with("seed", hex(s32(0x08).expose()))
                .with("side", if by_listener { "1" } else { "0" })
                .with("challenge", hex(&c))
                .with("transport-key", hex(&s))
                .with("actor", hex(actor.as_bytes()))
                .with("keys", hex(&key.0))
                .with("digest", hex(&digest))
                .with("rnd", hex(&RND))
                .with("signature", hex(sk.sign(Domain::ConnectionProof, &digest, &mut FixedRng::new(&[&RND])).unwrap().as_bytes())),
        );
    }
    VecFile { header: generated_header("sign", SPEC), cases }
}
