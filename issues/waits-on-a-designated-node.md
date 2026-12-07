# Holders wait with no bound for one particular node
> Summary: Broken at the root: No designated node (notes/principles.md, Shape of the design). Per-face verdicts: the key faces (left-out holder, overlooked, tip add) end once readers may box a current holder and any holder relays a Stranded report; the deposit faces end once a full budget evicts in place of refusing; the ended link ends by its own reading; a history-less holder's beside write, a writerless thing's departures and a purge at another bag's stores wait on a role that alone may act (Tess: accept role waits as stated properties).
> Priority: normal
> Tags: tess-call, sync, keys, perm, spec

The principle: no design waits for a particular node to do something; any node may be gone for good, and a stall with no bound is a bug however rare. If it is fine for nobody to do X, nobody needs the power to do X.

Verdicts: (a) a node already present can act, by a rule change; (b) the act is not needed; (c) availability: the wait ends once any holder of the data syncs; (d) only one role may act, so the wait is on that role (Tess question 1).

## Premises checked
- Boxes need write (code: `core/engine/src/apply/validity.rs:776`, a `secrets.0` delta needs write unless it puts history boxes only; spec/keys.md §4 Validity of key writes). Readers already box: history adds (spec/keys.md §13), and may-grant readers box their grantees (spec/permissions.md §2.3 The may-grant exemption).
- Re-seal is gated on `may_rotate` (`core/engine/src/rotation/mod.rs:917`).
- A Stranded message goes only to peers proving write or above (`core/sync/src/stranded.rs:7`, `:232` `Engine::writer_of`); a node keeping S unread sends none and judges no roster (`stranded.rs:14`).
- A left-out node opens A **ended** at any holder of A, stores included, by its old epoch's proof, and is served the rotations superseding that epoch (spec/sync-opens.md §6). It cannot deposit there: the head's deposit key moved (spec/sync-deposits.md §1 Who deposits).
- A certificate blob (public key records of holders) is wrapped under a sync roles secret (spec/crypto.md §4 Who wraps under what), so a store can log one.
- Stores serve their deposited entries to readers (spec/sync-streams.md §4 Fill order), and readers apply deposited commits (spec/sync-deposits.md §1): reading needs no promotion.

## Faces

| Face | Rule today | Verdict | Proposal |
|---|---|---|---|
| **Left-out holder** M of A (issues/left-out-holder-waits-for-a-writer.md) | M's keyset reaches A's writers only from M's readers logging it under A (they cannot: no current epoch) or a Stranded message on meeting a writer; only a node that may rotate re-seals | (a), then (c) | **Relay**: a Stranded message goes to every peer A is open with, whole or ended; a receiver holding A's head that will not re-seal M itself logs the holder keys under A as a deposited certificate copy (stores included, within the deposit budget). **Reader boxing**: a box put to a current holder at an epoch the author holds needs the role its key names, within the limits of Reader boxing below, so any reader of A re-seals M. The wait then ends once M's node meets any holder of A's head and a reader of A syncs with that holder |
| **Overlooked** holder (spec/keys.md §14 Overlooked) | re-sealed only by a node that may rotate holding e's secret | (a) | Reader boxing: any holder of e re-seals |
| **Tip add** (spec/keys.md §13: a dropped epoch whose every holder only reads waits on a rotator) | only a node that may rotate read boxes dropped epochs | (a) | Reader boxing: a tip add by any holder of the epoch |
| **Writerless thing M**: a departure from M no remaining node may cover (self-removal, last writer gone) | M is left out of everything above until M rotates | (d) | Boxing M's stale keyset reaches the departed party, and a reader rotation would let a hostile reader drop carried lowerings (spec/keys.md §5). Users see: a group whose every writer is gone loses what it holds once a member leaves; an admin of a thing above grants the members directly |
| **Junk-deposited section** (spec/sync-deposits.md Junk sections) | the genuine variant stays deposited; the writer that cannot open it clears it past `DEPOSITS_WAITING` | (c), given the eviction below | Stores serve the genuine deposit and readers of the section open it; it leaves a store only by budget eviction, and any holder re-offers it (spec/sync-judgement.md §4 Giving a body). The writer-only clearing goes |
| **Filled deposit budget** (spec/sync-deposits.md Deposit budget) | a full budget refuses (5) until a writer promotes or clears | (a) | A full budget evicts a held deposit (local policy) in place of refusing; an evicted deposit is no longer shown, so its holders re-offer it. A flood then delays deposits only while it lasts (rate and peer budgets bound it); none waits on a writer. Replaces "Clearing deposits" and its must-not-hold mark |
| **Beside write** for a holder granted without history (spec/keys.md §17) | reaches the holder only as a writer's snapshot | (d) | A reader cannot help: the write's own commit reveals its header (other things' tids) and replaced content, and a reader cannot write a snapshot (state is trusted on its writer's signature). Only per-part signatures would let a reader pass verifiable state; not worth it. Property: a write concurrent with the grant reaches the holder once a writer holding it syncs (its author is one) |
| **Purge at another bag T's stores** (issues/purge-not-prompt-at-carrying-bags.md) | deletes at T's stores need T's current write key | (d) | Every alternative (notes/write-authority.md §4, (c) to (g)) also waits on a writer of T: to end a removed party's delete power. The choice is which wait (Tess question 2) |
| **Ended link** every source refuses (issues/ended-holder-untold.md, A link every source refuses) | the role-history end applies only before the join | (b) | The redeemer opens K ended by the epoch L's claim gave it and is served the rotation ending L. A join no source took before that rotation can never be logged (L's deposit key is gone), so the redeemer ends the link then too: it drops the join and the link's peers. No other node needed |

## Reader boxing
Modelled in TLA rotation Depth0 (core/test/tla/rotation/README.md, `D0_relay*`, `D0_hostile*`; premises above checked in code):
- The relay and reader re-seal end the left-out wait with the thing's one writer gone at any point (`D0_relay_live`); without either it fails.
- A reader re-seals by Seal whole, left-out records included: without them a reader not knowing a removal re-seals at the holder's keyset made before it (`D0_relay_out` fails `NoLeakOrder`). A reader writes no left-out record (records need write).
- A hostile reader holds the epoch, so its boxes leak nothing it could not hand out itself. What it could add is forced rotations: a box departure (boxing a non-holder or a removed party) or a stale box beside a good one. Two limits stop both (`D0_hostile`; each off fails):
  1. A reader's box is valid only to a current holder of the role at its point, and its point follows its epoch's rotation commit: a party that epoch names removed fails, and backdating does not escape.
  2. A reader's box counts only at a key no box by a node that may rotate fills. Several reader boxes at one key stay live and each is tried (as history entries), so a junk box at a left-out key denies nothing.
  - So a reader's boxes force at most one rotation per empty key, and only honest rotations and grants leave keys empty.
- Cost: limit 1 makes a `secrets.0` part's verdict read the recipient's role and the epoch's rotation commit at its point (today judged from the delta alone, `secrets_role` in `core/engine/src/apply/validity.rs`); limit 2 is a new reading of the box map (each live entry's author role).
- Not modelled: the tip add (Depth0 has no dropped epochs), the overlooked holder (the same re-seal, triggered by a grant), the deposit verdicts, the ended link.

## Not a problem
- A wait that ends once any node holding the data syncs with the waiter: availability, which the threat model leaves to holders.
- Nothing to wait for: data gone at every node alike.
- A hostile admin withholding (inside the threat model).

## Questions for Tess
1. **Role waits.** Some acts need a role's authority and no lower role can do them safely: covering a departure (rotating M), a writer's snapshot, a stamp, a delete at a bag's stores. Where every holder of that role is gone for good, nothing else may act, but nothing new is written under that role either: the thing is frozen. Recommendation: restate the principle as "no wait on a particular node; a wait on a role is allowed only where the act needs that role, stated as a property ('once a writer of the thing syncs'); a wait on a role where a lower one could act safely is a bug". This settles the writerless thing, the beside write, and (with question 2) the purge, and makes spec/overview.md Convergence's "once a writer has synced" clause the rule rather than an exception.
2. **Purge at carrying bags.** Under the built rule a purge of D reaches another bag T's stores once a writer of T syncs with them; until then a party holding T's sync and an old read secret of D (including one given D's history after the purge) can fetch the purged ciphertext there. Per-blob delete keys let D's purger delete there directly, but leave a removed party able to delete until a writer of T acts, and cost a header list per write (or a new proof system, (g)). Recommendation: keep the built rule and weaken spec/crypto.md's "Deleted stays deleted" to "at every node following the thing, and at another bag's stores once a writer of that bag syncs".

## Next
- Tess: the rule above widens who writes boxes (spec/keys.md §4 Validity of key writes, §12, §14 Re-seal, §13 Tip add; spec/sync-status.md §4 Stranded to any open peer, the receiver logging a deposited certificate copy).
- Build, not small: reader box validity and the box map reading (engine), the re-seal gate (`may_rotate`, `core/engine/src/rotation/mod.rs` `reseal_scan`) widened to a holder of the epoch, the tip add by readers, Stranded to every peer the unit is open with (`core/sync/src/stranded.rs` `report`) and the deposited copy.
- Held-model and the sync models check no liveness property yet; the deposit eviction wants one (a deposit some holder keeps reaches every reader once floods stop). The ended link's own end (verdict (b)) is unmodelled.
