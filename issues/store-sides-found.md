# A store's sides are enumerated
> Summary: A node keeping a thing in a blind store tries every assignment of trust over the forks reaching it up to `SIDES_MAX`, so a side trusting seven or more of them goes unserved, and a removed admin adds forks by signing backdated lowerings. An arbitrary cap an attacker can push toward: a bug. Direction (modelled, `ForkNamed`, pending nodes and role entries included): judge each operation by its own side, names and path; it needs the rotation duty over every carried lowering (built), path sides and the head dropping blocked epochs.
> Priority: normal
> Tags: engine, sync, keys, security

notes/forks-store.md (`SIDES_MAX`). Models: core/test/tla/forks/README.md (Which sides a store serves; A store judging by an epoch's own side).

## The direction (modelled: `ForkNamed`, every invariant exact but `FN_nb_cover`)
- **Own side** of an epoch or role entry: its side of each fork its names give (spec/keys.md §5; an epoch's are `members::named_fork_lowerings`, a derived epoch's its root's), and of each fork on its commit's stated path, the side the path holds under (`members::commit_rests`). Every other fork is read the node's own way; no answer depends on that choice. A pending node is judged the same way: its recorded sides are only its own way.
- **Head**: an epoch current and not blocked on its own side, superseded there only by an epoch agreeing with its sides and naming no fork it does not. Blocked counts the rotation duty, a box to a forked holder's blocked keyset, and a derived epoch's root.
- **Each operation**: a stamp by its key's epoch; an open, and the peer's role, by its sync epoch; a Delete under key k of an entry x where k is a head on the side both their own sides give (`FN_nb_key` fails judging at k's side alone), or no side takes x; whether a role commit gives, and an epoch's superseding entries, by their own sides.

No enumeration and no `SIDES_MAX`: one walk per distinct own side among the held epochs and role commits, per change of the thing's grants, each side's reading kept and moved by what changed, not tried anew per change (issues/store-readings-rejudge-whole-node.md). spec/sync-store.md §3 Readings becomes "judged by its own side"; "Stores serve every side" (notes/forks-principle.md property 6) becomes "every side whose epochs are not blocked".

## What it rests on
- **The rotation duty over every carried lowering** (built: notes/forks-principle.md, The rotation duty): honest epochs name only forks that block what they key, or the epoch each side's rotation supersedes stays a head (`FN_nb_carry`).
- **Path sides**: needed (`FN_namesonly` fails `Lineage`): an epoch or role entry valid on one side by its path alone is taken there. The model reads a path's side as one literal per fork (a conjunction); the walk under each side of a fork on the path, the others at the node's own reading, gives it while no lowering's validity rests on another fork. Unchecked against the walk where it does.
- **The head rule in the engine**: `heads::head_of` drops only `uncovered` epochs; one blocked by the duty (`members::fork_unnamed`), through a box, or a derived head key whose root is blocked (`heads::derived_write_keys`) still counts (`FN_duty_head`, `FN_derived` fail `NoExtra`). spec/sync-store.md §3 Head names only departures.

## Open
- A box put later (`members::late_stale`) blocks an epoch only where it names a fork lowering the epoch does not; since the duty covers every carried lowering, nearly every such epoch is blocked by the duty already (`a_box_put_before_the_fork_was_held_is_stale_once_it_is` no longer tells them apart). What stays: a lowering no rotation of the thing carries (its party keeps the role by another route). Whether Stale's fork clause can go is unchecked.
- `FN_nb_cover`: an epoch every side supersedes, each by an epoch naming a side of a fork it does not name and that blocks nothing for its role, stays a head at the node. Telling is a covering question over those forks, exponential in them. Only a keyset carrying a lowering its rotation would not carry makes such an epoch (a party keeping its role by another route), by a party that may rotate the role on those sides; entries the node takes under the stale head are taken by the sides on which its epoch is established.

## Costs (accepted by Tess)
- A side with no rotation since a fork cannot open at stores until it rotates; it still fetches the entries that catch it up, and its writers are already blocked.
- A writer that has not heard of a fork has its stamps under the old epoch refused, as at any departure.
- A removed party with k rotations naming distinct sides costs k walks per change of the grants: work in proportion to what it delivers, not to the change; a shared or incremental walk is left.

## Rejected
- A store keeping one side like any node: one holding both lowerings with no order takes the walk's side, the backdater's, where every rotation of the honest party is invalid (`FT_text`).
- The peer stating its side at the open: each peer shows its trust set to every store, store-to-store pulls have none to give, and "an entry no side takes may be deleted" cannot be checked.
- Rotations stating their side (`ForkSides` `stated`): the cliff moves to the count of rotators, with a privacy cost, a duty, and a side with no rotator unserved.
- Enumerating only coherent sides: a removed party's own forks collapse where the honest removal is trusted, but parties it grants removing each other give 2^k distinct sides.
