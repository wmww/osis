# Full post-quantum cryptographic suite selection
> Summary: Choose post-quantum primitives (signatures, KEM, symmetric, hashes and output lengths, transport) and handle PQ signature size impacts; waiting on Tess.
> Priority: normal
> Tags: tess-call, security, crypto, spec

Following the NSA's advisory for an immediate transition to post-quantum cryptography (CNSA 2.0), osis needs to move to full post-quantum crypto (signatures and transport, not only sealed boxes). Today `spec/crypto.md` uses hybrid X25519 + ML-KEM-768 for boxes, XChaCha20-Poly1305, BLAKE3-256, and classical Ed25519 for signing and transport (`spec/sync-transport.md`).

Note: under the simpler single-secret (`read`-only) key design being worked out for `vision/`, the two classical-only pieces of the old spec (additive Ed25519 derived write keys and X25519 DH step/claim keys) go away, leaving no structural blockers to full PQ.

## Decisions waiting on Tess

### 1. Signatures (replaces Ed25519)
Used for commits, grants and removals, blind-store stamps and deletes, and transport peer authentication.
- **ML-DSA-87** (FIPS 204, CNSA 2.0): ~2.6 KB pubkey, ~4.6 KB signature. Integer-only, safest to implement, largest.
- **ML-DSA-65 / ML-DSA-44** (FIPS 204): ~1.95 KB / ~1.3 KB pubkey, ~3.3 KB / ~2.4 KB signature. Below CNSA 2.0's Category 5 level.
- **FN-DSA-512 / FN-DSA-1024** (Falcon, FIPS 206): ~897 B / ~1.8 KB pubkey, ~666 B / ~1.28 KB signature. Much smaller, but floating-point Gaussian sampling makes side-channel-safe signing harder and Rust ecosystem support thinner; not in CNSA 2.0.
- **Pure PQ vs. hybrid** (e.g. Ed25519 + ML-DSA during transition as a hedge against a lattice break).
- **Agility:** keep suite/algorithm tags on keys and signatures so smaller NIST Round 3 candidates (e.g. MAYO/UOV with ~150–450 B signatures and large pubkeys, HAWK, SQIsign) can be added if standardized later.

### 2. Actor keys / sealed boxes (KEM)
- Current: hybrid X25519 + ML-KEM-768 (~1.2 KB per box).
- **ML-KEM-1024** (FIPS 203, CNSA 2.0, ~1.5 KB per box): pure ML-KEM-1024 vs. hybrid X25519 + ML-KEM-1024.

### 3. Symmetric encryption (AEAD)
- Current: **XChaCha20-Poly1305** (256-bit key, 192-bit nonce — already PQ-safe, avoids short-nonce reuse and slow software/WASM AES).
- Strict CNSA 2.0 alternative: **AES-256-GCM** (or AES-256-GCM-SIV), trading away XChaCha20's nonce margin and software/WASM speed.

### 4. Hash, KDF, MAC, and output length
- Current: **BLAKE3** at 256 bits (32 bytes) everywhere.
- 256 bits gives 128-bit quantum preimage/key security (sufficient for symmetric keys, KDFs and MACs), while theoretical quantum collision search (BHT) gives ~85 bits on 256-bit hashes (practical quantum memory costs keep 256-bit widely considered safe, but CNSA 2.0 mandates 384+ bits for 128-bit theoretical collision resistance).
- Options:
  - Keep **BLAKE3-256** everywhere (pragmatic).
  - Use **BLAKE3** with **384-bit (48-byte) XOF output** for integrity/ID hashes (commit IDs, blob IDs, signed digests, content hashes) and 256-bit for keys/KDFs (+16 bytes per hash).
  - Switch to **SHA-384 / SHA-512** (+ HKDF/HMAC) for strict CNSA 2.0.

### 5. Transport (`spec/sync-transport.md`)
- **Key exchange:** QUIC / TLS 1.3 with PQ key exchange (ML-KEM-1024 or hybrid X25519 + ML-KEM-1024). Especially important if rosters travel unencrypted over transport.
- **Peer authentication:** replace raw Ed25519 keys with the chosen PQ signature algorithm, and pin a **hash** of the transport public key (32 or 48 bytes) in `peer://` URLs and LAN announcements so addresses stay compact.

## Protocol impacts of PQ signature sizes
- **Per-commit overhead is substantial with ML-DSA-87:** 4,627 B per signature (vs. 64 B for Ed25519) means ~4.6 GB of commit signatures per million small commits (such as chat messages) before stamps. This is a real cost to weigh against FN-DSA (~666 B–1.28 KB), batching bursts where possible, or migrating later if a compact NIST Round-3 signature standardizes.
- Reference signing keys by `tid` or grant ID rather than embedding ~2–2.6 KB public keys in commits or removals.
- Batch blind-store stamps and deletes using a structure that still verifies after individual entries are deleted (such as a signed Merkle root with an inclusion path per entry), rather than paying ~4.6 KB per tiny blob.
- Links stay compact: a 32-byte link seed deterministically derives both ML-DSA and ML-KEM keys.

## 120-bit `tid` security bound
`tid`s stay at 120 bits (20 base64 URL characters in `vision/abstract-model.md`). Because a `tid` is the first 120 bits of BLAKE3 over a thing's creation record:
- **Accidental collisions:** no risk.
- **Hostile author collision (~2^60 hashes):** feasible classically today. A hostile author can craft two distinct creation records with the same `tid`; today's spec keeps whichever record a node sees first (`spec/data-model.md` §1), so nodes can disagree permanently on initial admin with no fork shown (e.g. a removed author presenting newcomers with a different record under the same `tid`). Open improvement: surface a conflict whenever a node sees two valid creation records for one `tid` rather than silently ignoring the second.
- **Taking over someone else's `tid` (~2^120 classical / ~2^60 sequential quantum steps):** not realistic.
