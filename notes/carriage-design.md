# Carriage: design reasons
> Summary: Why carriage is shaped as it is: an address per thing among readers, a bag per kept thing toward keepers, opens per sharing point, finding by a held-set log, holder stubs; the measured finding costs and what is open (what of the build is open: notes/dependence-proposal.md Build order). The rules are spec/sync.md, spec/sync-set.md §2, spec/sync-opens.md §4-§5.

Inputs: notes/dependence-proposal.md (Four root causes, Carriage), notes/thing-cost.md (costs). Models: held-model `addresses` and `reconcile` (core/test/held-model/README.md).

## Why each part
- **Opens per sharing point** (spec/sync-opens.md §4): every holder of X reaches the first sharing point up X's record chain, so one open covers X for all of them and an unshared thing costs no open. Model held-model `addresses`: split units, a grant one reader missed then removed, a holder chain nobody was told of, 300 random histories told and untold agree with the oracle. Controls, of 600 histories: opens per key-minted thing fail 3, no wanted things 555, no stubs of reached things 3; no holder stubs fails the holder chain alone. Coverage by the record chain alone gives what coverage through holders gives (spec/sync-opens.md §4, Why sharing points suffice), so it is no control.
- **A rotation re-shows one credential per sharing point deriving from it, per peer**: a removal from M deriving k shared things' epochs re-shows k credentials. The size of the change in secrets, not O(1).
- **Holders on rosters followed as stubs** (spec/sync-set.md §2 Stubs): carrying R's grant to U under U's unit does not work (the granter need not read U); that would make the granter a carrier of U's data. Model `holder_stubs`.
- **Coverage lowered still covers in the stub class** (spec/sync-opens.md §4 Covers): a reader behind on a lowering of P's role on X names X within P as covered; only a side judging P covers X in the stub class by the grant once given names it back, so whoever holds the lowering (a stub-only author, a reader of X) serves it there, and a peer naming X on its word alone learns nothing. Cost: P's peers keep being served X's role entries after X left P (issues/roster-shown-past-promise.md). Model `lowered_stubs`.
- **Keepers learn no structure**: a keeper keeps one kept unit per thing it keeps; it names kept units only within opens, and readers name read thing units only within opens at read. One leak remains: blobs shared across kept units (issues/keeper-learns-past-promise.md).
- **A claim key opens at sync only**, costing one more round trip at first contact for a holder that takes its read secret through the claim: it shares the read thing unit only after a second Hit by its new read proof (a rise to read). A claim key cannot open at read: nodes holding the holder's sync secret derive it too, so they would be shown read thing units.

## Finding: measured
held-model `reconcile`: a server holding n things under one credential, a peer holding p of them, 20 changes a side, then a reconnect.

| n | p | first contact | reconnect, smaller side lists | reconnect, held-set log | reconnect, range-based |
|---|---|---|---|---|---|
| 10^3..10^6 | 100 | 1.7 KB | 1.7 KB | 0.7 KB | 2.1 KB |
| 10^4..10^6 | 1000 | 16 KB | 16 KB | 0.7 KB | 18 KB |
| 10^6 | 5×10^5 | 8 MB | 8 MB | 0.7 KB | 11 MB |

Range-based reconciliation saves nothing between a server and a partial peer (they differ for good); it helps only near-identical replicas meeting without a record, the spec's open requirement (spec/sync-opens.md §4 Finding units, Near-identical sets).

## Open
- **Near-identical sets at first contact**: requirement stated, mechanism not designed (RIBLT or negentropy within an open).
- **Holder stub bound**: worst case O(holders on a roster) per reader (a thing granted to 10^4 accounts one by one), repeated up every holder (issues/keeper-learns-past-promise.md, which is also a privacy leak). Candidate: follow a roster's holders only while one could give a higher role than the node holds. Not modelled.
- **Carriage with keys**: core/test/tla/depcarry (notes/dependence-proposal.md, Carriage). A boxed role's head moves only by the thing's own rotations, at every node: its derived epoch counts only as frozen, which the mint admin's rotations never move (spec/crypto.md §4 Derived epochs). Past derived epochs for a new holder and sync-level claim keys are required there (`E_hist`, `E_syncclaim`).
