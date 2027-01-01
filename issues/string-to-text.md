# A string aspect cannot become a text
> Summary: No schema change turns a `string` into a `text`: an app that wants to needs a new AK and a transition. If it stays so, the text row of the register embedding has no purpose left.
> Priority: low
> Tags: schema, crdt, spec, tess-call

`string` to `text` is no allowed change (spec/versioning.md §4). A string above `CHUNK_THRESHOLD` is a link, which a join cannot embed (spec/crdt.md §7): the value would read absent and the first edit would hide it.

The first edit writing the string's chars itself does not mend it. Two nodes that each make a first edit while apart write two copies of the text: joined, they show doubled, or, with a reset before each, the later drops every edit made on the other. Small strings merge, as both nodes derive the same dots for their chars. Large ones would need the same: chars written under `Derived` dots that the register's own value cannot confirm.

For Tess: is a new AK enough? Then the text row of the embedding goes, with `embed_text`, `fit_embedding`, `Derived` sources and their part of crdt-model: a large simplification of osis-crdt and its spec. If not, the rule above is to be designed.
