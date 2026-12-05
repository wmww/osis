# Epoch-level derivation
> Summary: Why epochs are derived from the mint admin's or random (spec/crypto.md §4 Derived epochs, the rules): the three conditions the design needs and the model failure each prevents, what cannot be had, and the TLA model (core/test/tla/derive). Not yet in the engine.

D a thing, M its mint admin, r a role. A **direct holder** of D is one outside M (spec/crypto.md §4 Derived epochs).

## Verdict
**Viable, with three conditions.** Without each, the model fails (Model, below).
1. **Salts, not counters.** Two departures handled at once by two rotators each bumping a counter to c+1 make one secret, and the rotator that did not know the other departure boxes it to the departed party (E_int). Each derived rotation picks a fresh random salt; concurrent ones fork, as random rotations do.
2. **A keyed mint admin.** A rotator that does not hold M's secret can only go random, and a random epoch must be sealed to M (its holders are D's holders). With no KEM key on M, M's holders are left out until a writer of M acts: a wait on a designated node (E_unkeyed). So M carries KEM keys at the roles any direct holder of D may rotate, made by the granter of the grant that first lets such a holder rotate. The granter always can (Liveness). This is cause 3 (sealing needs keys only rotators publish) met on the mint admin's side, and it is met at the grant, not left as a wait.
3. **Shared things pay per rotation of M.** A derived epoch moves with M's epoch, so every direct holder of D needs a new box after each rotation of M. Made lazily by M's writers, or the direct holder rotates D random itself. Things with no direct holder pay nothing.

What cannot be had, stated plainly:
- **Nobody without M's secret derives.** "Derived" is only ever a choice of rotators through M; a direct writer's rotations are random. Once a direct writer rotates, the thing's roles at or below write are random until a rotator through M chooses derived again.
- **A derived epoch has no KEM public key.** No post-quantum KEM derives public keys (notes/dependence-proposal.md cause 3 (a)), so a derived epoch's KEM pair is known only to its holders: every holder of M's epoch of r (those removed from M since included, until M rotates) and every boxed holder. Its public half must be written by a holder and changes with every rotation of M and every salt. Hence an **actor's epochs are random** (they publish KEM keys). Signing keys are another matter: an Ed25519 public key can derive additively from M's public key, tid and salt, which `authority` may use.

The rules are spec/crypto.md §4 Derived epochs; this note keeps why.

## Model
`core/test/tla/derive/EpochDerive.tla` (README there): one role (read); M admins m1, m2 (rotators through M), y a reader of M, h a direct admin of D, x a direct reader. Removal of y from M, of x from D (or x's self-removal), h lowering the record grant, eager rotations derived or random, an ignorant fork of M, lazy re-boxes, any delivery order (Met). Crypto as access over every box ever written; departed parties derive every salt from every epoch of M they hold. `NoLeak`: content written knowing a departure is never opened by the departed party. `NoStuck`: an entitled writer always has an epoch to write under or may make a rotation giving one. `ReachM`: a random epoch made while the record grant stands seals M.

| cfg | what | result |
|---|---|---|
| `S_dep` | departures from D (removal by h, m1 or m2; self-removal), concurrent salt and random rotations | pass (275,105 states) |
| `S_lower` | h lowers the record grant | pass |
| `S_m` | y removed from M, an ignorant fork of M, re-boxes of direct holders | pass (by hand) |
| `S_all` | every action together (MaxM 2, MaxD 3) | no violation, unfinished at 118 million states (BFS depth 15, 71 min at 12 workers) |
| `P_*` | probes: knowing writes under salt, random and moved-with-M epochs are reachable | fail (expected) |
| `E_int` | counters (max known + 1) instead of salts | fails `NoLeak` (concurrent bumps collide; the unaware one boxes x) |
| `E_nobump` | a derived epoch covers a departure from D without a salt rotation | fails `NoLeak` |
| `E_lower` | derived epochs still count after the record grant is lowered | fails `NoLeak` (M's holders read h's write) |
| `E_nomcover` | a derived epoch ignores its epoch of M's coverage (an ignorant fork of M) | fails `NoLeak` (y reads) |
| `E_unkeyed` | M carries no KEM key | fails `ReachM` (h's random rotation leaves M out) |
| `E_deriveonly` | no random rotations | fails `NoStuck` (h cannot rotate after M does) |

A first run found a leak through history: a node re-boxing at a derived epoch blocked at it (a salt fork made without knowing x's removal) wrote a history box carrying the covering epoch, which x opened. The rule that already forbids new history at a blocked epoch closes it; the model carries it.

Not modelled: write and admin roles separately, floors, steps, a fight's contested lowerings, temporal liveness (re-boxes eventually reaching everyone).
