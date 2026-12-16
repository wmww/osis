# Simplified keys and roster design proposal
> Summary: Proposal for a single-secret (read-only) key design with unified actors, served rosters, per-grant proofs, and grant-encrypted carried removals; waiting on Tess.
> Priority: normal
> Tags: tess-call, keys, perm, sync, security, spec

Candidate design developed in conversation with Tess while drafting `vision/keys.md`, building on `issues/keys-permissions-rethink.md` and `issues/roster-design.md`. Nothing here is to be built until Tess settles `vision/`.

## 1. Core model: actors and keys

### Unified actors (retiring "holder")
Anything that can hold a role on a thing is an **actor**. There are three kinds:
1. **Thing actor**: a thing marked as an actor. Has its own roster, boxed `read` keys, and an asymmetric encryption (KEM) keypair derived from its current `read` key. A node thing is a thing actor minted with a key actor.
2. **Key actor**: a fixed non-thing keypair derived from one 32-byte seed using domain-separated KDFs: an **asymmetric signing keypair** and an **asymmetric encryption (KEM) keypair**. Has no roster and never rotates (if compromised, remove its grant). Because it has a KEM half, a key actor can hold roles, sign commits, **and receive boxed `read` keys**:
   - Eliminates the contradiction of bare signing keys holding `read`/`write`/`admin` without being able to decrypt.
   - Paper backup/recovery keys (one 32-byte seed granted `admin` on an account) recover both admin control and decryption of everything the account reads.
   - Links no longer need a dummy "link key thing `L`" with a special no-rotation rule: the link thing `K` simply grants the link's key actor directly.
   - Algorithm migration works by granting a new key actor onto a thing and removing the old one, keeping the thing's `tid`.
3. **The public**: the special actor standing for everyone. Conceptually equivalent to a key actor with a well-known fixed seed (never a thing actor — it has no roster and cannot be forked, rotated or closed). At the wire layer, boxes to `the public` can stay raw 32-byte open boxes and skip redundant proofs while keeping the model uniform.

### The four key types
Instead of four rotating per-role secrets (`sync`, `read`, `write`, `admin`) plus step, claim, deposit and derived write keys, the model has only:
1. **Asymmetric signing keys**: owned by key actors; sign commits, blind-store stamp/delete batches, and connection proofs. Do not rotate (replace by adding a new key actor and removing the old one).
2. **Asymmetric actor keys (KEM)**: derived directly from a thing actor's boxed `read` key (so rotating `read` automatically rotates the actor key) or from a key actor's seed. Used to box other things' `read` keys to the actor.
3. **Symmetric boxed `read` keys**: random per-epoch 32-byte secrets on things that are actors, minted with a key actor, ever shared outside their mint admin, whose mint admin dropped below `read`, or granted without history. Encrypt content and rotate lazily when an actor loses `read`.
4. **Symmetric derived `read` keys**: derived via KDF from the mint admin's `read` key and the thing's `tid` while every reader holds `read` only through the mint admin. Store nothing, automatically follow mint-admin rotations, and promote/freeze to boxed once shared outside the mint admin.

*(Internal plumbing only, not model keys: per-blob random AEAD keys wrapped under `read`, per-thing dedup hash keys from the creation nonce, link seeds that derive a key actor, transport keys, and optional local at-rest shredding keys.)*

### Why one `read` secret works across nested actors
Roles are ordered `sync < read < write < admin`. Every role `>= read` includes `read`, and `sync` does not. Along any chain of actors, effective role is `>= read` iff every grant on the chain is `>= read`. Sealing `T`'s `read` key to actor `M`'s single `read` KEM key therefore reaches exactly the parties with `>= read` on `M` (who hold `>= read` on `T`) and never leaks to `sync`-only actors on `M`.

Eliminated compared to the current spec: `admin` secrets (unused), `write` secrets and additive Ed25519 derived write keys, rotating `sync` secrets, step keys, claim keys, claim blocks/pages, deposit keys, outdated opens, certificate epochs, readable excerpts, and dummy link-key things.

## 2. Creation records, grants, and served rosters

### Creation records (`created.0`)
A creation record is an immutable struct holding the initial admin (thing actor or key actor), a 32-byte random nonce, an optional link target, and an optional expiry; its hash *is* the `tid`. It is not a commit:
- **Immune to removals/forks:** `hash(record) == tid` is a mathematical fact, so removing or forking the minter can never un-create a thing.
- **Self-verifying and small:** no signature or path needed to read the initial mint grant; ~55 bytes for mint-admin things (critical with ~4.6 KB PQ signatures).
- **No bootstrap circularity:** `tid` exists before the thing's first commit.

A creation record travels either as a `created.0` delta inside the thing's first commit blob, or standalone in a **record blob** when sent later as evidence.

### Uniform grant model
- `created.0` defines **Grant #0** (the mint grant), giving the initial actor `admin`.
- Every subsequent grant is its own signed record with an opaque **grant ID** (its commit hash, with random blind).
- Removing an actor ends its specific grant ID(s), including ending the mint grant for the initial admin. Lowering ends the old grant ID and creates a new grant ID at the lower role.
- Active grants are always uniformly **mint grant + grants − removals** — no 3-state mint-admin special case, zero roster storage on unshared things, and no resurrection if all actors are removed.

### Public signing key placement and sync
- Public signing keys live only in `created.0` (for a thing minted with a key actor) or inside a key-actor grant record on a thing's roster.
- Commits reference them by `tid` (for the mint grant) or by `(tid, grant ID)` — never repeating ~2–2.6 KB PQ public keys per commit.
- They require no separate sync channel: they travel once as part of the grant-chain evidence for commits that use them.

### Served rosters (unencrypted rosters)
- Rosters are not encrypted under a rotating `sync` secret, removing the circularity of needing a roster's secret to learn whether you are on or removed from that roster (`issues/roster-design.md`).
- No static roster key is used either: transport encryption protects the wire, and things carried unread inside another thing `X`'s blind store are already wrapped under `X`'s `read` secret.
- Honest peers verify an asker against their copy of `T`'s roster before serving `T`'s roster and blobs:
  - A node reading `T` through thing actor `M` can prove membership in `M` with a proving key derived from `M`'s current `read` key (proving "current member of `M`" without naming which member).
  - A `sync`-only actor or key actor proves identity with its signing key and grant path.
  - A removed actor that still holds `T` is served only its removal (with what is needed to judge it) so it learns it lost access and drops `T`.

## 3. Commits, blobs, sections, and blind stores

### Per-commit signing
A commit has one header listing each touched `(tid, ak)` and its keyed delta hash; the author signs the header hash once per commit. This keeps semi-atomicity, allows individual deltas to be purged or unreadable in multi-thing commits without breaking the signature, and pays one PQ signature per commit rather than per delta.

### Three blob kinds
Blobs are immutable, ciphertext-addressed packages (Blob ID = hash of whole blob), each encrypted with a fresh random blob key and a small cleartext prefix (expiry, durable/ephemeral/relay-only class):
1. **Commit blob:** commit header + signature + zero or more sections.
   - Outer blob key is wrapped under each sync unit's `read` key (hides headers from blind stores and lets one blob be shared across units).
   - **Sections** exist only inside commit blobs: one section per touched thing, holding that thing's deltas (including `created.0` on creation), encrypted under that thing's own `read` key. Keeping the inner section even on single-thing commits prevents a kept unit from leaking `A`'s new content to `X` if a peer wraps `A`'s blob under `X` before hearing `X` lost `read` on `A`.
2. **Data blob:** a chunk, tree node, CRDT page, or link page — no sections, encrypted once under its own random blob key (linked from inside encrypted deltas).
3. **Record blob:** standalone creation records carried as evidence.

### Blind stores
- A blind store of `T` holds `T`'s kept unit (an opaque bag of `T` plus `T`'s readable closure).
- Everything in `T`'s kept unit **except `T`'s own roster** — including the rosters and creation records of all inner things `D` in `T`'s closure — is wrapped under `T`'s `read` key. `T`'s blind store never sees `D`'s `tid`, `D`'s roster, or closure structure.
- **Stamps and deletes** are signed by the writer's own signing key + grant path (batched under one PQ signature per batch). Because `T`'s blind store checks paths against `T`'s roster (and carried removals), removing a node from an account cuts that node off from `T`'s blind stores as soon as the removal reaches them, without waiting for an admin of `T`.

## 4. Rotation, nested actors, and grant-encrypted carried removals

### Lazy `read` rotation
- Only a departure below `read` (or a nested actor rotating/losing `read`) triggers a `read` rotation; lowering `admin -> write -> read` requires no key rotation.
- Any `write` or `admin` actor on `T` may rotate `T`'s `read` key, boxing the new key to all current `>= read` actors on `T`'s roster. A hostile writer leaving someone out cannot remove them from the roster; any honest writer heals by rotating again.
- Removing a node from account `A` (where `A` holds only `read` on `T`) stops honest peers of `T` from serving the removed node as soon as they hear `A`'s removal/new key (without writing to `T`); cryptographic exclusion from new `T` content takes effect once any writer of `T` hears `A`'s new key and rotates `T` lazily before writing.
- History boxes encrypt earlier established `read` keys under the new `read` key (omitted for grants without history).

### Minimal path proofs and grant-encrypted carried removals
Consider `(X, Y, Z) -> I` and `(I, K) -> A` (or deeper: node `N1 -> B -> I -> A`), where `K` has no role on `I` or `B`.

1. **Minimal grant chains:** When `X` writes to `A` along `X -> I -> A`, `X` attaches only `X`'s grant on `I` and its granter chain back to `I`'s root — never sibling grants for `Y` or `Z`.
2. **Which removals travel:** Only `write`/`admin` removals (and lowerings below `write`) travel down from `I` (and `I`'s `write`/`admin` ancestors) to `A`. `read`-only and `sync`-only removals never travel. Once an ancestor actor `B` is removed from `I`, `B`'s subtree removals stop traveling to `A`.
3. **Encrypting carried removals under the removed grant:** Plain carried removals at 2+ levels (node `N2` removing `N1`'s grant on `B`) would still reveal `B` and `N2` to `K` as the signer/target of the removal. Instead, before carrying a removal outside its own thing, encrypt the signed removal commit (plus its signer's proof) under a symmetric key derived from the removed grant's secret material (`kdf("removal", secret)`) and index it by `tag = hash("tag", secret)`:
   - For a normal grant, the secret material is the grant commit's ID (full hash entropy from the commit's random blind).
   - For the mint grant, the secret material is the creation record bytes (256-bit entropy from the creation record's random nonce).
   - **Normal case:** `K` (and `A`'s blind stores) see only opaque `(tag, ciphertext)` entries — never *who* was removed, *who* removed them, or *which* actor up the tree the removal happened on.
   - **Hostile attempt:** If removed `N1` tries to write to `A` or forge a key rotation of `I` (even while `B` and `I` are offline), `N1` must present its grant on `B`. `K` hashes that grant to compute `tag`, finds the matching entry, decrypts the removal, verifies it, and immediately rejects `N1`.
   - **Chained removals unravel on demand:** If a third node `N3` later removed `N2` too, unlocking `N1`'s removal reveals `N2`'s grant, which immediately unlocks `N2`'s removal. Forks inside `B` surface the same way if conflicting removals are presented.

## 5. Privacy summary (access vs. decryption)

| Party relative to `T` | Content (access / decrypt) | Metadata (access / decrypt) |
|---|---|---|
| **Current `read` / `write` / `admin`** | Served & decrypts `T` (from grant floor onward) | Sees `T`'s full roster; sees grant chains of actors who write to `T` or sign `T`'s actors' key rotations; sees counts of opaque carried removals |
| **Current `sync` (blind store of `T`)** | Served encrypted blobs of `T` and `T`'s closure; **decrypts nothing** | Sees `T`'s own roster (never inner closure things' tids/rosters); sees which actor connects (or `M`'s proving key); sees which writer + path stamped/deleted each batch; sees blob counts, sizes, timing, expiry |
| **Removed actor** | Old content: refused by honest peers once told, **permanently decryptable** if obtained. New content (after rotation): refused & **cannot decrypt** | Refused by honest peers once told (served only its removal). Future roster entries are **not** protected by rotating encryption if leaked by a hostile/buggy peer |
| **Blind store of `X` carrying `T`** | Holds encrypted blobs wrapped under `X`'s `read` key; **decrypts nothing** | **Sees nothing of `T`** (no `tid`, no roster, no closure structure) |
| **Outsider (even knowing `T`'s `tid`)** | Refused by honest peers; **cannot decrypt** | Refused by honest peers; wire traffic (including rosters) protected by PQ transport encryption |

**Unilateral grants:** Granting actor `G` a role on a trap thing `U` leaks nothing about `G` on its own (`U` has no role on `G`, and `G`'s nodes do not sync `U` unless they choose to). Even if a node reading `G` does sync `U`, `U` only learns whoever actually writes to `U` or signs `G`'s own key rotations, plus counts of opaque encrypted removals — never `G`'s `read`/`sync` members, inactive writers, or removed actors' identities.

## 6. Post-quantum alignment

See `issues/post-quantum-crypto.md` for algorithm selection. Because this design drops additive derived Ed25519 write keys and X25519 DH step/claim keys, it has no classical-only dependencies and works cleanly with full PQ primitives (e.g. ML-DSA-87, ML-KEM-1024, XChaCha20-Poly1305, BLAKE3, and PQ TLS 1.3 transport). Batching blind-store stamps/deletes and referencing signing keys by `tid` or grant ID keep PQ signature/key sizes manageable.

## 7. Open questions to settle and model

1. **Served rosters at depth (`issues/roster-design.md`):** model two-level nested actors, role loops, mutually-removed-and-regranted peers meeting, and bounds on hostile peers re-offering old things after forgetting.
2. **Rotation machinery for the single `read` key:** check which parts of today's rotation protocol (names, establishment, coverage, left-out records, joint seals, keyless cycle grants) remain required for the single `read` chain and which can simplify now that `sync`/`write`/`admin` epochs are gone.
3. **Encrypted carried removals details:** who may attach `(tag, ciphertext)` entries to `I`'s rotation (bounding spam from a hostile writer of `I`), pruning expired (`until`) or removed-subtree entries, and interaction with compaction snapshots.
4. **Public `write` semantics:** whether writes under `the public` are anonymous (signed with the well-known public key) or whether an actor may sign as itself when `the public` holds `write`.
5. **Syncable signing keys:** Tess flagged possibly tying signing keys to a thing so the private half can sync across nodes in principle (needs a separate check on authorship, removals, and forks).
6. **Orthogonal open issues from `issues/keys-permissions-rethink.md`:** rings of removals / fork sides, addenda vouching for removals and purges, snapshots keeping late removed writes, and how a removed node forgets (*Removed is never held*).
