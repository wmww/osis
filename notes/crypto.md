# Crypto: suite 1
> Summary: Why suite 1 (spec/crypto.md) uses its primitives, how wraps and sections bind a key, what sealed keys cost, traps in osis-crypto, rejected primitives.

**Principle**: secrets live in every node's store for good, so whatever seals a secret must resist a future quantum attacker. Everything else is the simplest safe classical primitive.

## Primitives
- **Ed25519**, verified strictly, so every node accepts the same signatures. No batch verification: it accepts some that strict checks reject. vision/crypto.md wants post-quantum signatures (issues/post-quantum-crypto.md); one costs some fifty times the bytes.
- **Hybrid sealed keys** (X25519 and ML-KEM-768): a classical one harvested today would later give up every blob under its secret, and nothing could protect it again. The cost falls only on role changes.
- **XChaCha20-Poly1305, not AES-GCM**: GCM's short nonces invite reuse under frequent local rewrites, and it is slow without hardware support and in WASM.
- One signature domain per kind of signed object, so no signature verifies as another kind.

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
- A sealed key is about 1.2 KB, one per actor and key. A joint sealed key seals once per key of the actor it names.
- A history entry grows by 32 bytes and a name per earlier key, and goes once a newer key carries what it did.
- An actor's public key is about 1.2 KB: too big for a QR code, so a contact by QR code is a link.

## Traps in osis-crypto
- **Keys are checked when parsed**, so sealing to a parsed key never fails. Hold keys in their parsed type, never as bytes parsed again per use.
- Derived secret keys live with the seed they come from, in wiped memory. A held read key is a `ReadKey`; ask it for what derives from it.
- Crypto builds every sealed key's associated data from its slot, so a sealed key opens only in its own place.

## Rejected
- A node's keys as the only sealing target: a granter would need the grantee's list of nodes, and each new node new grants from everyone.
- A tid committing to the key used for sealing: 1.2 KB in every copy of its record, and a rotation would need a new tid.
- HPKE (SHA-256 inside, no hybrid), AEGIS (slow without hardware), ML-KEM-1024 (768 matches TLS practice).
