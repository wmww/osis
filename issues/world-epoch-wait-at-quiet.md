# A world seed pends at quiet on an epoch wait sources serve
> Summary: World driver seed 759113532425 (89 steps, a fork at the end): node 1 pends at quiet on a part waiting for an epoch (`Reason::Epoch`, not excluded), which the quiet check (`Engine::pends_at_quiet`) refuses. Fails on main's code alike (726b75d4c6); cause untraced.
> Priority: normal
> Tags: osis, engine, tests

Replay: `OSIS_WORLD_START=759113532425 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --include-ignored promises::promises_hold_of_any_history_plain`. Fails with `node 1 pends at quiet: [(CommitId(e5e10cf3f7178723..), Epoch(Tid(RN9gmqVPRKAvs_nxlpa7), Epoch { n: 5, .. }))]` (the world's quiet check). Seen by the pending-3 gate; the branch's change (carriers per part) does not reach it.

Leads: the script ends `Fork(0, 3, 2, 72863), Write(1, 2, 1), Quiet`; an epoch made on the other side of a fork is never brought (notes/pending.md, What a commit awaits), so check whether the epoch is excluded at node 1 and the quiet check reads it so, or whether a source holding it serves it.
