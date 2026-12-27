# Sync: units and the store
> Summary: Blobs, units and how a blob's key is wrapped for each, what a node keeping a thing in a blind store judges and by which roster, stamps and deletes signed by a writer with its path, the one store per node, taking entries, expiry, relay-only blobs and caps.

**Principle:** a unit is synced under its thing's address; a node that cannot read it takes from a writer what the writer signs, judged by the thing's roster as it holds it now.

## Properties
- **Forgeries teach nothing**: a store takes a role commit, a stamp or a delete only on a signature and a path that its own roster bears out.
- **A removed writer stops**: once a store holds a writer's removal, at any depth of its path, it takes no new stamp or delete of it, whatever time it claims. What it held stays, and a current writer stamps again whatever honest readers still need.
- **What a store learns**: the thing's roster, the permissions units of the actors it reaches (spec/sync-judgement.md §2), which actor opens it, which node stamped or deleted each entry and along which path, and the number, size, timing and expiry of entries. It learns no content, and nothing of the things its kept unit carries besides: no tid, roster or structure.
- **Writers at stores**: a current writer of a thing can stamp and delete any entry of its units at a store until the store holds its removal; honest nodes holding it log each back once per change of ground (spec/sync-judgement.md §5), and what a reader holds is not lost.
- **Stores serve every side** of a fork: a store takes, keeps and serves for each side that gives it a role, for as long as the fork stands. No side deletes there what a writer of the other stamped: a purge reaches a store's copy of an entry only by a writer of every side its stamp holds on, so a fork can hold one side's purge up there until it ends.

## 1. Blobs
- A **blob** is one of:
  - an encrypted commit (header plus unpurged deltas; spec/commits.md);
  - an encrypted chunk, tree node or page (spec/data-model.md §6, spec/crdt.md §8, a header list spec/commits.md §1);
  - a record blob (spec/wire.md §3).
- A node keeping S in a blind store cannot tell the sealed ones apart.
- **Layout**: **clear prefix** || ciphertext. The prefix holds a salt, an optional expiry `T` and the blob's **class**. Ciphertext: spec/crypto.md §4. Bytes, padding, **Blob ID** and the `MAX_BLOB` bound: spec/wire.md §5.
- An add event or fetch answer whose bytes do not hash to its blob ID is ignored, whoever sends it.
- **Class**: durable, ephemeral or relay-only, set as spec/wire.md §5 states; how each is held: §5, §6 Relay-only.
- **Several blobs of one commit**: one commit may travel as several blobs (one per expiry of its deltas and one of its purge request, spec/sync-judgement.md §1 Bodies; purge rewrites, certificate copies, concurrent re-encryptions): same header and commit ID, each with its own key, salt and ID.
- **Prefix of a commit encryption**: its expiry is that of each delta its sections list, all alike; a header-only blob (spec/history.md §8) has none (spec/wire.md §5). A node opening a blob of a commit refuses it unless its prefix expiry is the one this rule gives for every delta listed, opened or not.
- **Chunk reuse**: a chunk reused by a later delta keeps its blob and prefix, unless it must be re-encrypted.
  - It is re-encrypted when one of these holds:
    - its class is not the new delta's commit's;
    - its expiry is earlier than the new delta's;
    - its link's salt is not what its prefix bears (spec/data-model.md §6): a reused link is copied verbatim.
- **Repair** of a chunk or tree node blob:
  - A node repairs the blob when all of these hold:
    - a held, unexpired delta of the node's own commit or snapshot links the blob through its large values' trees, the blob not one that commit, a repair, encrypted afresh (a blob a repair reused counts as any own commit's);
    - some source of S it reached has deleted the blob (a writer that had not seen the reuse) and none shows it present;
    - the node may write the aspect and holds the blob.
  - It judges these by its view once it has applied every entry of S it can open (those it learned of with the deletion included) and holds no commit pending (not parked) on the aspect.
  - To repair, it writes each large position of the aspect's current value whose tree holds the blob again, whole and without a reset (`put_new`, spec/crdt.md §5.6), reusing every other chunk and re-encrypting the blobs it repairs (one commit for those of one own commit), with that delta's purge-by and expiry (a snapshot's: the aspect's default purge-by, no expiry).
  - A repair carries current state, as a snapshot does (spec/keys.md §11): the live value at a position whose tree reaches the blob. A blob only replaced versions reach is history and is not repaired, even where its bytes match a live one's.
  - How often is local policy.

## 2. Units and wraps
- A thing's **units** (spec/sync.md §1: its thing unit and its kept unit) are named by its address, for its life. Actors come and go; a unit is never replaced or retired.
- **Wraps**: under a unit of thing T, a blob's key goes (spec/crypto.md §4):
  - **open**, for a **role entry**: what every node holding T's units reads, a store included: T's role commits and what they link (a page of their parts, a piece of their header's lists), the record blobs, and every entry of a permissions unit (spec/sync-judgement.md §2);
  - sealed under the **roles secret** of a key of T, for a blob of the kept unit that carries role parts of other things, and for every other certificate there (spec/sync-judgement.md §2 Inside a kept unit): an actor granted T without history opens these from before its grant, and no content;
  - sealed under a key of T, for everything else;
  - as random filler, for any other chunk, tree node or page, which its link opens.
- The key sealed under is T's newest current one (spec/keys.md §10).
- A commit with a role part on T writes T alone (spec/commits.md §2), so an open wrap shows nothing of another thing.

## 3. Roles at a store
- A node keeping T in a blind store holds T's role entries and the permissions units T reaches, judges them as a reader does, and reads its own role, every peer's and that of whoever signs a stamp, from them. It judges no content.
- **Readings**: where it holds forks that reach T, it has one reading of T per side (spec/validity.md §5.2 Sides of its forks) that gives it a role. A question about a role is answered yes where any reading does. A store MAY judge only some of the sides where there are many (local policy, a bound on work that whoever makes forks would else set); of the others it knows nothing, so gives nothing by them, and takes no delete of an entry but one signed as its stamp is.
- **Taken on their own signature**: a role commit or record blob needs no stamp, whoever offers it, and counts toward no cap: a record where something held needs it, a role commit where a part of it could have applied (spec/validity.md §1.9). Any other role commit is as never received, and wanted again once a part of it could. Every node takes the entries of a permissions unit by this rule alone, whether it holds the actor, keeps it in a blind store or does neither: one whose wrap, blob, header or grant parts it cannot read (spec/versioning.md §2) it cannot judge so, and it too is as never received, asked for again on a later connection, by a newer build among them. What such a commit links (a page of its parts, a piece of its header's lists) is a role entry as it is, taken where a role commit held or waiting here links it; one that came before its commit is asked for again once that waits for it. So a self-removal, a may-grant grant or a link's join reaches every store without a writer.
- **Roles first**: on every connection, in each direction, the role entries of a unit the receiver lacks, and those of the permissions units its thing reaches, go before any other entry, stamp or delete of it is sent or judged. A stamp is judged once a source showing its entry has listed those units to their end and every role entry it shows of them is here; one that source does not give holds back nothing. That is what "now" means below.

## 4. Stamps and deletes
- A **stamp** vouches for one entry (a blob and its wrap) under one unit. It names, as a commit does, the thing and key actor it is signed as, and the path to the unit's thing T, and is signed by that key actor (spec/wire.md §9).
- A **delete** names one entry the same way, whom it is said to, and the piece salt it expects where it deletes a freed link (spec/sync-compaction.md §1).
- **Judged**: a store takes a stamp only where its path gives write on T in one of its readings, at its own clock, by the roles it holds now; a delete only where its path gives write in every reading in which the path of the entry's stamp does, and in one at least. The time it was made is neither stated nor asked. The grants of the path are read from T's roster and the permissions units T reaches. A signature whose evidence (spec/validity.md §3) the store lacks is not taken.
- **Said to one store**: a writer deletes an entry at a store for what that store holds beside it (spec/sync-judgement.md §4 Deletes), so signs the delete for that store on that connection (spec/wire.md §9), and no other takes it. A stamp says that the unit needs the entry, which is so wherever it is held: it is good at every store.
- A stamp once taken stays good; its entry leaves only by a delete, expiry or caps.
- A reader keeps the stamp an entry came with, so any holder passes a stamped entry on.
- **Writers stamp**: a writer of T syncing with a store stamps every entry that its judgement says the unit needs and the store lacks (spec/sync-judgement.md §4), where it has no stamp the store would take. A blob ID the store has deleted goes again only as a fresh encryption.
- A node that does not write T brings a store only role entries and entries a writer stamped. A commit it makes on another thing in T's kept unit reaches T's stores through a writer of T.

## 5. The store per unit
A node keeps one store of ciphertext for all the units it holds, read and kept in a blind store alike; plaintext and everything derived from a secret is the engine's, above the store. The store is the truth for ciphertext: after a crash, a node derives again what a stored row gives that it lacks, and drops whatever it derived from a row the store does not hold.

Per unit:
- **Entries**: blob ID, wrap, stamp or none, optional pending deletion time.
- **Tombstones** (blob ID) of deleted entries, kept `TOMBSTONE_LIFETIME`; an ephemeral entry's `MAX_DRIFT`, in memory.
- Its events go in the store's one node log (spec/sync-streams.md §3).

Across units:
- A blob's bytes are deleted when no unit references them; a blob fetched under one unit is taken under every other held unit whose entries name it.
- A commit blob the node opened or sealed may be held as what makes it again byte for byte, in place of its bytes; once the node can no longer make it while an entry names it, the bytes are kept again first.
- Ephemeral entries and their tombstones are held in memory only and lost at a restart. Relay-only blobs are never held.
- **Caps** (the node's `caps^.0` entry, spec/sync-set.md §1, spec/data-model.md §9: `policy` and per-thing `things`, applied to each unit the thing owns, local policy) govern only the units the node keeps in a blind store and count only their entries; a unit moving between read and kept in a blind store is counted again. A reader's own units take nothing from the room others may use.

## 6. Operations at a store
- **Taking an entry** it pulls (spec/sync-streams.md §4), a node keeping S in a blind store refuses:
  - one neither a role entry taken so (§3) nor stamped as §4 says (code 9);
  - a blob whose prefix expiry has passed; a blob ID with a tombstone; a blob above `MAX_BLOB` (code 3); an ephemeral blob past S's ephemeral cap (code 12).
  - Taking a held blob ID again changes nothing and logs no event.
- **Relay-only** entry: the blob is not stored. It goes on to the other nodes holding S by the stream (spec/sync-streams.md §4, a Stream with no cursor) and leaves no entry, log event, tombstone or expiry.
  - Dropped, nobody told (no Stream answers it):
    - without an expiry or with one more than `2 × MAX_DRIFT` ahead;
    - at or past its expiry;
    - above `MAX_RELAY_BLOB`;
    - at a node keeping S in a blind store, without a stamp it would take (§4);
    - past S's relay rate, or past the equal share of it of the source it came from (each connection sharing S, and the node's own sends, one source each).
  - **Taken once**: every node holding S, reading it or keeping it in a blind store, takes a relay-only blob ID once per unit until its expiry, and drops a repeat. At a reader one that does not open as it was given was not taken. It remembers a bounded number of them (local policy): past the bound the earliest-expiring is forgotten and its expiry becomes the unit's **floor**, at or below which relay-only blobs of that unit are dropped. A commit's delivery is judged apart, by commit ID (spec/sync-compaction.md §2 Delivered once).
- **Wraps of one blob**:
  - A node holding the blob's key takes only a wrap opening to that key. An entry a source holds under a wrap that does not so open counts as lacking there (spec/sync-judgement.md §3), and is given again as a fresh encryption. A wrap opening under no key held counts so only until a key arrives that opens it.
  - A node holding no key of the blob keeps the wrap it has, unless the new one opens and its own does not.
- **Delete** (spec/wire.md §11.2): each item is judged alone and answered with the first that holds of: 13 where S is not shared on the connection; 14 where the node reads S's thing; 1 where §4 refuses it; 0 where the entry is not held; else 0, the entry gone, leaving a tombstone, unless the item names a salt the blob's prefix does not bear. Who deletes what is the writer's judgement (spec/sync-judgement.md §4).
  - A role entry is never deleted at a store: a delete of one is refused (1). The store drops by its own judgement a role commit it would not take now (§3), what no role commit it holds links any more, and a record blob nothing it holds needs. Of the blobs of one role commit it judges which strip or lose as a reader does (spec/sync-judgement.md §3 Per blob), by the keys spent at it (spec/keys.md §9). One that goes so leaves a tombstone, so what a peer goes on showing is not taken and dropped again.
- **Expiry**: at the prefix's `T` every node deletes the entry outright: no tombstone.
- **Caps**: a node caps storage per unit and the memory of ephemeral entries per unit and in total, counting each entry's, log record's and tombstone's overhead besides its blob. At the total cap the unit using most gives way: its oldest entries by their latest log event, with no tombstone; role entries never. It may rate-limit deletes and relay-only entries per unit (code 4, refused for now); entries it pulls are refused for room alone (spec/sync-streams.md §4 Full).
