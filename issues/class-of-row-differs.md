# class_of: the mint admin's row and the walk disagree
> Summary: At one seed the node closure's class of a plain thing differs between the mint admin's row (`plain_class`: Stub) and the walk (`walked_class`: Kept), failing the debug assert in `sync::units::class_of`. It predates 042bb03081. `order::held_set_decides_plain` and `order::rotations_first_or_last_read_alike_plain` are disabled on this issue.
> Priority: normal
> Tags: engine, sync, tests

Failing (core/engine/src/sync/units.rs `class_of`): "FTQRhIuYWBd6nJcNHM-s: its class by its mint admin 0stkQpw5f4LWlf6tI69n's row, and walked", left Stub, right Kept.

Replay: `OSIS_ORDER_SEED=728286014990 OSIS_ORDER_LEN=60 cargo test -p osis-engine --test it -- --ignored --exact order::held_set_decides_plain` (the same seed fails `order::rotations_first_or_last_read_alike_plain`). Both are disabled on this issue.

Cause: not traced. A guess: `walked_class` counts `core.unread(x).holds_any()` toward Kept, and `AdminHold` (`admin_hold`, `plain_class`) does not. The failure also shows on a binary from before 042bb03081, so the void-grant change did not cause it.
