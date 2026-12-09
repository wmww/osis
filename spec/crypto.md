# Cryptography
> Summary: Suite 1 and its derivations: the confidentiality properties, primitives, signatures, the key derivations (signing keys, roles secrets and nonces, KEM keys, derived epochs, link keys, boxes, history, dedup), blobs and wraps (path entries, sections, who wraps under what), hashes and links, and algorithm agility.

**Principle:** suite 1 fixes every algorithm and derivation; what is encrypted under which epoch is spec/keys.md's.

**Properties**:
- **Readers**: a reader learns only what it may read. Sharing one thing reveals no value of another; the things one commit writes show each other's readers that they were written together.
- **Nothing guessable**: no identifier on the wire is predictable without a read key, and nothing on the wire derives from plaintext that could be guessed. Nothing a node retains once it has dropped purged content lets anyone, a reader included, confirm a guess of it, however low its entropy.
- **Secrets travel sealed**: no secret passes where a node without the keys meant to open it could read it. Secrets resist a future quantum attacker; signatures need not.
- **Deleted stays deleted**: where the platform offers erasable key storage, a node that deleted honestly and is compromised later yields nothing of what it deleted; elsewhere, deleted data is unrecoverable through the platform's own storage. Purged content leaves another unit's stores once a writer of that unit's thing syncs with them (spec/history.md, Prompt).

## 1. Suite 1 primitives
- **Signature**: Ed25519 (RFC 8032) with strict verification: reject non-canonical encodings and small-order points (as ed25519-dalek `verify_strict`).
  - A valid Ed25519 public key is the canonical encoding of a curve point not of small order.
  - Batch and single verification MUST agree.
- **AEAD**: XChaCha20-Poly1305: 32-byte key, 24-byte nonce, 16-byte tag.
- **Hash, KDF, MAC**: BLAKE3. `kdf(purpose, secret, input) = keyed_hash(derive_key("osis v1 " + purpose, secret), input)`; BLAKE3 XOF output where more than 32 bytes are needed.
- **Sealed box**: hybrid KEM X25519 + ML-KEM-768 (FIPS 203).
  - Sender: X25519 ephemeral exchange (reject a non-contributory result) giving `ss_x`, `ct_x` (the ephemeral public key); ML-KEM encapsulation giving `ss_m`, `ct_m`.
  - `K = derive_key("osis v1 hybrid kem", ss_x || ss_m || ct_x || ct_m || pk_x || pk_m)`.
  - The payload is sealed under `AEAD_K` with nonce 0 and the box's AD. Box layout: spec/wire.md §7.
  - Public key `pk_x || pk_m` (spec/wire.md §3). It is valid iff `pk_x` is not of small order and `pk_m` passes the FIPS 203 encapsulation-key check. Nothing is sealed to an invalid one.
- **Randomness**: OS CSPRNG.
- Every hash osis computes itself is BLAKE3.

## 2. Signatures
- Signed input is `domain || digest`: an ASCII domain string, then the 32-byte BLAKE3 digest of the signed canonical bytes. Digests per object: spec/wire.md.
- Domains, one per signed object:
  - `"osis v1 commit"` (input digest: the commit ID, spec/wire.md §4)
  - `"osis v1 sync open"` (an open signature, spec/sync-opens.md §4)
  - `"osis v1 stamp"` (stamps, spec/sync-store.md §6)
  - `"osis v1 claim block"` (a claim block, spec/sync-store.md §3)
  - `"osis v1 deposit"` (spec/sync-deposits.md §1)
  - `"osis v1 role entry"` (a stamp or deposit signature of a role entry, in place of the two above, spec/sync-store.md §6)
  - `"osis v1 delete"` (a Delete, spec/sync-store.md §6)
  - `"osis v1 connection proof"` (a connection proof, spec/wire.md §11.2: over the prover's role, the verifier's challenge and the listener's key)
- What signs: signing keys (commits signed as the thing their grant is on, spec/permissions.md §1.2; connection proofs, spec/sync-opens.md §2), unit role keys (spec/sync-store.md §2).

## 3. Derivations
A `kdf` written with two arguments has empty input; a tid as input is its 15 bytes; an Ed25519 key "from" a kdf output is the key with that 32-byte seed (RFC 8032). Epochs, keysets and boxes are spec/keys.md's.
- **Signing key** (spec/permissions.md §1.2): one 32-byte seed; the Ed25519 key from `kdf("sign", seed)`.
- **Roles secret** of role r's secret s: `kdf("roles", s)`.
- **Nonce rule**: the nonce of role r's secret s of thing A at n is `kdf("epoch", kdf("roles", s), A's tid || role byte || le64(n))`, 32 bytes; role byte 0 read, 1 write, 2 admin, 3 sync.
- **KEM key pair** of an epoch: from `kdf("kem", role secret)`, one per role per epoch. Claims (spec/sync-store.md §3) are sealed to the pair of the keyset a holder's box in the same commit is to, and their claim keys computed with that pair's X25519 half.
- **Derived secret** (spec/keys.md §3): of role r of thing D at an epoch of its mint admin M, `kdf("thing <role>", s, D's tid)`, s M's secret of r at that epoch.
- **Derived write key**: with (a_M, A_M) the scalar and public key of the write key of the epoch of M (itself so derived where that epoch is derived) and t = `kdf("key tweak", A_M, tid)` read as 64 XOF bytes, little-endian, mod ℓ, the key is the scalar a_M + t mod ℓ with public key A_M + t·B, and nonce prefix `kdf("key nonce", p_M, tid)`, p_M the epoch of M's key's RFC 8032 nonce prefix (or so derived). It signs as RFC 8032 with that scalar and prefix. Every other secret of a derived epoch is a hardened kdf output.
- **Link key** (spec/links.md §1 Link): its role secrets at its first epochs are `kdf("role <role>", seed)` of the link's seed; its creation nonce is `kdf("creation nonce", seed, "")` (spec/wire.md §3).
- **Box and history keys**: a symmetric box wraps under `kdf("box", s)`, s the holder's own secret; a history box encrypts under `kdf("history", secret)` of its epoch (spec/keys.md §4, §7; spec/wire.md §7).
- **Dedup secret** of a thing = `derive_key("osis v1 dedup", creation nonce)`.

## 4. Blobs and wraps
- **Blob encryption**: a fresh random 32-byte key per encryption, and no key encrypts two plaintexts; nothing encrypts a blob under a caller-chosen key (a copy's section is sealed under the fresh key before the blob is). Two keys are not fresh, each encrypting its one plaintext: a held blob made again byte for byte from its seal takes the key it was made with, and a claim page's key is derived (spec/wire.md §5 Claim pages). Framing, padding, AD and blob ID: spec/wire.md §5; spec/sync-store.md §1.
- **Wrap** (per unit, per blob): carries the blob's suite byte, blob key and order under the wrap key `kdf("wrap", read secret)` of the unit's thing; a blob carrying a role part (spec/keys.md §7 Roles secrets) of the unit's thing under `kdf("wrap", roles secret)` of a sync epoch; a certificate blob under that of a sync or a read epoch (Who wraps under what). Deterministic. Bytes: spec/wire.md §5.
- **Path entry** (per thing, in a split commit's header, spec/wire.md §4 `Split`): `commitment ‖ sealed`. `sealed` is the thing's path under its **path key** `kdf("path", roles secret, blind ‖ tid)`, the read roles secret of the thing at its write epoch (spec/wire.md §4 field 7; a reader tries the path key an encryption of the thing's parts carries, then the read roles secrets it holds of the thing and of the things up its record chain, newest first), `blind` the header's, nonce 24 zero bytes. `commitment` = `kdf("path commit", path key, "")`, 32 bytes. A key is an entry's path key only if the entry commits to it: a reader takes no other, whatever carried it (an encryption of the thing's parts, a copy, a header-only copy, a roles secret). An entry whose committed key does not open it holds nothing (spec/commits.md §4 Path entries). Every encryption of the thing's parts carries the key (spec/wire.md §4 `Contents`).
- **Section** (per thing, inside a commit blob): its parts under the section key `kdf("section", read secret of the thing, commit ID || nonce)` (random or derived, spec/keys.md §3; a derived one's derivation list, spec/wire.md §4, and the 16-byte random nonce are in the clear beside it), used for that one plaintext: a section sealed again takes a fresh nonce. A reader tries the read secrets it holds of the thing, those derived through the derivation list from the epochs it holds of any thing on it (the thing's record may be inside the section), newest first, and the blob key, taking the first whose key opens the ciphertext (a ciphertext may open under two secrets' keys). Its role parts, if any, go in a section of their own, its key `kdf("section", roles secret of a sync epoch of the thing, commit ID || nonce)`; nothing else goes under a roles secret. Bytes: spec/wire.md §4. A node's own content commit's sections go under the write epochs its header names (spec/keys.md §11 Writing), its own role commit's role-part sections under the sync epochs its header names, and every node's of a role commit writing a thing's keys under the one named there (below); any other section's epoch is chosen as for a wrap; a copy's one section (spec/sync-judgement.md §1) takes its key from the blob key, so the blob's wraps gate it.
- **Order**: 0 for a commit with a purge request or a part on a role-class aspect, `created.0` or `retention^.0`, else the commit's `ts` (a header-only blob too). It is read only to order a node's first sync (spec/sync-streams.md §5), and a wrong one changes nothing else.
- A wrap names no epoch: a node tries the read secrets it holds, newest first, each followed by its epoch's roles secret, the read roles secrets it holds alone, then the roles secret of each sync epoch it holds, newest first.
- **Who wraps under what**:
  - A node logging an entry of its own commit wraps under the newest current read epoch whose secret it holds (spec/keys.md §9), one carrying role parts under the newest current sync epoch whose secret it holds; Passing on (spec/keys.md §17) otherwise.
  - A node holding no current secret logs nothing: it is stranded (spec/sync-status.md §4 Stranded).
  - Exception: a role commit writing a thing's `keys.0` or `secrets.0` has its role parts on the thing, and a blob carrying them, go under the sync epoch its group names (spec/wire.md §4 field 7), at every node and under every unit of that thing; a node not holding that epoch's roles secret logs no such blob. Its author names (any role commit's group, as the epoch its own section goes under), where the commit **gives** sync epochs (its `secrets.0` boxes them, or its `keys.0` writes a sync keyset: a rotation, a grant, a re-seal), an epoch they supersede (a recipient learns an epoch only from the commit giving it, so opens that commit with what it held before), never one they are: the one with the greatest n, ties by lowest nonce, among those whose roles secret it holds, else among them all; where they supersede nothing (the thing's first), the newest it gives; otherwise its newest current sync epoch held, else its newest current one. It names the epoch as itself, derived or not, with an empty derivation list.
    - Any holder of the named epoch that holds the commit logs it (spec/keys.md §17 Passing on), and a recipient holding none takes it by its claim (spec/sync-store.md §3).
  - A **certificate blob** (a certificate copy, header-only copy or record blob, spec/sync-judgement.md §1) carries no content of the unit's things: what a store of the unit's thing T reads, the evidence of T's role parts, their readable excerpts and the public key records of T's holders (spec/sync-judgement.md §2 Copies; a copy of the walk's excerpt, carried by T's thing unit alone, spec/sync-judgement.md §2 Copies; spec/sync-judgement.md §2 Readable excerpt), is wrapped, where the plain rule lets the node wrap at all, under the roles secret of the sync epoch the commits it serves are wrapped under; any other (a copy of S's excerpt, holding a part no store reads; records nothing a store reads names) under the roles secret of the read epoch the plain rule picks, which a holder of T holding only sync does not hold. The epoch a certificate blob is wrapped under is its **certificate epoch**. An excerpt or record's sync certificate epoch, at a node, is the least (by n, ties by lowest nonce) of the sync epochs whose roles secret it holds named by the groups on the thing of the held role commits writing its `keys.0` or `secrets.0` whose evidence holds it (spec/validity.md §3 Evidence of a commit), read from their headers; held by no such commit's evidence, the newest current sync epoch. A blob of several takes their certificate epoch, which they share (record blobs, one per certificate epoch: spec/sync-judgement.md §2 Logging certificates). So a holder removed by any such commit opens all the evidence that commit's judgement needs, whatever rotations followed, a holder opens every write deciding its grant (each is in the evidence of the commit giving it that grant), and every holder every certificate blob a store reads.
- A unit's role keys at a peer are those of the epochs the peer's head registers (spec/sync-store.md §3).

## 5. Hashes and links
- Keyed content hashes, under the dedup secret:
  - delta hash `kdf("delta", dedup secret, delta bytes)`;
  - link content hash of a chunk, page or tree node: spec/wire.md §6 (a header list's under its list key, spec/wire.md §4).
- **Piece salt**: the prefix salt of a chunk, tree node, page or link page blob is the first 16 bytes of `kdf("piece salt", d, blob key)`, d the key keying its content hashes (its thing's dedup secret; a header list's: its list key). It marks the blob as a piece of that thing (spec/sync-compaction.md §1 Freed links).
- **Link**: (link content hash 32, blob ID 32, suite byte || blob key 33, prefix salt 16): what reads the blob; the salt is its writer's claim (spec/sync-store.md §1 Chunk reuse).

## 6. Agility
- Keys, KEM public keys and sealed boxes are enums (`signing_key`, `kem_key`, `sealed`) with one case today. Cases are never removed; a new primitive is a new case.
- AEAD and KDF choices ride on the suite byte of wraps and links and the suite ID of a secret epoch. Suite 1 is the only suite.
- An unknown case or suite parks (spec/versioning.md §2).
- Migrating a thing to a new suite is a new epoch under that suite; old content stays under its suite. A signing key migrates by being replaced (a new key granted, the old one removed).
