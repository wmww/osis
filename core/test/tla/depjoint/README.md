# The dependence proposal's parts together (TLA+)
> Summary: TLC model joining epoch derivation, store heads and explicit actors (notes/dependence-proposal.md): read and write roles derived or boxed (notes/epoch-derivation.md: boxed once held outside the mint admin, by the role history, sticky; a boxed role's derived epochs only as frozen, never moved by the mint admin, stale by its keyset; rotations random), additive derived write keys never boxed outside the mint admin (a write grant outside it comes with a random write rotation), a store taking stamps only under a current write epoch covering every departure it holds, departures from D, from M and of M, concurrent with grants and rotations. Safety (`NoLeak`, `NoMLeak`, `NoStale`), no designated node (`Live`, `NoStuck`), probes and negative controls.

`DepJoint.tla`. D minted with M; roles read and write (writers hold read). m1 admin of M (admin of D through the record grant, M's only rotator), y writer of M (removable from M by m1), h direct reader of D (m1 may grant it admin), x direct reader of D (m1 or admin h may grant it write and remove it; it may leave by itself), admin h may lower the record grant to `LowerTo`. Every party is an actor (KEM keys, M's included). Nodes m1, h and the store s, which keeps D's bag and reads M's role entries. Delivery is causal; h's view is tracked only once it is granted admin; writes are only those made knowing a departure. Crypto as access over every box ever written: a party derives every salt at every epoch of M it holds, and holding a derived write epoch's scalar gives M's write scalar at that epoch, so every salt's (additive derivation). Departed parties' stamps are judged by the store's view; deletes are checked by the same rule, so `NoStale` covers them. Junk keys, forgeries and the head's convergence are core/test/tla/heads's; floors, sync, admin epochs and forks of M are not modelled.

`Boxed` (the design): read is boxed from genesis (h and x hold it); write is boxed at a node once it holds a grant of write outside M (to h or x) or the lowering, and stays so. A boxed role's derived epochs are current only as frozen (boxed to a holder outside M), at every node, m1 included; its rotations are random; a write grant outside M rotates write random. A derived write role's epoch moves with M at every node, the store included (it computes the write key from M's keyset), and it never rotates. `Named` (the re-box design, a control): outside M, derived epochs at the greatest epoch of M a box of D names, moved by m1's re-boxes. `StaleByKeys`: outside M a frozen epoch is a box to M at its epoch of M, blocked once a departure from M is known. `ProbeHRand`: h writes knowing y's removal under a random epoch it made.

Constants: bounds `MaxM`, `MaxD` (commits, the initial ones included), `MaxW`, `MaxRot` (plain rotations); `LowerTo`; `Acts` (which departures and grants happen); controls `NoRecon` (write grants box the current write epoch, derived included; a boxed write role rotates derived; re-boxes of derived write), `StoreNoCover` (stamps under any current write epoch).

Properties: `NoLeak` (content written knowing a departure from read is never opened by the departed party), `NoMLeak` (no holder outside M holds M's write scalar), `NoStale` (no party gone from write in the store's view holds a write secret the store takes), `Live` (whoever may remove x or grant write outside M can make every rotation that needs), `NoStuck` (every writer has an epoch of each role or may make a rotation giving one). Probes `Probe*` must fail.

Not modelled: freezing a derived read role by a grant (read is boxed from genesis here), a freeze concurrent with a rotation of M by another node through M, sync. Stickiness has no control here: with write boxed only while a holder outside M holds it (not sticky), every instance still passes (`J_dep` without `granth`); it is the rule that lets every node judge the state from the history it holds.

## Run
`../run.sh depjoint`; by hand, from this directory:
```
java -XX:+UseParallelGC -cp ~/.cache/tla/tla2tools.jar tlc2.TLC -workers 8 -metadir ../../../../target/tlc-states -config J_dep4.cfg DepJoint
```

## Instances
Times at one worker on a loaded box.

| cfg | instance | result | distinct states | time |
|---|---|---|---|---|
| `J_dep` | grants (h admin, x write), x removed by m1 or h or leaving by itself, one plain rotation; MaxD 3 | pass | 3,200 | 7 s |
| `J_m` | h granted admin, y removed from M, plain rotations of M, one plain rotation of D; MaxM 3 (finding 1: h rotates random) | pass | 4,674 | 5 s |
| `J_low1` | grants, removal of x, h lowers the record grant to read | pass | 2,344 | 2 s |
| `J_low0` | ... to nothing | pass | 2,674 | 2 s |
| `J_dep4`, `J_m4` | by hand: as `J_dep` with MaxD 4, as `J_m` with MaxM 4 | pass | 52,796; 20,552 | 4 s; 2 s (8 workers) |
| `P_knowing`, `P_kem`, `P_remy`, `P_hrand` | probes: a write knowing a departure; h seals a random epoch to M by its KEM key; after y leaves M the store takes h's new random write epoch; h rotates and writes knowing y's removal | fail (expected) | | |
| `E_recon` | write grants box the derived write epoch | fails `NoMLeak` | 3 | 1 s |
| `E_reconstale` | ... and boxed write rotates derived: x, removed, derives the removal's write epoch from M's scalar | fails `NoStale` | 786 | 1 s |
| `E_nocover` | the store takes stamps under any current write epoch: h grants x write concurrently with m1 removing x | fails `NoStale` | 1,108 | 2 s |
| `E_f1` | the re-box design (`Named`): h, knowing y left M, writes under the derived read epoch its boxes name | fails `NoLeak` | 551 | 1 s |
| `E_f1stale` | `Boxed` without `StaleByKeys`: h writes under the frozen read epoch knowing y left M | fails `NoLeak` | 124 | 1 s |
