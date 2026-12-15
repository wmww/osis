//! `sign/`: Ed25519 signatures over `domain || digest` for every signature domain, and the unit
//! open signature (spec/crypto.md §2, spec/wire.md §11.2). Generated.

use super::{case, generated_header, s32};
use crate::file::VecFile;
use crate::hex;
use osis_base::Tid;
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
    let (l, c, s) = (Tid::from_bytes([0x0a; 15]), [0x18u8; 32], [0x19u8; 32]);
    for (name, by_listener) in [("sync open by dialer", false), ("sync open by listener", true)] {
        cases.push(
            case(name, "spec/wire.md §11.2")
                .with("seed", hex(s32(0x08).expose()))
                .with("side", if by_listener { "1" } else { "0" })
                .with("unit", hex(l.as_bytes()))
                .with("challenge", hex(&c))
                .with("transport-key", hex(&s))
                .with("digest", hex(&open_digest(by_listener, &l, &c, &s)))
                .with("signature", hex(&sign_open(&sk, by_listener, &l, &c, &s).0)),
        );
    }
    VecFile { header: generated_header("sign", SPEC), cases }
}
