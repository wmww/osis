# Derived values rerun on reads wider than their answer
> Summary: Values that record what they read (notes/engine.md, Derived values) but read more than decides them, so they rerun on changes that cannot move them: in the engine, sync's read, status, the grants watches, failed addenda.
> Priority: low
> Tags: engine, sync, osis, performance, tests

A face of issues/work-grows-past-change.md. The fix is always to narrow the read to what decides the answer, never to settle less often. To find a cause: `costs` counts each key that settled to the value it had, by the container that moved (`"{name} unchanged <- {container}"`).

- **Aspect state rows are stamped per aspect**, so a join moves every part's replaced-at date there. Better: stamp a date by the positions it read.
- `body_facts` tries every snapshot ever held of an aspect against each body.
- **Not memos at all**, derived at each ask: `State::keys_open`, `roster_of`, `readable_by`, `part_body`.
- **Sync read**: about a seventh of its judgements when granting give the answer it had. `Live::held_blobs` scans every unit naming a blob, so a copy logged under one unit moves the judgement under each. Better: a store read of "some unit carrying this body holds an entry of the blob", stamped so that a second such entry moves nothing.
- **A commit on many things is one stamp**, so letting go of one of its parts judges it again under every other unit it is on: a revoke of n things made by one commit takes about n/50 steps, each judging n. Better: the parts stamped each alone. Guards: `read::a_new_unit_judges_nothing_again_under_the_others`, `growth::flat_work`.
- **Status counts a blind store's lack over the whole unit** whenever an entry moves, so a first sync of a large unit costs entries times settles. Only the display uses it: count when asked, or from the differences.
- **A watch on a thing's grants** listens to every role change in the process (`watch.rs`, `slots`). Better: the thing's roles, or the subscriber's role on it, as `role_on` does.
- **A failed addendum** has no reads, so `addenda::decide_due` tries it again each transaction.
- **The routine prune of removal stamps** makes judgements run again, and checks every reader of an absent row. Better: bound the stamps by the readers too.

Not checked since a13a8d32c7.
