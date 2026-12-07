# Paged state still loaded whole on some paths
> Summary: State and deltas page (notes/engine-paged.md, notes/crdt.md Wire), so most writes and reads load only the pages they touch and a 10^6-key map's commit or snapshot applies in about 0.23-0.35 GB, but several paths still load a paged body or state whole: `covered` of a body paged below a map entry, tree roots of a collection paged inside another's elements, a snapshot's root tables at a partial read (about 50 MB at 10^6 commits), sequence edits against a stale or repeated base, ops with struct or map keys, writing a whole collection, snapshots of sequences holding writes with an end; a cold sequence edit writes about twice its pages' bytes.
> Priority: low
> Tags: security, performance, crdt, engine, store

A face of issues/work-grows-past-change.md (whole loads), and of bounded input where a peer's body is read whole (issues/resource-limits.md).

## Durable deltas
The pieces: streaming re-encode and piece iterator (osis-crdt `stream.rs`, notes/crdt.md Wire), engine apply per piece (notes/engine-paged.md Streamed apply), streamed readers of held parts (Streamed readers), encoder pages as elements come (`codec::Pager`). Target: memory about one decoded page plus the state pages touched, the store transaction's 16 MiB spill buffer, and a few bytes per element of tracking.

### Whole at the writer, within the rule (10^6 keys)
- The delta: the op API takes whole `Value`s (`Mutation::set`) and `DeltaBuilder` resolves the ops into one fragment, so the writer holds the input value (about 0.4 GB with the step's clone) and the delta (`approx_bytes` 1.9 GB: about 1.9 KB per entry of an int key and int value, a representation cost of `Map`'s records and key index). That is a fixed multiple (about 5x) of what the app handed over, within the rule; a streamed write API would need ops built and encoded page by page.
- A `set` of a whole collection loads it whole: it writes the difference (spec/crdt.md §9), so its delta names every live record of each key or value it removes, O(the old state's entries) however small the new value. A replace or removal of the position is the bounded way (notes/engine-paged.md, Whole-position writes).

### Measured (`memory::big_map_apply_memory`, release, in-memory stores, 10^6 keys)
Commit / snapshot with pages 21 / 22 MB. Write 2.2 GB, 135 s; a node holding the thing applies 0.23 GB, 276 s; a node applies the snapshot alone 0.35 GB, 224 s; about 0.23-0.26 GB of each is what the store keeps. Box at load 25-60, so times only roughly comparable. The snapshot's writer (a page at a time) is not among these figures.

### Left whole at a reader
- `covered` of a body paged below a map entry: one group, the body whole (`Fragment::positions_at` takes the snapshot's whole record at an entry, so a group of its pages meets every other group's writes there). Splitting it needs `positions_at` to descend into a record's content.
- Tree roots of a state with a collection paged inside another's elements (`osis_crdt::each_piece` with `keys` gives `Ok(None)`): read whole. A key's records on two pages of the outer map each hold their own inner pages, so an inner page read as the whole reads it needs the key's other records and their inner pages' records of its keys, recursively.

### Also not streamed
- Role-class bodies stay whole (rosters of thousands, not millions). Not streamed: paged positions inside a `Slots` slot, a sequence element's content or a page; paged sequences at apply; a reset over nested paged collections.

Store transaction memory is bounded already (the pager spills past `StoreConfig::spill_bytes`, 16 MiB).

## Texts and lists
Counted: osis-engine `scale::text_edits_are_flat` (by hand), `scale::map_edit_is_flat`, `set_by_value_is_flat`; whole fallbacks show as `paged op whole:` cost spans.
- **Placement bytes per cold edit**: an insert or delete rewrites two placement-table leaves (the top with its group rows, and the block's), a move more; about 15 KB on top of the edit's own pages at 10^5 chars. Byte-packed blocks and chunks with compact group rows would halve the table but need a block-to-pack map across splits. Rejected: keying chunks near blocks (an insert's chunk is the newest dots', not near its block); moving the top and groups into the aspect unit (grows by about what it saves).
- **Whole loads**: an edit whose base no longer matches the read near its change or has another length (a session flushing against its old base after a remote change), or whose window repeats elsewhere in the base (exact without a whole load needs the session's base version); an op whose layered follow or placement fails other than by a miss (`Partial::whole_pass`); a list edit with large items whose window the list does not lend; ops whose map keys or set values have struct or map parts (matched as the writer's type projects them, which the index cannot see).
- **Moves**: a move's follow finds each moved subtree's end by depth (`Placement::past`); after many moves depths are uneven and it can read most blocks.
- **Snapshots once writes end**: a snapshot of a paged sequence (or a collection paged inside another's elements) holding writes with an end reads the stored state whole before joining what they superseded (`pages::joins_by_page`): `osis_crdt::Joined` cuts what it joins at a page's dot range, and a range record may straddle it. Fix: split the joined records at the page's bounds.
- **Not paged apart**: collections inside list elements or at a `Slots` position (needs the element record's anchors kept apart, osis-crdt work).
- O(aspect state) by nature (notes/engine-paged.md, Whole rewrites): a reset of a paged collection or above it, a validity rebuild, a page coming to hold a collection to page.

## Snapshot root tables
A snapshot's root tables page (spec/crdt.md §8), but a reader covering only some positions still loads every table page first (`Src`/`Ci` count entries across the pages in link order): about 50 MB at 10^6 commits. Per-page tables would read in proportion to the positions read, at roughly 10-30% more bytes on text and list snapshots and a rewrite of the decoder's table and canonical checks (notes/crdt.md).
