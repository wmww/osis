# Sync: compaction and ephemeral commits
> Summary: How covered bodies go (who writes a snapshot and when, own bodies, carriers, freed links, sweep, duplicates, a snapshot turning invalid), and how ephemeral commits are held in memory, compacted, superseded and capped, and relay-only ones delivered.

**Principle:** a body that is still needed goes only once something else in its unit stands in for it: a snapshot covering it, or another blob of its commit.

## 1. Compaction and deletion
- **Compact**: a node that may write an aspect writes a snapshot of it (spec/commits.md §2), drops the bodies it covers, and deletes them at peers that keep the unit in a blind store where it may purge them.
  - **Trigger**: a snapshot is due once the bodies it would drop cost more than about twice what it costs itself; how they are weighed, and when, is local policy. They are two at least, and a snapshot is not counted as one. A node writes one only of a content aspect that is no signal and has no fixed retention, and only where it may pass on every write the snapshot would carry (spec/keys.md §10 Passing on).
- **Dropping**: a node drops a body once a held valid snapshot covers it (spec/history.md §5) and its keep bound is past (spec/history.md §4), whoever wrote the snapshot and whether or not the node may purge the body. Deleting it at peers takes a node that may purge it, and `MAX_DRIFT` more.
  - **Own bodies**: a delta the node wrote, none of whose writes is dead (spec/history.md §1), it drops only under a snapshot of its own.
  - Of two snapshots covering each other the one with the higher commit ID goes.
- **Carriers**: a body is deleted at a unit only while other entries there carry each of its deltas that holds a live write, is kept (spec/sync-judgement.md §3), or was dropped as covered and not purged. A carrier is a snapshot covering the delta, or another blob of the commit that holds it and is not must-not-hold. Of two identical bodies the one with the higher blob ID goes without waiting.
  - **No carrier**: a node that must delete a body with live writes and finds none writes a covering snapshot first, where it may write the aspect and holds no blob of the commit that will carry them.
- **Duplicates**: of two blobs of one commit with the same deltas under one unit, both per-unit copies (spec/sync-judgement.md §1) or neither, a writer deletes the one with the higher blob ID. Where the unit's body is a copy, a shared blob goes beside a copy whatever its ID; so does one that counts as lacking at a store (spec/sync-store.md §6 Wraps of one blob).
  - **Only what the node checked**: here and for a loss as needed (spec/sync-judgement.md §3 Per blob), deltas are compared where the node opened them and checked them against the header, every other section by its bytes. Two blobs with sections it cannot open that differ both stay.
- **Sweep**: with a snapshot of a durable content aspect other than `retention^.0`, a writer also clears what is deleted but still holds later writes, in an ordinary content commit at the snapshot's delta stamp:
  - a reset of each map entry and list element that is not live, holds a write beside its creation and its reset, and whose creation is dead (spec/crdt.md §5.6, §5.7);
  - a delete of each text element whose creation is dead and that holds an undelete's char.
  - A creation counts as dead where the record holds a reset of its own, or where the creation is not held though the node's state reflects the delta that wrote it (applied and valid here, or reached by a held valid snapshot's `Frontiers` or `Absorbed`, spec/crdt.md §8). Any other record lacking its creation is left, as is the payload of an enum case that is not current.
- **A snapshot turning invalid**: the node at once ends its own tombstones of the commits it dropped as covered on that aspect, takes their entries as not held and fetches them where present (spec/sync-judgement.md §4 Dropped bodies), and asks each peer of a unit holding the thing for its live ephemeral entries again (a Pull with `ephemeral`).

### Freed links
- **Freed links**: large values and pages are blobs of their own, which a delta links. A node that drops a body, other than as invalid, puts the links it held in the **freed set** of the delta's thing.
  - A link leaves the set, kept, where a body or live state of the thing that the node holds still reaches it. This is judged when its delete is sent; a node blob needed for that and not held is fetched first.
  - Else it is freed: a node or page blob's own links join the set, the blob's bytes are dropped, and the node keeps only its blob ID and its **piece salt** (spec/crypto.md §5), derived from the link's key and the thing's dedup secret.
  - Only a blob whose prefix bears that salt is a piece of the thing. So a link to another thing's piece frees nothing, and a Delete of a freed link names the salt (spec/sync-store.md §6).
  - A writer of a unit of the thing deletes a freed link at each peer that keeps the unit in a blind store and holds an entry of it. The link leaves the set once the node knows no entry of it left to delete.
  - A node that loses read on a thing (spec/keys.md §12) discards its freed set, and drops the pieces only the forgotten parts reached.

## 2. Ephemeral commits
Ephemeral state is held in memory by the nodes that sync it. It converges among them as durable state does, outlives contact with its author, and is lost once no node holds it. A node that restarts gets it back from those that still do.

- **Sending**: a write's ephemeral values are one ephemeral commit, its ephemeral signals one relay-only commit (spec/commits.md §2, §3).
- **As durable bodies**: an ephemeral commit is verified, judged, logged, deleted, expired and purged as a durable one (spec/sync-judgement.md, spec/history.md), with these differences.
- **Holding**: every node holds ephemeral commits, their blobs and all it knows of them in memory only. No cap bounds what a reader holds of what it reads; **Caps** at a blind store: spec/sync-store.md §5.
  - An entry counts as held at a peer only while its stream on the connection up now listed it (spec/sync-judgement.md §4). A tombstone lasts `MAX_DRIFT`.
  - Nothing of one from another node is decoded before its author's signature is verified and its header lists, its deltas' pages and the root nodes of its large values are held. Once it applies the rest of its values is fetched at once.
  - After a start a node deletes nothing at a peer for being outside a unit's scope, unless it held the body in that scope.
- **Forgetting**: a node forgets an ephemeral commit whole, header included, once it holds none of its parts and none waits. One with an invalid or purged part is forgotten as spec/history.md §12 says. Its large values go by its freed links (§1).
- **Dropping covered bodies**: as §1, by a snapshot that is itself ephemeral. A writer deletes the entries of what it dropped at a blind store once an entry of the covering snapshot is held there, or the store is full for the unit; what went for another reason, at once.
  - A snapshot's `Frontiers` stop below a body that is invalid or missing at its writer (spec/crdt.md §8), so a later body of that session is not covered at a node that never received it. A held body is covered by the join alone.
- **A snapshot turning invalid**: as §1. A node that may write the aspect and still holds a valid ephemeral part of it also writes a new snapshot from its state, which no tombstone on the old entries stops.
- **New sessions**: a node one of whose session-form writes under its current sessions turns invalid begins new sessions (spec/crdt.md §2.1).
- **Superseded parts**: a part of an ephemeral commit that has an `expires` goes without a snapshot once its author has written it over. Every node drops it, its author too, as if it had never been applied, once it holds a valid part of another ephemeral commit of the same author on the same aspect (neither a snapshot) such that:
  - no entry in force for the aspect's key keeps history (spec/history.md §3);
  - the later part expires no earlier, and each of its writes has a later `ts` than every write of the older;
  - neither carries a reset (spec/crdt.md §4.2; tombstones and list deletes count, text deletes do not);
  - the older creates no record: no map entry, set, bag or sequence element (spec/crdt.md §5);
  - the later writes at every place the older does, a place being a position taken no deeper than the first map key, element, or position holding several encodings (spec/crdt.md §7);
  - joined with the older it reads as it does alone, every write of the older into a record being dead there (spec/crdt.md §4.8).

  The drop stands until a held part on the aspect turns invalid or is purged. Then such parts are fetched again as for A snapshot turning invalid, and judged anew; one that every node dropped stays gone everywhere alike. Entries of a superseded part are not deleted at a blind store: they expire there. An own write superseded before it was sent is not sent.

### Relay-only commits
- **Relay-only commits** carry ephemeral signals. A node verifies one like an ephemeral commit, tells listeners its valid parts once, and holds nothing of it.
- **Dropped unopened**: spec/sync-store.md §6 Relay-only.
- **Delivered once**: one commit arrives in different blobs under different units, each with its own parts. So a node remembers, per relay-only commit ID, the parts it delivered, until the commit's expiry (`ts` plus `MAX_DRIFT`, spec/wire.md §5), and delivers only the others. It remembers at most `MAX_DELIVERED` commits; past that it forgets the earliest delivered, and drops from then on every one of that author stamped no later. It drops one past its expiry, or stamped more than `MAX_DRIFT` ahead of its clock.
- **Passing on**: a node that reads the unit passes on each new one it verified, stamped as received; a blind store each one it takes (spec/sync-streams.md §4 Relay-only entries).
