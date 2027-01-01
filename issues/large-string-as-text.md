# A large string turned into text is lost
> Summary: After a schema changes an aspect from `string` to `text`, which the evolution rules allow, a stored string above the chunk threshold reads as absent, and the first edit drops it.
> Priority: normal
> Tags: schema, crdt, spec, data-model

Checked at the osis API: under `string` a 2 MB value is written, then the schema's next revision, which `osis_schema::check` passes, says `text`. A 10-byte value reads and edits as before. The 2 MB one reads absent, and inserting 2 characters leaves those 2 alone.

Cause, two rules that each leave links out:
- **Read**: a string above `CHUNK_THRESHOLD` is stored as a link (spec/data-model.md §6), and a `text` position takes none (`takes_link` in core/schema/src/typed.rs), so the typed read is a mismatch.
- **Edit**: the embedding of a register in a text slot takes "a string" (spec/crdt.md §7; `embed_text`), and a link is none. So the new slot starts empty and, being newer, is what reads.

The read alone could take a link at `text`. The edit cannot be mended the same way: a join holds no chunks, so it cannot embed what a link stands for. Directions: the first edit under `text` writes the string's chars itself, as a writer that holds the chunks; or `string` to `text` leaves the allowed changes (spec/versioning.md §4) and is a new AK.
