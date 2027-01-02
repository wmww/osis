# Review of the picked trade-offs
> Summary: Two picked durations trade one real thing against another and wait on Tess: `MAX_DRIFT` 1 h and `TOMBSTONE_LIFETIME` 30 days. A third, `ROLE_KEEP`, bounds nothing and can go.
> Priority: low
> Tags: tess-call, spec

**For Tess**, not before alpha: keep, change, or make each a setting? (spec/wire.md §2; every other picked number: notes/arbitrary-values.md.)
- `MAX_DRIFT`, 1 h: how much clock skew a node tolerates, against how far ahead a commit's time may lie.
- `TOMBSTONE_LIFETIME`, 30 days: how long a deletion mark lasts, against the rows kept. A node away longer logs a deleted entry again, and the next writer deletes it again.

**No question**: `ROLE_KEEP`, 90 days, keeps replaced role parts from being dropped as covered, and no role aspect is ever covered by a snapshot. It goes as the spec is rewritten (spec/history.md §2 Fixed retention, §4; `retention/history.rs`).
