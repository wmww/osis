# `osis://` links in text are not references
> Summary: A tid spelled `osis://<tid>` in a string or text value should be a weak reference (spec/data-model.md §8), so backlinks find a note that links a thing (Tess, by plain substring matching, not Markdown parsing). The reference index counts tagged tids only.
> Priority: low
> Tags: engine, data-model

- Wanted: every `osis://` followed by a tid's 20 base64url characters (spec/data-model.md §1 text form) in a string or text value of current state is a weak reference to that tid, from that thing and AK. It keeps and syncs nothing. Matching needs no parser and works in every string type; a false match costs one backlink row (references may dangle). Index rules today: notes/engine-refs.md, Counted.
- Design points:
  - Text CRDT values (`markdown`, `text`): the index is kept per write in proportion to the write, so an edit updates matches from the edited span and up to 26 characters before it, never by rescanning the value.
  - Large strings are chunked (spec/data-model.md §5) and a match may span a chunk boundary; a large value's references are read once from its chunks and kept per link (notes/engine-refs.md, Large values): text needs the same.
  - `osis://link/...` (a share link, spec/wire.md §10) is not a tid and must not match.
  - Whether backlinks tell a text reference from another weak one (rows carry source and AK only).
