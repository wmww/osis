# `osis://` links in text are not references
> Summary: Tess wants a tid written as `osis://<tid>` in a string or text to count as a weak reference, so that backlinks find a note that links a thing. The index counts tagged tids only.
> Priority: low
> Tags: engine, data-model

By plain matching, no Markdown: `osis://` and 20 base64url characters, in the current state. It keeps and syncs nothing. A false match costs one backlink. `osis://link/...` must not match. Index rules: notes/engine-refs.md.

- In a text, an edit updates matches from the edited span and 26 characters before it, never the whole text.
- A match may cross a chunk of a large string.
- Whether backlinks say that a reference came from text.
