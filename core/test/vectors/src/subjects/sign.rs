//! `sign/`: Ed25519 signatures over `domain || digest` for every signature domain, and connection
//! proofs (spec/crypto.md §2, spec/wire.md §11.2). Generated.

use super::{case, generated_header, s32};
use crate::file::VecFile;
use crate::hex;
use osis_crypto::*;

const SPEC: &str = "spec/crypto.md §2";

pub fn signatures() -> VecFile {
    let mut cases = Vec::new();
    let sk = SigningSecret::from_seed(&s32(0x08));
    let pk = sk.verifying_key();
    let digest = [0x17u8; 32];
    for d in Domain::ALL {
        let sig = sk.sign(d, &digest);
        assert_eq!(pk.verify(d, &digest, &sig), Ok(()));
        cases.push(
            case(d.as_str(), SPEC)
                .with("domain", d.as_str())
                .with("seed", hex(s32(0x08).expose()))
                .with("public", hex(&pk.to_bytes()))
                .with("digest", hex(&digest))
                .with("signature", hex(&sig.0)),
        );
    }
    let (c, s) = ([0x18u8; 32], [0x19u8; 32]);
    for (name, by_listener) in [("proof by a dialer", false), ("proof by a listener", true)] {
        let digest = proof_digest(by_listener, &c, &s);
        cases.push(
            case(name, "spec/wire.md §11.2")
                .with("seed", hex(s32(0x08).expose()))
                .with("side", if by_listener { "1" } else { "0" })
                .with("challenge", hex(&c))
                .with("transport-key", hex(&s))
                .with("digest", hex(&digest))
                .with("signature", hex(&sk.sign(Domain::ConnectionProof, &digest).0)),
        );
    }
    VecFile { header: generated_header("sign", SPEC), cases }
}
