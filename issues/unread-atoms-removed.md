# A whole `set` may remove an element whose blobs are not here
> Summary: A large string in a set, or as a map key, reads as absent while its blobs are missing, and a whole-value `set` made on that read removes it, though its writer never saw it.
> Priority: normal
> Tags: crdt, engine, data-model

Found by reading, not run. spec/data-model.md §6 has an unreadable link read as absent. `SchemaView::project` (core/schema/src/view.rs) gives a link of type `string`, `blob` or `any` as it is, so `diff` finds it typed, not among the new items, and removes it. Of any other type, the engine reads the link first (`Atoms`), and one it cannot read is opaque and stays.

Direction: an atom whose link cannot be read is opaque whatever its type. Whether it can is a question of blobs held, not of reading them.
