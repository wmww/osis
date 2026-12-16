# Sync: store
> Summary: osis-sync's `store` module, the one store of ciphertext per node: its durable and memory parts, blobs the engine makes again, whose entries they are, parked entries, caps, what peers can make it keep.

Spec: spec/sync-store.md §5-§6. Layouts and shape: the module docs of core/sync/src/store/ (mod.rs, rows.rs, entries.rs). Underneath: notes/local-store.md.

**Principle**: one store of ciphertext per node, every operation one transaction, every change stamped. It shreds what it removes, since a node keeping one unit in a blind store may read others on the same machine.

## Two parts
A durable store, and one in memory for ephemeral entries. The blob's class says which. Heads, the node log and peer records are the durable part's alone. They are two stores because the engine's open transaction may hold no memory rows.

## Rows other modules keep
A module keeps rows on a peer's record under its own tag. They go with the record.

## Blobs the engine makes again
A commit blob the engine can make from what it holds keeps no bytes here, only its length (notes/engine-store.md, Blob seals). Every reader of bytes goes through `store::blob_bytes`. Before the engine changes what made a blob it gives the bytes back (`CipherStore::unmade`).

## Own entries
When the engine forgets a commit, the node's own entries of its blobs go too, under every unit, with no marker. Lost access is the exception: the entries stay as ciphertext for the access to return.

## Parked entries
The store's form of notes/sync.md, Arriving early: the doc of `follow.rs`. An entry that did not open waits for its unit's secrets. One with a sealed section waits for that section's thing to be held or its secrets to grow. A certificate blob of this node's own waits for nothing.

A pending commit's copy stays in the engine only while an entry or a showing source carries it (notes/pending.md).

## Caps
Only units kept in a blind store have caps (`caps^.0`). Role entries count toward none. Past the total, the unit using most gives way, oldest first. No cap covers the whole node (issues/resource-limits.md).

## What peers can make it keep
- A delete of something not held writes nothing, so deletion markers never outnumber what was held.
- **Stamp verdicts**: a stamp is checked once, where the entry enters, and the key it was checked under is kept. It counts only while the head has that key.
- A peer's stamp that does not verify replaces none held.
- Entries a reader pulls are kept with no bound per peer. Deposits have a budget (notes/sync-deposits.md).

## A reader's store
It keeps a writer's blob as it came, and passes that on. It encrypts afresh only where spec/crypto.md §4 requires.
