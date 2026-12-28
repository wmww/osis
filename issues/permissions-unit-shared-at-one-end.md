# At quiet, two nodes can differ on which permissions units they share
> Summary: One end of a connection still shares an actor's permissions unit that the other end no longer does, with nothing in flight and no hostile node acting yet.
> Priority: normal
> Tags: sync

In the hostile node's story as a stranger, before it bends anything, node 3 (the reader) shares two permissions units with node 1 (Bob) that node 1 does not share with it. spec/sync-opens.md §4 has one shared set for both.

**Replay**: take the `UnitKind::Permissions` filter out of `history::check` (osis-sync's harness), then `OSIS_SYNC_START=804722780264 OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored bent::two_bends_plain`. It fails with "node 1 and node 3 hold different shared sets on their connection".

**Not traced.** The cause may be a statement that crossed another, or one never made as a node let the unit go (`opens/share.rs`). Nor is it known what a user would see: such a unit may count for nothing (§4 Answering), and then the rule wants its words changed, not the code.
