# Safer Rust crypto crates
> Summary: Replace libcrux-ml-kem and ring with pure-Rust RustCrypto crates (ml-kem, ml-dsa, custom rustls CryptoProvider), drop ed25519-dalek, and cross-test against NIST ACVP vectors and libcrux.
> Priority: normal
> Tags: security, crypto, transport

Two parts of the current crypto dependency tree pull in unnecessary C/assembly or `unsafe` surface, and moving to full post-quantum crypto (`issues/post-quantum-crypto.md`) is the right time to clean them up.

## Changes

### 1. Use RustCrypto `ml-kem` and `ml-dsa` in `osis-crypto`
- **Problem:** `osis-crypto` currently depends on `libcrux-ml-kem` (`0.0.x`), which uses `unsafe` SIMD intrinsics. Independent audits of `libcrux` (Symbolic Software) found bugs in `libcrux-ml-dsa`'s unverified platform glue and verifier checks (since patched), showing that formal verification on parts of the codebase does not cover the full crate boundary.
- **Direction:** Switch `osis-crypto` to RustCrypto's `ml-kem` (0.3+) and `ml-dsa`, both `#![forbid(unsafe_code)]`, pure Rust, `zeroize`-backed, and maintained by the same org as `chacha20poly1305`. Modern versions support deterministic key generation from plain seed bytes (note `notes/architecture.md` §5 had earlier picked `libcrux-ml-kem` when `ml-kem` lacked that).
- **Mitigating lack of audit:** RustCrypto's `ml-kem` and `ml-dsa` do not yet have an independent third-party audit. Add `libcrux-ml-kem` and `libcrux-ml-dsa` as **dev-dependencies** in `core/test/vectors` and cross-check keygen, encap/decap, and sign/verify against both `libcrux` and official NIST ACVP vectors on every target we test. Revisit SIMD crates only if profiling shows ML-KEM/ML-DSA is a real bottleneck.

### 2. Replace `ring` in `osis-transport` with a pure-Rust `rustls` provider
- **Problem:** `osis-transport` pulls in `ring` (C/assembly, and no post-quantum support). `rustls`'s default PQ provider is `aws-lc-rs`, a large C/C++ BoringSSL fork with a heavy build and large unsafe surface.
- **Direction:** Build a minimal pure-Rust `rustls` `CryptoProvider` (or adopt a tiny vetted pure-Rust provider crate) backed by the exact crates `osis-crypto` already uses (`chacha20poly1305`, `x25519-dalek`, `ml-kem`, `ml-dsa`) plus `sha2` for TLS 1.3 transcript hashing and HKDF. `osis-transport` only needs one TLS 1.3 suite (ChaCha20-Poly1305 with SHA-256, hybrid X25519 + ML-KEM-768 KEX, raw ML-DSA-65 public keys), so the provider surface is small and avoids any big C crypto library.
- **Also needed for QUIC**: its first packets of a connection (Initial) and its Retry tag are always protected with AES-128-GCM under keys anyone can compute, whatever suite is agreed later (RFC 9001 §5.2, §5.8). So the provider also needs AES-128-GCM and its header protection (RustCrypto `aes-gcm`, `aes`), or quinn refuses the configuration. Nothing secret rests on it. From the RFC; not tried in code.

### 3. Remove unused classical signing crates
- Drop `ed25519-dalek` and `curve25519-dalek` once signing and transport move to ML-DSA-65 (`issues/post-quantum-crypto.md`). Keep `x25519-dalek` for hybrid KEM.

### 4. Keep `blake3` (default SIMD) and `chacha20poly1305`
- `blake3`'s default C/asm is a small, stateless, well-audited SIMD compression kernel with major throughput gains on multi-GB blobs; acceptable to keep (its `pure` feature remains a fallback if ever needed).
- `chacha20poly1305` is pure Rust and NCC Group audited.

## Follow-up
- Update the dependency allowlist in `notes/architecture.md` §5 and `Cargo.toml` feature pins when landing these changes.
