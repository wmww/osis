# Holders wait with no bound for one particular node
> Summary: Broken at the root: No designated node (notes/principles.md, Shape of the design). Per-face verdicts: the key faces (left-out holder, overlooked, tip add) are built on reader boxes (any holder of an epoch re-seals and takes Stranded reports); the relay through nodes that do not re-seal is not; the deposit faces end once a full budget evicts in place of refusing; the ended link ends by its own reading; a history-less holder's beside write, a writerless thing's departures and a purge at another bag's stores wait on a role that alone may act (Tess: accept role waits as stated properties).
> Priority: normal
> Tags: tess-call, sync, keys, perm, spec

The principle: no design waits for a particular node to do something; any node may be gone for good, and a stall with no bound is a bug however rare. If it is fine for nobody to do X, nobody needs the power to do X.

Verdicts: (a) a node already present can act, by a rule change; (b) the act is not needed; (c) availability: the wait ends once any holder of the data syncs; (d) only one role may act, so the wait is on that role (Tess question 1).

## Premises checked
- A node keeping S unread sends no Stranded message and judges no roster (`core/sync/src/stranded.rs`).
- A left-out node opens A **ended** at any holder of A, stores included, by its old epoch's proof, and is served the rotations superseding that epoch (spec/sync-opens.md §6). It cannot deposit there: the head's deposit key moved (spec/sync-deposits.md §1 Who deposits).
- A certificate blob (public key records of holders) is wrapped under a sync roles secret (spec/crypto.md §4 Who wraps under what), so a store can log one.
- Stores serve their deposited entries to readers (spec/sync-streams.md §4 Fill order), and readers apply deposited commits (spec/sync-deposits.md §1): reading needs no promotion.

## Faces

| Face | Rule today | Verdict | Proposal |
|---|---|---|---|
| **Left-out holder** M of A (issues/left-out-holder-waits-for-a-writer.md) | any holder of A's epoch re-seals M with reader boxes (spec/keys.md §4 Reader boxes, §14), and a Stranded message goes to every peer proving read or above, any of which takes it (spec/sync-status.md §4) | (a), then (c) | **Built** (`rotation::readers`, `rotation::reseals`, `Engine::resealer_of`). Left: a receiver that will not re-seal M (a store, a sync holder) logging the holder keys under A as a deposited certificate copy, so the report reaches A's readers that never meet M's node (Next) |
| **Overlooked** holder (spec/keys.md §14 Overlooked) | re-sealed by any holder of e holding the grant | (a) | **Built** by the same re-seal trigger; no test of its own |
| **Tip add** (spec/keys.md §13) | by any holder of read holding the dropped epoch, as reader boxes | (a) | **Built**; no test of its own, unmodelled |
| **Writerless thing M**: a departure from M no remaining node may cover (self-removal, last writer gone) | M is left out of everything above until M rotates | (d) | Boxing M's stale keyset reaches the departed party, and a reader rotation would let a hostile reader drop carried lowerings (spec/keys.md §5). Users see: a group whose every writer is gone loses what it holds once a member leaves; an admin of a thing above grants the members directly |
| **Junk-deposited section** (spec/sync-deposits.md Junk sections) | the genuine variant stays deposited; the writer that cannot open it clears it past `DEPOSITS_WAITING` | (c), given the eviction below | Stores serve the genuine deposit and readers of the section open it; it leaves a store only by budget eviction, and any holder re-offers it (spec/sync-judgement.md §4 Giving a body). The writer-only clearing goes |
| **Filled deposit budget** (spec/sync-deposits.md Deposit budget) | a full budget refuses (5) until a writer promotes or clears | (a) | A full budget evicts a held deposit (local policy) in place of refusing; an evicted deposit is no longer shown, so its holders re-offer it. A flood then delays deposits only while it lasts (rate and peer budgets bound it); none waits on a writer. Replaces "Clearing deposits" and its must-not-hold mark |
| **Beside write** for a holder granted without history (spec/keys.md §17) | reaches the holder only as a writer's snapshot | (d) | A reader cannot help: the write's own commit reveals its header (other things' tids) and replaced content, and a reader cannot write a snapshot (state is trusted on its writer's signature). Only per-part signatures would let a reader pass verifiable state; not worth it. Property: a write concurrent with the grant reaches the holder once a writer holding it syncs (its author is one) |
| **Purge at another bag T's stores** (issues/purge-not-prompt-at-carrying-bags.md) | deletes at T's stores need T's current write key | (d) | Every alternative (notes/write-authority.md §4, (c) to (g)) also waits on a writer of T: to end a removed party's delete power. The choice is which wait (Tess question 2) |
| **Ended link** every source refuses (issues/ended-holder-untold.md, A link every source refuses) | the role-history end applies only before the join | (b) | The redeemer opens K ended by the epoch L's claim gave it and is served the rotation ending L. A join no source took before that rotation can never be logged (L's deposit key is gone), so the redeemer ends the link then too: it drops the join and the link's peers. No other node needed |

## Reader boxing
Modelled in TLA rotation Depth0 (core/test/tla/rotation/README.md, `D0_relay*`, `D0_hostile*`), built as spec/keys.md §4 Reader boxes:
- Reader boxes live in `secrets.0`'s own `readers` map, fresh puts by any holder of the epoch's role, so who wrote a box is read from where it is, never from its commit's author.
- A reader re-seals by Seal whole, left-out records included (`D0_relay_out`), and writes no left-out record and no history box.
- Limit 1 (its holder holds its role, with key access, as its commit leaves the grant; its commit not before its epoch's rotation commit), limit 2 (no box at its key in `boxes`) and limit 3 (its holder not left out at a current keyset of its own: `D0_hostile_out`; `rotation::tests_left_out`) are counting rules read with the state (`rotation::readers::counted`), not validity: they read the timeline and the epoch's rotation commit, which a `secrets.0` verdict, judged from its delta alone, cannot. A box that does not count still opens for its holder, as an invalid one does. Key access in limit 1 is beyond the model: a hostile reader's box to a keyless holder would be a taint.
- Tests: `rotation::tests_readers` (each limit off fails its own test; the randomized re-seal with the writer gone).
- A junk reader box alone at a key holds back no re-seal by a node that may rotate (its trigger reads `boxes` alone) and no asked one (the ask is answered unless `boxes` holds Seal's box); it holds back other readers' unasked re-seals until the holder asks.
- Gaps: a reader box whose commit is forgotten (its dots carried by a compaction snapshot alone) counts for nothing, so its holder is re-sealed again, once per compaction while no writer fills `boxes`.

## Not a problem
- A wait that ends once any node holding the data syncs with the waiter: availability, which the threat model leaves to holders.
- Nothing to wait for: data gone at every node alike.
- A hostile admin withholding (inside the threat model).

## Questions for Tess
1. **Role waits.** Some acts need a role's authority and no lower role can do them safely: covering a departure (rotating M), a writer's snapshot, a stamp, a delete at a bag's stores. Where every holder of that role is gone for good, nothing else may act, but nothing new is written under that role either: the thing is frozen. Recommendation: restate the principle as "no wait on a particular node; a wait on a role is allowed only where the act needs that role, stated as a property ('once a writer of the thing syncs'); a wait on a role where a lower one could act safely is a bug". This settles the writerless thing, the beside write, and (with question 2) the purge, and makes spec/overview.md Convergence's "once a writer has synced" clause the rule rather than an exception.
2. **Purge at carrying bags.** Under the built rule a purge of D reaches another bag T's stores once a writer of T syncs with them; until then a party holding T's sync and an old read secret of D (including one given D's history after the purge) can fetch the purged ciphertext there. Per-blob delete keys let D's purger delete there directly, but leave a removed party able to delete until a writer of T acts, and cost a header list per write (or a new proof system, (g)). Recommendation: keep the built rule and weaken spec/crypto.md's "Deleted stays deleted" to "at every node following the thing, and at another bag's stores once a writer of that bag syncs".

## Next
- Tess: the widened box writing (spec/keys.md §4 Reader boxes, §12, §13 Tip add, §14 Re-seal; spec/sync-status.md §4) stands as built; the relay below is the rest of the proposal.
- The relay: a Stranded receiver that will not re-seal the holder (a store, a sync holder) logs the holder keys under A as a deposited certificate copy, within the deposit budget.
- Tip add and overlooked holder by readers: built, want a focused test each and the tip add a model.
- Deposit eviction (a full budget evicts in place of refusing) and the writer-only clearing's removal; the held-model and sync models check no liveness yet (a deposit some holder keeps reaches every reader once floods stop).
- The ended link's own end (verdict (b)) is unbuilt and unmodelled.
