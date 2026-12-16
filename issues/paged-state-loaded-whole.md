# Paged state still loaded whole on some paths
> Summary: Large values are kept in pages (notes/engine-paged.md), but some paths still load a whole body or state, so one small edit can cost the size of the value.
> Priority: low
> Tags: security, performance, crdt, engine, store

Whole loads show as `paged op whole:` in `costs`. Flat and tested: `scale::map_edit_is_flat`, `scale::set_by_value_is_flat`, `scale::text_edits_are_flat` (by hand).

**Reading what others wrote**
- A body paged below a map entry, when judging what covers it (`Fragment::positions_at`).
- A collection paged inside another's elements, when finding references (`osis_crdt::each_piece`).
- A snapshot's source tables: every table page before the first position. Tables per page would cost some bytes and a rewrite of the decoder's checks.
- Role bodies, and collections inside a `Slots` position or a list element.

**Writing**
- A text or list edit whose base is stale near the change, has another length, or repeats elsewhere in the text. An exact answer without loading needs the base's version.
- An op whose map keys or set values hold structs or maps: they are matched as the writer's schema projects them, which the index cannot see.
- A `set` of a whole collection writes the difference, so it reads the old state. Replacing the position is the bounded way.
- The writer holds the value it was given and the delta, a fixed multiple of it. Streaming would need an API that takes pages.

**Snapshots** of a sequence holding writes with an end read the whole state, since a joined record may straddle a page (`pages::joins_by_page`). Fix: split such records at the page's bounds.

**Bytes**: a cold text edit writes about twice its own pages, for the placement table. Byte-packed blocks would halve that. After many moves, following one can read most blocks.

By nature whole: a reset of a collection, a rebuild after a validity change.

Not checked since a13a8d32c7.
