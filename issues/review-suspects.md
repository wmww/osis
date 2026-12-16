# Suspicions from a review, none confirmed
> Summary: Six doubts about engine and sync code from reading it. Test each: confirm it and file an issue, or drop it.
> Priority: low
> Tags: engine, sync, security

- **`Ground::may_log` returns early** (sync `read/live.rs`) when the engine says no over every stored blob. That is right only if more blobs never turn a yes into a no, and `loses_among` skips a blob that loses to another, so one may.
- **Two cutoffs reading each other's rows** panic (base `memo/cutoff.rs`). No pair does. Treat it as stale, or state the rule in the docs.
- **A `T/` record has two owners**: `forget_timed` and the sweep in `prune_timed` (engine `rotation/lost.rs`).
- **Trying a wrong secret on a section** costs a pass over the whole section, for every epoch held. Trying the blob's own key first would make copies cost one pass.
- **`records_moved`** puts off logging a new reader's record blob to the next pass each time. If records move more often than passes complete, it never goes.
- **A chosen side is forgotten at a release**, so a node that syncs the thing again may take the side its user decided against.

Not checked since 92a85a5b16.
