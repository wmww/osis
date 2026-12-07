# Epoch-level derivation (TLA+)
> Summary: TLC model of the rejected design of epoch-level derivation (notes/epoch-derivation.md: there a derived role has no holder outside M, so never rotates): holders outside M while derived, a thing D's epochs derived from its mint admin M's epoch plus a fresh salt, or random; departures from D, from M and of M (the record grant lowered), concurrent salt rotations, an ignorant fork of M, re-boxes, any delivery order. Safety (`NoLeak`), no designated node (`NoStuck`, `ReachM`), probes and negative controls.

`EpochDerive.tla`; the design, rules and verdict are in notes/epoch-derivation.md, which this model checks. One role (read); m1, m2 admins of M, y a reader of M, h a direct admin of D, x a direct reader of D. Crypto as access over every box ever written; a party derives every salt from every epoch of M it holds; history boxes are keyed by one epoch. A commit is known only with the departures it names (Met). Re-boxes are made by m1 and m2 only (to bound the search). Constants: bounds `MaxM`, `MaxD` (commits, the initial ones included), `MaxW`; controls `IntCounter`, `NoBump`, `DeriveAfterLower`, `NoMCover`, `DeriveOnly`, `KeyedM = FALSE`; options `SelfLeave`, `Lowering`.

Properties: `NoLeak` (content written knowing a departure is never opened by the departed party), `NoStuck` (an entitled writer has an epoch to write under or may make a rotation giving one), `ReachM` (a random epoch made while the record grant stands seals M). Probes `Probe*` must fail.

## Run
`../run.sh derive`; by hand, from this directory:
```
java -XX:+UseParallelGC -cp ~/.cache/tla/tla2tools.jar tlc2.TLC -workers 8 -metadir ../../../../target/tlc-states -config S_dep.cfg EpochDerive
```

## Instances
Times at 8 workers unless noted.

| cfg | instance | result | distinct states | time |
|---|---|---|---|---|
| `S_dep` | no rotation of M; x removed (by h, m1 or m2) or leaving by itself; concurrent salt and random rotations | pass | 275,105 | 9 s |
| `S_lower` | no rotation of M; h lowers the record grant | pass | 16,518 | 10 s |
| `S_m` | by hand: no rotation of D; y removed from M, an ignorant fork of M, re-boxes | pass | 68,004 | 45 s |
| `S_all` | by hand: MaxM 2, MaxD 3, self-removal: every action together | no violation (unfinished, stopped at BFS depth 15, queue still 49M) | 118,109,825+ | 71 min (12 workers) |
| `P_derived`, `P_random`, `P_moved` | probes: a knowing write under a salt rotation's epoch, under a random epoch, by h under an epoch moved with M | fail (expected) | | |
| `E_int` | counters instead of salts | fails `NoLeak` | 470 | 1 s |
| `E_nobump` | no salt rotation at a departure from D | fails `NoLeak` | 1,447 | 1 s |
| `E_lower` | derived epochs count after the lowering | fails `NoLeak` | 6,808 | 1 s |
| `E_nomcover` | derived epochs ignore their epoch of M's coverage (MaxM 3) | fails `NoLeak` | 753 | 1 s |
| `E_unkeyed` | M carries no KEM key | fails `ReachM` | 179 | 1 s |
| `E_deriveonly` | no random rotations | fails `NoStuck` | 132 | 1 s |

## Not covered
Write and admin roles apart, floors and grants without history, steps, contested lowerings of a fight on M, temporal liveness (re-boxes eventually reaching every holder), grants after the start (x and h hold from the start).
