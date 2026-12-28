# What osis-crdt carries that may not pay
> Summary: Parts of osis-crdt built for a speed never compared with doing without, or kept twice, heaviest first, each with what to try. Found by reading the crate whole.
> Priority: low
> Tags: crdt, performance

- **The followed placement** (`seq_lin.rs`, `seq_place.rs`, `Layered`, `Foot` and `dry_follow` in `seq.rs`, the kept view in `delta.rs`; about 2,500 lines). A sequence's order is kept and patched, in blocks, in part, over a layer, so that an edit of a huge text costs what it changes. A whole pass is `linearize.rs`, 380 lines. To measure: up to which size a pass per edit is not felt, and whether splitting a text into parts serves the rest. Three ways to join a delta over a sequence follow the same records.
- **The index of held writes** (`held.rs`, `row_pages.rs`; about 2,300 lines without tests). It dates every write's death as bodies come and go, and packs its rows by a compressor of its own. To try: date when history or a drop asks, from the bodies at the positions asked.
- **Four names for a place**: `paging::Step`, `touch::Seg`, `supersede::At`, `winners::Place`, with a walk each. One path type and one walk would do: `touches` and `places` differ in how deep they go.
- **`Checked`** (`stream.rs`): reading a checked delta again skips the prune check alone now, so four entry points save about one pass. To measure, then perhaps drop.
- **`Op::Paste`, `cut_dots`**: no API reaches them, and they are wrong where a hidden character shares a row (issues/seq-paste-index-row-start.md). Out until the clipboard is designed (issues/api-deferred.md).
