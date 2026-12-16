# Sync
> Summary: Overview of sync: its words (addresses, thing units and kept units, entries), the one-node model and what a peer can and cannot do, how a node holds a thing (read, or kept in a blind store).

## 1. Words
- **Address** of a thing X: `kdf("address", tid)` (spec/wire.md §8), the same for X's life.
- **Unit**: what nodes sync under one name, X's address and a kind (spec/wire.md §8): X's **thing unit** (X's own entries) or T's **kept unit** (the entries of T's readable closure, as one bag), each holding the bodies of its **scope** (spec/sync-set.md §2 Units); or an actor's **log unit**, which holds no body: its role commits as the nodes judging by it are shown them (spec/sync-judgement.md §2 Logs).
- **Entry**: a blob held under a unit in a node's own store, with its wrap and its stamp, where it has one (spec/sync-store.md §5). A node **logs** an entry in its own store; an entry is **held at** a peer when this node knows it there (spec/sync-judgement.md §4 `known`); a peer **pulls** what it lacks.
- **Peer**: another node a node has a connection to. A peer is served a thing by the role its proofs give it there (spec/sync-opens.md §3). A **source** of unit S at a node: a peer sharing S on a connection up now. Connections, peers and sources are the only network roles; no node is of a kind.
- **Node closure**: what a node holds, walked from its node thing by strongs (spec/sync-set.md §2); its **sync set** is the units it syncs.
- **Writer** of a unit S: a node whose role on S's thing is write or above; it **stamps** entries there for nodes that keep S in a blind store (spec/sync-store.md §4).
- **Role entry**: an entry any node holding its unit opens: the roster of the unit's thing and what judges it (spec/sync-store.md §2).

## 2. One kind of node
- Every node runs the same protocol and the same rules. Whether a node reads data is a property of the pair (node, thing), never of the node: per thing T a node holds T **read**, **kept in a blind store**, or not at all (§3).
- Every node holding unit S keeps one store of S's ciphertext (spec/sync-store.md §5), serves it to every peer sharing S, and pulls S from every source (spec/sync-streams.md §4), whoever dialed. A peer's store changes only by its own judgement of what it pulled and by the Deletes it takes (spec/sync-store.md §4); nothing else writes into another node's store.
- What a node syncs is decided by its node closure alone (spec/sync-set.md §2); which peer it syncs S with is decided by each side alone, by the thing's roster (spec/sync-opens.md §3). No list of peers or of units to serve exists.
- **Every reader of a thing syncs it with every other**: two nodes reading X share X's thing unit on every connection between them, whatever brought X to each and whatever else either holds. No unit carries X for another reader to depend on.
- Every feature works with no server, relay or internet.
- **Unread data**: a node keeping T in a blind store may hold the only copy of T's kept unit, and never waits on T's readers being online. Holding a unit never lets a party delete its entries at a node, make it send them again, or store content there without a writer's stamp. What such a node learns: spec/sync-store.md, Properties. A node limits the storage and rate of what it keeps in a blind store knowing at most the accounts it keeps data for.
- **A peer's word** changes only what that peer holds: identity and authorization come only from proofs on the connection (spec/sync-opens.md §2) and from verified data, and nothing a peer says is taken as identity, authorization or deletion (a stream's `Deleted`, a refusal: spec/sync-streams.md §4 Applying).
- **Bounded input**: bad bytes are ignored, and every message costs bounded work (spec/wire.md §12).
  - What a node holds of an input is bounded by the bytes its author delivered for it, never by what they name: a header holds its lists only as linked to it (spec/wire.md §4 Inline or link), and what a peer names is held once per unit.
  - A read whole (node policy bound `b`) holds at most about `b` of what it reads: a large value at most `b` bytes decoded beside its `b` canonical bytes, whatever its shape; an aspect's state at most `b` bytes as held in memory, loaded piece by piece and refused before the piece that passes it. Past it the read fails as too large (local), not as bad input.
- **What a connection shows**: a connection shows the peer this node's address (a relayed one too: its two sides exchange addresses, spec/sync-transport.md §3) and the units it opens; only a transport below osis, such as an anonymity network, hides them. Under the default policy a node proves its own things and their claimed paths to every peer (spec/sync-opens.md §1 Policy), so any node it connects to, whoever dialed, learns its node thing, its accounts and how many actors it reads.
- **Transport boundary**: sync sees only connections: an ordered, confidential byte stream with an authenticated transport key per side, a rank and a dial by key, and the dial candidates discovery finds (spec/sync-transport.md §1). No rule above that boundary depends on how a peer is reached.
- **Work in proportion to change**: every rule is driven by events (an entry logged, pulled, deleted or expired; a key, roster or closure change; a connection up or down). Each event re-judges only what it touches: the entries of the commits and aspects it changes, the units whose roster or closure it changes, the connections whose shared set it changes. No rule re-derives a whole unit, store or connection on a timer, and an idle node does no per-unit work. Where a rule costs more than the change, its file states the cost.

## 3. Holdings
A node holds thing T, at each moment, by its role on T (spec/sync-set.md §2 The node's role), which it reads from T's roster:
- **Read**, at read or above, whether or not it can open T's keys yet (spec/sync-status.md §4). It holds T's thing unit, judging every entry by the full rules (spec/sync-judgement.md §3-§5), and acts on it. Where it serves a blind store of T it holds T's kept unit too, judged alike (spec/sync-set.md §2 Kept units at readers).
- **Kept in a blind store**, at sync. It holds T's kept unit, of which it judges only T's roster and signatures (spec/sync-judgement.md §6). It trusts only what it holds and can judge from the roster.
- A change between the two never empties a store (spec/sync-judgement.md §6).

## 4. Constants and policy
Constants are spec/wire.md §2. A node's own timing values (`resync_ms`, `REDIAL_MS`, `DIAL_TIMEOUT_MS` and the like) are local policy unless spec/wire.md §2 fixes them.
