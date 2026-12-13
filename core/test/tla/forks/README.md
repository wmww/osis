# Fork models (TLA+)
> Summary: TLC models of notes/forks-principle.md and the open fork issues: what a side excludes (`ForkSeed.tla`), a store under a direct fork (`ForkStore.tla`), whether exclusion feeds the walk (`ForkWalk.tla`), grants of a forked holder and a box put later (`ForkGrant.tla`), what a rotation's removals cost the other side once Stale reads the state (`ForkRemoval.tla`), which sides a store serves (`ForkSides.tla`), a pending node (`ForkUndecided.tla`), when a fork ends (`ForkEnd.tla`), which commits make an epoch count and by whose path, and which epochs a write may name (`ForkIntake.tla`), which header rule keeps a side reading alike when a write from before the fork reaches it only under the other side's wrap (`ForkPass.tla`). Each cfg's first line says what it checks; run with `../run.sh forkseed|forkstore|forkwalk|forkgrant|forkremoval|forksides|forkundecided|forknamed|forkintake|forkend|forkpass`. A model goes once the design it checks is built and default tests carry its controls (notes/principles.md, Model before building).

## What a side excludes (`ForkSeed.tla`)
notes/forks-principle.md. It reads an older rule than A box put later: Stale reads through histories and a rotation is due only when every current epoch is blocked, so its unfinished instances are not run until it is brought in line. X: P removes Q (rp, keyset xp, read by P); with `Fork`, Z (admin by Q's backdated grant) removes P stamped before rp (r2, keyset xz carrying r2 and lo, read by Q), an indirect fork; Q removes O after rp with its rotation xw (lo, read by P and Q), a hop no fork lowers. Side p applies rp, side z r2 and lo. Bob and Carol (Y's writers) take the side of the first fork lowering held (both at once: z, the walk's order). `Seed` picks what is defeated: `stand` (the rule: F per node by main's "cannot stand beside", so {rp, r2} where both are held, less what the side applies), `pernode` (F by main's probes), `seeds`, `contested`, `unapplied`. Excluded: what names a defeated lowering, directly or through what it names. `Carry`, `Open`, `Grant`, `GRec`, `StaleEx`, `LeftBlock`, `Store` as in the module header; the rule is `cause`, `est`, `TRUE` throughout, `Store` `none` or `pending`. Invariants: `NoLeak` (a write made on a side is read by no party that side removed: with X a holder at its writer, through anything but what had not reached it; with X no holder, through what its writer held), `NoTake` (a box resting on a grant made on a side never seals X at a keyset of the party that side removed), `Quiet`, `Kept`, `LiveW`, `Readable` (settled, every write counting at a node is readable by its later holders), `Shared` (settled, a write made before its writer had a side counts everywhere), `Served` (an epoch placed at the store stays there until every node holds it). `MaxR` 3, `MaxW` 1. Module `ForkSeed`.

| cfg | setting | result | distinct states |
|---|---|---|---|
| `FS_rule` | the rule, X a holder from the start | no violation (unfinished: stopped at 21.9M distinct states, depth 20, 4.5M queued, 37 min at 14 workers, loaded) | 21,864,601+ |
| `FS_rule_nofork` | the rule, no fork (the race alone) | pass | 1,298,192 |
| `FS_post` | ... a grant to X after the fork | pass | 304,268 |
| `FS_preout` | ... X left out of epoch 1 with nothing recorded, re-sealed by sided nodes | no violation (unfinished: stopped at 20.3M distinct states, 4.7M queued, 20 min at 14 workers) | 20,349,763+ |
| `FS_store` | ... Y's epochs only through a no-order store keeping what it excludes | no violation (unfinished: stopped at 30.5M distinct states, 8.8M queued, depth 19) | 30,508,101+ |
| `FS_pernode` | F by main's probes | **fails** `NoLeak`: Carol (z) rotates leaving X out and writes; at Bob (p) r2 is no fork, so her epoch is not excluded; he re-seals X at xp; P reads | 19,875 |
| `FS_reader` | `Carry="reader"`: a left-out record stands only where its cause does | **fails** `NoLeak`: Carol (p) leaves X out, cause rp; Bob (z) holds rp unapplied, re-seals X at xz; Q reads | 42,377 |
| `FS_post_norec` | a grant after the fork, `GRec=FALSE` | **fails** `NoTake`: Bob (p, xp not held) grants X, boxing nothing and recording nothing; Carol (z) holds the grant and re-seals X at xz | 1,898 |
| `FS_post_nostale` | ... `GRec`, `StaleEx=FALSE` | **fails** `NoLeak`: Bob's grant boxes X at xp into epoch 1; at Carol (z) that box is excluded and ignored, she writes under epoch 1; P reads | 4,053 |
| `FS_preout_noleft` | X left out of epoch 1 with nothing recorded, `LeftBlock=FALSE` | **fails** `NoLeak`: Bob (p) re-seals X at xp into epoch 1 and writes; Carol (z) rotates, her epoch's history gives epoch 1 to Q | 998 |
| `FS_open` | `Open="held"` (no header) | **fails** `Readable`: Carol's z-side write counts at Bob, boxed in her epoch, who may not pass it on | 868,484 |
| `FS_store_drop` | `Store="drop"` (the store refuses or drops what it excludes) | **fails** `Served`: the store (side z) drops Bob's epoch boxing X at xp, which Carol lacks | 171 |
| `FS_seeds` | only the trust set's seeds | **fails** `NoLeak` | 18,525 |
| `FS_contested` | side-dependent lowerings on any hop | **fails** `Shared`: an epoch made knowing lo, before any side, vanishes at side p | 1,038,863 |
| `FS_unapplied` | every unapplied lowering, no fork | **fails** `Shared` alike, from the plain race | 19,205 |

Not modelled: switching, several nodes per side, depth past one holder, the walk (applications are given per side), re-seals and the grant travelling through the store.

## A store under a direct fork (`ForkStore.tla`)
notes/forks-principle.md (The store), not built. X = {P, L}: P removes L, L backdates the removal of P. One unit of a thing rotated through X; W a third party valid on both sides, sided `WSide`, whose rotations box X at its side's keyset (valid on both sides, excluded on the other). An epoch is taken in on a side when valid there, not excluded there, and every epoch it lists is taken in there. P and W are honest; L rotates listing any epochs, stamps under any key it holds and deletes what the store lets it. `HeadRule`: `text` (every epoch valid at the store's side `StoreSide`, no order being z), `valid` (every epoch valid on some side, lists read from commits alone), `union` (the rule: every side's head). `Del`: `head` (any head key), `lineage` (the key's epoch is or descends from the stamp's), `side` (the rule: one side has the key at its head and takes the stamp), `all` (every side taking the stamp has the key at its head). Invariants: `Served` (each side's head is in the store's), `NoCrossDelete` (nobody deletes an entry whose stamp its own side does not take), `Compact` (an honest party deletes what its side takes under any head key of its own). `MaxE` 4, `MaxN` 2. Module `ForkStore`.

| cfg | setting | result | distinct states |
|---|---|---|---|
| `FT_rule` | the rule, W sided z | pass | 35,670 |
| `FT_rule_wp` | ... W sided p | pass | 27,137 |
| `FT_text` | `text`, no order | **fails** `Served`: P rotates, and its epoch, invalid at the store's side, is no head epoch there | 2 |
| `FT_text_p` | `text` at a store on side p, `head` | **fails** `NoCrossDelete`: W's z-side epoch is a head there, L holds its key and deletes P's entry | 836 |
| `FT_union_head` | `union`, `head` | **fails** `NoCrossDelete` alike | 266 |
| `FT_valid_lineage` | `valid`, `lineage` | **fails** `NoCrossDelete`: L's rotation lists P's epoch, so its key descends from it | 1,017 |
| `FT_union_lineage` | `union`, `lineage`; `Served`, `NoCrossDelete` | pass (a forged list makes no head epoch on any side; `Compact` fails between sibling heads, the wrong key) | 35,670 |
| `FT_all` | `union`, `all` | **fails** `Compact`: once one side rotates no key deletes a shared entry | 29 |

Not modelled: caps and floods, opens, the walk (validity per side is given), a store whose user chose.

## Does exclusion feed the walk (`ForkWalk.tla`)
notes/forks-principle.md (Roles and keys). The walk is given per world as functions of the grant writes it reads; the module is a worked argument with a rotation counter, not a search. Worlds and modes in the module header. Invariants: `Agree` (no lowering applied and defeated at one node), `Quiet`, `Fix`.

| cfg | setting | result |
|---|---|---|
| `FW_two`, `FW_self` | the rule: the walk reads every grant write | pass |
| `FW_two_strat` | excluded grants leave the reading after F is read | **fails** `Agree` |
| `FW_two_strat_quiet` | ... | **fails** `Quiet`: each rotation of V carries the applied lowering, which is defeated |
| `FW_two_fix` | exclusion and the walk iterated | pass |
| `FW_self_fix` | ... a grant naming the lowering it enables | **fails** `Fix`: no fixpoint |

## Grants of the forked holder, and a box put later (`ForkGrant.tla`)
notes/forks-principle.md (Roles and keys; A box put later). X = {P, Q, O}: keyset xo is side p's (valid at z and excluded there), xq side z's (invalid at p). Bob (p) and Carol (z) write and rotate Y; X holds nothing on Y until a node in `Grants` grants it, boxing its own side's keyset into its current epochs: a box put later, as a re-seal's is (`MaxS` per node). A grant's role stands wherever held; it gives key access only where its box's keyset is taken in. X counts as a holder wherever a grant is held: a rotation that cannot box it records it left out, the causes being the rotator's side's lowering, so the epoch names that side (spec/keys.md §12 Left out). A node rotates while any current epoch is blocked (stale, or leaving X out with X a holder for keys there). `Ign` nodes do not hold the fork at first and take nothing naming the other side's keyset until they learn. `Late`: `names` (the rule: a box put later naming a keyset that names a fork lowering its epoch does not name is stale at every node holding the fork, and such a node puts none), `waits` (stale only where its keyset waits), `sealer` (waits, and the rule read at sealing only), `text` (a box at an excluded keyset not stale), `exclude` and `nocarry` (waits, and an epoch with a held box at a keyset not taken in is excluded, or carried by no history). `Seal` `keyless` (the rule) or `reseal`. `ZRule` (notes/forks-principle.md, Roles and keys: a grant through a grant across sides): a member of X on a side grants Z read on Y through a held grant of X, boxing nothing, and Bob or Carol seals Z where Z's grant is taken in for keys: `path` (the rule: only where X's grant on its path is), `vacuous` (a grant with no box is taken in), `none`. `RotRule` (a rotation through a grant across sides): the member of X on a side, holding the role by a held grant of X and no secret of Y, rotates Y, boxing X at its side's keyset; a node taking the epoch in adds the epochs it lists to its history: `wait` (the rule: established only where the grant on its path is taken in for keys), `take`, `none`. `Reach`: Stale read through every held epoch whose history gives the epoch. Invariants: `NoLeak` (a write made holding the fork, under an epoch its writer held a box to X at, is read by no party its side removed, through anything ever made but what had not reached the writer; a write under an epoch with no box to X at its writer is shared), `NoTake` (no rotation boxes X on the other side's grant alone), `NoGain` (a party reads no write of Y while no node of its side granted X), `Quiet` (rotations per node at most `QY`), `LiveW`, `Kept` (settled, each side's current epochs give the epoch from before the fork), `Readable` (settled, a side's member of X reads every write counting there), `ZNoTake` (no node seals Z on the other side's grant of X), `ZLive` (settled, a grant to Z through its own side's grant of X is taken in for keys there), `RotLive` (settled, a rotation through its own side's grant is taken in there). `MaxR` 5, `MaxW` 1. Module `ForkGrant`.

| cfg | setting | result | distinct states |
|---|---|---|---|
| `FG_rule` | the rule, both grant | pass (`QY` 2); by hand at `MaxW` 2, `MaxS` 2 before the left-out record: pass, 684,499 | 4,923 |
| `FG_rule_ign` | ... Carol not holding the fork at first | pass (`QY` 3) | 12,195 |
| `FG_path` | the rule with `ZRule="path"`, both grant (by hand: about 1 min at 4 workers) | pass | 394,709 |
| `FG_path_ign` | ... Carol not holding the fork at first (by hand: about 3 min at 4 workers) | pass | 959,735 |
| `FG_path_probe` | probe: a grant to Z through its own side's grant is sealed | **fails** `ZNever`, as meant | 434 |
| `FG_path_vacuous` | `ZRule="vacuous"` | **fails** `ZNoTake`: Q grants Z through Bob's grant; Carol (z) seals Z on it | 661 |
| `FG_rule_one` | ... Bob alone grants | pass (`QY` 2) | 285 |
| `FG_rule_probe` | probe: the rule's world settles with both writes made | **fails** `Unsettled` (expected) | 4,536 |
| `FG_waits_one` | `waits`, Bob alone grants | pass | 66 |
| `FG_waits` | `waits`, both grant | **fails** `NoLeak`: Bob grants and writes under epoch 1; Carol's grant boxes xq into epoch 1 (or into her rotation listing it); Q reads | 20 |
| `FG_waits_churn` | `waits`, both grant, re-seals | pass (`QY` 2): each side's epochs since its grant name its lowering (box or record), so the other side never re-seals into them | 1,749 |
| `FG_sealer` | `sealer`, Carol not holding the fork at first | **fails** `NoLeak`: Carol grants, learns of the fork, writes under the epoch her box is in; Bob's rotation gives it to P | 186 |
| `FG_text` | `text`, both grant | **fails** `NoLeak`: Carol writes under the epoch Bob's grant boxed xo into | 20 |
| `FG_exclude` | `exclude` | **fails** `Kept`: Bob's box takes epoch 1 from Carol | 68 |
| `FG_nocarry` | `nocarry` | **fails** `Kept`: Carol's rotation leaves epoch 1 out of its history | 374 |
| `FG_reach` | `waits`, `Reach`, both grant | pass (`QY` 2), as `FG_waits_churn` | 2,325 |
| `FG_reseal` | `reseal`, Bob alone grants | **fails** `NoGain`: Bob writes and grants; Carol's rotation boxes Q's keyset on Bob's grant, with history; Q reads Bob's write | 98 |
| `FG_reseal_rest` | `reseal`, both grant; every invariant but `NoGain`, `NoTake` | pass (`QY` 2) | 4,585 |
| `FG_rot` | the rule with `RotRule="wait"`, Bob alone grants, `MaxR` 3 | pass | 114,681 |
| `FG_rot_both` | ... both grant (by hand: about 20 CPU-min) | pass | 4,424,919 |
| `FG_rot_take` | `RotRule="take"` | **fails** `NoGain`: Q rotates through Bob's grant; Carol takes the epoch in and writes under it | 425 |
| `FG_rot_probe` | probe: a rotation through its own side's grant becomes current | **fails** `RotNever`, as meant | 86 |

Not modelled: a rotation through a grant across sides with Carol not holding the fork at first (stopped at 6.6M distinct states, no violation), tip adds and reader boxes, depth past one holder, a hostile writer's boxes (as a node not holding the fork puts them, less the bound).


## A rotation's removals on the other side (`ForkRemoval.tla`)
notes/role-inputs.md (Stale: the boxes the `secrets.0` state holds). A rotation's `secrets.0` part applies at a node whether or not its epoch is established there (another side's, whose keyset or boxes name a lowering this side defeats; or the node's own side's, whose inputs have not arrived), so its removals at the epochs it lists reach the state there. A holder whose box at a current epoch the state holds removed is left out with nothing recorded: the epoch is blocked and the node rotates first (a forced rotation). One thing, one role; epoch 0 made before the fork; nodes `b*` of side p, `c*` of side z, `N` holding neither lowering (its rotations shared); every removal applies at every node holding it (worst case). `List`: `current` (the rule: a rotation lists the rotator's current epochs) or `state` (every keyset live in the node's state). `Waits`: a rotation of the node's own side may arrive waiting. `Keys`: `map` (the rule: every keyset written stays a record, a removed one as a tombstone naming its rotation commit) or `register`. Invariants: `OncePerEpoch` (an epoch blocks a node at most once), `BlockedShared` and `SharedBound` (without waits only an epoch current on both sides is blocked, so a node's forced rotations are at most the shared epochs: no ping-pong), `OncePerForeign` (a rotation of another side costs a node at most one rotation), `RotatorKnown` (every current epoch's keyset record, so its rotation commit, is in the state). `MaxSpont` 1, `MaxR` 6.

| cfg | setting | result | distinct states |
|---|---|---|---|
| `FR_rule` | the rule, b1, c1, c2 | pass | 12,573 |
| `FR_neutral` | ... b1, c1 and N making shared epochs after the fork | pass | 41,133 |
| `FR_waits` | ... b1, b2, c1, a rotation of the node's own side arriving waiting | pass (`OncePerEpoch`, `OncePerForeign`, `RotatorKnown`) | 869,417 |
| `FR_state` | `state` | **fails** `SharedBound`: b1's forced rotation lists c1's epoch, which c1 then finds removed, and back | 21 |
| `FR_register` | `register` | **fails** `RotatorKnown`: two concurrent rotations, the state keeps one keyset | 16 |
| `FR_probe` | probe | **fails** `NoForced`: a forced rotation happens | 15 |

Not modelled: what a removed box sealed at (the fail-closed clause's safety is by construction: a box the state no longer shows is judged at each of the holder's keysets), several roles, snapshots carrying the removals.

## Which sides a store serves (`ForkSides.tla`)
issues/store-sides-found.md. Two forks reach a thing a store keeps in a blind store: four sides (the subsets of the two lowerings trusted). Epoch 1 is from before the forks, taken in on every side; an honest rotator of a side (`Rotators`) lists its side's head and makes an epoch taken in on that side alone; the hostile party H (side `HSide`, when `Hostile`) rotates stating any side. `Rule`: `enum` (the first `B` assignments, fewest trusted first: today's `SIDES_MAX`) or `stated` (a rotation states its rotator's side; the store tries the sides of the newest `B` statements, epoch 1 stating none trusted, each author's newest alone where `PerAuthor`). Invariants: `Served` (each side in `Readers` has its head in the store's, once every rotator whose side still reads epoch 1, superseded elsewhere, has rotated: the duty), `ServedAlways` (the same without waiting for the duty), `Cost` (sides tried at most `B`). `MaxE` 5. Module `ForkSides`.

| cfg | setting | result | distinct states |
|---|---|---|---|
| `FX_enum` | `enum`, `B` 4 | pass | 341 |
| `FX_enum_cliff` | `enum`, `B` 3 | **fails** `Served`: side {1, 2}, fourth in order, rotates and its head is no store head | 113 |
| `FX_enum_hostile` | `enum`, `B` 4, H rotating | pass (H adds no fork here) | 1,555 |
| `FX_stated` | `stated`, a rotator on every side | pass | 341 |
| `FX_stated_norot` | ... side {2} has readers, no rotator | **fails** `Served`: sides {} and {1} rotate, epoch 1 is no store head, side {2} still writes under it | 5 |
| `FX_stated_noduty` | ... `ServedAlways` | **fails**: between another side's rotation and its own, a side is unserved | 2 |
| `FX_stated_flood` | `stated`, every statement counted, `B` 3, H rotating | **fails** `Served`: H's statements push side {1, 2} out | 303 |
| `FX_stated_bound` | `stated`, each author's newest, `B` the authors (4), H rotating | pass | 1,555 |

Not modelled: forks made by the hostile party (under `enum` each doubles the sides), several nodes per side, validity (a rotation is taken in on its side alone), the walk.

## A pending node (`ForkUndecided.tla`)
spec/validity.md §5.2 Pending (built; notes/forks.md, Pending and ending). Dan holds both lowerings with no order and takes no side; Bob (side p) and Carol (side z) grant, write and rotate as in `ForkGrant`. `URot`: `free` (today's duties), `own` (the rejected reading on: no part the node itself excludes), `unread` (the pending state, the direction: Dan acts on nothing in the fork's reach, Y once it holds a grant of X). `EndW`: the side winning once a node holds the removal ending the fork (`none`: no end). `../run.sh forkundecided` runs the controls; the passing instances are by hand. Each cfg's first line says what it checks.

| cfg | result | distinct states |
|---|---|---|
| `U_rule`, `U_ign` (`own`) | pass | 6.1M, 11.6M |
| `U_reseal` | pass, "No gain by a fork" dropped (Dan stays safe) | |
| `U_free` | **fails** `Quiet`: a node making `keys.0` parts it excludes rotates for good | |
| `U_reseal_gain` | **fails** `NoGain` through a node that took a side | |
| `U_probe` | **fails** `UChosenNever`, as a probe should (Dan writes once it chooses) | |
| `U_unread` | pass (`UUnread` too; about 5 min at 14 workers) | 6,125,004 |
| `U_unread_probe` | **fails** `UChosenNever`, as meant | 1,969 |
| `U_unread_bw` | no violation (unfinished: stopped at 18.5M states) | 18.5M+ |
| `U_end_gain` | the fork ends for z after Bob alone granted: pass `NoGain` (50 s at 14 workers) | 1,557,388 |
| `U_end_gain_reseal` | **fails** `NoGain`: the other side sealing its own keyset, Q reads once z wins | 357 |
| `U_end_p_read`, `U_end_z_read` | an end, Bob alone granting, re-seals: pass `Readable`, `LiveW` | 2,280,104, 2,520,392 |
| `U_end_p` | an end for p, both grant, no re-seals, every other invariant: no violation (unfinished: stopped at 28.8M states) | 28.8M+ |

Not run: `U_rule_bw`, `U_unread_ign`, `U_end_z`.

## When a fork ends (`ForkEnd.tla`)
issues/fork-ends-when-a-party-is-removed-everywhere.md. Parties A, B, C of one account; candidate lowerings `a` (A removes B), `b` (B removes A, backdated: fork 1 with `a`), `c` (C removes B), `d` (B removes C before `c`: fork 2 with `c`), `e` (B removes itself), `f` (C removes A), arriving in any order. A side picks one lowering per live fork; the walk applies lowerings by stamp where their author stands. A fork ends when one author is removed on every side; ended forks are the least fixpoint. `../run.sh forkend`, each under a second.

| cfg | lowerings | result |
|---|---|---|
| `FE_all` | all | pass `Mono` (ending order does not matter), `Today` |
| `FE_probe` | all | **fails** `NeverEnds`, as a probe should: B's self-removal ends both forks |
| `FE_one` | all but `d` | **fails** `One`: B removes itself and C removes A, two winners |
| `FE_stays` | all but `f` | **fails** `Stays`: `c` ends fork 1, `d` reopens it |
| `FE_stays_final` | all but `d`, `f` | pass `Stays` |

## A store judging by an epoch's own side (`ForkNamed.tla`)
issues/store-sides-found.md. A node keeping a thing in a blind store, or holding it pending (spec/validity.md §5.2 Pending: kept as in a blind store), judges each epoch and role entry by its own side: its literals (a fork whose side it names; a fork on its commit's stated path, which holds on one side), the node's own reading `dflt` for every other fork. `dflt` is any fixed choice, picked at Init (a store's own reading, a pending node's recorded sides), so each pass holds for every choice. `Served`, `NoExtra`, `DelExact` (stamps under any epoch, and role entries), `Lineage` (an epoch's superseding entries), `GivesExact` (whether a role commit gives) and `PeerRole` (a peer's role read at its sync epoch's side) compare the node with the exact every-side reading. The rule (`Sup` `within`, `Del` `join`, `HeadRule` `head`):
- **Head**: an epoch is a head where it is current and not blocked on its own side, superseded only by an epoch agreeing with its literals and naming no fork it does not (one that names more supersedes it on some sides alone).
- **Delete** under head key k of an entry x: k not superseded nor blocked on the side of both their literals, or x consistent with no side.
- **Blocked**: by a fork it names no side of, path literals naming nothing (the rotation duty); a derived epoch where its root is.

`../run.sh forknamed`; `FN_named_flood` by hand. NB: a fork reaching the thing that blocks nothing for the role.

| cfg | setting | result | distinct states |
|---|---|---|---|
| `FN_named` | two forks, every side rotating, role entries, a peer's role resting on fork 2 | pass | 30,940 |
| `FN_named_flood` | H adds a fork and rotates naming anything (by hand, about 2,000 CPU-s) | pass | 2,348,384 |
| `FN_nb` | an NB fork, role entries resting on it, H naming it | pass | 10,680 |
| `FN_onesided_duty` | a fork departing nothing on its trusted side, with the duty | pass | 390 |
| `FN_enum_cliff`, `FN_enum_flood` | enumeration at `B` | **fail** `Served` | 28, 1,198 |
| `FN_namesonly` | path literals dropped | **fails** `Lineage`: P's rotation valid on side {1} alone, naming nothing, read at a `dflt` untrusting fork 1 | init |
| `FN_nolemma` | a rotation depends on a fork that blocks nothing | **fails** `NoExtra` | 96 |
| `FN_onesided` | no duty | **fails** `Served`: the pre-fork head of the side where the fork departs nothing judged where it is blocked | init |
| `FN_duty_head` | the head keeps an epoch only the duty blocks (`heads::head_of` today) | **fails** `NoExtra` | init |
| `FN_derived` | the head keeps a blocked epoch (`heads::derived_write_keys` today) | **fails** `NoExtra` | init |
| `FN_nb_key` | a Delete judged at k's own side alone | **fails** `DelExact`: a role entry resting on the NB fork's other side | 87 |
| `FN_nb_side` | superseded by what is established at the own side | **fails** `Served`: H names the NB fork's `dflt` side, the other side's head unserved | 144 |
| `FN_nb_carry` | honest rotations name an NB fork (a lowering below the thing they carry, outside the duty, the engine today) | **fails** `NoExtra`: each side's rotation names its side, the epoch before stays a head | 250 |
| `FN_nb_peer` | a peer's role resting on an NB fork | **fails** `PeerRole` | 14 |
| `FN_nb_cover` | open: H rotates twice, naming each side of the NB fork, both listing an honest head | **fails** `NoExtra`: the node keeps it, superseded on every side | 1,804 |

What it settles:
- **The pending node** adds nothing of its own: its sides are a store's, its own reading only `dflt`, and no answer depends on `dflt`.
- **Path sides are needed** (`FN_namesonly`): an epoch or role entry valid on one side by its path alone (made before its author held the fork) is taken by that side; its own side must say so for `Lineage`, `GivesExact` and a Delete's "no side takes it". An honest epoch made knowing the fork names it, so a path literal matters only for what the duty blocks anyway: never a head.
- **The duty must cover every fork lowering a rotation carries** (`FN_nb_carry`), lowerings on things below the thing included: honest rotations name them, so the epoch before must be blocked. Then honest epochs name only blocking forks, and NB forks stay only for a lowering no rotation of the role carries (its party keeps the role by another route), named only by a hostile keyset. A peer's role rests only on blocking forks (`FN_nb_peer`): a fork lowering a peer's route to the thing is carried or boxed.
- **Open** (`FN_nb_cover`): an epoch every side supersedes, each by an epoch naming a fork it does not, stays a head at the node: knowing it is superseded everywhere is a covering question over those forks, exponential in them. Only a keyset carrying a lowering its rotation would not carry makes it, by a party that may rotate the role on those sides; what the node then takes under the epoch, the sides taking it established take too.

Not modelled: several roles, the walk (every set of forks is a coherent side), how a path's side is read off the walk (a conjunction of literals is assumed).

## Which commits make an epoch count, and which epochs a write may name (`ForkIntake.tla`)
spec/keys.md §1 (rotation commit of an epoch), §9 Established (the path condition), §9 Taken in for writes, §2 Who rotates, §3 (derived epochs, freezing); notes/forks-principle.md (The rotation path). `canon` is the path rule as built; `built`, `trust` and `norew` are rules it replaced, kept as controls. Two worlds. `fork`: fork 1 on X (P removes Q, Q's side removes P); Bob raises X to admin on Y after it, boxing X at a keyset carrying P's removal; X held Y at `L0` before. Fork 2 on X (K removes O, O removes K), its lowering carried by that keyset too, which P, Bob and Carol never hold. Views: `p`, `z` (Q's side, where Q holds admin by the raise and no keys), `o` (p, and O's side of fork 2: the raise is taken in for keys only up to `L0`, P still valid), `u` (no order: every fork lowering defeated). One role, `Role`. Writers (Bob p, Carol z, Olga o, P p) hold every commit; Q, hostile, rotates through the raise (its history box naming any epoch it may hold), re-writes its epoch and writes `keys.0` and `secrets.0` snapshots; one reader (`Rz`, `Ro`, `Du`). `derive`: Y minted with admin M, its read derived from M's epochs until Bob (through M) freezes it in a grant to Carol and RF (with history); then Bob and Carol rotate it; Ma rotates M, Mb (a removed admin of M, `Hostile`) too; reader `RM` (through M) or `RF` (no epoch of M). Every rotation's history box names each established epoch its writer holds (by secret, or by roles secret alone where `NoHist`); writers make the history adds due before the world settles. A `keys.0` snapshot carries the current records; a `secrets.0` snapshot keys the current epochs and copies every established epoch's history box; each absorbs the rotation commits before it. A reader fetches every commit, M's among them (a reader of Y follows M as a stub: checked in the engine, an outside reader establishes M's epochs), but one absorbed by a held pair of snapshots (canon: and superseded by an epoch it establishes) or one its side's writers dropped (absorbed and superseded by a legit epoch); a rotation commit is never either, as every epoch has a write under it (spec/history.md §4 Kept for keys), except under `rc_drop`. `Rule`: `built` (the header of the commit the earliest record's dot names where held, else any other held rotation commit of the epoch or snapshot keying it resting), `trust`, `norew` (two weaker rules), `canon` (the epoch's own rotation commit alone, the earliest held commit whose own body writes its record; with none held, a record's dot names what to fetch; a snapshot covers that commit only where an established epoch supersedes its epoch), `canonhdr` (canon with the dot trusted). `Forge`: a snapshot's record may carry any dot. `Take` (which epochs take one in for writes): `rc` (the rule, one door: a valid rotation commit of it held and it not waiting; a derived one where a valid rotation commit of its epoch of M is held; lists, history boxes and snapshots take nothing in), `rc_drop` (`rc` with superseded rotation commits covered and dropped). `Adder`: H, a reader valid on every side, adds history entries carrying any earlier epochs (a reader's add is valid, spec/keys.md §4). `Named` (what a write under a derived epoch names): `skip` (its epoch of M, one not known let in unjudged), `root` (the rule: its epoch of M, taken in where a valid rotation commit of it is held), `own` (the epoch of its own thing: a node not holding M's secret cannot tie it to an epoch of M). Invariants: `Safe` (a node establishes only what its view establishes by each epoch's own rotation commit, every commit held), `NoGain` (no z or u node establishes Q's epoch above `L0`), `Live`, `WLive`, `NoStall` (readers and writers establish their side's current epochs), `TakenSafe` (no node takes in a write under an epoch its side, judging each by its own rotation commit, a derived one by its epoch of M, makes wait, nor under a made-up one), `TakenLive` (a settled reader takes in every write it can open under an epoch its side does not make wait, however far back); probes `NeverBefore`, `NeverAfter` (RF takes in a write under a derived epoch from before the freeze, from after it). `MaxH` honest acts, `MaxQ` hostile ones, `MaxM` rotations of M.

| cfg | setting | result | distinct states |
|---|---|---|---|
| `FI_built` | `built`, `rc_drop`, reader `Ro` | **fails** `Live`: Carol's `keys.0` and P's `secrets.0` snapshots cover epoch 1's rotation commit; P's path is not taken in at o, so epoch 1 waits there for good | 10,277 |
| `FI_built_safe` | `built`, reader `Rz`, every invariant | pass | 209,339 |
| `FI_built_forge` | `built`, `Forge`, `Safe` and `NoGain` | **fails** `Safe`: Q's `keys.0` snapshot records its epoch with the dot of Bob's epoch-1 rotation commit; Carol judges Bob's header and takes Q's admin epoch in | 402 |
| `FI_built_forge_dos` | ... `NoStall` | **fails**: Q records Carol's epoch with the dot of P's earlier commit, invalid at z; Carol's own epoch waits | 355 |
| `FI_trust`, `FI_norew` | `trust`, `norew`, `MaxQ` 3 (by hand, about 1.5 min at 12 workers) | **fail** `Safe`: Q's own snapshots cover its admin epoch's rotation commit | 381,948, 357,658 |
| `FI_canonhdr` | `canonhdr`, `Forge`, `Safe` and `NoGain` | **fails** `Safe`, as `FI_built_forge` | 394 |
| `FI_rc_w` | `rc`, `Forge`, `Hostile`, `L0` write, `Role` write (Q's rotations count, its history boxes naming what it likes), `MaxQ` 1 (by hand; at 2 past a hold's limit) | pass | 17,101 |
| `FI_rc` | `rc`, `MaxH` 4, no hostile act, every invariant but `NoGain` (by hand) | pass: a write two rotations back taken in once its rotation commit, kept, is fetched | 46,797 |
| `FI_rc_nohist` | ... `NoHist` (by hand) | pass | 144,491 |
| `FI_rc_drop` | ... `rc_drop` | **fails** `TakenLive`: the epoch between is covered and dropped, so a write under it waits for good: retention is what makes one door live | 12,404 |
| `FI_rc_hostile` | `rc`, `Forge`, `Hostile`, `Adder`, `MaxH` 2, `MaxQ` 2, reader `Rz`, every invariant (by hand, about 4 min at 14 workers) | pass | 511,128 |
| `FI_rc_hostile_o`, `FI_rc_hostile_u` | ... reader `Ro`, `Du` (by hand, about 6 min at 14 workers each) | pass | 511,128, 511,128 |
| `FI_rc_hadd`, `FI_rc_hadd_inv` | `rc`, `Adder`, `Rotators` Carol and Olga, or Carol and P (the other side's epoch, its rotation commit invalid here), every invariant but `NoGain` | pass (what `hist`, the rule before, failed: H adds Olga's epoch to Carol's history box and Rz took it in until Olga's rotation commit arrived) | 1,123, 1,123 |
| `FI_ub_inv` | `ub` (spec/keys.md §9 unbacked: an epoch whose only held rotation commit is invalid here takes writes in where nothing it names, by its keyset or its boxes' keysets, is defeated), `Adder`, `Rotators` Carol and P (P's epochs invalid at `Rz`), every invariant but `NoGain`, and `TakenSide` | pass: an epoch made after the raise names its side by its box to X, so the other side's never takes a write in | 1,123 |
| `FI_ub_own` | ... `ub_own` (the keyset's own names alone) | **fails** `TakenSide`: P's epoch, leaving no one out, is taken in on Q's side | 31 |
| `FI_ub_hostile` | `ub`, `Forge`, `Hostile` (Q's keyset naming its side or not), `Adder`, `MaxH` 2, `MaxQ` 1, reader `Rp`, every invariant and `TakenSide` (by hand) | pass | 15,754 |
| `FD_rc`, `FD_rc_nohist` | `derive`, `rc`, reader `RF`, Mb rotating M, `MaxH` 3 (by hand, about 7 min at 14 workers) | pass | 375,567, 907,903 |
| `FD_rc_m` | ... reader `RM` (through M) | pass | 375,567 |
| `FD_own` | ... `Named` `own` | **fails** `TakenLive`: RF cannot tell which epoch of M a write naming Y's own derived epoch derives from (its nonce comes from its secret), so takes none from before the freeze in | 7,296 |
| `FD_probe_before`, `FD_probe_after` | probes | **fail**, as meant | 7,296, 16,423 |
| `FD_skip` | `skip` | **fails** `TakenSafe`: a write naming a made-up epoch of M is let in | 1 |

Not modelled: several roles at once, a reader not holding fork 1, timing (each path read as the grants stand at the end), Q covering honest commits by a snapshot's frontier alone, stores, M's own taken-in rule (an epoch of M counts where known and legit), concurrent freezes, floors beyond history boxes carrying no secret, a hostile list or snapshot copy (Q lists its current epochs; its `secrets.0` snapshot copies no history box: under `rc` no list or copy takes anything in), and a node lacking the keyset of an epoch it finds listed (`NamesOK` reads every listed epoch's names, held or not).

## A side reading alike when a write reaches it under the other side's wrap (`ForkPass.tla`)
spec/keys.md §17 Passing on (the header clause), spec/history.md §5 Covered. W, on side 3, wrote c before the fork under E2; P2 (side 2) missed it; R, pending, takes a side later. W's snapshot on side 3 covers c (side 2 excludes it). W's g, written on side 3 under E6 and valid on both sides, must never reach P2 (`NoLeak`). A node logs a commit (its own, or by `Dep` and `Hdr`) verbatim, wrapped again under its chosen epoch, or (W's own, `Fresh`) encrypted afresh; `Relog` replaces its entries of a commit with one under its chosen epoch. `Hdr`: `wrap` (as before: an unwrap under an epoch held for its role), `section` (the rule: or a genuine section opened under one), `open` (every opened epoch counts). `Keep`: `drop` (side 3 drops c once covered), `keep` (direction 2 of the issue: kept, its cover excluded on side 2). `Hostile`: P2 holds g's header from the start and sends every entry of g it can build, its section forged (opening nothing genuine) under E2, and every node also seals g afresh once the departures clause lets it; `Gen` FALSE (control) counts a forged section as an opening. `Two` (k in `Cs`): thing T2 too (epoch F, unforked, held by W and R), and W's k on both things, its blob under F carrying T2's section alone; the header clause counts an opening only under an epoch of the wrap's thing (`Hdr` `any`, control: of any thing). Invariants: `Alike` (at quiet, nodes of one side read alike), `NoLeak`, `NoContent` (P2 never holds a section of g it opens: what NoLeak becomes once P2 holds the header), `NoHeader` (P2 never holds an entry of k); probe `Bridge` (P2 reads c that R unwrapped under E6 alone). A thing whose read secrets the wrap's thing holds (spec/keys.md §17 Passing on, its keys open it) is not modelled. `Cs`: the commits modelled; they share only the side and the cover, so a run of some of them checks their invariants as a run of all would (`FP_two_hostile` leaves c out). A copy's section (under its blob key) counts under its wrap's epoch, an unwrap the header clause already reads, so copies are not modelled. A hostile writer of its own commit is not modelled: what it seals under an epoch it gives that epoch's holders itself. Nor is one holding a commit's plaintext and an established epoch, who could forge a section the header clause counts: such a node may wrap the blob under that epoch itself (a section's key and a wrap's derive from the same read secret), which the clause already counted.

| cfg | setting | result | distinct states |
|---|---|---|---|
| `FP_section_drop` | `section`, `drop` | pass | 4,162 |
| `FP_section_drop_fresh` | ... W encrypting its own afresh | pass | 144,244 |
| `FP_section_probe` | `section`, probe `Bridge` | **fails** (reachable) | 103 |
| `FP_wrap_drop` | `wrap`, `drop` | **fails** `Alike`: W wraps c again under E6, R takes it there alone, W drops c as covered, R takes side 2 and reads c, may not log it; P2 never reads it | 737 |
| `FP_wrap_keep` | `wrap`, `keep` | **fails** `Alike`: W keeps c but logs it again under E6; R still may not log it | 609 |
| `FP_open_drop` | `open`, `drop` | **fails** `NoLeak`: R, on side 2, logs g opened under E6 for reading only | 140 |
| `FP_section_hostile` | `section`, `drop`, `Hostile` | pass | 228,931 |
| `FP_section_hostile_gen` | ... `Gen` FALSE | **fails** `NoContent`: R counts P2's forged section under E2 and seals g afresh under E7 | 160 |
| `FP_open_hostile` | `open`, `drop`, `Hostile` | **fails** `NoContent`: R seals g afresh under E7 by its E6 opening | 152 |
| `FP_two_drop` | `section`, `drop`, `Two` | pass | 240,870 |
| `FP_two_hostile` | `section`, `drop`, `Two`, `Hostile`, c left out | pass | 19,065 |
| `FP_two_any` | `any`, `drop`, `Two` | **fails** `NoHeader`: R, pending, takes k under F alone and wraps it under E2, which P2 holds | 529 |
