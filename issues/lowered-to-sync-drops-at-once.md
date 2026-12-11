# A reader lowered to sync drops at once, with no pass
> Summary: spec/keys.md §15 (When it learns it) keeps a node that lost read syncing until a complete pass of the thing's units ends, so a grant again in that pass gives it back; a reader lowered to sync drops at once, since `Engine::read_ids` lists read units only and its units are kept in a blind store by then.
> Priority: normal
> Tags: engine, sync

Checked (world seed 73, before 6d5ce56eba): node 2 applies its lowering to sync, and `Life::drop_lost` drops at the next step (`thing_sync` is `Unread([Kept, Thing])`, `lost_passed` true at once); the grant again behind it arrives in the same exchange, after the drop. Since lost access keeps the node's own invalid parts, nothing is lost but the work of dropping and fetching again.

Direction: the pass a loss waits for runs over the units the node syncs of the thing, blind ones included, or the read units stay read until that pass ends (spec/sync-judgement.md §6 Read and unread move).
