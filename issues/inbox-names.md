# Inbox names outlive the inbox
> Summary: The engine's `flows::inbox`, osis-sync's `inbox` module, notes/sync-inbox.md and test variables still say "inbox" for what the spec calls external signals, sealed fires and deposits (spec/sync-deposits.md); rename them so the code reads as built that way.
> Priority: low
> Tags: engine, sync

Any thing takes external signals; no thing is an inbox. Names to change: `osis_engine::flows::inbox` (fires: `fire`, `carries`, `FIRES`, `drop_fires_on`), osis-sync `inbox/` (deposits, held fires, links, stranded), notes/sync-inbox.md (renamed for deposits, its links with it), and "inbox" in comments and test names (engine `strangers.rs`, `carriers.rs`, `rotation/tests_stranded.rs`, osis-sync `inbox.rs`, `driver/`).
