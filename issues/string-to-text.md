# A string cannot become a text
> Summary: No schema change turns a `string` into a `text`, so an app that wants to starts a new aspect. For Tess: is that enough? Then the machinery that shows old writes through a new encoding goes, some 400 lines of osis-crdt and the harder part of its spec.
> Priority: low
> Tags: schema, crdt, spec, tess-call

**Today** the change is refused (spec/versioning.md §4), though much of spec/crdt.md §7 (Embedding) exists for such changes: it shows what was written under one encoding through another, as a number becomes a counter. For text it cannot be made whole. A string past `CHUNK_THRESHOLD` is a link, which a join cannot embed, so it would read absent and the first edit would hide it. Nor can the first edit write the characters itself: two nodes that each do so apart leave two copies, or one that drops all edits made on the other.

**For Tess**, one of:
- **A change of type is a new aspect**, as most others are. Each encoding keeps its own writes, and the read shows the one written last. An app copies old values over by itself, also from a number to a counter, which is allowed today. `embed_text`, `fit_embedding`, the `Derived` dots of a source and their part of crdt-model go.
- **Keep it, and lose a little**: the first edit under the new type writes the whole value anew. Of two first edits made apart one is lost, once for each value. About as much code goes.
- **Keep it whole**: characters written under dots that both nodes derive alike, which a string held as a link cannot confirm. To be designed.
