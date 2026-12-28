# Full post-quantum suite, 192-bit tids, and safer crates
> Summary: Move signing and transport to ML-DSA-65 and hybrid X25519 with ML-KEM-768, widen tids to 192 bits (vision/crypto.md, vision/abstract-model.md), and take pure-Rust crates for all of it. It changes every format and size, so early.
> Priority: normal
> Tags: security, crypto, transport, spec

Today signing and transport are Ed25519 (spec/crypto.md, spec/sync-transport.md), `ring` (C and assembly, no post-quantum) gives QUIC its TLS, and tids have 120 bits.

## Suite
BLAKE3 and XChaCha20-Poly1305 stay. Seals: X25519 with ML-KEM-768 (public key 1,216 B, ciphertext 1,120 B). Signatures: ML-DSA-65 (public key 1,952 B, signature 3,309 B). `tid`: the first 24 bytes of the BLAKE3 of the creation record, 32 base64url characters. Keep the enums for suites, so a compact signature can come later as a new case.

## Crates
- **`ml-kem` (0.3 or later) and `ml-dsa`** of RustCrypto, both `forbid(unsafe_code)`, in place of `libcrux-ml-kem` with its unsafe SIMD. They now take plain seed bytes. They have had no independent audit, so cross-check keygen, encapsulation and signatures against `libcrux` (a dev-dependency in core/test/vectors) and NIST's ACVP vectors on every target we test.
- **A small `rustls` `CryptoProvider` of our own** in place of `ring`, on the crates osis-crypto uses plus `sha2`: one TLS 1.3 suite (ChaCha20-Poly1305 with SHA-256, hybrid key exchange, raw ML-DSA-65 public keys). `aws-lc-rs`, the default with post-quantum, is a large C library. QUIC's Initial packets and Retry tag always use AES-128-GCM under public keys (RFC 9001 §5.2, §5.8), so the provider needs that too, or quinn refuses it (from the RFC, not tried).
- `ed25519-dalek` and `curve25519-dalek` go; `x25519-dalek`, `blake3` with its C and assembly, and `chacha20poly1305` stay. notes/architecture.md §5 follows.

## Protocol
- **Transport**: pin the 32-byte BLAKE3 of the transport public key in `peer://` URLs, relay messages, `dial.0`, links and LAN announcements, and check it in the handshake.
- **Commits** name key actors by ID already. A link derives both key pairs from its 32-byte seed.
- **`Delete` at a blind store** (spec/wire.md §9, §11.2): sign once per message, not per item.
- **`stamp`** (spec/wire.md §9): one signature over a set of blobs stamped together, with a proof per entry so each still verifies after its siblings are deleted, or each chunk pays 3.3 KB.
- While formats change: a LINK's 16-byte salt repeats what its key and thing give (spec/crypto.md §5) and can go, 17 B per link.
