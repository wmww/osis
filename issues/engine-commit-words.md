# The engine's commit words differ from the API's
> Summary: `osis_engine::Written` and `osis_commit::Kind` name commit concepts the API names `Commit` and `CommitKind`; each should say what it carries (recommended: `Written` documented as a write's receipt, `Kind` renamed for the header's kind).
> Priority: low
> Tags: naming, engine, api

The API has one word per concept (notes/api-design.md); below it the engine keeps older words that name less or other.

- **`Written`** (`ephemeral/mod.rs`: a written commit's `id` and `ts`): what a write call returns of the commit it made, before anything reads it. `osis::Commit` is a read of a held commit (stamp with author and receipt, kind, reverts, parts). `written_in` builds a `Commit` from it, and for a commit nobody holds (an ephemeral signal's) invents `CommitKind::Content` and no parts. Options: (a) the engine write calls return the `osis::Stamp` fields they know (id, author, `ts`) as the engine's `Stamp`, and the API's write returns `Stamp`, not a `Commit` it may have to invent; (b) keep `Written` with its difference stated in its doc (a write's receipt, never a read).
- **`Kind` vs `CommitKind`**: neither is coarser: the header splits snapshots by class (`Content`, `Role`, `ContentSnapshot`, `RoleSnapshot`; wire values, spec/wire.md §4), the API merges them and adds `Revert` (a content commit with `reverts`). Options: (a) keep both, `Kind` renamed for what it is (the header's kind), the API's derived from it plus `reverts`; (b) the API exposes the header's kinds and `Revert` becomes the `reverts` field alone. About 200 uses of `Kind`.

Recommended: (a) for both, so each type says what it carries.
