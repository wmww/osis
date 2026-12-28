# Review of the picked trade-offs
> Summary: Three picked durations trade one real thing against another and wait on Tess: `MAX_DRIFT` 1 h, `ROLE_KEEP` 90 days, `TOMBSTONE_LIFETIME` 30 days.
> Priority: low
> Tags: tess-call, spec

**For Tess**, not before alpha: keep, change, or make each a setting? (spec/wire.md §2; every other picked number: notes/arbitrary-values.md.)
- `MAX_DRIFT`, 1 h: how much clock skew a node tolerates, against how far ahead a commit's time may lie.
- `ROLE_KEEP`, 90 days: how long a node can be offline and still sync cleanly, against replaced rotations kept.
- `TOMBSTONE_LIFETIME`, 30 days: how long a deletion mark lasts. A node away longer logs a deleted entry again, and the next writer deletes it again.
