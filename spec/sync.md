# Sync
> Summary: Overview of sync: its words (addresses, thing units and kept units, sharing points and opens), the one-node model, how a node holds a thing (read, kept unread, stub), the principle of each area and the map of the sync spec files.

## 1. Words
- **Address** of a thing X: `kdf("address", tid)` (spec/wire.md §8), the same for X's life.
- **Unit**: what nodes sync under one name, X's address and a kind (spec/wire.md §8). Two kinds (spec/sync-set.md §2 Units):
  - X's **thing unit**: X's own entries (the bodies of its commits and the certificates they need). Held by the nodes reading X, and by the nodes following X's role entries alone (stubs).
  - T's **kept unit**: the entries of T's readable closure, as one bag. Held by the nodes keeping T unread, and by the readers serving them.
  - A unit's **scope** is the things whose bodies it holds: its thing for a thing unit, T's readable closure for a kept unit (spec/sync-set.md §2).
- **Entry**: a blob held under a unit in a node's own store, with its wrap and its stamp or deposit flag (spec/sync-store.md §5). A node **logs** an entry in its own store; an entry is **held at** a peer when this node knows it there (spec/sync-judgement.md §3 `known`); a peer **pulls** what it lacks.
- **Sharing point**: a thing minted with a key, or ever given a grant other than its record grant, as the role entries a node holds show it (spec/sync-opens.md §4): once one, always one, so a removal leaving it no other holder is served within its own open. A function of role entries, not a state. A thing a node follows without holding its record counts as one there, each side judging on what it holds now (spec/sync-opens.md, Principle): without the record it cannot find the first sharing point up the thing's chain, and the open costs one the peer refuses where the thing is none (a link's K is opened so before K's record arrives).
- **Peer**: another node a node has a connection to. An **open** of a sharing point P on a connection, at sync or at read, lets the two sides share the units P covers there (spec/sync-opens.md §4). A **source** of unit S at a node: a peer sharing S on a connection up now. Connections, peers and sources are the only network roles; no node is of a kind.
- **Node closure**: what a node holds, walked from its node root by strongs (spec/sync-set.md §2); its **sync set** is the units it syncs.
- **Read secret** of a thing: its read-role secret at some epoch (spec/keys.md §1 Epochs and keysets). **Sync secret**: its sync-role secret, held by every holder of sync or above (spec/permissions.md §1).
- **Writer** of T's kept unit: a holder of a current write epoch of T; it **stamps** entries there. A non-writer **deposits** (spec/sync-deposits.md §1). Thing units carry no stamps.

## 2. One kind of node
- Every node runs the same protocol and the same rules. Whether a node reads data is a property of the pair (node, thing), never of the node: per thing T a node holds T **read**, **kept unread**, as a **stub**, or not at all (§3).
- Every node holding unit S keeps one store of S's ciphertext (spec/sync-store.md §5), serves it to every peer sharing S, and pulls S from every source (spec/sync-streams.md §4), whoever dialed. A peer's store changes only by its own judgement of what it pulled and by the Deposit items and Deletes it takes (spec/sync-store.md §6, spec/sync-deposits.md §1); nothing else writes into another node's store.
- What a node syncs is decided by its node closure alone (spec/sync-set.md §2); which peer it syncs S with is decided by each side alone (the open rule, spec/sync-opens.md §4). No list of peers or of units to serve exists.
- **Every reader of a thing syncs it with every other**: two nodes reading X share X's thing unit wherever they share an open covering X, whatever brought X to each and whatever else either holds. No unit carries X for another reader to depend on.
- Every feature works with no server, relay or internet: on a LAN, on a mesh, through any willing node.
- **Unread data**: a node keeping T unread may hold the only copy of T's kept unit, and never waits on T's holders being online. Holding a unit never lets a party delete its entries at a node, make it send them again, or store content there without a writer's stamp, beyond the deposit budget (spec/sync-deposits.md §1), which is best effort: it can be used up, and what needs it then waits. A node keeping T unread learns of T's readable closure nothing but entry counts, sizes and timing: no thing's tid, structure or roles beyond T's role entries and those of its record chain (spec/sync-store.md §2 What a sync holder learns). A node limits the storage and rate of what it keeps unread knowing at most the accounts it keeps data for.
- **Transport boundary**: sync sees only connections: an ordered, confidential byte stream with an authenticated static key per side, a route rank and a dial by key, and the dial candidates discovery finds (spec/sync-transport.md §1). No rule above that boundary depends on how a peer is reached.
- **Work in proportion to change**: every rule is driven by events (an entry logged, pulled, deleted or expired; a secret, roster, head or closure change; a connection up or down). Each event re-judges only what it touches: the entries of the commits and aspects it changes, the units whose credentials or closure it changes, the connections whose shared set it changes. No rule re-derives a whole unit, store or connection on a timer, and an idle node does no per-unit work. Where a rule costs more than the change, its file states the cost.

## 3. Holdings
A node holds thing T, at each moment, by its role on T (spec/sync-set.md §2 Own things) and the secrets it holds:
- **Read**: it holds a read secret of T. It holds T's thing unit, judging every entry by the full rules (spec/sync-judgement.md §2-§5), and acts on it. Where it serves a keeper of T it holds T's kept unit too, judged alike (spec/sync-set.md §2 Kept units at readers).
- **Kept unread**: it holds a sync secret of T and no read secret. It follows T as a stub too (spec/sync-set.md §2 Stubs), and holds T's kept unit: T's role entries, opened by its sync secrets and judged as a reader judges them (spec/permissions.md §4 Stub), its head T's current epochs there (spec/sync-store.md §3); of the rest of the unit it keeps ciphertext, relays it, verifies stamps, deposit signatures, claim blocks and delete signatures (spec/sync-judgement.md §6).
- **Stub**: it follows T's role entries alone (spec/sync-set.md §2 Stubs): T's thing unit in the stub class (spec/sync-opens.md §4 Source), none of T's content.
- One predicate decides read and kept unread: read exactly while a read secret of T is held. A change of holding never empties a store (spec/sync-judgement.md §6 Read and unread move).

**Kept units.** Principle: a node keeping T unread trusts only what it holds: only a current epoch of T whose sync secret it holds keeps the unit's entries. Nothing the granter, a roster or a chain says is needed or used.
- **Held sync secrets** of T: those its boxes in T's role entries gave it (opened directly, or by a claim, spec/sync-store.md §3 Taking a claim: of its own things, of the holders it reaches T through, and the public's), those it derives (spec/crypto.md §3, spec/keys.md §3 Derived epochs), and those it held of T when it stopped reading it.
- It syncs only the units it keeps; the node keeps this state as its own, and shares none of it with other nodes.

## 4. Areas
Each area has one principle; every rule in its file follows from it, and a rule whose reason does not follow from its principle is a defect of the rule, not an exception to the principle.

| area | file | principle |
|---|---|---|
| 1. What a node holds | spec/sync-set.md | A node holds exactly its node closure: what its node root reaches by strongs, each thing as its role there gives (read, kept unread with its readable closure, a stub, or not at all); every thing it reads it syncs under its own address with every node reading it; roles never decide what syncs. |
| 2. Units | spec/sync-store.md | A unit is synced under its name for its thing's life; its keys are its thing's current epochs. |
| 3. Connections and opens | spec/sync-opens.md | Each side opens a sharing point toward a peer only on its own proof, judged on what it holds now, that the peer holds its secrets, and shares a unit only where an open covers its thing; who dialed proves nothing. |
| 4. Judgement per unit | spec/sync-judgement.md, spec/sync-compaction.md | A reader's store of S holds what its own judgement says S needs, and a body leaves it only for a reason every holder sees after one exchange (expiry, purge, a right holder's covering snapshot, or S not needing it); a node acts at a peer only over what it knows that peer holds (`known`), deletes there only by a Delete signed for the right, and every delete and every logging again is bounded by a change of ground. A node keeping S unread judges nothing but signatures. |
| 5. Deposits | spec/sync-deposits.md | A deposit is the one way a non-writer adds an entry, taken by any holder whose verification it passes, whoever offers it. |
| 6. Streams and flow control | spec/sync-streams.md | Every node pulls each open unit from each peer by one stream over that peer's node log; a push only continues a pull, and a gap is repaired by reading again, never by trusting order. |
| 7. Status | spec/sync-status.md | Status says only what is true now, per unit, of the sources connected now. |
| 8. Hostile peers | spec/sync-hostile.md | A peer's word changes only what that peer holds; nothing it says is taken as identity, authorization or deletion, and every message costs bounded work. |
| Transport | spec/sync-transport.md | Sync needs only an ordered, confidential byte stream with an authenticated peer key. |

## 5. Constants and policy
Constants are spec/wire.md §2. A node's own timing values (`resync_ms`, `REDIAL_MS`, `DIAL_TIMEOUT_MS` and the like) are local policy unless spec/wire.md §2 fixes them; each passes the zero-and-infinity test of its class (the rule that uses it states what happens at each end).
