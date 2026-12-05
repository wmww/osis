# Carriage under the epoch direction
> Summary: Carriage design (spec written; the walk per thing, units by address, opens per sharing point and kept units at readers built, the held-set log, wanted things and holder stubs' claim keys not: notes/dependence-proposal.md Build order 3): an address per thing among readers, a bag per kept thing toward keepers, opens per sharing point, finding by a held-set log. The rules are spec/sync.md, spec/sync-set.md §2, spec/sync-opens.md §4-§5; this note keeps why, the measured costs, what is open, what branch `cleat-addresses` says, and the build order.

Inputs: notes/dependence-proposal.md (cause 1, Tess's answers), notes/thing-sync-study.md (costs), branch `cleat-addresses`. Models: held-model `addresses` (`Rule::CRED`) and `reconcile` (core/test/held-model/README.md).

## Why each part
- **Opens per sharing point** (spec/sync-opens.md §4): every holder of X reaches the first sharing point up X's record chain, so one open covers X for all of them and an unshared thing costs no open. Model `Rule::CRED`: split units, a grant one reader missed then removed, a holder chain nobody was told of, 300 random histories told and untold agree with the oracle. Controls, of 600 histories: opens per key-minted thing fail 4, no wanted things 547, no holder stubs 8, coverage by record chain alone 4.
- **A rotation re-shows one credential per sharing point deriving from it, per peer**: a removal from M deriving k shared things' epochs re-shows k credentials. The size of the change in secrets, not O(1).
- **Holders on rosters followed as stubs** (spec/sync-set.md §2 Stubs): carrying R's grant to U under U's unit does not work (the granter need not read U); that is a bridge again. Model `holder_stubs`.
- **Keepers learn no structure**: a keeper keeps one kept unit per thing it keeps; it names kept units only within opens, and readers name read thing units only within opens at read.
- **A claim key opens at sync only**, costing one more round trip at first contact for a holder that takes its read secret through the claim: it shares the read thing unit only after a second Hit by its new read proof (a rise to read). A claim key cannot open at read: nodes holding the holder's sync secret derive it too, so they would be shown read thing units.

## Finding: measured
held-model `reconcile`: a server holding n things under one credential, a peer holding p of them, 20 changes a side, then a reconnect.

| n | p | first contact | reconnect, smaller side lists (branch) | reconnect, held-set log | reconnect, range-based |
|---|---|---|---|---|---|
| 10^3..10^6 | 100 | 1.7 KB | 1.7 KB | 0.7 KB | 2.1 KB |
| 10^4..10^6 | 1000 | 16 KB | 16 KB | 0.7 KB | 18 KB |
| 10^6 | 5×10^5 | 8 MB | 8 MB | 0.7 KB | 11 MB |

Range-based reconciliation saves nothing between a server and a partial peer (they differ for good); it helps only near-identical replicas meeting without a record, the spec's open requirement (spec/sync-opens.md §4 Finding units, Near-identical sets).

## Open
- **Near-identical sets at first contact**: requirement stated, mechanism not designed (RIBLT or negentropy within an open).
- **Holder stub bound**: worst case O(holders on a roster) per reader (a thing granted to 10^4 accounts one by one). Candidate: follow a roster's holders only while one could give a higher role than the node holds. Not modelled.
- **Carriage with keys**: core/test/tla/depcarry (notes/dependence-proposal.md, Carriage). Holders of a thing alone learn its head moved from boxes naming the mint admin's epoch, taken before any commit under it (spec/crypto.md §4 Re-box). Past derived epochs for a new holder and sync-level claim keys are required there (`E_hist`, `E_syncclaim`).

## Branch `cleat-addresses`
139 of 657 osis-sync failures, sampled by panic message, a few traced:

| class | tests | cause |
|---|---|---|
| keeper never fed (`keeps S unread`: None or Stub), so stores, deletes, deposits, retention, pieces fail after it | ~60 | a sync-only grantee never takes the sync secret or never gets a kept unit founded; not traced |
| reading through holders, past derived content | ~20 | holder stubs; past epochs |
| storms (fetch and delete loops) | 11 | not traced |
| obsolete premises (units carrying records or chains, main's reference walk, a strong to an unshared thing now wanted) | ~12 | tests to rewrite or delete |
| work grows with held state | ~9 | finding by listing; per-thing derivation per commit |
| a removed reader still served (`opens::a_removal_*`, `an_until_passing_*`) | ~5 | ending per open and per member; security, not traced |
| other | ~20 | mixed |

Reusable as reference: the per-thing walk (`sync::units::Closure`, `class_of`), `osis_blob::Unit` keying, thing units without stamps or copies, wanted things in the sync set, O(k) commit cost (`may_log` per section, read's wait per (unit, body)), the header pass once per commit.

## Build order
Restart from main once keys and heads are in the engine: the walk and thing units with wanted things; opens per sharing point with the held-set log; holder stubs; kept units with stamps by current writers. Code citing the old rules is marked `interim (notes/dependence-proposal.md Build order)`.
