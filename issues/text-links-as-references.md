# `osis://` links in text are not references
> Summary: Tess wants a tid written as `osis://<tid>` in a string or text to count as a weak reference, so that backlinks find a note that links a thing. The index counts tagged tids only.
> Priority: low
> Tags: engine, data-model

By plain matching, no Markdown: `osis://` and a tid, in the current state; `osis://link/...` must not match. It keeps and syncs nothing, and a false match costs one backlink. Index rules: notes/engine-refs.md. In a text, an edit updates matches near the edited span, never the whole text; a match may cross a chunk of a large string. Open: whether backlinks say that a reference came from text.
