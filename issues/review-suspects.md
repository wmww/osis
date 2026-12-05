# Unconfirmed engine and sync suspicions
> Summary: Suspicions from a review of engine and sync code, each unconfirmed: `may_log`'s early return, cutoffs reading each other, two owners of a `T/` record, section trial cost, `records_moved` starving a new reader, sides lost on release. Probe each: confirm and open an issue, or drop it.
> Priority: low
> Tags: engine, sync, security

- **`Ground::may_log`'s early return** (core/sync/src/read/live.rs): it answers false when the engine's `may_log` over every stored blob is false, sound only if `may_log` grows with its blob list. `loses_among` (core/engine/src/sync/bodies.rs) skips a blob that loses to another in the list, so an extra stored blob may make a deciding one lose. Check monotonicity, or run the early check over `held` alone.
- **Cutoffs reading each other** (core/base/src/memo/cutoff.rs, `WouldBlock => unreachable!`): cutoff A whose derivation reads B's rows, with B reading A's, panics on re-entry. No pair does today; detect it and treat it as stale, or state the rule in the Cutoff docs.
- **Two owners of a `T/` record**: `forget_timed` follows the thing's secrets, while `prune_timed`'s "no longer held" sweep (core/engine/src/rotation/lost.rs) also runs. Keep one.
- **Section trial cost**: a wrong secret costs a Poly1305 pass over the whole section, not a 72 B wrap. Readers try held read secrets newest first, then the blob key, so a copy section of a thing with E held epochs costs E+1 passes, and a departed holder pays E passes per section of every commit it cannot read. Trying the blob key first for a blob with one empty-chain section would make copies cost one pass.
- **`records_moved`** moves the wait to the current pass at every move of S's certificate records. If they move more often than a pass completes, a new reader's record blob is never logged.
- **Sides on release**: a chosen side goes with R on a whole release. A node that syncs the thing again judges afresh, possibly taking the walk's side against what its user chose, and the dispute is told again: sides should stick. While the thing is held, R stays (spec/permissions.md §6 keeps role commits of any validity, `roles.0` is never snapshotted).
