# Large values read a failed chunk read as absent
> Summary: `engine/large.rs` `references_below` reads any error of a large value's chunks but `Missing` (a store failure included) as an absent value; a store failure must fail the call.
> Priority: low
> Tags: engine

`references_below` returns `Result<_, BlobId>` (the missing blob), so `osis_commit::Error::Storage` falls into "unreadable: absent". Direction: its error carries a store failure apart, and its callers return it. osis-sync's sites are fixed and checked (`tools/policy.py` `swallowed_failures`, `types::OrFail`).
