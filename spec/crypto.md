# Cryptography
> Summary: Suite 1 and its derivations: the confidentiality properties, primitives, signatures, the key derivations (actors' keys, derived data keys, history, dedup), blobs and their wraps, sections, who made a commit, hidden values, hashes and links, and algorithm agility.

**Principle:** suite 1 fixes every algorithm and derivation; what is encrypted under which key is spec/keys.md's.

## Properties
- **Readers**: a reader learns only what it may read. Sharing one thing reveals no value of another; the things one commit writes show each other's readers that they were written together.
- **Nothing guessable**: nothing on the wire derives from plaintext that could be guessed. Nothing a node retains once it has dropped purged content lets anyone, a reader included, confirm a guess of it, however low its entropy.
- **Grants**: who holds roles on a thing, and its key records, are readable by every node that holds them: honest nodes hand them only to parties the grants name (spec/sync-opens.md §3), and the transport hides them on the way.
- **Actors**: an actor shows its keys and what replaced them, and nothing else. Which thing it acts for, and who acts as it, only the readers of that thing learn: from its grants, from its hidden values, and from who made each commit (§4). Anyone else learns the size of these alone, that of a commit's inner author to the next power of two, so about how many steps behind the author its writer stands, and that of what a succession tells in four sizes (§4 Told).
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
Only actors sign. What is signed names its actor, and the ID of each key of it that signs: one, or one of each rival (spec/actors.md). There is one signature per key named, in their order, each by the signing key of that key, and it stands only if every one verifies.

The message is a 32-byte digest, the BLAKE3 of the signed canonical bytes, and the FIPS 204 context is an ASCII domain string, one per signed object:

| domain | digest |
|---|---|
| `"osis v1 commit"` | spec/wire.md §4 |
| `"osis v1 inner author signature"` | spec/wire.md §4 Inner author |
| `"osis v1 succession"` | spec/wire.md §4 Successions |
| `"osis v1 stamp"` | spec/wire.md §9 (spec/sync-store.md §4) |
| `"osis v1 delete"` | spec/wire.md §9 (spec/sync-store.md §4) |
| `"osis v1 connection proof"` | spec/wire.md §11.2 Prove (spec/sync-opens.md §2) |

## 3. Derivations
A tid as input is its 24 bytes.
- **Acting key** of an actor, from one random 32-byte seed: its ML-DSA-65 key pair comes from ξ = `kdf("sign", seed)`, its KEM key pair (its **sealing key**) from `kdf("kem", seed)`. Its **ID** is the hash of both public keys (spec/wire.md §3).
- **Key set** of an actor: an acting key for admin, one for write and one for read, each from a seed of its own. A level may have none, and then has the key of the level above it. Which key counts, and what it gives: spec/actors.md.
- **The public** (spec/permissions.md §1.1): one key for every level, of the seed `derive_key("osis v1 the public", "")`. Its record has 32 zero bytes for its nonce and no `of`. Its ID in text is `YbCbxBVV4luYYchWx3Cd2PinN11Vx3vLL2IYQ7Ats0Q`.
- **Derived key** (spec/keys.md §2) of thing D at base b, the seed of its mint admin's acting key for read: `kdf("data key", b, D's tid)`.
- **Actor of**: an actor F of thing A is committed to A in its record by `kdf("actor of", o, A's tid)`, o 32 random bytes, which A keeps hidden (spec/wire.md §7 `actor.0`). It tells nobody else of A.
- **Roles secret** of a data key k: `kdf("roles", k)`.
- **Check** of a data key of thing X, from its roles secret r: `kdf("key check", r, X's tid)`.
- **History**: an entry at key k is encrypted under `kdf("history", k, nonce)`, its nonce random.
- **Dedup secret** of a thing: `derive_key("osis v1 dedup", creation nonce)`.
- **List key** of a header: `derive_key("osis v1 header list", skeleton)` (spec/wire.md §4 Inline or link).

## 4. What is encrypted
- **Blob encryption**: a fresh random 32-byte key per encryption, but for a record blob (spec/wire.md §3 Record blob); no key encrypts two plaintexts. A held blob made again byte for byte from its seal takes the key it was made with. Framing, padding, AD and blob ID: spec/wire.md §5.
- **Wrap** (per unit, per blob): gives the blob's key to who may open it there, with the blob's suite and order. It is **sealed**, under `kdf("wrap", s)`, s a data key of the unit's thing or the roles secret of one, or **open**, in the clear. Which blob goes under which: spec/sync-store.md §2 Wraps. Bytes: spec/wire.md §5.
- **Order**, in a wrap: 0 for a role commit, and for a commit with a purge request or a part on `created.0` or `retention^.0`, else the commit's `ts`. It is read only to order a node's first sync (spec/sync-streams.md §5), and a wrong one changes nothing else.
- **Section** (per thing, inside a commit blob): the commit's parts on the thing, sealed under `kdf("section", k, commit ID || nonce)`, k a data key of the thing and nonce 16 fresh random bytes, the key's ID and the nonce in the clear beside it. In a copy (spec/sync-judgement.md §2) and in a role commit, k is the blob key, so the blob's wraps alone gate it. Bytes: spec/wire.md §4.
- **Inner author** (per commit, beside its signatures): who wrote it, told to those behind its author (spec/wire.md §4 Inner author). `nonce || AEAD` under `kdf("inner author", k, nonce)`, k a current data key of the thing behind the author, nonce 16 fresh random bytes, the AEAD nonce 0, the AD the commit's inner digest. Its length is that of its padding, a power of two, and it names no key: a reader of that thing tries those it holds.
- **Told** (beside a succession of actor F, spec/wire.md §4 Successions): the same under `kdf("told", k, nonce)`, k a data key of the thing behind F, the AD F's ID, and padded to 64 KiB, 256 KiB, 1 MiB or 4 MiB. What its size still tells: about how many are behind F and how large the causes are, by which of the four it is; the least holds some 15 actors that have all three seeds.
- **Hidden value** (in a role part of thing X, spec/wire.md §7): what X's grants do not show to a node that keeps it in a blind store. `nonce || AEAD` under `kdf("hidden", k, nonce)`, k a data key of X, whose ID stands beside it, nonce 16 fresh random bytes, the AEAD nonce 0, the AD canonical `[tid, ak, key ID]`.

## 5. Hashes and links
- Keyed content hashes, under the dedup secret:
  - **delta hash** `kdf("delta", dedup secret, delta bytes)`;
  - **link content hash** of a chunk, page or tree node: spec/wire.md §6 (a header list's under its list key, spec/wire.md §4).
- **Piece salt**: the prefix salt of a chunk, tree node, page or link page blob is the first 16 bytes of `kdf("piece salt", d, blob key)`, d the key keying its content hashes. It marks the blob as a piece of that thing (spec/sync-compaction.md §1 Freed links).
- **Link**: (link content hash 32, blob ID 32, suite byte || blob key 33, prefix salt 16): what reads the blob; the salt is its writer's claim (spec/sync-store.md §1 Chunk reuse).

## 6. Agility
- Public keys and sealed payloads are enums (`signing_key`, `kem_key`, `sealed`) with one case today; a new primitive is a new case, and none is removed. AEAD and KDF choices ride on the suite byte of wraps and links and the `suite` of a key record. Suite 1 is the only suite.
- An unknown case or suite parks (spec/versioning.md §2).
- A thing moves to a new suite by a rotation under it; old content stays under its suite. An actor moves by a succession to keys under it (spec/actors.md).
