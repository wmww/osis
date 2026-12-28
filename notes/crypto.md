# Crypto: suite 1
> Summary: Why suite 1 (spec/crypto.md) uses its primitives, how wraps and sections bind a key, what seals cost, traps in osis-crypto, rejected primitives.

**Principle**: secrets and grants live in every node's store for good, so what seals or signs them must resist a future quantum attacker. Of each kind there is one primitive and no choice.

## Primitives
- **ML-DSA-65** (FIPS 204), alone: a forged signature works only against who checks it now, so a break of ML-DSA would call for a new suite, not for a second signature on every commit. One costs 3.3 KB, some fifty times a classical one (notes/thing-cost.md; what could be saved: issues/signature-cost.md).
  - **Hedged**, as FIPS 204 has it by default: with fresh randomness, always at hand here, a fault or a side channel never meets one computation twice, and a bad generator leaves it as safe as the deterministic form. So one digest has many valid signatures; `Signed` vouches for exact bytes.
  - **FIPS 204's context string** is the domain, which it binds by length and place, so no prefix of our own is needed.
  - **What is signed is a 32-byte BLAKE3 digest**, in the pure mode: the pre-hash mode would name the hash and bring a second one.
- **Hybrid seals** (X25519 and ML-KEM-768): a classical one harvested today would later give up every blob under its secret, and nothing could protect it again. The cost falls only on role changes.
- **XChaCha20-Poly1305, not AES-GCM**: GCM's short nonces invite reuse under frequent local rewrites, and it is slow without hardware support and in WASM.
- One signature domain per kind of signed object, so no signature verifies as another kind.

## Crates
- **`ml-dsa`** (RustCrypto): no unsafe code. Never audited, so osis-crypto's tests hold it to NIST's ACVP vectors (`core/crypto/tests/data/acvp.py`; all of them with `OSIS_ACVP_FILE`).
- **`libcrux-ml-kem`**, held to them too, rather than RustCrypto's `ml-kem`: both have unsafe SIMD code, and libcrux's is the one verified against a model of FIPS 203.

## Wraps
- **What a wrap is sealed under is never said**: naming the key would show when a thing's keys rotated.
- **Role entries go under an open wrap**: everyone with a role may read the grants, and connections are encrypted, so a key on them would protect nothing (notes/keys.md). In another thing's kept unit the same blob goes sealed.
- Encrypting a blob never takes a key from the caller, so a rewritten blob always gets a new key and ID.

## Key commitment
XChaCha20-Poly1305 does not bind a ciphertext to one key: whoever picks both keys and has a free block can make one open under both. The rule is that a reading depends on the secrets held, never on the order they are tried in or how a key arrived. Where a reader may hold two candidate keys:
- **Path entries** carry a commitment to their key.
- **Sections** need none: the commit fixes the plaintext and the key takes the commit ID, so a section opening under two keys is junk under both.
- **Blob wraps** need none: forging one takes about 2^72 blob encryptions, and gains only withholding the writer's own commit.

## Costs
- A seal is about 1.2 KB, one per actor and key. A joint seal seals once per key of the actor it names.
- An actor's public keys are 3.2 KB, 4.2 KB as text: too big for a QR code, so a contact by QR code is a link.
- Signing takes about 0.36 ms and checking 0.13 ms (release build, x86-64 laptop), where Ed25519 took 0.014 and 0.029. A check expands the key each time, about 40 KB of matrix.

## Traps in osis-crypto
- **Sealing keys are checked when parsed**, so sealing to a parsed key never fails. Hold them in their parsed type, never as bytes parsed again per use. Any 1952 bytes are a signing key.

## Rejected
- A node's keys as the only sealing target: a granter would need the grantee's list of nodes, and each new node new grants from everyone.
- A tid that is the hash of the keys in use: replacing them would need a new tid. It commits to the first keys only, at 3 KB a key in the record.
- HPKE (SHA-256 inside, no hybrid), AEGIS (slow without hardware), ML-KEM-1024 (768 matches TLS practice).
