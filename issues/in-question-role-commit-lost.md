# A role commit giving nothing now is not fetched again once it would give
> Summary: A role commit giving nothing held is let go once no store entry keeps it (past its bringer's budget, spec/sync-ids.md §5 Peer budget), at readers and stores. Some of these give later without any side being chosen: a grant write a lowering dropped, once a later-held commit voids that lowering; a grant write whose writer's own grant arrives after it was let go. Nothing pulls its sync ID anew then, so the node reads as if it never existed until a join from the start.
> Priority: normal
> Tags: engine, sync

Only a side choice pulls anew (`Engine::choose`). Wanted: a role change that can turn a let-go write valid (any grant newly applied or lowering newly void on its thing) fetches it again (spec/sync-judgement.md §3 Dropped bodies: "valid again, the body counts missing and is fetched"), without keeping every dropped write (which hands a hostile writer unbounded storage). A test: lowering L drops b's grant g at a reader past b's budget, then the mint admin's removal of L's author (earlier point) arrives; g must apply.
