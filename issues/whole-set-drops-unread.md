# A `set` removes what its writer could not read, where something beside it ends sooner
> Summary: A whole `set` that lasts longer than some character of a text in the value is made again as a replace, which drops what did not read there with all else, such as what a later revision of the schema wrote.
> Priority: normal
> Tags: crdt, engine

Replay: osis `ephemeral::repro_a_set_beside_a_text_that_ends_leaves_what_it_cannot_read`. The element of an enum case that the writer's schema does not know is gone, against spec/crdt.md §9 View. It takes no undelete, only a text partly written by a write that ends.

Checked: `resolve` (osis-engine, engine/write.rs) makes the ops again with `Writer::renewing`, and where that still keeps something that ends, turns each `Op::Set` into an `Op::Replace`. For a text it always does:
- `diff` (osis-crdt, ops.rs) notes every shown write of a text as kept before it looks which characters it writes again.
- By reading: the text's diff (seq_diff.rs) asks whether the character's creation ends, where an undelete's own write shows it.

By reading: a list of which anything ends is replaced whole there too, so items that did not read go.

Direction: a text and a list keep and renew character by character and item by item, by the write that shows each. Then nothing that ends is ever kept the second time, and the replace in `resolve` goes. The files are those of notes/engine-paged-design.md: after that work.
