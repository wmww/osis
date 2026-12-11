# Engine: paged state and large values
> Summary: How the engine keeps big states and big values at O(change): paged collections and sequences, streamed apply and readers, the snapshot writer, large values, freed links and repair, measured costs.

## Principle
Work is in proportion to change, whatever a state's or value's size: a write costs the pages and chunks it touches, a read loads what it reads and lets it go, and anything that must go whole is listed under Whole rewrites.

## Paged state (`engine/pages.rs`)
- **Rule**: a state pages every collection of two elements or more whose own bytes (collections paged below taken out, deepest first) encode to more than `PAGE_BYTES` (3 KB), by bytes alone, at any depth below struct fields, enum payloads and map entries. List elements and `Slots` slots are not stepped into (issues/paged-state-loaded-whole.md). The rest is the skeleton. Pages are size-split rows of table 0, not content-defined: local pages need no history independence.
- 3 KB: an op decodes and rewrites each page it touches whole (at 8 KB page decode and join were most of a cold edit's time), and 3 KB is above the store's 2 KB inline limit, so a page write leaves its neighbours alone.
- **Reads hold what they load only while they run**: a state a read loaded leaves the cache after it. A bounded read charges each piece it loads and fails `TooLarge` before the piece past the bound.
- **Lazy in memory**: a session loads the skeleton, then what it needs: a read at a path loads the pages along it (map keys through the key index, a sequence element through the stored placement); a write addressing map keys, fields or set values loads those; a join loads the pages holding the delta's dots and, in a map or set, every record of the values whose read it may move; anything else loads every page.
- **Whole-position writes**: a replace, put or removal reads nothing below its position (the reset covers every write there), and the apply joins it a page at a time, so replacing a paged map holds about a page. A `set` of a whole collection still loads it whole (its delta names every removed record).
- **Writes**: only the touched pages and the changed skeleton are rewritten, splitting a page past twice its target, dropping an emptied one. So a set gaining an element per write (the account's `holds.0`) writes one page, flat in the set. Every rebuild writes the whole state, old pages dropped shredded. A drop as covered rewrites shredded only the pieces that held the body's writes, flat in the state. Rejected: an append or delta form for unpaged states (a second stored form with its own shred and covered-drop rules). Table 1 (the key index) is a superset until the next whole write.
- A cached state is `None` exactly when the whole state is empty: an empty loaded part loads every page first (the skeleton drops a record holding only paged content, so cheaper rules dropped valid paged maps).

## Paged sequences
- A paged text or list keeps its placement in table 2 (`osis_crdt::SeqPlace`: blocks with visible counts and depths, two levels so an edit rewrites only the groups at its ends, a dot → block map in chunks). Exact when present: a write it does not follow removes it, laid out anew at the transaction's end; a read finding it missing reads the sequence whole and never writes.
- **The work bound** (joins and ops alike): run on what is loaded, load what the run missed, run again, until a run misses nothing or the runs before the latest summed past about one whole pass in work, then go whole. The latest run's work is left out, as going whole repeats it: one dear run never goes whole for its cost alone, and all the runs cost at most a whole pass plus two runs, each at most the run on the whole state (`pages::Runs`). Work, not runs: a move and an insert far apart take many runs of little work each. A follow notes every miss it can before changing anything.
- **Loaded ahead**: a commit's op names indices on the state its earlier ops made, so each op's reads are taken back through the earlier ops' shifts and loaded before the first run. Rejected: keeping a run's progress across loads (the builder borrows the state its view follows).
- A local insert stamped above the placement's newest position write places right after its anchor, so a cold insert loads only the page its record goes to.
- An `Op::Edit` (what `osis::text` writes) resolves at base's indices when the read matches base near the change, else looks at every record. Still whole: a list edit whose window the list does not lend, an edit whose base no longer matches, a `Slots` text. Each whole load is counted in a cost span (`paged op whole: ...`); the paged tests assert none.

## Streamed apply (`apply/atomic.rs`)
- `examine` decodes whole only role-class and `created.0` parts; every other part is checked streaming, keeping nothing, and streamed again at apply decode-only, each piece joined and its pages evicted.
- A piece resetting a paged collection joins a page at a time (`pages::join_reset`), re-laid out whole only when encodings change or an element outgrows a page.
- Deaths are noted join by join and dates read no piece, so neither listener events nor history rows show how a delta was split.
- A record on a paged collection's path whose content is all paged keeps its creation only in the set's keyed path, taken again at every write of the set, else a creation arriving after the content was lost to the store. Rejected: a "paged" marker in osis-crdt (non-lattice) or keeping such records in the skeleton.
- Oracle: the pre-streaming join (`apply/oracle.rs`) swapped in for the join alone; `apply/tests_paged.rs` runs random and hostile histories in both, reloading from the store after every step (the cache can hide what the store lost).

## Streamed readers
- What reads a held part again goes through `apply::each_held_piece`, a piece at a time.
- **Checked once.** A stored record holds only parts `examine` checked in full, so every read of a stored part is decode-only: it takes `osis_crdt::Checked`, made only by `apply::checked` (tools/policy.py refuses others). The store backs it: records and pages are AEAD units, so changed bytes fail to open; decode-only still enforces grammar and limits. Bytes not yet checked (received, pending, parked) go through the full check.
- **Read at positions** (`apply::held_part_at`): the part's skeleton and only the leaf pages holding the asked positions, named by the part's page index (`pi/`, built at first apply, about 30-60 B per leaf). So a cover judgement is flat in the snapshot's size. Rejected: keeping a paged snapshot decoded whole (memory O(state) per held snapshot).
- **One reader of a stored paged state** (osis-crdt `page_view`, notes/crdt.md): whatever reads the state as stored rather than through the cache goes through it, each page stripped of gone writes and given back records the pages dropped. Readers differ only in where they need a page: in place (the snapshot encoder, the sweep) or standalone (presence, a snapshot's writes and stamps, tree roots).
- **The snapshot writer** (`retention::snapshot::SnapState`) reads the stored skeleton and pages a page at a time and never loads the state; debug builds encode whole too and require the same bytes. A snapshot of the state as it reads once writes with an end are gone (spec/crdt.md §8) joins the stored state with `over`, the join of what those writes reach without them, page by page, so it too holds a page at a time. Rejected: keeping that state stored beside the current one (a second stored state per aspect with expiring writes).
- **Left whole**: a body joining its aspect's held writes (once), role-class bodies, `covered`'s body side, undo's before state for map and set writes, and what is whole by nature (`rebuilt`).

## Whole rewrites (O(aspect state) or more)
Every rebuild (also O(aspect history)); a reset where `join_reset` does not apply; a page or skeleton coming to hold a collection to page (once); an op neither addressing keys, fields or set values, nor replacing a whole position, nor served by a sequence's placement; `Engine::get` of a whole value; the index rebuild once per build. What remains: issues/paged-state-loaded-whole.md.

## Large values (`engine/large.rs`)
- **Writing**: large positions are chunked before ops resolve, one `BlobWriter` per position. A list `edit` keeps the links the list lends at the edit's window and writes only trees of items not held.
- **Reuse**: a `set`/`replace` over a held link builds the new tree reusing equal chunks (blob and key kept unless class, expiry or salt differ). An edit writes and logs the changed chunks plus the root (within 1.03-1.1x of the new-chunk bytes); local CPU stays O(value).
- **Reading**: whole up to `MAX_READ` (1 GiB); streaming through `next_chunk`.

## Freed links and repair
- **Freed sets** (`retention/freed.rs`; design: notes/chunk-links.md): a body dropping (not as invalid) puts the links it holds into `fl/` rows. Every transaction ends by judging them: a link still reached is kept; one that does not open under its key or salt (copied or forged) is removed with nothing dropped; else it is freed, its node walked and the key zeroed. A source node not held leaves links waiting (memory only; a start judges every row).
- **`engine/tree_refs.rs`**: reachability counted by what moved, never walked whole. Per thing, a count per link from sources' roots and counted nodes; roots are a memo per source, and nodes are immutable, so an edit costs its changed tree path, whatever the value's size. A link is counted by what opens it (blob, hash, key): a wrong-key link counted first would hide the tree the right one opens. About 350 B memory per counted link (notes/decode-bounds.md). Debug builds compare every answer with a fresh walk (a wrong answer loses a held chunk).
- Sync's side: notes/sync-read.md (Pieces, repair, freed links). Lost access: notes/engine-lost-access.md, Forgetting.
- Residue: a tree no reachable peer holds keeps its thing's freed links waiting for good. A body dropped as invalid frees nothing (a holder judging it valid still logs it). A co-writer's concurrent reuse can lose a piece at a node keeping S in a blind store (repair below). Rows last until every source acks, about 12 000 for a dropped 1 GB value.
- **Repair** (spec/sync-store.md §1): read judges a held piece of a must-hold body lost once some source shows it deleted and none present, and calls `Engine::relink`. It rewrites, with a fresh stamp and re-encrypted, only the large positions of the current value whose tree holds the lost blob, where the node may write and passes the content on (spec/crypto.md §4). A plain write: it overrides a concurrent unseen edit of that position (bounded to the affected positions). Not repaired: set elements and map keys holding links, values whose own delta was compacted, expired values.

## Costs counted
At n and 10n (to count again across sync: issues/sync-tests-owed.md):
- A map entry edit (500 / 5000 entries): 30 / 40 KB of store writes; a new session's first read loads 2 pages, its first edit 3, writing 1.
- Set ops by value in a new session (10^3 / 10^4): 1-3 pages loaded, 0-1 written.
- A text op in a new session (80k / 800k chars): a read 2-3 pages; an insert, delete, edit or undo 2-5 loaded, 4-6 written; 40-107 KB of store writes; no blob read except the aspect's first death (reads the first commit once).
- A read+write rotation (20 / 200 writers): 2.76 KB per remaining holder (budget: notes/chat.md).
