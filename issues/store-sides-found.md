# A store's sides are enumerated
> Summary: A node keeping a thing in a blind store tries every assignment of trust over the forks reaching it up to `SIDES_MAX`, so a side trusting seven or more of them goes unserved, and a removed admin adds forks by signing backdated lowerings. An arbitrary cap an attacker can push toward: a bug. Direction: judge each operation by the side its own epoch names (modelled, `ForkNamed`), which rests on a claim about blocked epochs that fails where one side's lowering is no departure (a key party, a lowering to a role): closed by the duty below (coordinator: one mechanism, rotation, already the answer to every departure; the store rule brings back a walk per side).
> Priority: normal
> Tags: engine, sync, keys, security

notes/forks-store.md (`SIDES_MAX`). Models: core/test/tla/forks/README.md (Which sides a store serves; A store judging by an epoch's own side).

## The direction
- **An epoch's own side**: its side of each fork its names give (spec/keys.md §5), and, for each fork on its rotation commit's stated path (spec/keys.md §9 Established, the path condition: one path per epoch), the side under which that path holds, for validity and for keys (the grants it runs through taken in for keys, which reads the boxes and records of their writes, `members::commit_rests`). Every other fork is read the store's own way; any fixed choice gives the same answers.
- **Head**: an epoch is a head at the store where it is a head on its own side.
- **Each operation by the side of the epoch it names**: a stamp by its key's epoch; an open, and the peer's role on the thing, by its sync epoch; a Delete under key k where the entry's epoch is established on k's epoch's side, or not established even on its own; a role entry by its commit's own side.
- **Head rule**: at a node keeping a thing in a blind store, an epoch blocked by a fork's departure is no head, as one blocked by a departure from the thing itself already is.

No enumeration and no `SIDES_MAX`: one walk per distinct own side among the held epochs and role commits, per change of the thing's grants, and each side's reading kept and moved by what changed, not tried anew per change (a trial re-judges the whole node: issues/store-readings-rejudge-whole-node.md). `sides::Readings` becomes one reading per distinct own side; spec/sync-store.md §3 Readings becomes "judged by the epoch's own side". "Stores serve every side" (notes/forks-principle.md property 6) becomes "every side whose epochs are not blocked".

## What it rests on, and where it fails
The claim: every side applies one lowering of each fork, so each fork is a departure on every side from a holder that every epoch of the roles it holds boxes, and an epoch naming no side of a fork on such a holder is blocked on every side. `FN_nolemma` shows the rules fail `Served` without it.

Tested (engine `rotation::tests_forks::a_fork_blocks_what_boxes_its_thing_on_every_side`, judged by `blocked_epoch` at nodes on each side and in a trial of the other): it holds where both lowerings remove a thing holder outright, for the forked thing's epochs and those boxing it, derived epochs judged at the epoch of their mint admin they derive from. It fails, cause checked, where one side's lowering is no departure for the epoch's role (`a_fork_with_a_key_blocks_what_boxes_its_thing_on_every_side`, `a_fork_lowering_to_a_role_blocks_what_boxes_its_thing_on_every_side`, ignored on this issue):
- **A key party**: a key's removal is no departure (a key holds nothing sealed, `departures::departure_of`). Where a's removal of the key stands, nothing of t or y is blocked.
- **A lowering to a role**: a lowers b to write while b removes a. Where a's lowering stands b departs admin alone, so t's sync, read and write epochs, and y's (boxing t), are not blocked.

On such a side nothing is due, so its head stays the epoch from before the fork, which names no side; a store reading that fork its own way may refuse it for good. The public is no case: it signs nothing and nothing rests on its hop, so it is never a fork's party, and its removal is a departure like any. A seed undercutting R's author through another holder A (P holds admin on X through A) departs A, which X's epochs box: blocked through the box, as tested.

Model (`ForkNamed` `OneSided`, core/test/tla/forks/README.md): `FN_onesided` fails `Served`. Two ways out, both pass there; the choice is Tess's:
- **A duty (the direction)**: a node holding a fork rotates every role of the forked thing, naming its side (`departures::carried` reads a key's removal and a lowering to write as carried; untested), so every fork blocks on every side and `FN_named` holds as is. Cost: a rotation of the forked thing per side, nodes with no departure due among them.
- **Read such a fork on its side that blocks nothing** (`namedos`; `FN_onesided_lean`, `FN_onesided_lean_flood` pass): for an epoch naming no side of a fork, the store takes the side whose lowering is no departure for the epoch's role, where there is one. No rotation, but per fork and role the store must know which side departs: one walk per side of each fork, and a rule naming roles and keys in the store's judgement.

Also unchecked: `blocked_epoch` and the head (`heads::derived_write_keys`) do not follow a derived epoch to its epoch of the mint admin, so a derived epoch whose root is blocked counts as unblocked; outside forks a mint admin's departure comes with its rotation, so whether a node ever writes under one is open.

## Costs (accepted by Tess)
- A side with no rotation since a fork cannot open at stores until it rotates; it still fetches the entries that catch it up, and its writers are already blocked.
- A writer that has not heard of a fork has its stamps under the old epoch refused, as at any departure.
- A removed party with k rotations naming distinct sides costs k walks per change of the grants: work in proportion to what it delivers, not to the change; a shared or incremental walk is left.

## Rejected
- A store keeping one side like any node: one holding both lowerings with no order takes the walk's side, the backdater's, where every rotation of the honest party is invalid (`FT_text`).
- The peer stating its side at the open: each peer shows its trust set to every store, store-to-store pulls have none to give, and "an entry no side takes may be deleted" cannot be checked.
- Rotations stating their side (`ForkSides` `stated`): the cliff moves to the count of rotators, with a privacy cost, a duty, and a side with no rotator unserved.
- Enumerating only coherent sides: a removed party's own forks collapse where the honest removal is trusted, but parties it grants removing each other give 2^k distinct sides.

Model it with the pending state (notes/forks.md, Pending and ending) first: both change what an epoch's side means at a node and both walk per side.
