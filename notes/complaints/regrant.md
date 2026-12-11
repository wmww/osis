# regrant
> Summary: A hung world seed cost hours to locate: osis's `it` has no `testenv::checkpoint`, libtest captures node traces of a hung seed, and no stack sampler (gdb, perf) is on the box.

- `promises_hold_of_any_history_plain` at a hung seed prints "no checkpoint reached" and nothing else: the world driver and `ManualNet::until` pass no `testenv::checkpoint`, so no backtrace ever prints. Planting checkpoints in `Engine::run`, the node settle loop and `ManualNet::until` (and printing at every 2000th once hung) found the spot.
- `OSIS_NODE_TRACE` lines of a seed that never ends stay in libtest's capture: `--nocapture` is needed, which the hung-seed message does not say.
- A `ManualNet` storm at one instant took about a second a delivery, so `MANUAL_CAP` (20,000) never fired within the seed timeout: a storm read as a hang. A per-run wall or per-delivery cost bound, or a checkpoint in `ManualNet::until`, would have named it.
