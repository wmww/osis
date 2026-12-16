# Derived values rerun on reads wider than their answer
> Summary: Values that record what they read (notes/engine.md, Derived values) but read more than decides them, so they rerun on changes that cannot move them: in the engine, sync's read, status, the grants watches, failed addenda and the stub covering.
> Priority: low
> Tags: engine, sync, osis, performance, tests

A face of issues/work-grows-past-change.md. The fix is always to narrow the read to what decides the answer, never to settle less often, which only hides the cost. To find a cause: `costs` counts each key that settled to the value it had, by the container that moved (`"{name} unchanged <- {container}"`).

## Engine
- **Aspect state rows are stamped per aspect**, so a join moves every part's replaced-at date there. Better: stamp a date by the positions it read.
- **Reads of a thing's whole component** by `rotation due`, `reseal: scan` and `may_rotate`, though they only bound the clock.
- `epochs` reruns on any change of `ix.secrets`. `body_facts` tries every snapshot ever held of an aspect against each body.
- **Not memos at all**, derived at each ask: `blocked_roles_of`, `upkeep`, `rotation_due`, `reseal_candidates`, `Core::keys_open`, `finalizable`, `roster_of`, `certs::destroyed_upstream`, `part_body`. `readable_by` cannot be one yet: it reads unstamped state.
- **Debug comparisons** cost a few percent of test time (`apply::check_rebuilt` after every changing transaction).

## Sync read judges again with the answer it had
About a seventh of its judgements when granting. The one cause that grows: `Live::held_blobs` scans every unit naming a blob, so a certificate copy logged under one unit moves the judgement under each. What would hold: a store read of "some unit carrying this body holds an entry of the blob", stamped so that a second such entry moves nothing. Rejected: keeping the answer as a row per commit (it costs more elsewhere).

Guards: `read::a_new_unit_judges_nothing_again_under_the_others`, `growth::flat_work`.

## Status counts a source's lack whole
What a blind store lacks of a unit is counted again over the whole unit whenever an entry moves, whether or not anyone reads status. So a first sync of a large unit costs entries times settles. Only the display uses it. Fix: keep the count from the differences, at the cost of a key per entry, or count when asked.

## Grants watches wake on every role change
A watch on a thing's grants shows them only to a reader, and a role change elsewhere may give or take that. So it listens to every role change in the process (`watch.rs`, `slots`). Fix: wake on a change of the thing's roles, or of the subscriber's role on it, as `role_on` does.

## A failed addendum is decided again every transaction
A decision that waits is stamped by its reads. One that failed has none, so `addenda::decide_due` tries it again each time. Fix: let it wait for a change of what it read.

## Serving holder stubs walks shared things
`Core::stub_covering_now` walks every shared thing it reaches whenever one moves, for a node thing all its account's. Things shared with nobody cost nothing (engine `scale::a_node_things_stub_covering_is_flat_in_unshared_things`). Fix: keep, per thing, the sharing points on which it holds sync or more. A recursive memo cannot: grants form cycles.

## Pruning removal stamps
The routine prune of a store table's removal stamps makes judgements run again though nothing they read changed, and checks every reader of an absent row. Fix: bound the stamps by the readers too.

Not checked since a13a8d32c7.
