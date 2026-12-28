# Per-thing commit headers
> Summary: Proposal: a content commit's signed header keeps only commit-wide fields and one salted hash per thing written. Each thing's own part travels with that thing's copy, so a reader of one thing learns nothing of the others a commit wrote.
> Priority: low
> Tags: crypto, data-model, sync, tess-call

Asked of Tess in issues/blind-store-learns-past-promise.md. Today the header lists every thing and aspect written, with purges and paths, and every copy carries it whole.
- **Header**: version, author, kind, `ts`, expiry and the like, and per thing the hash of its **entry** with a random salt, sorted by value and padded to a power of two. The salt must be random, or whoever has one copy could test guessed tids.
- **Entry**: the tid, aspects, purge items, path and salt, sealed under the thing's key. A copy for T carries T's entry and the other hashes.
- It would remove the `Split` form, path keys and the rule of one path. To check: every rule that reads another thing's part of the same commit.

**Open**: a hostile writer can put in two entries for one thing. Readers given different copies then read different writes, and no one sees it. A tag per entry from the tid and a commit-wide random value would show equal tags to all, but lets anyone with a copy who knows a tid test whether the commit wrote it.
