# Engine store records and the persisted index
> Summary: What the engine keeps in its encrypted store, which tables are only an index, how a commit blob is made again instead of stored, and how an open uses them.

**Principle**: the commit records and local records are the truth. Every `node/*` table is an index, a function of the held commits, so a store whose index does not read is rebuilt, never repaired.

## Local records
- **Stored facts** (`engine/facts.rs`): most of what the node keeps beside its commits is a fact held whole in memory, declared once by the module that owns it (`Fact`: the key and value, how it is found by something else, whether its rows shred) and held as a field of `Indexes` (`Facts`). Only the owner can change it, and changes it in memory alone: each transaction's end writes the rows of what changed, an open reads them back. Nobody writes such a row by hand. A new fact is declared this way.
- **A row's class** (memory or durable) is its owner's: a memory commit's and an ephemeral aspect's rows are memory, whatever transaction writes them (`facts::Owner`). A row kept while its owner is not held here (a blob of a waiting commit, a forgotten commit's covers) carries the class itself (`Fact::memory`). A row in the wrong class shows nowhere until a restart, so the index check compares every row's class with its owner's (`Facts::checked`, `check_records`). A transaction's memory mode says what work it does, and places the blobs and commits it makes.
- **Others**, with no copy in memory or kept by hand until the keys rethink: prefixes and layouts in `engine/records.rs` and the module each names. `c/` holds applied commits whole, with what this node holds of each part; `t/` creation records; `k/` opened epochs.

## Aspect units
A unit exists exactly while its aspect has a state, so listing units by key lists a thing's aspects. It holds the state, the skeleton of a paged one (notes/engine-paged.md), or the ID of the commit whose part is the state. An aspect's tables: 0 pages, 1 keys of paged maps and sets, 2 a paged sequence's placement, 3 held writes (notes/engine-retention.md, Rows).

## Index tables
Rebuildable, in `engine/index.rs`; the debug index check requires a rebuild to give every row.
- `node/metas` holds only what this node judged of a commit, never what its header says. Every judgement input that came from a body is there, so an open judges a part as the running node did.
- `node/perm` holds the grant writes read from each role commit.

## Blob seals
A commit's blob is a function of the commit and its **seal**: its length, its key, and per section a key and nonce. So a reader keeps the seal (`bp/` rows) and not the blob's bytes, and makes the blob again, byte for byte, when a peer asks (`Engine::regenerate`). Serving costs one encryption.
- A seal is kept only where it was checked to make its blob again. Record blobs, and blobs carrying a part the commit as held lacks, keep their bytes.
- **Before what makes a blob changes, its seal changes** (`bodies::unseal_record`). A section whose part is leaving is kept as ciphertext. Where the header changes or the commit goes, the blob is made a last time and its bytes are given back to the store, if an entry still names it, and the seal is shredded: a key left in a row opens the blob wherever its bytes still are.
- **A strip is a fact of the record**: which parts a blob must leave out is read from the record alone, and a strip is for good.
- Rejected: the blob as the truth and no parts in the record. Every body read would open an AEAD to save about 250 B a thing.

## Rows that repeat no stored fact
An open decodes each header from its record, so no table repeats one. Two rows are kept though they could be derived:
- `t/` creation records: some arrive with no `created.0` part here, and all must be held before an open judges anything.
- `refs from`: without it the closure walk would read every state of a thing to find its references.

## Open
- **Fast**, when the tag matches (a hash of the sources that derive the index): it reads record heads, headers and index rows, and no blob. Each held commit is judged once after it.
- **Rebuild**, when the tag differs or a row does not decode: every commit is judged again and the index written. Boxes are opened only after that: before it, a removal read too early removes nobody, and the node would take back secrets it had dropped.
- The role walk is rebuilt at every open (issues/start-cost-grows-with-held.md).
