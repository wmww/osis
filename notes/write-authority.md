# Write authority checked by keys
> Summary: Why store authority follows the current roles of the thing whose bag a store keeps: heads by current covering epochs (spec'd: spec/sync-store.md §3) and additive derived write keys (spec'd: spec/crypto.md §4), with the reasons and model findings; and the open proposal to drop per-blob delete keys (a bag's current writers delete, as they stamp), its one fundamental limit and its question for Tess. Model: core/test/tla/heads.

Assumes the epoch model of notes/dependence-proposal.md (cause 2): each role's epoch is derived from the mint admin's epoch or random, chosen by its rotator; no dependent/independent state; derivation only while the record grant stands. **T** is the thing whose bag (unit) a store keeps; **D** a thing a commit writes, carried in T's bag (D = T or not).

## Verdict
- **Works** for every authority a store can check against T's own roles: stamps, deletes and the head of T's bag follow T's current roles, the mint admin special nowhere, and a thing in the cheap case (every holder at sync or above through its record grant) stores nothing for it. It takes two removals (per-blob delete keys, admin steps), each a simplification.
- **Cannot work without a window or structure**: purge authority at a store following the current roles of the *written* thing D when D is not T. A store follows only T's roles (it holds T's sync secret, not D's) and must not learn which thing a blob serves (bags hide structure: Tess). A key fixed in a blob at write time proves only a right as of the write; making it follow D's rotations needs either the store to follow D (structure), per-blob rekeys (O(blobs) per departure), or lineage successions posted by T's writers with a proof at delete time, which leave a removed party a window until a writer of T acts (notes/purge-options.md). This design takes none: a bag's writers vouch what it holds, in (stamps) and out (deletes).
- The mint admin hole closes by itself: with no delete keys nothing reads the record chain for authority; derivation reads it for key material only.

## 1. One key per bag: its thing's current write epochs
- **Stamp**: signed by the write key of a current, unblocked (§2) write epoch of T. Unchanged but for the head.
- **Delete**: one signature by such a key, over any entries of T's bag. Expiry and caps aside, nothing else removes an entry at a store.
- **Who deletes what**: a writer of T on its own judgement as a reader of T's bag (spec/sync-judgement.md §3: must-not-hold, covered and dropped, purged, losing certificates). A purge of a carried thing D reaches T's stores once a writer of T judges the request (it reads D: D is in T's sync unit because T's keys open D). Stamping already works so: a writer of D that is not a writer of T deposits, and a writer of T promotes.
- **Follows roles**: lowering a writer rotates write; the rotation moves the head (§2); the lowered party's key stops at each store that holds the rotation.
- **What goes**: delete levels and their keys (spec/crypto.md §7 whole: header lists, Checked keys, First steps, Page links checks, commitments, delete blind, thing and link blinds' delete use, delete nonce, certificate blob commitment), the delete base, the admin epoch's delete key and the head's delete key, the prefix's commitment groups (spec/sync-store.md §1, spec/wire.md §5), Chunk reuse's delete-key triggers, miskeyed and unjudgeable-by-key states, steps riding as evidence, notes/delete-keys.md, issues/lowered-writer-deletes-at-stores.md (solved: its option 1, with the carried-bag cost taken as the principle). Purge-by stays: it is the model's right, judged by readers.
- **Costs and residues**:
  - A purger of D that is not a writer of T no longer deletes at T's stores itself (today: a level key plus T's sync key). Until a writer of T passes, the ciphertext stays at T's stores; readers do not fetch it (must-not-hold). A store taking a stamp waits on T's writers already.
  - A malicious current writer of T can delete any entry at T's stores (today: `writer`-class deltas and its own). Availability only, within "authenticated malicious writers are bounded" (spec/overview.md): honest holders log the body again once per change of ground, a fresh encryption under a new blob ID where a tombstone stands; a writer can already push others' entries out by stamping to the cap; its power ends at its lowering's rotation. spec/sync-hostile.md §2 changes accordingly.
  - Less per write: no listed keys in headers, no commitments in prefixes, no key check at readers.
- notes/sync-reasons.md (Delete keys) records why levels exist: a thing's admin who only reads S could delete at S's stores (Tess: "signatures over hashed tokens"). This design gives that up: question 1.

## 2. The head: current epochs, no steps
The rules are spec/sync-store.md §3 Head. Why:
- **Covering, found by the model** (`HC_nocover`): a writer rotating concurrently with a lowering boxes the lowered writer at an epoch that stays current; a store taking stamps under any current epoch keeps taking that writer's.
- **The gap it closed**: with admin-issued steps a writer's rotation moved no head until an admin was online, so a removed sync holder kept opening and a lowered writer kept stamping meanwhile.
- **Junk keys**: a writer can publish a write key whose secret it boxes to nobody else, making itself the only stamper until an honest writer, finding no secret it holds for a current epoch, rotates (model: `Junk`, `Follow` holds). Availability only.
- **Reworked, not done here**: StepKeys (sealing a holder by keysets its steps bind) becomes keysets bound by their rotation commits; the Steps and Entry models; notes/sync-access.md.

## 3. Derived write keys: why additive is sound
The rule is spec/crypto.md §4 Derived epochs (write and delete keys; May derive).
- With §1 and §2, the only public keys anyone without the secret checks are a write epoch's write key (stores of T's bag) and a sync epoch's step key (sync-only claimants and their stores). Admin epochs need none; read epochs a KEM key only where published for actors.
- **Soundness for this use**:
  - A child scalar plus the parent's public key gives the parent's scalar (a_M = a_T − t), so every sibling's. A derived write epoch must never reach a holder that lacks its parent. Symmetric secrets (read, sync, and the seed material of everything else) stay hardened kdf outputs and may be boxed anywhere.
  - **Nonces**: Ed25519's deterministic nonce comes from a secret prefix; the child needs its own (kdf of the parent's, tid, counter), else one message signed under parent and child shares r and two equations give the scalar. That stamps cover the unit tid must not be what saves it.
  - Related keys: EdDSA hashes the public key into the challenge, and additive tweaks hashed from the parent public key are the BIP32 non-hardened and Tor v3 setting, analysed as secure for Schnorr-type signatures (Das, Erwig, Faust, Loss, Riahi, "The Exact Security of BIP32 Wallets", CCS 2021). A child that is the identity or of small order has negligible probability; strict verification rejects it anyway.
  - Linkability: anyone with A_M and the tid links A_T to M. Only T's keepers compute A_T, and they hold T's record already. Nothing new.
  - The §7 blind commitments go with §1. Had they stayed: a blob committing to a parent and a child key under one salt and blind would sign one digest with one nonce under two scalars, recovering the key.

## Question for Tess
1. **Drop per-blob delete keys**: deletes at a bag's stores by its thing's current writers only (compared with the alternatives in notes/purge-options.md). A purge of a thing reaches another bag's stores through that bag's writers, and a malicious writer can delete any entry of its bag at stores (availability, recovered by holders). Adopt?
