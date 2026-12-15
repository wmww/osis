# Sync: the engine's facade
> Summary: `osis_engine::sync`, most of what sync reads the engine through: how bodies are sealed, values kept per key, waits for blobs, what certificates a unit carries, the tables the engine keeps for sync. Each call's contract is its rustdoc.

**Principle**: sync reads the engine's judgements as values, never `Core`, its indexes or a commit's `Meta`. Most are here; sync also calls other `Engine` methods (issues/core-structure.md). Every value call is a memo or reads stamped rows, so a module reading it depends on exactly what the engine read. `Engine::follow` refreshes the rows once per settle round, never inside a transaction.

## Sealing
- `seal_body` is the only fresh encryption of a body, and `rewrap` logs a held blob under another unit. Both wrap by `wrap_secret`, which gives nothing under a blocked epoch (spec/keys.md §11). `may_log` is true exactly where one of them would pass the body on.
- Sealing each section under the epoch it was opened under is safe too, but a second rule beside spec/keys.md §17.

## Per-key rows
Values derived from walks that move far more often than the answer are kept per key (notes/engine.md, Per-key rows): a unit's certificates, a commit's body in a unit, whether an epoch is blocked, how each unit is synced.

## Pending
Every stored copy is a key of the pend table (notes/engine-verdicts.md), so whatever moves an input examines it again. Outside that table stand blob waits, and boxes refused by the budget for reading-only secrets, which are read again as room comes.

## Blob waits
Each waiting part keeps only the edge of its walk (`apply/walks.rs`), indexed by the blob it lacks. So many commits over one held tree cost an edge each, and a page costs one walk step, whatever order a server sends them in. A part is not decoded until it has every blob.

**Loose records**: a record nothing here awaits is held in memory, carried by its blob's store entry, and learned once something awaits it.

## Certificate bodies
What a unit carries beside its bodies (spec/sync-judgement.md §2) is a function of what the node holds and the unit, the same at every node judging it. If it depended on the node, two honest nodes would delete each other's copies for ever. Content never reads the certificates.

## Certificate blobs
Records travel in one blob per unit and kind (spec/sync-judgement.md §1). Nothing logs one again because a store shows it deleted: a store also drops entries for room, and logging again each time would storm (issues/cert-blob-hostile-delete.md).

## Engine tables kept for sync
- **Passes** (`cp/`): the last complete pass per unit. A want for one has a place in an order shared with arrivals, so only a pass begun after its cause meets it, whatever the clock reads.
- Falls, self-removals waiting to go out, and what was checked of each blob.
- **Dial peers**: the `dial.0` entries of a unit's thing. `publish_dial` writes this node's.
