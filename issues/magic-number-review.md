# Review of the picked tradeoff values
> Summary: Three picked durations trade one real thing against another and wait on Tess's review: `MAX_DRIFT` 1 h, `ROLE_KEEP` 90 days, `TOMBSTONE_LIFETIME` 30 days. Keep, change, or make each configurable? Every picked number with its justification: notes/arbitrary-values-table.md.
> Priority: low
> Tags: tess-call, spec

| value | trades | where |
|---|---|---|
| `MAX_DRIFT` 1 h | clock skew tolerated vs how far a commit's `ts` may lie ahead (and every bound measured from it) | spec/wire.md §2 |
| `ROLE_KEEP` 90 days | how long an offline node can return and sync cleanly vs replaced rotations kept | spec/wire.md §2 |
| `TOMBSTONE_LIFETIME` 30 days (recommended) | a holder offline longer logs a deleted entry again (re-deleted by the next writer that judges it) vs tombstone storage | spec/wire.md §2, spec/sync-store.md §5 |

## Question for Tess
These three are agreed trade-offs (notes/arbitrary-values.md), so each needs your sign-off: keep, change, or make it a setting? How much clock skew a node tolerates (1 h), how long a node can stay offline and still sync cleanly (90 days), how long a deleted entry's tombstone lasts (30 days). Not needed before alpha.
