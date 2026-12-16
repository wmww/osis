# Per-thing commit headers
> Summary: Proposal, not built: the signed header keeps only commit-wide fields and one salted hash per thing written. Each thing's own part travels sealed with that thing's copy, so a holder of one thing learns nothing of the others a commit wrote. Open: a commit with two entries for one thing.
> Priority: normal
> Tags: crypto, data-model, sync, tess-call, keys-rethink

Asked of Tess in issues/roster-shown-past-promise.md.

Today the header lists every thing and aspect written, with purges and paths, and every copy carries it whole.
- **Header**: version, author, kind, `ts`, expiry and the like, and per thing the hash of its **entry** with a random salt. The hashes are sorted by value and padded to a power of two, so only a rough count shows.
- **Entry**: the thing's tid, aspects, purge items, path, list, and the salt. It is sealed under the thing's roles secret (sync for a role commit, else read). A copy for T carries T's entry and the other hashes.
- The salt must be random, not derived from a header field, or a holder of one copy could test guessed tids.
- It would remove the `Split` form, path keys and the rule of one path.
- To check when building: every rule that reads another thing's part of the same commit.

**Open**: a hostile writer can put in two entries for one thing. Readers given different copies then read different writes, and no one sees it, since salted hashes cannot be told apart. A tag per entry from the tid and a commit-wide random value would show equal tags to all. But then anyone with a copy who knows a tid can test whether the commit wrote it. No secret that every holder of a thing has at every epoch exists to key the tag.
