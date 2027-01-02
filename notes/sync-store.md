# Sync: store
> Summary: osis-sync's `store` module, the one store of ciphertext per node: its durable and memory parts, blobs the engine makes again, whose entries they are, parked entries, caps, what peers can make it keep.

Spec: spec/sync-store.md §5-§6. Layouts and shape: the module docs of core/sync/src/store/ (mod.rs, rows.rs, entries.rs). Underneath: notes/local-store.md.

**Principle**: one store of ciphertext per node, every operation one transaction, every change stamped. It shreds what it removes or replaces, the rows naming a unit too (notes/local-store.md, Shred semantics), since a node keeping one unit in a blind store may read others on the same machine.

## Two parts
A durable store, and one in memory for ephemeral entries. The blob's class says which. The node log and peer records are the durable part's alone. They are two stores because the engine's open transaction may hold no memory rows.

## Rows other modules keep
A module keeps rows on a peer's record under its own tag. They go with the record, and with their unit. A row about one blob is found by the blob alone too, so what sources show of a blob costs what they show, however many units are synced.

## Blobs the engine makes again
A commit blob the engine can make from what it holds keeps no bytes here, only its length (notes/engine-store.md, Blob seals). Every reader of bytes goes through `store::blob_bytes`. Before the engine changes what made a blob it gives the bytes back (`CipherStore::unmade`). So with the open blob of what a succession tells, made from the engine's row of it (`actors::Tolds`).

## Own entries
When the engine forgets a commit, the node's own entries of its blobs go too, under every unit, with no marker. Lost access is the exception: the entries stay as ciphertext for the access to return.

## Parked entries
The store's form of notes/sync.md, Arriving early: the doc of `follow.rs`. An entry that did not open waits for its unit's keys. What an opened one left sealed is the engine's to ask for again (`Engine::redeliver_feed`).

## Caps
Only units kept in a blind store have caps (`caps^.0`). Role entries count toward none. Past the total, the unit using most gives way, oldest first. No cap covers the whole node (issues/resource-limits.md).

**In a fork of a writer's keys** the unit's room goes by side (`sides.rs`, spec/sync-store.md §5 Sides). Whom an entry counts to is a row beside it (`Charge`); which side that is on is asked of the engine as room is short (`Engine::sides_of`), so nothing is moved as a fork comes, grows or ends.
- **Why by order**: a store sees keys alone, and k sets made up look like k honest ones. Equal shares, or "who uses most gives way", leave the honest side one in k + 1. When each came to the store is all that whoever makes sets later cannot change.
- **Why not first come, all**: where the hostile set came first the honest side would have nothing.
- **What stays**: whoever made k successions before the honest one came leaves that a share of 2^-k beside what is free. Honest nodes go on having what the store refuses, and an admin of the thing who is on no side may grant a new actor.

## What peers can make it keep
- A delete of something not held writes nothing, so deletion markers never outnumber what was held.
- A peer's stamp that does not verify replaces none held.
