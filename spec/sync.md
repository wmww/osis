# Sync
> Summary: Overview of sync: how it goes from a write to every node that holds the thing, its words (unit, entry, peer, source, writer), what every node does alike, what a peer's word is worth, and the two ways a node holds a thing.

**Principle**: every node runs the same rules. A thing's own data says who gets it and in what form; no peer is trusted for more than handing over bytes.

## 1. How it goes
1. **What a node holds** follows from its node root: every thing its strongs reach, as far as the node has a role there (spec/sync-set.md).
2. **Meeting**: two nodes connect, each proves one actor it acts as, and each reads from the grants it holds what that gives the other (spec/sync-opens.md).
3. **Sharing**: each names what it may give the other and what it wants. What both name they sync, over that one connection (spec/sync-opens.md §4).
4. **Pulling**: each reads the other's log of what it holds, from where it last stopped, and fetches what it lacks (spec/sync-streams.md).
5. **Judging**: a node that reads a thing opens what came, checks it and decides itself what to keep (spec/sync-judgement.md). A node that cannot read it checks only that a writer of the thing vouches for it (spec/sync-store.md).
6. **Leaving**: data goes when it expires, is purged, or a snapshot stands in for it (spec/sync-compaction.md).
7. **Status** says what the nodes connected now have of it (spec/sync-status.md).

### Words
- **Address** of a thing X: `kdf("address", tid)` (spec/wire.md §8). Things are named by it on the wire.
- **Unit**: what nodes sync under one name, a thing's address and a kind:
  - a **thing unit**: one thing's data, for the nodes that read it;
  - a **kept unit**: the data of a thing T and of what T's readers reach from it, as one bag, for the nodes that keep T in a blind store (spec/sync-set.md §2 Units);
  - a **key unit**: an actor's creation record and successions, in the open (spec/actors.md §1).
- **Entry**: a blob held under a unit in a node's store, with the wrap that gives its key and, where it has one, a stamp. To **log** an entry is to write it in the node's own store. A peer **pulls** what it lacks; an entry is **held at** a peer when this node knows it there (spec/sync-judgement.md §4 `known`).
- **Role entry**: an entry that every node holding its unit can open: the thing's role commits and creation record (spec/sync-store.md §2).
- **Peer**: a node this node has a connection to. A **source** of unit S: a peer sharing S on a connection up now.
- **Writer** of a unit: a node one of whose actors has write or above on the unit's thing. It **stamps** entries for the nodes that cannot read them (spec/sync-store.md §4).

## 2. One kind of node
- Whether a node reads data is a property of the pair (node, thing), never of the node. No node is a server, relay or home by kind, and every feature works without one and without internet.
- **Every reader of a thing syncs it with every other**: two nodes reading X share X's thing unit on every connection between them, whatever brought X to each.
- A node keeps one store of ciphertext, serves each unit in it to every peer sharing the unit, and pulls the unit from every source, whoever dialed. Its store changes only by its own judgement and by the Deletes it takes (spec/sync-store.md §4). A node keeping T in a blind store may hold the only copy, and never waits for T's readers.
- **A peer's word** says only what that peer holds. Identity comes from proofs on the connection; authorization, content and deletion from signed data the node checks itself.
- **Bounded input**: bad bytes are ignored, and every message costs bounded work (spec/wire.md §12).
  - What a node holds of an input is bounded by the bytes its author delivered for it, never by what they name.
  - A read of a value or aspect takes a bound `b` (local policy) and holds in proportion to `b`: past it the read fails as too large, which says nothing against the input.
- **Transport boundary**: sync sees only connections, each with a transport key per side and a rank, and the dial candidates discovery finds (spec/sync-transport.md §1). No rule depends on how a peer is reached.
- **Work in proportion to change**: every rule is driven by events (an entry, key, grant, closure or connection change), and each event re-judges only what it touches. Nothing re-derives a whole unit, store or connection on a timer; an idle node does no work per unit.

## 3. Holdings
A node holds thing T by the best role T's grants give an actor of its own (spec/sync-opens.md §2) or the public (spec/sync-set.md §2):
- **Read**, at read or above, whether or not it can open T's keys yet. It holds T's thing unit and judges every entry of it by the full rules (spec/sync-judgement.md §3-§5). While it serves a blind store of T it holds T's kept unit too.
- **Kept in a blind store**, at sync. It holds T's kept unit and judges only T's grants, its actors' keys and signatures (spec/sync-judgement.md §6).

A change between the two never empties the store.
