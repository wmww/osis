# Sync: overview
> Summary: Map of osis sync as built: the principle, the crates, how a write reaches a peer, what waits for what, and the index of the sync notes.

The rules: spec/sync.md and spec/sync-*.md; bytes: spec/wire.md.

## Principle
The engine owns plaintext and every judgement of what a thing carries. Sync owns ciphertext, connections and what peers showed. Sync reads the engine through `Engine` methods, most of them the facade's (notes/sync-facade.md), and the engine calls nothing of sync's. Every rule is driven by change, so an idle node does no work per unit.

There is one kind of node. For each unit, a node reads it, keeps it in a blind store, holds it as an actor's permissions unit, open to anyone, wants it (its roster not held yet), or does not hold it (`osis_engine::sync::Holding`).

## Crates
- **osis-sync**: one step with no I/O. A module per area, each owning its state: `session`, `opens`, `store`, `read`, `leave`, `streams`, `redeem`, `status`, `life`, `driver`. Module docs say what each does; the notes below say why.
- **osis-engine `sync`**: the facade. **osis-proto**: message codecs and limits. **osis-blob**: blob prefix, wraps, stamps, links. **osis-transport**: connections. **osis** steps a `Node` per handle.

## How a write reaches a peer
1. The app writes; the engine commits; the handle calls `handle(Wrote)`.
2. `read` judges the commit's bodies per unit and logs an entry in the store, stamped where a blind store is to take it and this node writes the thing.
3. On each connection sharing the unit, `streams` pushes it to a peer that follows, with small bodies inline.
4. The peer opens the entry, which gives the engine the commit, or, as a blind store, checks the stamp. It then stores its cursor and reports.
5. `status` at the writer counts the commit as held elsewhere.

## Arriving early
**An item that arrives before what it needs parks under the one thing it awaits, and that thing arriving wakes only what is parked under it.** No layer grows its own wait and retry.
- In the engine, a pending commit's verdict records what it read (notes/pending.md).
- In sync, what is awaited is always a value of the facade, so a waiting item is an `Effects` key that read it. Where many entries await one value, the value is one key and the entries a set under it (`store::follow`, `Shut`).
- Waits on a peer are back-offs and timers instead.

## Classes
Each statement of a unit says how its side holds it: reader, store, open (a permissions unit), or wanting it (`osis_proto::SourceClass`). Every rule reading a source goes by that. A change of class is a leave and a join, and the unit is read from the start.

A permissions unit is named to a peer to which this node names a thing that reaches its actor, to one to which it names a wanted thing where it acts through that actor itself, and in answer to a peer that names it (`opens/share.rs`; spec/sync-opens.md §4 Naming). One named in answer alone counts for nothing: nobody waits for it (`Record::asides`). So nothing this node learned elsewhere of the roster of a thing it wants is told to a peer.

## The sync notes
- One per module: notes/sync-driver.md (and sessions), sync-opens.md, sync-store.md, sync-read.md, sync-leave.md, sync-streams.md, sync-status.md.
- Why the design is so: notes/sync-reasons.md, notes/sync-convergence.md, notes/convergence-design.md, notes/networking.md. Rejected: notes/sync-unit-scope.md.
- Tests: notes/sync-test-harness.md. Open: issues/sync-unbuilt.md (per module), issues/sync-tests-owed.md.
