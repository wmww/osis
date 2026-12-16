# Simplified keys and roster design proposal
> Summary: Single-secret (read-only) key design with unified actors, served rosters, KEM-challenge opens, per-path blind-store stamps, and nested-actor removal handling; waiting on Tess and modelling.
> Priority: normal
> Tags: tess-call, keys, perm, sync, security, spec

**Modelled and made buildable in issues/simple-keys-build.md, which wins where the two differ** (its Departures: §4 candidates 1 and 2 are both dropped, a rule for things that read each other is added, §7 items 1 and 2 are answered there).

Candidate design for `vision/crypto.md`, building on `issues/keys-permissions-rethink.md` and `issues/roster-design.md`. Nothing here is to be built until Tess settles `vision/` and the nested-actor and blind-store pieces are modelled.

## 1. Core model: actors and keys

### Unified actors (retiring "holder")
Anything that can hold a role on a thing is an **actor**. There are three kinds:
1. **Thing actor**: a thing marked as an actor. Has its own roster, boxed `read` keys, and an asymmetric encryption (KEM) keypair derived from its current `read` key. A node thing is a thing actor minted with a key actor.
2. **Key actor**: a fixed non-thing keypair derived from one 32-byte seed using domain-separated KDFs: an **asymmetric signing keypair** and an **asymmetric encryption (KEM) keypair**. Has no roster and never rotates (replace by adding a new key actor and removing the old one). Because it has a KEM half, a key actor holds roles, signs commits, and receives boxed `read` keys:
   - Eliminates bare signing keys holding `read`/`write`/`admin` without being able to decrypt.
   - Paper backup/recovery keys (one 32-byte seed granted `admin` on an account) recover both admin control and decryption of everything the account reads.
   - Links need no dummy link-key thing: the link thing `K` grants the link's key actor directly.
   - Signing-algorithm migration works by granting a new key actor onto a thing and removing the old one, keeping its `tid`.
3. **The public**: the special actor standing for everyone. It has no key pair, no roster, and cannot be closed; nobody signs *as* `the public`.
   - `the public` may hold any role (`sync`, `read`, `write`, `admin`, with or without `may_grant`).
   - A writer acting through `the public` signs with its own key actor and states a path through `the public`'s grant.
   - Self-removal requires `admin` on the leaving actor, which nobody holds on `the public`, so only an admin of the thing can remove `the public`'s grant (with public `admin`, anyone can).
   - The role gives what it gives any actor: with `write`, rotating `read` keys and deleting at blind stores; with `admin`, removing other admins. One hostile writer cannot be shut out while `the public` holds `write`, only `the public` as a whole (the removal's list then decides which earlier writes and grants stand).
   - Boxes to `the public` are open (raw 32-byte `read` key), and opening a public thing needs no proof.
   - Storage limits against strangers filling storage remain open (`issues/resource-limits.md`); a per-direct-actor budget gives all strangers one shared budget.

### The four key types
Instead of four rotating per-role secrets (`sync`, `read`, `write`, `admin`) plus step, claim, deposit and derived write keys, the model has only four key types:
1. **Asymmetric signing keys**: owned by key actors; sign commits, blind-store stamp/delete batches, and path proofs. Do not rotate.
2. **Asymmetric actor keys (KEM)**: derived directly from a thing actor's boxed `read` key (so rotating `read` automatically rotates the actor key) or from a key actor's seed. Used to box other things' `read` keys to the actor and to answer KEM challenges on connect.
3. **Symmetric boxed `read` keys**: random per-epoch 32-byte secrets on things that are actors, minted with a key actor, ever granted `>= read` outside their mint admin, whose mint admin dropped below `read` or closed, or rotated/granted without history. Encrypt content and rotate lazily when an actor loses `read`.
4. **Symmetric derived `read` keys**: derived via KDF from the mint admin's `read` key and the thing's `tid` while every reader holds `read` only through a thing-actor mint admin (granting `sync` only does not break derivation). Store nothing, automatically follow mint-admin rotations, and switch one-way to boxed once any condition above stops holding.

*(Plumbing outside the four model keys: per-blob random AEAD keys wrapped under `read`, per-thing dedup hash keys from the creation nonce, per-delta random nonces protecting low-entropy delta hashes, link seeds deriving a key actor, transport keys, an optional per-thing beacon secret, and platform at-rest shredding keys — mandatory where the platform offers erasable key storage to uphold Deleted stays deleted.)*

### Why one `read` secret works across nested actors
Roles are ordered `sync < read < write < admin`. Every role `>= read` includes `read`, and `sync` does not. Along any chain of actors, effective role is `>= read` iff every grant on the chain is `>= read`. Sealing `T`'s `read` key to actor `M`'s single `read` KEM key reaches exactly the parties with `>= read` on `M` (who hold `>= read` on `T`) and never leaks to `sync`-only actors on `M`.

Eliminated compared to the current spec: `admin` secrets (unused), `write` secrets and additive Ed25519 derived write keys, rotating `sync` secrets, step keys, claim keys, claim blocks/pages, deposit keys, outdated opens, certificate epochs, readable excerpts, and dummy link-key things.

## 2. Creation records, grants, and served rosters

### Creation records (`created.0`)
A creation record is an immutable struct holding the initial admin (thing actor or key actor), a 32-byte random nonce, an optional link target, and an optional expiry; its first 120 bits of BLAKE3 hash are the `tid`. It is not a commit:
- Self-verifying by hash (~55 bytes for mint-admin things, avoiding ~4.6 KB PQ signatures per thing in a record chain) and creates `tid` before the first commit.
- Immune to removals or forks of the author that minted the thing (barring the 120-bit collision bound below).
- Travels either as a `created.0` delta inside the thing's first commit blob, or standalone in a **record blob** for evidence.

**120-bit `tid` security bound:** `tid`s stay at 120 bits (20 base64 URL characters in `vision/abstract-model.md`):
- Accidental collisions: no risk.
- A hostile author can craft two distinct creation records with the same `tid` in ~2^60 hashes (feasible classically). Today's spec silently keeps the first record seen (`spec/data-model.md` §1), letting nodes disagree permanently on initial admin with no fork shown (a removed author could present newcomers with a different record under the same `tid`). Open improvement: surface a conflict whenever a node sees two valid creation records for one `tid`.
- Taking over someone else's existing `tid`: ~2^120 classical hashes, or ~2^60 mostly sequential quantum steps (not realistic).

### Role timeline and grants
- **One role timeline per `(actor, thing)`**, as in `spec/validity.md` §1: `created.0` provides the initial `admin` grant, and each grant write sets, lowers, or removes that actor's role on the thing. Every removal or lowering carries its **received-list**, which decides which earlier writes and grants of the removed actor stand.
- Grant IDs serve only as compact references (e.g. naming a key actor's grant in a commit header), never as independent add/remove entries that would let unseen earlier grants or concurrent lowerings survive a removal.

### Public signing key placement and sync
- Public signing keys live only in `created.0` (for a thing minted with a key actor) or inside a grant record of a key actor on a thing's roster.
- Commits reference them by `tid` (mint grant) or `(tid, grant ID)` — never repeating ~2.6 KB PQ public keys per commit. They sync once as part of the commit's path evidence.

### Served rosters and connection opens
- **Rosters are unencrypted**, protected by **honest peers checking the roster before serving** and by **PQ transport encryption** on the wire (no rotating roster key and no static roster key).
- **Opening a thing `T` at a peer:**
  - **At `read` or above through thing actor `M` — KEM challenge:** the peer seals a random challenge to `M`'s current KEM public key; the asker decapsulates with `M`'s KEM private key and returns a MAC derived solely for connection proving over the connection transcript and both peers' transport keys (never the decapsulated secret or any plaintext, preventing a decryption oracle). This proves live `>= read` membership in `M` with no extra key type and without naming which member of `M` connected.
    - *Being behind:* a current member that missed `M`'s rotation fails at `T`'s peers until it syncs `M` (an availability tradeoff compared to serving outdated holders); if `T`'s peer is behind, the member supplies `M`'s newer key with evidence.
    - *Connection-only:* proves nothing to third parties; stamps, deletes, and role writes still use a signing key + path.
  - **At `sync` only (or direct key actor):** the asker signs a connection proof with its signing key and states a grant path whose `sync` hops are verified against the peer's copy of `T`'s roster and carried actor updates. Requiring KEM challenge for every `>= read` hop means `read`-only removals inside an actor never need to travel (only the actor's new KEM key does).
  - **Removed actor still holding `T`:** honest peers serve only the removal (with what is needed to judge it) so the node drops `T`.
- **Required served-roster mechanisms** (from `notes/studies/served-roster.md`):
  - telling connected peers before forgetting a thing after removal;
  - role writes naming the role writes they build on;
  - showing a newer grant to a peer that knows only an earlier removal;
  - remembering one's side of a fork so the other side does not cause a forget-and-resync loop.
- **Discovery beacons:** creation nonces travel outside a thing's actors in creation-record evidence, so keying discovery beacons from the creation nonce would let outsiders who verified a path through `I` recognize who syncs `I`. Either accept and state that, or hand out a separate fixed **beacon secret** with the served roster, kept out of evidence.

## 3. Commits, blobs, sections, and blind stores

### Per-commit signing and split paths
- A commit has one header listing each touched `(tid, ak)` and its keyed delta hash (with a per-delta random nonce so low-entropy values stay unguessable even to parties holding the creation nonce / dedup key); the author signs the header hash once per commit.
- Multi-thing commits keep **encrypted per-thing split path entries** (keyed from each touched thing's `read` key) so readers of one thing do not see another thing's path (and role commits stay separate / per-thing headers per `issues/per-thing-headers.md`).

### Three blob kinds
Blobs are immutable, ciphertext-addressed packages (Blob ID = hash of whole blob), each encrypted with a fresh random blob key and a small cleartext prefix (expiry, durable/ephemeral/relay-only class):
1. **Commit blob:** commit header + signature + zero or more sections.
   - Outer blob key is wrapped under each sync unit's `read` key (or `kdf("roles", read key)` for blobs carrying inner roster/evidence parts in a kept unit; see below).
   - **Sections** exist only inside commit blobs: one section per touched thing, holding that thing's deltas (including `created.0` on creation), encrypted under that thing's own `read` key. Keeping the inner section even on single-thing commits prevents a kept unit from leaking `A`'s new content to `X` if a peer wraps `A`'s blob under `X` before hearing `X` lost `read` on `A`.
2. **Data blob:** a chunk, tree node, CRDT page, or link page — no sections, encrypted once under its own random blob key (linked from inside encrypted deltas).
3. **Record blob:** standalone creation records carried as evidence.

### Blind stores: kept units, grants without history, stamps, and deposits
- **Kept unit boundary:** a blind store of `T` holds `T`'s kept unit (an opaque bag of `T` plus `T`'s readable closure). Everything except `T`'s own roster — including inner things' creation records and rosters — is wrapped under `T`'s keys.
  - *Known correlation leaks:* reusing the exact same Blob ID across units lets a blind store holding both link them (fixable only by encrypting anew per kept unit, at a storage cost), and a commit mixing a roster write with another thing exposes its header unless kept separate (`issues/blind-store-learns-past-promise.md`).
- **Grants without history through blind stores:** wrap blobs carrying inner roster parts or evidence in `X`'s kept unit under **`kdf("roles", X's read key)`**, not `X`'s content `read` key. Every history box of `X` passes on earlier **roles secrets** (~32 bytes per epoch, no new rotating secret) even to a party granted `X` without history, while withholding earlier content `read` keys. This stays O(epochs) rather than O(closure) and needs no `write` role on inner things. *(Still open: `issues/history-less-grant.md`, Through a holder.)*
- **Stamps and deletes (and removed writers' stamps):**
  - Writers sign stamp and delete batches with their own signing key + grant path. Blind stores verify the path against `T`'s roster and carried updates, so removing a node from an account cuts it off from `T`'s blind stores as soon as the update reaches them, without waiting for an admin of `T`.
  - **Removed writer's stamps:** a blind store cannot read commits (so it cannot check a removal's list on stamps). Accepting stamps dated before a removal would let a removed writer backdate indefinitely. Therefore **a store refuses incoming stamps whose writer's path is no longer valid** (entries already held stay valid; a store joining later or recovering refuses entries stamped by a removed writer until a current writer re-stamps them). Current writers re-stamp in batches using a structure that still verifies after individual entries are deleted (e.g. a signed Merkle root with an inclusion path per entry). Applies equally when a path breaks higher up in a nested actor.
- **Role writes and deposits by non-writers:**
  - Because `T`'s blind store reads `T`'s roster, it accepts **verifiable role writes directly** (self-removals, `may_grant` grants, link joins, current actors' key/roster updates) signed by the actor's own key + path, bounded by a budget **per direct actor on `T`'s roster** (not per node, so one actor's many nodes do not multiply it; `the public` shares one budget).
  - For content writes to an inner closure thing by a party that holds `>= sync` (not `write`) on `T`, keep a bounded `sync`-authenticated deposit bucket promoted by `T`'s writers.

## 4. Rotation and nested-actor removals

### `read` rotation (`issues/simpler-nested-removal-keys.md`)
- Rotates on any removal or lowering below `read`, on a grant without history, or when a thing actor granted `>= read` on `T` rotates its `read` key. Lowering `admin -> write -> read` does not rotate `read`.
- A removal or lowering below `read` on a thing actor carries the actor's new key in the same commit wherever its author may rotate (so direct removals have no gap).
- **Thing actors rotate eagerly** as soon as any writer learns a rotation is due (a rotation of an actor granted on it, a reader's self-removal, a closed actor on its roster, or a passed `until`). **Normal things rotate lazily** before encrypting new content once they see an actor's new key.
- Writers seal to each `>= read` actor's current key (jointly across concurrent keys of that actor) and never leave an actor out for a removal further down the grant chain; peers keep accepting an actor's current KEM key until the actor publishes a newer key (`issues/simpler-nested-removal-keys.md`). This drops left-out records, their causes, re-key duties, and blocked-through-actors, with zero lockout of honest members — at the cost of a window in rare multi-hop/reader-departure cases until a writer of the actor eagerly rotates it.
- Any `write` or `admin` actor may rotate `read` (re-boxing to all current `>= read` actors); `read`-only actors never rotate. A hostile writer leaving an actor out cannot remove it from the roster, and any honest writer heals by rotating again.
- Removing a node from account `A` (where `A` holds only `read` on `T`) stops honest peers of `T` from serving the removed node once they receive `A`'s new KEM key (via direct role write/update to `T`'s peers, without writing content to `T`); cryptographic exclusion from new `T` content takes effect once any writer of `T` sees `A`'s new KEM key and rotates `T` lazily before writing.

### Nested-actor removals (decoupled from `read` rotation)
A lowering `write -> read` or a `sync`-only removal inside actor `I` does not rotate `I`'s `read` key, so carrying membership updates from `I` to things `I` holds a role on is decoupled from `read` rotation. (With KEM-challenge required for all `>= read` hops, `read`-only removals inside `I` need not travel — `I`'s new KEM key suffices.)

1. **Parties already seen on `A`:** `A`'s readers and blind stores may see removals inside `I` **in the clear** for any party whose grant `A` has already seen (they already know the party and need the removal's received-list to judge its earlier writes).
2. **Parties never seen on `A` — two candidates to model head-to-head:**
   - **Candidate 1 — Signed roster-root versions (inclusion proof):** each signed roster version of actor `I` carries one salted root hash over `I`'s current grants. A newcomer presenting a path through `I` proves its grant is under `I`'s newest root. Things above store one root per actor instead of every past removal, and unseen concurrent grants are excluded from the root. *Open points to model:* delays concurrent or `may_grant` writers and `sync`-only members until an admin's version includes them; concurrent versions by two admins (accepting either admits a removed party until merge; requiring both blocks a newcomer until merge); forks when a removed admin signs versions; delivery cost on every membership change.
   - **Candidate 2 — Grant-encrypted carried removals keyed by (actor tid, removed actor ID)** (using public key / hash for a key actor): catches unseen concurrent grants immediately and lets verifiers apply the standard role timeline, but has two weaknesses to weigh: opaque entries cannot be verified on arrival (replacing the set lets a hostile publisher drop entries; append-only lets junk grow permanently, and entry sizes leak removal-list size up to `MAX_LIST_BYTES`), and anyone who already knows a party's `tid`/key can test whether it was removed from `I`.

## 5. Privacy properties (access vs. decryption)

| Party relative to `T` | Content (access / decrypt) | Metadata (access / decrypt) |
|---|---|---|
| **Current `read` / `write` / `admin`** | Served & decrypts `T` (from grant floor onward) | Sees `T`'s full roster; sees grant chains of actors who write to `T` or sign `T`'s actors' key/roster updates; sees removals in clear for parties whose grants `T` has seen |
| **Current `sync` (blind store of `T`)** | Served encrypted blobs of `T` and `T`'s closure; **decrypts nothing** | Sees `T`'s own roster (never inner closure things' tids/rosters, barring cross-unit blob-ID correlation or mixed-header commits); sees which actor connects (or `M`'s KEM challenge); sees which node + path stamped/deleted each batch; sees blob counts, sizes, timing, expiry |
| **Removed actor** | Old content: refused by honest peers once told, **permanently decryptable** if obtained. New content (after rotation): refused & **cannot decrypt** | Refused by honest peers once told (served only its removal). **Future rosters are protected by honest peers and transport alone, not rotating encryption** |
| **Blind store of `X` carrying `T`** | Holds encrypted blobs wrapped under `X`'s keys; **decrypts nothing** | Sees nothing of `T`'s content or roster (barring cross-unit blob-ID correlation if holding both units, or mixed-header commits) |
| **Outsider (even knowing `T`'s `tid`)** | Refused by honest peers; **cannot decrypt** | Refused by honest peers; wire traffic (including rosters) protected by PQ transport encryption |

**Unilateral grants:** Granting actor `G` a role on a trap thing `U` leaks nothing about `G` on its own (`U` has no role on `G`, and `G`'s nodes do not sync `U` unless they choose to).

## 6. Post-quantum alignment

See `issues/post-quantum-crypto.md` for algorithm selection and 120-bit `tid` bounds. Dropping additive derived Ed25519 write keys and X25519 DH step/claim keys removes all classical-only dependencies, so the design works natively with full PQ primitives (e.g. ML-DSA-87, ML-KEM-1024, XChaCha20-Poly1305, BLAKE3, and PQ TLS 1.3 transport).

**Size cost:** ML-DSA-87 signatures are 4,627 B (vs. 64 B for Ed25519) — roughly 4.6 GB per million small commits (e.g. chat messages) before stamps. Referencing signing keys by `tid`/grant ID and Merkle-batching blind-store stamps help, but commit signature size remains a major factor in algorithm selection (`issues/post-quantum-crypto.md`).

## 7. Next steps and open questions

1. **Model first:** a small model of nested actors covering `sync` removals, `write -> read` lowerings, and unseen concurrent grants — comparing **Candidate 1 (signed roster roots)** against **Candidate 2 (encrypted carried removals keyed by actor IDs)** — plus one blind store covering **re-stamping after a writer's removal** and **served-roster loops/forgetting** (`issues/roster-design.md`).
2. **Rotation machinery for the single `read` key:** check which parts of today's rotation protocol (names, establishment, coverage, joint seals, keyless cycle grants) remain required for the single `read` chain now that `issues/simpler-nested-removal-keys.md` drops left-out records, re-keys, and blocked-through-actors.
3. **Two valid creation records for one `tid`:** decide whether nodes surface a conflict when meeting two valid records for the same 120-bit `tid`.
4. **Discovery beacons:** decide between creation-nonce beacons (state outsider correlation) vs. a separate fixed beacon secret handed out with the served roster.
5. **Syncable signing keys:** Tess flagged possibly tying signing keys to a thing so the private half can sync across nodes in principle (needs a separate check on authorship, removals, and forks).
6. **Orthogonal open issues from `issues/keys-permissions-rethink.md`:** rings of removals / fork sides, addenda vouching for removals and purges, snapshots keeping late removed writes, resource limits for public `write` (`issues/resource-limits.md`), and how a removed node forgets (*Removed is never held*).
