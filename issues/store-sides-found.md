# A store's sides are enumerated
> Summary: A node keeping a thing unread tries every assignment of trust over the fights reaching it up to `SIDES_MAX`, so a side trusting seven or more of them goes unserved, and a removed admin adds fights by signing backdated lowerings. An arbitrary cap an attacker can push toward: a bug. Direction: judge each operation by the side its own epoch names (modelled, `ForkNamed`), which rests on one claim about blocked epochs not yet tested.
> Priority: normal
> Tags: engine, sync, keys, security

notes/store-sides-design.md (`SIDES_MAX`). Models: core/test/tla/forks/README.md (Which sides a store serves; A store judging by an epoch's own side).

## The direction
- **An epoch's own side**: its side of each fight its names give (spec/keys.md §5), and, for each fight on the stated path the path condition reads (spec/keys.md §9 Established: its rotation commit's, or where the store lacks that header a `secrets.0` snapshot's keying it), the side under which that path holds, for validity and for keys (the grants it runs through taken in for keys, which reads the boxes and records of their writes, `members::path_waits`). An epoch keyed by several snapshots has a side per snapshot path: the model must say whether the store takes their union or any one. Judged by its own rotation commit alone (issues/keys-epoch-judged-by-its-rotation-commit.md), an epoch has one path and the question goes. Every other fight is read the store's own way; any fixed choice gives the same answers.
- **Head**: an epoch is a head at the store where it is a head on its own side.
- **Each operation by the side of the epoch it names**: a stamp by its key's epoch; an open, and the peer's role on the thing, by its sync epoch; a Delete under key k where the entry's epoch is established on k's epoch's side, or not established even on its own; a role entry by its commit's own side.
- **Head rule**: at a node keeping a thing unread, an epoch blocked by a fight's departure is no head, as one blocked by a departure from the thing itself already is.

No enumeration and no `SIDES_MAX`: one walk and trial per distinct own side among the held epochs and role commits, per change of the thing's grants. `sides::Readings` becomes one reading per distinct own side; spec/sync-store.md §3 Readings becomes "judged by the epoch's own side". "Stores serve every side" (notes/forks-principle.md property 6) becomes "every side whose epochs are not blocked".

## What it rests on
Every side applies one lowering of each fight, so each fight is a departure on every side, from a holder that every epoch of the roles it holds boxes. So an epoch naming no side of a fight on such a holder is blocked on every side, and an epoch that can be a head anywhere names its side of every fight that matters to it. Read from the spec, not tested; `FN_nolemma` shows the rules fail `Served` without it. Before building: an engine test that a fight on a holder blocks every epoch of that holder's roles from before the fight, on every side. Cases to check there: derived epochs, holders with no box (the public, link keys), and walk shapes where a fight's untrusted side applies no lowering.

## Costs
- A side with no rotation since a fight cannot open at stores until it rotates; it still fetches the entries that catch it up, and its writers are already blocked. Tess has not been asked this as a call of its own.
- A writer that has not heard of a fight has its stamps under the old epoch refused, as at any departure.
- A removed party with k rotations naming distinct sides costs k walks per change of the grants: work in proportion to what it delivers, not to the change; a shared or incremental walk is left.

## Rejected
- A store keeping one side like any node: one holding both lowerings with no order takes the walk's side, the backdater's, where every rotation of the honest party is invalid (`FT_text`).
- The peer stating its side at the open: each peer shows its trust set to every store, store-to-store pulls have none to give, and "an entry no side takes may be deleted" cannot be checked.
- Rotations stating their side (`ForkSides` `stated`): the cliff moves to the count of rotators, with a privacy cost, a duty, and a side with no rotator unserved.
- Enumerating only coherent sides: a removed party's own fights collapse where the honest removal is trusted, but parties it grants fighting each other give 2^k distinct sides.

Build with issues/no-order-takes-the-backdaters-side.md: both change what an epoch's side means at a node and both walk per side, so they are modelled together first.
