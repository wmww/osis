# Inbox names outlive the inbox
> Summary: osis-sync's `inbox` module, notes/sync-inbox.md and engine comments still say "inbox" for what the spec calls deposits (spec/sync-deposits.md) and a holder's keys; rename them so the code reads as built that way.
> Priority: low
> Tags: engine, sync

No thing is an inbox. Names to change: osis-sync `inbox/` (deposits, links, stranded reports) and its tests (`inbox.rs`, `driver/`), notes/sync-inbox.md (renamed for deposits, its links with it), and "inbox" in engine comments (core/engine/src: apply/mod.rs, apply/waits.rs, engine/mod.rs, engine/refs.rs, engine/write.rs, flows/mod.rs, retention/compact.rs, rotation/mod.rs).
