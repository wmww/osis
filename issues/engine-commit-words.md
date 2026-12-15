# The engine's commit words differ from the API's
> Summary: The engine's `Written` and osis-commit's `Kind` stand beside the API's `Commit` and `CommitKind` without saying how they differ.
> Priority: low
> Tags: naming, engine, api

- **`Written`** is what a write call returns: id and time. The API turns it into a `Commit`, and for an ephemeral signal, which nobody holds, invents a kind and no parts. Better: the engine's write calls return the fields of `Stamp`, and so does the API's write.
- **`Kind`** is the header's kind, with two kinds of snapshot. The API's merges those and adds `Revert`. Better: rename `Kind` for what it is (about 200 uses).
