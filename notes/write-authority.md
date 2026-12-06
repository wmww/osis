# Store authority: write keys of a bag's thing
> Summary: Why store authority follows the current roles of the thing whose bag a store keeps (spec/sync-store.md §3, §6; spec/crypto.md §4): stamps and deletes by a current covering write key, heads moved by any rotation, additive derived write keys; why purges at another carrying bag's stores go through that bag's writers, against the rejected per-blob delete key options (c) to (g); the one fundamental limit; model core/test/tla/heads.

**T** is the thing whose bag (unit) a store keeps; **D** a thing a commit writes, carried in T's bag (D = T or not; D ≠ T: T holds read on D and reaches it by strongs, spec/sync-set.md §2). Epochs are derived from the mint admin's or random (notes/epoch-derivation.md).

## Verdict
- **Works** for every authority a store can check against T's own roles: stamps, deletes and the head of T's bag follow T's current roles, the mint admin special nowhere, and a thing whose roles are all derived stores nothing for it. Per-blob delete keys and admin-issued steps are not needed.
- **Cannot work without a window or structure**: purge authority at a store following the current roles of the *written* thing D when D is not T. A store follows only T's roles (it holds T's sync secret, not D's) and must not learn which thing a blob serves (a bag hides its structure). A key fixed in a blob at write time proves only a right as of the write; making it follow D's rotations needs the store to follow D (structure), per-blob rekeys (O(blobs) per departure), or lineage successions posted by T's writers with a proof at delete time, which leave a removed party a window until a writer of T acts (Purge). So a bag's writers vouch for what it holds, in (stamps) and out (deletes).
- Nothing reads the record chain for authority; derivation reads it for key material only.

## 1. One key per bag: its thing's current write epochs
- **Stamp**: signed by the write key of a current, covering (§2) write epoch of T.
- **Delete**: one signature by such a key, over any entries of T's bag. Expiry and caps aside, nothing else removes an entry at a store.
- **Who deletes what**: a writer of T on its own judgement as a reader of T's bag (spec/sync-judgement.md §3: must-not-hold, covered and dropped, purged, losing certificates). A purge of a carried thing D reaches T's stores once a writer of T judges the request (it reads D: D is in T's sync unit because T's keys open D). Stamping works the same way: a writer of D that is not a writer of T deposits, and a writer of T promotes.
- **Follows roles**: lowering a writer rotates write; the rotation moves the head (§2); the lowered party's key stops at each store that holds the rotation.
- **Costs and residues**:
  - A purger of D that is not a writer of T does not delete at T's stores itself. Until a writer of T passes, the ciphertext stays there (issues/purge-not-prompt-at-carrying-bags.md); readers do not fetch it (must-not-hold).
  - A malicious current writer of T can delete any entry at T's stores. Availability only, within "authenticated malicious writers are bounded" (spec/overview.md): honest holders log the body again once per change of ground, a fresh encryption under a new blob ID where a tombstone stands; a writer can already push others' entries out by stamping to the cap; its power ends at its lowering's rotation (spec/sync-hostile.md §2).
  - A thing's admin who only reads S does not delete at S's stores itself; its purge reaches them through S's writers.

## 2. The head: current covering epochs
The rules are spec/sync-store.md §3 Head. Why:
- **Covering, found by the model** (`HC_nocover`): a writer rotating concurrently with a lowering boxes the lowered writer at an epoch that stays current; a store taking stamps under any current epoch keeps taking that writer's.
- **Why any rotation moves the head**: with heads moved only by admin-issued steps, a writer's rotation would move no head until an admin was online, so a removed sync holder would keep opening and a lowered writer keep stamping meanwhile.
- **Junk keys**: a writer can publish a write key whose secret it boxes to nobody else, making itself the only stamper until an honest writer, finding no secret it holds for a current epoch, rotates (model: `Junk`, `Follow` holds). Availability only.
- **Models still to rework**: core/test/tla StepKeys (sealing a holder by keysets its steps bind) becomes keysets bound by their rotation commits; the Steps and Entry models.

## 3. Derived write keys: why additive is sound
The rule is spec/crypto.md §4 Derived epochs (write keys; May derive).
- With §1 and §2, the only public keys anyone without the secret checks are a write epoch's write key (stores of T's bag) and a sync epoch's step key (sync-only claimants and their stores). Admin epochs need none; read epochs a KEM key only where published for actors.
- **Soundness for this use**:
  - A child scalar plus the parent's public key gives the parent's scalar (a_M = a_T − t), so every sibling's. A derived write epoch must never reach a holder that lacks its parent. Symmetric secrets (read, sync, and the seed material of everything else) stay hardened kdf outputs and may be boxed anywhere.
  - **Nonces**: Ed25519's deterministic nonce comes from a secret prefix; the child needs its own (kdf of the parent's, tid, counter), else one message signed under parent and child shares r and two equations give the scalar. That stamps cover the unit tid must not be what saves it.
  - Related keys: EdDSA hashes the public key into the challenge, and additive tweaks hashed from the parent public key are the BIP32 non-hardened and Tor v3 setting, analysed as secure for Schnorr-type signatures (Das, Erwig, Faust, Loss, Riahi, "The Exact Security of BIP32 Wallets", CCS 2021). A child that is the identity or of small order has negligible probability; strict verification rejects it anyway.
  - Linkability: anyone with A_M and the tid links A_T to M. Only T's keepers compute A_T, and they hold T's record already. Nothing new.

## 4. Purge
Readers drop purged content at once under every option below; what differs is how long ciphertext stays at keepers and who can remove entries there.

**(a), built: a bag's current writers delete at its stores, nothing else does** (§1). It is the only option where a party that loses the right loses its delete power (for old blobs too) the moment the store holds its lowering's rotation, with no window, at O(1) per removal, and stores learn nothing about structure. Its price: a purger who holds T below write cannot delete D's blobs at T's keepers itself; its purge gets there when a writer of T next syncs with that keeper, the same writer whose stamp put D's write there.

Against per-blob delete keys (the earlier design: keys up the record chain) it is not purely weaker:
- **D's own bag**: unchanged for every current right holder (every purge right needs write on D, spec/permissions.md §6, so every right holder is a writer of D). Removed parties lose all delete power.
- **Another bag T**: with per-blob keys a purge reached T's keepers directly only from a purger holding T at sync or above and the level key, or from T's admins. Under (a) it reaches them from any writer of T. Lost: direct reach for right holders on D that hold T at sync or read, not write. Gained: T's non-admin writers.
- **A malicious current writer of T** can delete any entry of T's bag at keepers (with per-blob keys: what its level keys covered; T's admins, anything). Availability only (§1).

**Cannot work, plainly:**
- Per-blob keys that stop working on a departure *at once* at a store of another bag, for a purger who does not write that bag, unless the store judges the carried thing's roles, which means learning which blobs are one thing's. Every per-blob option ((c) through (g)) has a window that lasts until a writer of each carrying bag acts. During it, a removed party that holds T's credential keeps deleting.
- "Consistent with No taking back" (claimed for (c)): No taking back is about what a party knows (spec/permissions.md). A purge right is current (spec/permissions.md §6, Holding a role), so delete power kept after removal is an act without a right: the lowered-writer hole of per-blob keys, open under (c) and (d).
- "Correct rotation, no structure at stores, O(1) per removal: pick two" is false as stated. (g) gets all three for direct deletes, but only after the window above, with lineage linkage revealed at delete time, O(blobs) when a thing leaves a lineage, and a custom zero-knowledge proof. It holds with "no window" in place of "correct rotation".

### The options
Store rules for an entry of D at T's keepers:

| | deletes at T's keepers | readers check keys |
|---|---|---|
| per-blob keys | level keys (record-chain bases) and a credential of T (sync; write for level 3), or T's admins (head delete key) | levels 1, 3 against steps up the record chain |
| (a) | T's current, covering write epoch (one signature, as a stamp) | nothing to check |
| (c) | level keys on D's own epochs at write time, and a credential of T; or T's current admins | the key belongs to the epoch the header names |
| (d) | level keys on D's own epochs (writer's claim), and a credential of T; or T's current writers | none |
| (e) | as (d), and on a departure ending a right, T's writers re-commit each affected blob to the new key | as (d) |
| (f) | blobs name D's key lineage; the store follows that lineage's current key | as (d) |
| (g) | blobs commit, unlinkably, to a lineage and a key on it; the deleter proves knowledge of the lineage's current key for the blob; T's writers post each lineage's successions | as (d) |

(c) needs a bag-level fallback (chunks, header lists and certificate blobs are framed without checked keys, and a key may be lost), so (c) without one is not an option. With T's writers as the fallback, the reader check guards nothing that (d) leaves open: a junk key only takes away its own writer's blobs' extra path. So (c) is dominated by (d) unless the fallback is T's admins.

#### Who can do what

| | current right holder on D, not a writer of T | writer of T | removed from D (still holding T's credential) | window after a departure |
|---|---|---|---|---|
| per-blob keys | deletes (holding T sync) | only `writer`-class and own (admins: all) | deletes its era's writes; the mint admin's holders also writes made after removal (any key up the chain counts) | none closes it |
| (a) | through T's writers | all | nothing | none |
| (c), (d) | deletes (holding T sync) | (c): as per-blob keys; (d): all | deletes writes listing an epoch it held: its era, plus writes by writers that had not yet received the rotation | none closes it |
| (e) | deletes once rekeyed | all | as (d) until the rekeys land at that store | until a writer of T rekeys every affected blob |
| (f) | deletes | all | nothing once the store holds the rotation | none, but the store learns structure |
| (g) | deletes | all | as (d) until a writer of T posts the succession | until a writer of T posts one O(1) entry |

#### Costs

| | per write | at rest | per removal | structure at stores |
|---|---|---|---|---|
| per-blob keys | header lists 32 B per level key; prefix 33 B per level per group; level keys in chunk links | the same, at every holder and keeper; steps (`sync.0`, ~290 B per rotation, permanent) | one rotation | purge-by class per blob (level bytes); number of key sets per commit (group count) |
| (a) | nothing | nothing | one rotation (already needed for stamps) | nothing |
| (c) | as per-blob keys, plus the epoch named per level in the header | as per-blob keys, plus the public keys of past admin and write epochs at every reader of D, permanently (late joiners must check old commits; keysets drop after `ROLE_KEEP`) | one rotation | as per-blob keys |
| (d) | as per-blob keys | as per-blob keys, minus steps | one rotation | as per-blob keys |
| (e) | as (d) | as (d) | O(blobs of D at that level) per carrying bag. Under derivation a removal from the mint admin M changes every derived thing: O(every blob of M's derived things), the cost dependence exists to avoid | each rekey batch tells the store which blobs are one thing's at one level, unless whole bags are rekeyed (O(bag)) |
| (f) | lineage id per blob | one lineage head per carried lineage per store | O(1) per lineage per store | links every blob of a lineage. To judge a rotation the store must also read the lineage's role writes: it becomes a keeper of D |
| (g) | about 32 B per level plus 64 B per group; the deleter's proof about 128 B per blob | lineage points (32 B per rotation per lineage) at every store of a carrying bag and at readers, kept while any blob may name them | O(1) per lineage per carrying bag, posted by a writer of the bag. A thing leaving a lineage (its record grant lowered, an admin grant outside the mint admin) costs O(its blobs) of rekeys, or its old blobs fall back to the bag's writers | at rest none (DDH). A delete reveals the blob's lineage (and, for voids, its thing) |

### (c): the claim, the derived key, the store
- **Claim** (a removed right holder keeps delete power only over writes made while it held the right): it holds, with one exception that matches reading. Writes made after the removal by writers that had not received the rotation still list the old epoch. Level 2 is the author's own write key, which no lowering on D rotates, so the claim holds there only because the author's power covers its own writes alone. It closes the mint admin hole (keys up the record chain counted for writes made after a removal), but not the lowered-writer hole (above).
- **A derived epoch's delete key**: level 3 is the write key, already additive (§3). Level 1 needs the admin epoch's delete key derived the same way: A_D = A_M + H(A_M, tid, salt)·B with its own nonce prefix, computed by anyone who reads M's keyset (sync on M). The scalar must never reach a holder outside M's admins: it gives a_M, hence every sibling's. A derived epoch is never boxed, and an admin grant outside the mint admin comes with a random admin rotation, so nothing new is needed there.
- **What breaks**: a reader of D outside M cannot compute A_D, so it cannot check level-1 keys. Either D's keyset publishes the derived public keys, written by a granter or rotator inside M and taken on its word by outside readers, or D's admin epoch goes random, which only an admin may do: a may-grant reader's grant to an outsider would wait on an admin (requirement 2). With no reader check, (d) has neither problem.
- **The store** needs nothing new under (c) or (d): commitments, delete signatures and T's credential, as with per-blob keys.

### (e): the window
A bag-level "per-blob keys void from head X" marker, posted by a writer of T, closes the window as soon as one writer acts (O(1), private). But it voids every thing's per-blob keys in T's bag, so direct deletes fall back to (a) for all of them until O(bag) rekeys. The departure itself cannot void anything at T's stores: it is a role write on D, which a store of T neither reads nor can tell concerns its blobs. Any ordering in which stores refuse the old key before a writer of T acts therefore needs the store to follow D's roles, which is (f). The window is zero only where the remover is itself a writer of every carrying bag.

### (g): how a shift escapes, and why the store learns nothing
Multiplicative updates do not escape. A public scalar u that moves commitments or keys is learnt by the store and anyone it tells, and a removed party holding a computes u·a. The store would also have to know which commitments to move (linking them) or move all of them (voiding other things).

An additive point shift with a proof does escape, because the store never transforms anything:
- A lineage is a chain of points L_0, L_1, … (a sharing point's admin or write epochs). A derived thing's key at point k is A = L_k + t·B, t = H(lineage id, tid, salt), fixed across the lineage's rotations, so one succession moves every derived thing at once.
- A blob carries H = h·B, C = h·A and G = h·Lid (Lid a hash-to-curve of the lineage id), h its blind. These are unlinkable across blobs under DDH.
- A writer of T posts each succession (only a party the store trusts can do it: an old key's holder could fork the chain).
- To delete, the deleter names the lineage and the point k, and proves knowledge of (h, s, t) with H = h·B, G = h·Lid, C = h·(L_k − L_n) + s·H and L_n = s·B − t·B. Only a holder of the current scalar l_n can do this.
- A toy check (prime-order subgroup, Fiat-Shamir) confirms that honest proofs verify. With the L_n relation dropped, a removed party proves with its old key by naming the current point. With the G relation dropped, a party current on another lineage forges with the removed party's old key. Each relation is needed.
- What it leaves: the window, delete-time linkage to a lineage, voids within a lineage (a thing leaving it) revealing t·B at delete time, O(blobs) for a thing leaving a lineage if its old blobs are to keep direct deletes, a lineage history kept at stores and readers, and a new proof system in the spec. Level 2 (the author's right on D ending while its key lives on) needs per-(author, thing) voids the same way.

### Spec rules
- **(a)** (built): spec/sync-store.md §6 Delete (one signature by T's current covering write key); spec/permissions.md §6's store paragraph (a purge reaches another bag's keepers through its writers); spec/sync-hostile.md §2 (a malicious current writer deletes any entry of its bag until its lowering's rotation). Purge-by, purge authors and purge requests are all judged by readers.
- **(c)**: per-blob keys return, rebased on D's own epochs. Without: delete bases, the record-chain search, steps (replaced by permanent past keys). Adds: additive admin delete keys, epoch names in headers, admin epochs in the store's head (for the admins' fallback).
- **(d)**: per-blob keys with levels, header lists, commitments, blinds and signatures. Without: Checked keys, First steps, Page links, miskeyed states, steps. Adds: additive admin delete keys; the store rule becomes levels with a credential of T, or T's write key.
- **(e)**: (d), plus re-commitment messages and their store rule.
- **(f)**: (d), plus lineage ids in prefixes, lineage heads at stores, and stores reading carried things' role writes.
- **(g)**: (d)'s rules with new commitments, the delete proof, succession entries and lineage history at stores, voids.
