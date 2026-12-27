# Sync: read
> Summary: osis-sync's `read` module, which judges every held body under a read unit: why each wait exists, what the own store logs and drops, what goes to other stores, record blobs, pieces and repair, what a node checked of a blob.

Spec: spec/sync-judgement.md, spec/sync-compaction.md §1. Why the rules are so: notes/sync-convergence.md. The two judgements (`judge::body`, `judge::toward`): the module doc of core/sync/src/read/mod.rs.

## State
Nothing durable but what was logged again at each source, so a start judges every held commit once and replays what each source showed. An act owed to a source belongs to its record, not to a connection, so it goes when the source returns. Only a source that is a store is owed anything: a reader is sent nothing on the strength of rows.

## Waits
Each wait stops a known loop or loss.
- **First sync**: another's body is logged only once the unit's first sync ended. Logging at once makes a newcomer's own copies of everything, which the others then delete.
- **Outside S**: a body judged to be in no unit waits for a complete pass before its entry leaves, since roles and references arriving later may put it there. It then leaves with no marker, so a wrong judgement only costs a fetch.
- **Unjudged**: an own entry of a commit still pending leaves after the passes in flight (notes/pending.md).
- **Resting on a verdict**: a delete at a store that rests on a purge or cover waits for a pass begun after that verdict last turned. It waits on those verdicts alone, or a peer could hold it back for good by sending invalid snapshots.
- **Role entries first**: a delete waits for this node's own role commits. Otherwise a node lacking a revoke deletes what others logged again because of it.
- **Inputs first**: a delete or a logging again waits while the source shows an entry this node wants (notes/convergence-design.md).

## Own store
- **Logs** each body that must be held and has no standing entry: the held blob as it came, else a fresh encryption. One settle logs in commit order, so a revoke goes before what was written after it.
- **Drops** what must not be held. A body judged invalid leaves with no marker.
- **Stamps**: where this node writes the unit, an entry stands only under its stamp, put on in place.
- An entry wrapped under a key this node no longer counts (it took the other side of a fork) is no log. It leaves once the body is logged again.
- **Fetching again**: a missing body is taken from the store's own entries, else from a source showing it, else asked of every reader by ID. A thing reached again is not read from the start where nothing of it can have been forgotten: its record first came since a complete pass last ended here.
- **Local**: covered parts drop past their keep bound, and a commit is forgotten once nothing names it.

## Toward other stores
Deletes are signed along the writer's path, which a store judges by the grants it holds now, so a lowered writer deletes nothing. A covered body is deleted only `MAX_DRIFT` after its keep bound, and never because it is invalid.

## Record blobs
A unit carries its own thing's creation record in the clear, and a kept unit that of each other thing sealed, one blob each.
- **Nodes that log one at once make the same blob**, so nothing competes. Its key comes from a roles secret: from the record alone, or from the thing's dedup secret, which a blind store has, a store that knows a thing's record could tell that the thing is there.
- **Two blobs of one record** come of logging it under two keys around a rotation, or again after a delete. The lower ID stays, as for any duplicate.
- **Logging and deleting wait for a pass** begun after what the unit carries last moved: a node holding part of it would delete what others need.
- A blob whose record something here awaits is always taken, from this node's own store too: a thing released and reached again has its record there and nowhere else.

## Pieces, repair, freed links
- A piece of a large value is keyed by its blob, not by a link to it.
- A piece nothing links any more stays followed until its blob is released. An edit's body usually arrives before its new root, and the old tree would otherwise be judged twice.
- **Repair** (spec/sync-store.md §1): a piece that a source shows deleted and none shows present is lost, and its position is written again. A repair is never repaired by way of itself, so a store refusing each encryption cannot force commits for ever.
- **Freed links**: the own entry goes, and each store gets a delete naming the piece salt (notes/engine-paged.md, Freed links and repair).

## Checked blob rows
Duplicates and losers are judged only by what this node checked: the parts it opened, and a digest of each section it could not. So a forged section never makes it delete a genuine blob. The cost: two genuine encryptions it cannot open in full both stay, until a writer that can judges them.

Not built: issues/sync-unbuilt.md.
