# A store's sides are enumerated
> Summary: A node keeping a thing in a blind store tries every assignment of trust over the forks reaching it up to `SIDES_MAX`, so a side trusting seven or more of them goes unserved, and a removed admin adds forks by signing backdated lowerings. An arbitrary cap an attacker can push toward: a bug. Direction: judge each operation by the side its own epoch names (modelled, `ForkNamed`), which rests on every fork blocking what boxes its thing on every side: the rotation duty (built) gives it.
> Priority: normal
> Tags: engine, sync, keys, security

notes/forks-store.md (`SIDES_MAX`). Models: core/test/tla/forks/README.md (Which sides a store serves; A store judging by an epoch's own side).

## The direction
- **An epoch's own side**: its side of each fork its names give (spec/keys.md §5), and, for each fork on its rotation commit's stated path (spec/keys.md §9 Established, the path condition: one path per epoch), the side under which that path holds, for validity and for keys (the grants it runs through taken in for keys, which reads the boxes and records of their writes, `members::commit_rests`). Every other fork is read the store's own way; any fixed choice gives the same answers.
- **Head**: an epoch is a head at the store where it is a head on its own side.
- **Each operation by the side of the epoch it names**: a stamp by its key's epoch; an open, and the peer's role on the thing, by its sync epoch; a Delete under key k where the entry's epoch is established on k's epoch's side, or not established even on its own; a role entry by its commit's own side.
- **Head rule**: at a node keeping a thing in a blind store, an epoch blocked by a fork's departure is no head, as one blocked by a departure from the thing itself already is.

No enumeration and no `SIDES_MAX`: one walk per distinct own side among the held epochs and role commits, per change of the thing's grants, and each side's reading kept and moved by what changed, not tried anew per change (a trial re-judges the whole node: issues/store-readings-rejudge-whole-node.md). `sides::Readings` becomes one reading per distinct own side; spec/sync-store.md §3 Readings becomes "judged by the epoch's own side". "Stores serve every side" (notes/forks-principle.md property 6) becomes "every side whose epochs are not blocked".

## What it rests on
The claim: an epoch naming no side of a fork on a holder it boxes is blocked on every side. It holds by the rotation duty (built: notes/forks-principle.md, The rotation duty): at a node holding a fork, every current epoch of the forked thing naming no side as its reading takes it is blocked until the node rotates it, so what boxes the thing is blocked through the box, whichever lowering stands there (a key's removal and a lowering to a role depart nothing). `FN_nolemma` shows the rules fail `Served` without it; `FN_onesided` (no duty) fails, `FN_named` (the duty) passes. Tested: engine `rotation::tests_forks::a_fork_blocks_what_boxes_its_thing_on_every_side` and its key and lowering-to-a-role variants, judged by `blocked_epoch` at nodes on each side and in a trial of the other, derived epochs at the epoch of their mint admin they derive from.

A derived epoch is blocked where its epoch of the mint admin is (spec/keys.md §11; `rotation::tests_forks::a_derived_epoch_is_blocked_where_its_root_is`).

## What building it needs
- **The model first**: `ForkNamed` has no pending node (notes/forks.md, Pending and ending: it too changes what an epoch's side means at a node, and walks per side) and covers epochs alone; a role entry's own side (Each operation) is defined nowhere yet. Both go in the model before code.
- **Names to sides**: a fork's trusted side is named by its R, its untrusted side by each lowering in `Timeline::cannot_stand_beside` of R; an epoch's names are `members::named_fork_lowerings`, a derived epoch's its root's (`Core::derivation`).
- **Path sides**: built nowhere. Per fork on the rotation commit's path (`members::commit_rests`), the side the path holds under: the walk with that fork trusted and untrusted, two walks per fork, never per assignment.
- **Head rule**: `heads::head_of` drops only `uncovered` epochs; one blocked by the duty (`members::fork_unnamed`), and a derived head key whose root is so blocked (`heads::derived_write_keys`), still counts. The exact reading the model compares with (`Head(s)`) drops them.

## Costs (accepted by Tess)
- A side with no rotation since a fork cannot open at stores until it rotates; it still fetches the entries that catch it up, and its writers are already blocked.
- A writer that has not heard of a fork has its stamps under the old epoch refused, as at any departure.
- A removed party with k rotations naming distinct sides costs k walks per change of the grants: work in proportion to what it delivers, not to the change; a shared or incremental walk is left.

## Rejected
- A store keeping one side like any node: one holding both lowerings with no order takes the walk's side, the backdater's, where every rotation of the honest party is invalid (`FT_text`).
- The peer stating its side at the open: each peer shows its trust set to every store, store-to-store pulls have none to give, and "an entry no side takes may be deleted" cannot be checked.
- Rotations stating their side (`ForkSides` `stated`): the cliff moves to the count of rotators, with a privacy cost, a duty, and a side with no rotator unserved.
- Enumerating only coherent sides: a removed party's own forks collapse where the honest removal is trusted, but parties it grants removing each other give 2^k distinct sides.
