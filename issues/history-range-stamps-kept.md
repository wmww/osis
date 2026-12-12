# Grant history range stamps are never dropped
> Summary: `held::Timelines::history_to`'s range stamps keep one stamp key per dyadic interval holding each key a grant's history ever changed at, after the grant writes there leave.
> Priority: normal
> Tags: engine

`Timelines::moved` stamps each `osis_perm::paths::Changed::grants` entry with `Stamps::wrote_at(.., |_, _| false)`: no interval is ever stamped empty, so none is pruned. Memory grows with the distinct keys at which held grants' histories ever changed (each about 50 stamp keys: one per dyadic level the held keys differ in), not with what is held now: releasing a thing leaves its grants' stamps. A node whose roles churn for years keeps them all (notes/principles.md, Close leaks).

`wrote_at`'s `empty` answer moves no reader either way (an empty interval is stamped as a removal, which still moves what read it, and its prune moves its bucket): it only decides what may be pruned. So any exact account of the places held fixes it without touching correctness.

Direction: places are the keys of the applied writes on the grant. `Changed::grants` names only the earliest changed key, so a change at `k` can drop places after `k` too (a released thing's whole history): keep the places stamped per grant in `Timelines` (as `stated_at` does for receipts, restored with the timeline), and at a change at `k` re-stamp each kept place at or after `k` the walk no longer holds (a range query on the walk's per-grant `hist`), `empty` answered from the kept places.
