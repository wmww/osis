# Sync: the engine's facade
> Summary: `osis_engine::sync`, most of what sync reads the engine through: how bodies are sealed, waits for blobs, what certificates a unit carries, the tables the engine keeps for sync. Each call's contract is its rustdoc.

**Principle**: sync reads the engine's judgements as values, never `Core`, its indexes or a commit's `Meta`. Every value call is a memo or reads stamped rows (notes/engine.md, Per-key rows), so a module reading it depends on exactly what the engine read. `Engine::follow` refreshes the rows once per settle round, never inside a transaction.

- **Sealing**: `seal_body` is the only fresh encryption of a body, and `rewrap` logs a held blob under another unit. Both encrypt only under the newest key of the thing, and not while its rotation is due (spec/keys.md §10). `may_log` is true exactly where one of them would pass the body on.
- **Blob waits**: each waiting part keeps only the edge of its walk (`apply/walks.rs`), indexed by the blob it lacks. So many commits over one held tree cost an edge each, and a page costs one walk step, whatever order a server sends them in. A part is not decoded until it has every blob.
- **Loose records**: a creation or actor record nothing here awaits (each of a few keys at most) is held in memory, carried by its blob's store entry, and learned once something awaits it.
- **Certificates**: what a unit carries beside its bodies (spec/sync-judgement.md §2) is a function of what the node holds and the unit, the same at every node judging it. If it depended on the node, two honest nodes would delete each other's copies for ever. Content never reads them. Records travel in one blob per unit and kind.
- **Passes** (`cp/`): the last complete pass per unit. A want for one has a place in an order shared with arrivals, so only a pass begun after its cause meets it, whatever the clock reads.
- **Dial peers**: the `dial.0` entries of a unit's thing. `publish_dial` writes this node's.
