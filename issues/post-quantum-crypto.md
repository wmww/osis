# Full post-quantum cryptographic suite and 192-bit tids
> Summary: Move signing and transport to ML-DSA-65 + hybrid X25519/ML-KEM-768, widen tids to 192 bits, drop ring for a pure-Rust rustls PQ provider, and batch blind-store deletes/stamps; apply after the keys refactor lands.
> Priority: normal
> Tags: security, crypto, spec

Today `spec/crypto.md` and `spec/sync-transport.md` still use classical Ed25519 for signing and transport, `ring` (C/asm, no PQ) for QUIC/TLS 1.3, and 120-bit `tid`s (`spec/data-model.md` §1). Apply the target suite from `vision/crypto.md` and 192-bit `tid`s from `vision/abstract-model.md` once the single-secret keys refactor lands.

## Target suite
- **Hash / KDF / MAC:** BLAKE3, 256-bit (32 bytes) everywhere. Keep default `blake3` SIMD C/asm kernels. (BLAKE3's internal chaining value is 256 bits, so longer XOF outputs add no collision resistance.)
- **Symmetric encryption (AEAD):** XChaCha20-Poly1305 (32-byte key, 24-byte nonce, 16-byte tag), via RustCrypto `chacha20poly1305`.
- **Asymmetric encryption (KEM / sealed sealed keys):** Hybrid X25519 + ML-KEM-768 (FIPS 203; 1,216 B pubkey, 1,120 B ciphertext + 16 B tag).
- **Signing:** ML-DSA-65 (FIPS 204; 1,952 B pubkey, 3,309 B signature).
- **`tid`:** 192 bits (24 bytes, 32 unpadded base64url chars) — first 24 bytes of BLAKE3 over the canonical creation record.

## Crates and verification
- Crate choices and verification plan (`ml-kem`, `ml-dsa`, dropping `ring` and `ed25519-dalek`, ACVP + `libcrux` cross-testing): `issues/crypto-crates-safety.md`.
- Keep agility enums (`signing_key`, `kem_key`, `sealed`) so a future finalized compact signature (FIPS 206 FN-DSA-1024 or a NIST Round 3 scheme) can be added as a new case later.

## Transport (`spec/sync-transport.md`)
- Move QUIC/TLS 1.3 to hybrid X25519 + ML-KEM-768 key exchange and raw ML-DSA-65 public keys, backed by a pure-Rust `rustls` provider (`issues/crypto-crates-safety.md`).
- Pin the **32-byte BLAKE3 hash** of the transport public key (transport key ID) in `peer://` URLs, relay `Dial`/`Register`, `dial.0`, links, and LAN UDP announcements so addresses and 44-byte LAN datagrams stay compact. Verify the raw public key hashes to the pinned ID during the TLS 1.3 handshake.

## Protocol impacts of ML-DSA-65 signature size (3,309 B)
- **Commits:** Key actors are already referenced by 32-byte ID in commit headers (not embedded pubkeys), and links derive both ML-DSA-65 and X25519+ML-KEM-768 keys deterministically from a 32-byte seed.
- **Blind-store `Delete` (`spec/wire.md` §9, §11.2):** Sign once per `Delete` message (per unit + author + path + connection proof digest) instead of per item, avoiding megabyte-sized delete batches.
- **Blind-store `stamp` (`spec/wire.md` §9):** Batch stamps over a set of blobs stamped together (e.g., signed Merkle root with an inclusion path per entry so individual entries still verify after siblings are deleted) rather than paying 3.3 KB per chunk/blob.
