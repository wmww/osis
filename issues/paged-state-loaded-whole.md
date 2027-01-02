# Paged state still loaded whole on some paths
> Summary: Large values are kept in pages (notes/engine-paged.md), but some paths still load a whole body or state, so one small edit can cost the size of the value.
> Priority: low
> Tags: security, performance, crdt, engine, store

Whole loads show as `paged op whole:` in `costs`. Flat and tested: engine `counts::inside_a_huge_value`.
- **Reading what others wrote**: a body paged below a map entry, when judging what covers it (`Fragment::positions_at`); a collection paged inside another's elements, when finding references (`osis_crdt::each_piece`); every page of a snapshot's source tables before the first position; role bodies, and collections inside a `Slots` position or a list element.
- **Writing**: a text or list edit whose base is stale near the change, has another length, or repeats elsewhere in the text (an exact answer needs the base's version); an edit of a list whose old or new items hold large values; an op whose map keys or set values hold structs or maps; a `set` of a whole collection, which writes the difference. The writer holds the value it was given and the delta: streaming needs an API that takes pages.
- **Snapshots** of a sequence holding writes with an end read the whole state, since a joined record may straddle a page (`pages::joins_by_page`). Fix: split such records at the page's bounds.
- **A text's placement** is laid out anew as a write in it ends. It is missing until the next edit where another step of the same transaction fails after the text was written.
- **References**: a collection in a record whose key another holds too, as two who put at one key at once leave it, at each join that reaches the key and each count of its links; the same at a reset.
- **Bytes**: a cold text edit writes about twice its own pages, for the placement table.

By nature whole: a reset of a collection, a rebuild after a validity change.
