# Engine reads that take a store failure for an answer
> Summary: A few reads turn a failing disk into "missing" or "absent". Each must fail its call.
> Priority: normal
> Tags: engine

- `references_below` in `engine/large.rs`: what it cannot read is absent, so a target may count as no longer referenced.
- The chunk-tree fetchers (`engine/blobs.rs`, `judge.rs`, `reads.rs`): as missing, so it is fetched and tried again.
- `Judge::stored`: as no pending copy. `Judge` has no way to return an error yet.

Known sites carry `// swallowed: issues/store-failures-swallowed.md`, which `tools/policy.py` checks.
