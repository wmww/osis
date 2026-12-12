# Engine reads that take a store failure as an answer
> Summary: A few engine reads still read a store failure as an answer: blob fetches for chunk trees as `Missing`, large values' chunk errors as absent, and a judged commit's stored pending copy as none. Each must fail its call.
> Priority: low
> Tags: engine

- `engine/large.rs` `references_below` returns `Result<_, BlobId>` (the missing blob), so `osis_commit::Error::Storage` falls into "unreadable: absent".
- The chunk-tree fetchers (`engine/blobs.rs` `TxBlobs`, `judge.rs` `BlobReads`, `reads.rs` `Fetch`) map a failed blob read to `osis_commit::Error::Missing` (fetch and retry), and `apply::resolve_held` reads any resolve error as "not resolved".
- `Judge::stored` (`engine/judge.rs`) reads a failed pending-copy read as no copy, so `apply::pend::judge` answers `Open`; `Judge` has no error path yet.

Direction: the fetchers return `Storage`, `references_below`'s error carries it apart, and `Judge::stored` and its callers return `Result`. Sites the policy check sees carry `// swallowed: issues/store-failures-swallowed.md` (`tools/policy.py` `swallowed_failures`, which covers osis-sync and the engine); `reads.rs` and `judge.rs` `fetch` go through names it cannot tell apart (`get`, `blob`).
