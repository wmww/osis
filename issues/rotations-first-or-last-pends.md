# A part dropped out of history before its epoch waits never waits
> Summary: A signal joined under an epoch not yet known to wait, then dropped as out of history by a setting, stays dropped once the epoch's rotation shows the epoch waiting; a node given the rotation first holds the same signal waiting. Arrival order decides what pends (spec/overview.md Determinism; spec/commits.md §4 Apply). Reads are alike. Cause checked to the drop; the fix's side unsettled.
> Priority: normal
> Tags: engine, tests

Reproducer: `order::a_signal_dropped_out_of_history_waits_with_its_epoch` (disabled on this issue): `cargo test -p osis-engine --test it -- --ignored --exact order::a_signal_dropped_out_of_history_waits_with_its_epoch` fails at order.rs `rotation last: the signal waits for its epoch: []`. Found by the deleted order harness property (seed 157231206432), shrunk to three steps.

Peer 2 removes peer 1 from G (a rotation to epoch 3), writes a signal under epoch 3; peer 0 writes G's setting keeping no signal history. The node holds all but the removal, so epoch 3 waits (its keyset names the removal). Rotation first: the signal pends for epoch 3. Setting and signal first: the signal joins (epoch 3 unknown), the setting drops it (`DropFor::Other`, out of history), and when the rotation comes `apply::atomic::wait_again` takes back only held parts; the dropped one is neither held nor made missing, so nothing pends.

Direction: `wait_again`'s doc says a waiting part keeps its body and is judged only once its wait ends, so no drop holds for it; a covered or invalid drop turns missing by its drop verdict (`retention::drops`). Either an out-of-history drop does the same (missing, fetched, then waiting), or a waiting part's drop out of history is judged without its epoch at both nodes. Spec first: whether a part past its history keeps waiting on its epoch.
