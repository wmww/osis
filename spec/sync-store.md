# Sync: units and the store
> Summary: Blobs, units and how a blob's key is wrapped for each, what a node keeping a thing in a blind store judges and by which grants, stamps and deletes signed as an actor with write, what the one store per node holds, taking and deleting entries, expiry, relay-only blobs and caps.

**Principle:** a node that cannot read a thing takes from its writers what they sign, judged by the thing's grants as the node holds them now. It needs no trust in the peer that brings it.

## Properties
- **Forgeries teach nothing**: a store takes a role commit, a stamp or a delete only on signatures by an actor that the grants it holds give the role, by keys that are that actor's.
- **A revoked writer stops**: once a store holds a writer's revoke, or a succession that replaces the keys it signs with, it takes no new stamp or delete of it, whatever time it claims, but by a rival set of keys (spec/actors.md §3.2) of its own making, for as long as that fork stands. What it held stays.
- **What a store learns**: the thing's grants and the key units of the actors they name; as which actor each entry was stamped or deleted, and nothing of who is behind that actor; the number, size, timing and expiry of entries. No content, and nothing of the other things in the kept unit: no tid, grants or structure.
- **Writers at stores**: a current writer can stamp and delete any entry of its units at a store until the store holds its revoke or that succession. Readers lose nothing by it: they log each entry again (spec/sync-judgement.md §5).
- **Stores serve every side** of a fork, for as long as it stands. No side deletes there what a writer of the other stamped, so one side's purge may wait there until the fork ends.
- **No side of a fork of keys fills a store** (§5 Sides): whatever is stamped by its keys, by however many successions or actors of their making, nothing leaves for it that every side stamped or that is by a writer of no side, and of the room beside, a side that was at the store before keeps half, one that came second a quarter, and so on. One who made many successions ahead of the honest one has so much less left to that.

## 1. Blobs
- A **blob** is an encrypted commit, an encrypted chunk, tree node or page (spec/data-model.md §6, spec/crdt.md §8, a header list's too, spec/commits.md §1), or a record blob (spec/wire.md §3). It is named by the hash of its bytes; bytes that do not hash to the ID asked for or announced are ignored. A blind store cannot tell the sealed kinds apart.
- What a blind store must know is in the blob's clear prefix (spec/wire.md §5): the expiry, and the **class**: **durable**, **ephemeral** (held in memory only) or **relay-only** (passed on and never held, §6).
- **Several blobs of one commit** may travel: one per time its deltas end (spec/sync-judgement.md §1 Bodies), rewrites after a purge, copies, encryptions made by several nodes. Header and commit ID are the same, key, salt and blob ID each blob's own.
- **Chunk reuse**: a later delta may link a chunk or tree node as it stands, copying its link verbatim. It is encrypted again where its class is not that of the new delta's commit, its expiry is earlier than the new delta's, or its salt is not the one the link bears (spec/data-model.md §6).
- **Repair**: a writer that had not seen a reuse may delete the reused blob. Where a source shows a chunk or tree node deleted, no source shows it present, and an own commit or snapshot of the node that is held and unexpired links it, the node writes each current value whose tree holds it again (`put_new`, spec/crdt.md §5.6), encrypting afresh the blobs lost and reusing the rest, with that delta's purge-by and expiry (a snapshot's: the aspect's default, none).
  - It does so only once it has applied every entry of the unit it can open and nothing on the aspect is pending, while it may write the aspect and holds the blob, and never for a blob a repair encrypted afresh.
  - What only a replaced version reaches is history, and is not repaired.

## 2. Units and wraps
A thing's units are named by its address (spec/sync.md §1), so actors come and go and a unit stays.

- **Wraps**: under a unit of thing T, a blob's key goes (spec/crypto.md §4):

  | blob | wrap |
  |---|---|
  | **role entry**: T's role commits and what they link (pages, pieces of their header's lists), T's creation record (spec/sync-judgement.md §2 Records), and every entry of a key unit | open: every node holding the unit reads it, a blind store too |
  | in a kept unit, a certificate of another thing, its creation record among them, or a blob with role parts of one (spec/sync-judgement.md §2 Inside a kept unit) | under the **roles secret** of a key of T, which an actor granted without history has too |
  | any other commit | under a key of T |
  | any other chunk, tree node or page | random filler: the link to it gives its key |

  The key of T is its newest current one (spec/keys.md §10).

## 3. Roles at a store
A node keeping T in a blind store holds T's role entries and the key units of the actors T's grants name. It judges them as a reader does, and reads from them its own role, its peers' and that of whoever signs a stamp.

- **Readings**: it takes no side of a fork. A role counts at a store where it may be held on some side (spec/validity.md §5.3), and a key of an actor's where it is current by one of the actor's rivals (spec/actors.md §3).
- **Taken on their own signature**: a role commit or record blob needs no stamp, whoever brings it, and counts toward no cap. So a self-revoke, a may-grant grant or a join by a link reaches every store without a writer.
  - A role commit is taken where a part of it could have applied (spec/validity.md §1.9), a record where something held needs it, and what a role commit links where a role commit held or waiting links it. Any other is as never received, and asked for again once that turns.
  - Every node takes the entries of a key unit on what spec/actors.md §2 asks of a succession, and by nothing else. A record of another there is bad input. One it cannot read (spec/versioning.md §2) is as never received, and asked for again on a later connection.
- **Roles first**: on every connection, the role entries of a unit that the receiver lacks, and the key units of the actors its thing's grants name, go before any other entry, stamp or delete of it. A stamp is judged only once the source showing it has listed those units to their end and every role entry it shows of them is here, but for those it does not give.

## 4. Stamps and deletes
- A **stamp** vouches for one entry (a blob and its wrap) under one unit. A **delete** names one entry the same way. Each names an actor and is signed by keys of it (spec/wire.md §9): one of level write of each current set its writer holds, as a commit is (spec/actors.md §4.1).
- **Judged**: a store takes neither unless the unit's thing T, by the grants the store holds now, gives the actor write on some side of any fork. Neither states a time. And
  - a **stamp** is by keys of level write or above, one of them current;
  - a **delete** is by such a key of each current set, or by one of the keys the entry's stamp is by that is still current; and the grant gives write on every side, or is that of the stamp's actor too.

  One whose evidence (spec/validity.md §3) or keys the store lacks is not taken.
- A stamp is good at every store, and stays good once taken: its entry leaves only by a delete, expiry or caps. A reader keeps the stamp an entry came with, so any node holding a stamped entry may pass it on.
- **Said to one store**: a delete rests on what one store holds beside the entry (spec/sync-judgement.md §4 Deletes), so it is signed for one connection to it and no other takes it.
- **Writers stamp**: a writer of T stamps every entry its judgement says the unit needs and a store lacks, where it has no stamp the store would take: so one whose stamp's keys were replaced before the store had it is stamped anew. A commit that counts by a word alone (spec/actors.md §5) is stamped as any. A blob ID the store has deleted goes again only as a fresh encryption.
- A node that does not write T brings a store only role entries and entries a writer stamped. A commit it makes on another thing in T's kept unit reaches T's stores through a writer of T.

## 5. The store per unit
A node keeps one store of ciphertext for all its units. Per unit it holds:
- **Entries**: blob ID, wrap, and stamp or none.
- **Tombstones**: the blob IDs of deleted entries, for `TOMBSTONE_LIFETIME`, an ephemeral entry's for `MAX_DRIFT`.

**Across units**, a blob's bytes are held once, and go when no unit names them. A blob fetched under one unit is taken under every other whose entries name it. Ephemeral entries and their tombstones are in memory only and lost at a restart.

**Caps** bound what a node keeps in a blind store, by its `caps^.0` (spec/sync-set.md §1, spec/data-model.md §9): the storage of each unit and in total, and the memory of ephemeral entries per unit and in total. An entry counts with its overhead, and a tombstone counts too. Role entries count toward none, nor does anything the node reads. At the total, the unit using most gives way, its oldest entries first, with no tombstone. A node may also limit the rate of deletes and relay-only entries per unit (code 4); an entry it pulls it refuses for room alone (spec/sync-streams.md §4 Full).

**Sides**: while an actor's keys are forked, the entries they stamped share a unit's room by the side they are on.
- An entry, and the tombstone it leaves, counts to the first of its stamp's keys that is current as the store takes it, for as long as it is held.
- A key is on **no side** where each end of its actor's keys (spec/actors.md §3.1) came of a set that has it, put out or not, or had such a one handed over to it or to what it came of. So without a fork none is on one, and once one succession replaced what all lines gave none is again. A line that ends by itself takes nothing off its side.
- Else its side is that of the set that has it: where that set's succession was the first here to replace a set, the side of the set it replaced, else one of its own, which comes in order as that succession came here. The first set's side comes first. Of several the first counts.
- An entry by an actor whom one of a side gave its write is on the later of that side and its own.
- Where an entry finds no room within its unit's caps, the entries of sides give way, those of no side never. What no side has takes all that sides have. Each side, in order, is let half of the room that is left it, and what those after it do not use. The first past that gives way, its oldest first, with no tombstone, tombstones with them. An entry that would take its own side past that is refused.
- At the total, the sides of the unit that gives way go so before its other entries.

## 6. Operations at a store
- **Taking an entry** it pulls (spec/sync-streams.md §4), a node keeping S in a blind store refuses:
  - one neither a role entry (§3) nor bearing a stamp it takes (§4): code 9;
  - one past its expiry (code 7), tombstoned (code 6), or above `MAX_BLOB` (code 3);
  - one past a cap: code 12.

  Taking a held blob ID again changes nothing.
- **Wraps of one blob**: a node that holds the blob's key takes only a wrap that opens to it. An entry a source holds under any other wrap counts as lacking there (spec/sync-judgement.md §3) and is given again as a fresh encryption. A node that does not hold the key keeps the wrap it has, unless the new one opens and its own does not.
- **Delete** (spec/wire.md §11.2): each item is answered by the first that holds:

  | code | where |
  |---|---|
  | 13 | S is not shared on the connection |
  | 14 | the node reads S's thing |
  | 1 | §4 refuses it, or the entry is a role entry |
  | 0 | the entry is not held, or it now goes, leaving a tombstone |

  An item naming a piece salt (spec/sync-compaction.md §1 Freed links) deletes only a blob whose prefix bears that salt; any other stays, answered 0.
- **Role entries** leave a store by its own judgement: a role commit it would not take now (§3), what no role commit held links, a record nothing held needs, and of one role commit's blobs those that strip or lose (spec/sync-judgement.md §3 Per blob). Each leaves a tombstone.
- **Expiry**: at the prefix's expiry every node drops the entry, with no tombstone.
- **Relay-only** entries go on to the other nodes holding S (spec/sync-streams.md §4 Relay-only) and are not held. A node drops, telling nobody, one with no expiry, past it, or with one more than `2 × MAX_DRIFT` ahead; one above `MAX_RELAY_BLOB`; at a blind store, one without a stamp it would take; and one past a rate it sets for S, shared equally between the sources it comes from.
  - **Taken once**: a node takes a relay-only blob ID once per unit until its expiry. At a reader, one that does not open under the wrap it came with was not taken. It remembers a bounded number of them (local policy); past that it forgets the earliest to expire, and drops from then on every one of that unit expiring no later.
