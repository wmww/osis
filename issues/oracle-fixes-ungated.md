# Oracle fixes no gate seed reaches
> Summary: undoing any of the sync differential's oracle and harness fixes still in code fails nothing at its default (gate) seeds, so a regression in them shows only at full size: as a release check's false failure, or as a product failure the oracle then excuses. Either give each oracle corner a cheap hand-built check, or accept review by reading.
> Priority: low
> Tags: tests, sync

Each planted back in core/sync/tests/it/harness (`tools/mutate.py`, filter `--include-ignored differential::histories_hold_their_closure_plain`, default size): none fails.
- `ran`: a run gives a value write only where the account's closure holds its thing (`synced[i].contains(..)` -> `true`).
- `freeze`: grants and rotations lost as value writes are (`!e.commits.is_empty()` -> `e.wrote.is_some()`).
- `snapshots_lost`: a snapshot lost by its signing node, not its account.
- `lost_writes`: a commit held only as evidence of another thing serves none of k (`holds(w.node(i).account, *k)` -> `true`).
- `hand`: the reference's clock set before its commits are handed, not after.
- `unpair`: only a store failure leaves a removal's outcome unknown (`is_err_and(Error::is_store)` -> `is_err()`).
- `World::run`: quiet waits out passes begun while it waited (`waited != Some(self.deliveries)` -> `waited.is_none()`).

Each was found at full size and guarded by a shrunk-script replay until those went (notes/principles.md, Never pin a seed). An undone fix can go either way: an excuse taken away fails a correct node, and a wrong one (a refused removal taken as applied, a reference missing a commit) stops checking what that node must read. The signal fixes of the same set (a removed node unaware of its removal taking a fire, signal expiry) are gone: the oracle takes the held signals from the reference twins.

Chosen (Sheave): each oracle corner gets a cheap hand-built check of the model itself (a small world given to held-model or the harness's reference, asserting its answer), so undoing an oracle fix fails a default test without pinning a seed.
