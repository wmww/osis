# Crypto: suite 1
> Summary: Why suite 1 (spec/crypto.md) uses its primitives, how wraps and sections bind a key, what boxes cost, traps in osis-crypto, rejected primitives.

**Principle**: secrets live in every holder's store for good, so whatever seals a secret must resist a future quantum attacker. Everything else is the simplest safe classical primitive.

## Primitives
- **Ed25519**, verified strictly, so every node accepts the same signatures. No batch verification: it accepts some that strict checks reject. Post-quantum signatures are not needed and cost ten times the smallest commit.
- **Hybrid sealed boxes** (X25519 and ML-KEM-768): a classical box harvested today would later give up every blob under its secret, and nothing could protect it again. The cost falls only on role changes.
- **XChaCha20-Poly1305, not AES-GCM**: GCM's short nonces invite reuse under frequent local rewrites, and it is slow without hardware support and in WASM.
- One signature domain per kind of signed object, so no signature verifies as another kind.

## Wraps
- **Opening is not encrypting under an epoch.** A proof that opens a unit shows a credential a departed holder also has, and nothing later relies on it. Treating it as encrypting deadlocked holders that needed the sync key to fetch the commit establishing their epoch. Stamps and deletes do count as encrypting: others act on them.
- **A role commit wraps under the sync epoch its header names**, so which epoch is a fact of the commit, not of what a node holds. A rotation names a superseded epoch, since its recipients may lack the new one. What that lets a removed party read: notes/keys-establishment.md, The superseded-epoch wrap.
- **Wraps name no epoch**: naming one would show when a thing's keys rotated.
- Encrypting a blob never takes a key from the caller, so a rewritten blob always gets a new key and ID.

## Key commitment
XChaCha20-Poly1305 does not bind a ciphertext to one key: whoever picks both keys and has a free block can make one open under both. The rule is that a reading depends on the secrets held, never on the order they are tried in or how a key arrived. Where a reader may hold two candidate keys:
- **Path entries** carry a commitment to their key.
- **Sections** need none: the commit fixes the plaintext and the key takes the commit ID, so a section opening under two secrets is junk under both.
- **Blob wraps** need none: forging one takes about 2^72 blob encryptions, and gains only withholding the writer's own commit.

## Costs
- A sealed box is about 1.2 KB per holder, role and epoch. Four admins removing a node rotate four roles: 16 boxes.
- A history box grows by 32 bytes per earlier epoch and about 75 per departure, and every rotation writes one (issues/rotation-names-grow.md).
- A keyset is about 1.2 KB per role: too big for a QR code, so a contact by QR code is a link.

## Traps in osis-crypto
- **Keys are checked when parsed**, so sealing to a parsed key never fails. Hold keys in their parsed type, never as bytes parsed again per use.
- Derived secret keys live with the seed they come from, in wiped memory. A held role secret is a `RoleSecret` with its key pair; ask it, rather than deriving again.
- Crypto builds every box's associated data from its slot, so a box opens only in its own place.

## Rejected
- A node's keys as the only sealing target: a granter would need the grantee's list of nodes, and each new node new grants from everyone.
- A tid committing to the key used for sealing: 1.2 KB in every copy of its record, and a rotation would need a new tid.
- HPKE (SHA-256 inside, no hybrid), AEGIS (slow without hardware), ML-KEM-1024 (768 matches TLS practice).
