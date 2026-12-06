# The dependence proposal's parts together (TLA+)
> Summary: TLC model joining epoch derivation, store heads and explicit actors (notes/dependence-proposal.md): read and write epochs derived or random, the keyed mint admin, re-boxes, additive derived write keys never boxed outside the mint admin (a write grant outside it comes with a random write rotation), a store taking stamps only under a current write epoch covering every departure it holds, departures from D, from M and of M, concurrent with grants and rotations. Safety (`NoLeak`, `NoMLeak`, `NoStale`), no designated node (`Live`, `NoStuck`), probes and negative controls.

`DepJoint.tla`. D minted with M; roles read and write (writers hold read). m1 admin of M (admin of D through the record grant, M's only rotator), y writer of M (removable from M by m1), h direct reader of D (m1 may grant it admin), x direct reader of D (m1 or admin h may grant it write and remove it; it may leave by itself), admin h may lower the record grant to `LowerTo`. Every party is an actor (KEM keys). Nodes m1, h and the store s, which keeps D's bag and reads M's role entries. Delivery is causal; h's view is tracked only once it is granted admin; m1 alone re-boxes; writes are only those made knowing a departure. Crypto as access over every box ever written: a party derives every salt at every epoch of M it holds, and holding a derived write epoch's scalar gives M's write scalar at that epoch, so every salt's (additive derivation). Departed parties' stamps are judged by the store's view; deletes are checked by the same rule, so `NoStale` covers them. Junk keys, forgeries and the head's convergence are core/test/tla/heads's; floors, sync, admin epochs and forks of M are not modelled.

How a node outside M (h, the store) judges derived epochs: `Named` (today's spec: at the greatest epoch of M a box of D names, moved by re-boxes; with `StaleByKeys` FALSE a departure from M is none of D's there), `Share` with `StaleByKeys` and `Blocks` (the outside rules, notes/epoch-derivation.md: only published epochs, never moved by M, stale once a departure from M is known; no re-box; rotations of a shared role random; m1 encrypts under a derived epoch only where every holder outside M has it), or neither (the original instances: outside nodes follow M's epochs). `ProbeHRand`: h writes knowing y's removal under a random epoch it made.

Constants: bounds `MaxM`, `MaxD` (commits, the initial ones included), `MaxW`, `MaxRot` (plain rotations); `LowerTo`; `Acts` (which departures and grants happen); controls `NoRecon` (write grants box the current write epoch, derived included; derived write and re-boxes with writers outside M), `StoreNoCover` (stamps under any current write epoch), `NoKeyedM` (grants do not key M).

Properties: `NoLeak` (content written knowing a departure from read is never opened by the departed party), `NoMLeak` (no holder outside M holds M's write scalar), `NoStale` (no party gone from write in the store's view holds a write secret the store takes), `Live` (whoever may remove x or grant write outside M can make every rotation that needs, keying M first), `NoStuck` (every writer has an epoch of each role or may make a rotation giving one). Probes `Probe*` must fail.

## Run
`../run.sh depjoint`; by hand, from this directory:
```
java -XX:+UseParallelGC -cp ~/.cache/tla/tla2tools.jar tlc2.TLC -workers 8 -metadir ../../../../target/tlc-states -config J_dep4.cfg DepJoint
```

## Instances
Times at one worker on a loaded box.

| cfg | instance | result | distinct states | time |
|---|---|---|---|---|
| `J_dep` | grants (h admin, x write), x removed by m1 or h or leaving by itself, one plain rotation; MaxD 3 | pass | 89,718 | 1.5 min |
| `J_dep4` | by hand: as `J_dep`, MaxD 4 | pass | 1,261,938 | 26 min |
| `J_m` | h granted admin, y removed from M, plain rotations of M, re-boxes, one plain rotation of D; MaxM 3 | pass | 79,472 | 1.5 min |
| `J_m4` | by hand: as `J_m`, MaxM 4 | pass | 2,246,617 | 55 min |
| `J_low1` | grants, removal of x, h lowers the record grant to read | pass | 40,362 | 1 min |
| `J_low0` | ... to nothing | pass | 44,742 | 30 s |
| `P_knowing`, `P_kem`, `P_remy` | probes: a write knowing a departure; h seals a random epoch to M by its KEM key; after y leaves M the store takes h's new random write epoch | fail (expected) | | |
| `E_recon` | write grants box the derived write epoch | fails `NoMLeak` | 21 | 1 s |
| `E_reconstale` | ... and x, removed, derives the removal's derived write epoch from M's scalar | fails `NoStale` | 4,674 | 2 s |
| `E_nocover` | the store takes stamps under any current write epoch: h grants x write concurrently with m1 removing x | fails `NoStale` | 23,936 | 1 min |
| `E_f1` | today's spec (`Named`): h, knowing y left M, writes under the derived read epoch its boxes name | fails `NoLeak` | 5,820 | 1 s |
| `C_f1` | outside rules: granth, remy, mrot | pass | 2,212 | 5 s |
| `C_dep`, `C_low1`, `C_low0` | outside rules, as `J_dep`, `J_low1`, `J_low0` | pass | 12,406; 4,554; 4,999 | under 1 min |
| `P_hrand` | probe under the outside rules: h rotates and writes knowing y's removal | fails (expected) | | |
| `E_f1stale` | outside rules, but a published epoch outside M is not stale by M's keyset | fails `NoStale` (the store takes y's stamps; `NoLeak` fails too) | 38 | 1 s |
| `E_unkeyed` | grants do not key M: admin h cannot remove x (its random read rotation cannot reach M) | fails `Live` | 45 | 1 s |
