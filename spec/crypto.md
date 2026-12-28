# Cryptography
> Summary: Suite 1 and its derivations: the confidentiality properties, primitives, signatures, the key derivations (key actors, sealing keys, derived read keys, history, dedup), blobs and their wraps, sections and path entries, hashes and links, and algorithm agility.

**Principle:** suite 1 fixes every algorithm and derivation; what is encrypted under which key is spec/keys.md's.

## Properties
- **Readers**: a reader learns only what it may read. Sharing one thing reveals no value of another; the things one commit writes show each other's readers that they were written together.
- **Nothing guessable**: nothing on the wire derives from plaintext that could be guessed. Nothing a node retains once it has dropped purged content lets anyone, a reader included, confirm a guess of it, however low its entropy.
- **Grants**: who holds roles on a thing, and its key records, are under no key. An actor's are anyone's who knows its tid. Any other thing's are readable by every node that holds them: honest nodes hand them only to parties the grants name (spec/sync-opens.md §3), and the transport hides them on the way.
- **Secrets travel sealed**: no secret passes where a node without the keys meant to open it could read it. Secrets and signatures resist a quantum attacker.
- **Deleted stays deleted**: where the platform offers erasable key storage, a node that deleted honestly and is compromised later yields nothing of what it deleted; elsewhere, deleted data is unrecoverable through the platform's own storage. Purged content leaves another unit's stores once a writer of that unit's thing syncs with them (spec/history.md, Prompt).

## 1. Suite 1 primitives
- **Signature**: ML-DSA-65 (FIPS 204), pure (no pre-hash), with a context string (§2). A public key is 1952 bytes, any of which are a valid one, and a signature 3309.
  - A private key is held as its 32-byte seed ξ (`ML-DSA.KeyGen_internal`).
  - Signing is hedged: `rnd` is 32 fresh random bytes. So one digest may have several valid signatures, and nothing may rest on there being one.
  - Verification is FIPS 204's whole, `sigDecode` included: a hint not in its one encoding or a response past its bound is refused.
- **AEAD**: XChaCha20-Poly1305: 32-byte key, 24-byte nonce, 16-byte tag.
- **Hash, KDF, MAC**: BLAKE3, for every hash osis computes itself. `kdf(purpose, secret, input) = keyed_hash(derive_key("osis v1 " + purpose, secret), input)`; BLAKE3 XOF output where more than 32 bytes are needed. A `kdf` written with two arguments has empty input.
- **Sealing** to a public key: hybrid KEM X25519 + ML-KEM-768 (FIPS 203).
  - Sender: X25519 ephemeral exchange (reject a non-contributory result) giving `ss_x`, `ct_x` (the ephemeral public key); ML-KEM encapsulation giving `ss_m`, `ct_m`.
  - `K = derive_key("osis v1 hybrid kem", ss_x || ss_m || ct_x || ct_m || pk_x || pk_m)`. The payload is sealed under `AEAD_K` with nonce 0 and the AD of what it is (layout: spec/wire.md §7).
  - A public key `pk_x || pk_m` (spec/wire.md §3) is valid iff `pk_x` is not of small order and `pk_m` passes the FIPS 203 encapsulation-key check. Nothing is sealed to an invalid one.
- **Randomness**: OS CSPRNG.

## 2. Signatures
Only key actors sign. The message is a 32-byte digest, the BLAKE3 of the signed canonical bytes, and the FIPS 204 context is an ASCII domain string, one per signed object:

| domain | digest |
|---|---|
| `"osis v1 commit"` | the commit ID, spec/wire.md §4 |
| `"osis v1 stamp"` | spec/wire.md §9 (spec/sync-store.md §4) |
| `"osis v1 delete"` | spec/wire.md §9 (spec/sync-store.md §4) |
| `"osis v1 connection proof"` | spec/wire.md §11.2 Prove (spec/sync-opens.md §2) |

## 3. Derivations
A tid as input is its 24 bytes.
- **Key actor** (spec/permissions.md §1.1), from one random 32-byte seed: its ML-DSA-65 key pair comes from ξ = `kdf("sign", seed)`, its KEM key pair comes from `kdf("kem", seed)`. Its **ID** is the hash of both public keys (spec/wire.md §3).
- **Sealing key** of a read key k: the KEM key pair from `kdf("kem", kdf("actor kem", k))`.
- **Derived key** (spec/keys.md §2) of thing D at base b, a key of its mint admin: `kdf("thing read", b, D's tid)`.
- **Roles secret** of a read key k: `kdf("roles", k)`.
- **Check** of a read key of thing X, from its roles secret r: `kdf("key check", r, X's tid)`.
- **History**: an entry at key k is encrypted under `kdf("history", k, nonce)`, its nonce random.
- **Dedup secret** of a thing: `derive_key("osis v1 dedup", creation nonce)`.

## 4. Blobs, wraps and sections
- **Blob encryption**: a fresh random 32-byte key per encryption, but for a record blob (spec/wire.md §3 Record blob); no key encrypts two plaintexts. A held blob made again byte for byte from its seal takes the key it was made with. Framing, padding, AD and blob ID: spec/wire.md §5.
- **Wrap** (per unit, per blob): gives the blob's key to who may open it there, with the blob's suite and order. It is **sealed**, under `kdf("wrap", s)`, s a read key of the unit's thing or the roles secret of one, or **open**, in the clear. Which blob goes under which: spec/sync-store.md §2 Wraps. Bytes: spec/wire.md §5.
- **Order**, in a wrap: 0 for a role commit, and for a commit with a purge request or a part on `created.0` or `retention^.0`, else the commit's `ts`. It is read only to order a node's first sync (spec/sync-streams.md §5), and a wrong one changes nothing else.
- **Section** (per thing, inside a commit blob): the commit's parts on the thing, sealed under `kdf("section", k, commit ID || nonce)`, k a read key of the thing and nonce 16 fresh random bytes, the key's ID and the nonce in the clear beside it. In a copy (spec/sync-judgement.md §2) and in a role commit, k is the blob key, so the blob's wraps alone gate it. Bytes: spec/wire.md §4.
- **Path entry** (per thing, in a split commit's header, spec/wire.md §4 `Split`): `commitment ‖ sealed`. `sealed` is the thing's path under its **path key** `kdf("path", roles secret, blind ‖ tid)`, the roles secret that of the read key the writer seals the thing's section under, `blind` the header's. `commitment` = `kdf("path commit", path key, "")`. Every encryption of the thing's parts carries the path key, and a reader takes only one the entry commits to, whatever carried it. An entry whose committed key does not open it holds nothing (spec/commits.md §4 Path entries).

## 5. Hashes and links
- Keyed content hashes, under the dedup secret:
  - **delta hash** `kdf("delta", dedup secret, delta bytes)`;
  - **link content hash** of a chunk, page or tree node: spec/wire.md §6 (a header list's under its list key, spec/wire.md §4).
- **Piece salt**: the prefix salt of a chunk, tree node, page or link page blob is the first 16 bytes of `kdf("piece salt", d, blob key)`, d the key keying its content hashes. It marks the blob as a piece of that thing (spec/sync-compaction.md §1 Freed links).
- **Link**: (link content hash 32, blob ID 32, suite byte || blob key 33, prefix salt 16): what reads the blob; the salt is its writer's claim (spec/sync-store.md §1 Chunk reuse).

## 6. Agility
- Public keys and sealed payloads are enums (`signing_key`, `kem_key`, `sealed`) with one case today; a new primitive is a new case, and none is removed. AEAD and KDF choices ride on the suite byte of wraps and links and the `suite` of a key record. Suite 1 is the only suite.
- An unknown case or suite parks (spec/versioning.md §2).
- A thing moves to a new suite by a rotation under it; old content stays under its suite. A key actor is replaced by granting to a new one and revoking the old one's grants.
