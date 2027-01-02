# Local store: encryption at rest and erasing for good
> Summary: The encrypted local store (osis-store): everything lives in units whose keys hang from one erasable root, so dropping a key erases its unit; landing, shredding, padding, failed writes and reads, the ciphertext store, stamps, the memory overlay.

## Requirement
spec/crypto.md, Deleted stays deleted and Nothing guessable: a node that deleted honestly and is compromised later yields nothing, not even confirmation of a guess. The attacker has the device unlocked, so disk encryption does not help, and freed pages and journals count.

**Principle**: no storage engine erases reliably, so never rely on erasing data. Erase keys. Every piece of plaintext or key material lives in a unit under its own key. The unit keys live in a tree whose root sits in the one place the platform can erase. Deleting a unit drops its key and replaces the keys on the path to a fresh root. The storage engine only ever holds ciphertext, so freed pages are harmless and the backend is a free choice.

## Units
What lives where:
- **Blobs** are already ciphertext under random keys. They sit outside the key tree and are deleted only to free space.
- **Wraps** (a blob's key under a unit's secret): a page of a unit's entries. A reader holds the secret, so a lingering wrap is a key: removing one rewrites its page under a fresh key.
- **Aspect state**: a unit per small aspect. A large collection is a table of pages, so an edit rewrites a page and its path (notes/engine-paged.md).
- **Indexes** are rebuildable. They are dropped and rebuilt when the code that derives them changed, or when a purge reaches what they cover.
- **Secrets**: units per thing. Old data keys and roles secrets stay until nothing needs them.
- Memory, swap and core dumps are out of scope.

A blob held under several units keeps the wraps of the others: only the purged unit's wrap goes. A blind store honours signed deletes and expiry only; until a writer deletes an entry there, anyone with a key its wrap opens by can open it.

## Key tree
A 256-way tree of keys: leaves are unit keys, each node lists its children's keys encrypted under its own, and the root lives in platform storage.
- A delete writes fresh keys up the path and stores the new root last. Until the root is durable the old tree still opens, so only then is the deletion complete.
- It has only the levels its slots need. A fixed depth would reseal empty levels at every commit of a small store.
- The only root storage built overwrites a small file (`FileRoot`). Hardware keystores: issues/root-key-erasure-tier.md.

## Landing
**Principle**: a commit is one thing, being durable another. What a node must not lose is what it answered or sent, so its disk is written once before that, not at each commit.
- One store file holds two stores, the engine's and sync's: each a **part** with its own rows, key tree and caches, both under one root. One row holds the top of every part, so what they commit becomes durable at one point, or none of it does.
- While the file **stages** (`Store::stage`), a commit is taken in memory: later transactions, reads and views see it. `Store::land` writes all of it in one landing: one write, or three where anything is shredded (the rows, the root, the old rows gone).
- With no staging, a commit lands at once. So forgetting to stage costs writes, never a promise.
- The engine stages each of its calls, sync each of its steps (notes/sync-driver.md, The step). A crash before a landing undoes the whole call or step, which nobody was told of.
- A shred is done when it lands, and one landing's shreds share one new root. A value written and dropped between two landings never reaches the disk, or only under a key that never does (a spill: Versions and rollback).
- A closed node lands nothing: a commit that failed may be staged in one part alone.

## Row padding
A freed page keeps an old row's length, and a length difference across a drop would confirm a guess. So each row is padded inside its encryption to a Padmé size, and unit rows to at least 512 B. Row names stay readable: they show the pattern of writes, never content.

## Shred semantics
Which things a node had, and whom it knew, is told by the rows that index them as by what they held. So no caller is asked where a row goes:
- **A removal always shreds**: of a record, a table's row, an aspect, a pending copy. Nothing that removes takes a `Shred`.
- **`put_local` shreds what it replaces**, which costs nothing for a new row or the same again. osis-sync's rows are written by nothing else.
- **`Shred` is said where the engine rewrites** content and its records: `Yes` makes the previous bytes unrecoverable at commit, `No` may leave them recoverable until a later shred on the same path. A stored fact says it once (`Fact::SHRED`): all do but those whose value is a count or a place, with the reason beside each. It is no answer for a key that moves with each write (a log's event at a new position): the later shred lies elsewhere.
- **A row outliving what it names shreds as it is rewritten**: one row of all that is held of a thing (the settings, the snapshots, what the node trusts) names in its earlier versions what went since, and no removal reaches them. Where the new value still names all the old did, `No` is enough: the next that lacks one shreds every version before it.
- A table page whose entries move elsewhere is always shredded.

A shred covers for the pages beside its own (up to 256, whose keys it replaces), so a small store hides one that is missing: a test takes a tree of few keys a node (`World::store_cfg` in osis-sync's harness).

## Failed writes
**Principle**: a commit reported landed is durable; one not known to be durable is `Err`.
- After a failed sync the bytes sit in the page cache. Reads see them, a power cut may drop them, and Linux never writes them again, so nothing built on top is known durable.
- **So a failed durable write closes the store**: every call fails until it is opened again, which reads what the disk holds. The node closes with it. There is no recovery in place: everything held in memory would have to be derived again, which is what an open does.
- A commit answers with its outcome: landed, not applied, or unknown (a failed sync). The API: `Error::Storage`, `Error::OutcomeUnknown`, then `Error::Closed`.
- **An open must read the disk, not the cache.** It syncs the redb file and drops its cached pages first. Only Linux and Android can do that: elsewhere an open after a failed sync fails until the process restarts.
- **An open writes the root record again** (`RootStorage::repair`): no run knows whether a sync of it failed in an earlier one, and the store could move on to a root the disk lacks.

## Failed reads
**Principle**: a failed read is no fact of the node's state, so no outcome rests on one, however the code took the error.
- **Work over a failed read fails** (`Reads`): a transaction, a read, a view's read and a load each give that failure at their end, in place of the answer or the fault the code made of it, and nothing commits. So code under one may take a failed read as any default, and needs no arm for it. A savepoint rolled back keeps the failure.
- **Nothing keeps an answer made over one** (`memo::read_failed`): no memo holds it, and a followed key stays due.
- **What memory builds up over many reads says what it has not read**, and that it has all is found from that: a state in pages from the ranges loaded (`Fragment::held_whole`), a part in the undo index from what is due (`undo::touch`). A mark set for the whole, or a list of what is due taken before it is read, leaves a part taken for all once a read fails midway: a later write then loses what was not read.
- **A watch is told of it, and called again once it reads otherwise**: what failed is made again within `RETRY_MS`, by a wake of its own and never sooner, as each time may open the file again.
- It does not close the store: one unreadable row would close the node at every read of it. It ends the store's open views, which would keep a second open of the file out, and the node publishes a new one at the next read. So every later read of a watch's reading fails with it. A call of the writer's that it cut (redb fails all alike) runs again, a commit too: it writes the same once more. A read that fails inside a commit does, as a failed write, and so does one in the work after a commit (a writer step's end) or in a sync step: what that work took out of memory only an open derives again, passing failure or not.

## Versions and rollback
Large transactions write rows early, under a journal; the next `begin` rolls back what an aborted one left. A transaction on top of staged ones writes early only once it commits, as its abort must leave theirs.

## Making and opening
**Principle**: a store's data is never written over, and nothing about a damaged one is guessed.
- A store is made by its first landing, whose commit point is the root, as of any landing that shreds. The node's first rows are in it, so a store has a node or is none.
- So rows with a pointer row (`r`) once had a root. `create` refuses them, and a root with no rows. Only a file with neither is made anew: it is empty, or its making was cut short.
- `open` makes no file. It tells a lost root, lost rows, and a root and rows of two times (`Error::RootGone`, `RowsGone`, `Apart`).
- redb panics on a file cut short or damaged. `RedbBackend` answers each panic as `Damaged`. A row is authenticated, so damage never reads as other data; a blob is checked by its name where it is read.

## Savepoints
What is not landed is kept in persistent maps, so a savepoint is a clone of them, and so is a view of what is staged. Nothing is written early while one is open.

## Tables
A B+tree with pages of up to 8 KiB; every entry fits a page alone. Not content-defined pages: local pages need no independence from history. Separators hold keys exactly, so a shredded key leaves no copy.

## Ciphertext store
The engine's blobs live in the node's store of ciphertext (`cipher.rs`), the other part of the store file, and sync keeps its entries there too (notes/sync-store.md).
- An engine transaction's holds and releases there commit with it and land with it, so engine state never names a blob that is gone.
- A commit the engine forgets takes sync's entries of its blobs with it, so no sweep is needed.

## Stamps
Rows carry stamps for the memo system (notes/engine.md, Derived values). Read "does any row under this prefix exist" through `cat_any`, which depends only on the first such row.

## Memory overlay
Rows of ephemeral aspects and of memory commits live in memory (`overlay.rs`); the engine says each row's class (notes/engine-store.md, Local records). A row already in memory stays there, and one over a durable row is a bug. The node log and peer records are durable whatever the mode, so osis-sync keeps its memory part in a second store.

## Implementation
- **Backends** (`Backend`): `MemoryBackend`, where `record_history` keeps every value ever written for the forensic tests, and `RedbBackend` (pure Rust; SQLite was rejected for its C build). redb refuses every call after an I/O error until it is opened again.
- **`Faults`** plans failures over every durable write: fail, crash, or succeed unsynced.
- Files are created readable by their owner only, and tightened on open.
