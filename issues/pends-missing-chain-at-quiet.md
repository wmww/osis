# A node pends a commit on a missing record chain at quiet
> Summary: World seed 208062627705 ends with node 2 pending a commit as `MissingChain` at `Quiet`: the record chain it waits on never reaches it. Fails on main (98b0ff8242) and on verdicts-18 alike; cause untraced.
> Priority: normal
> Tags: sync, engine, tests

Replay: `OSIS_WORLD_START=208062627705 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`. Fails at core/osis/tests/it/world/check.rs:129: `node 2 pends at quiet: [(CommitId(50413336802b319c..), MissingChain(Tid(gsUChmqPZdS_WC1Pszy5)))]`, after 61 steps (the last: `Lose(3), Restart(0), Write(0, 1, 1), Write(0, 2, 0), Quiet`).

Found by the verdicts-18 gate; reproduced on main before that change. Cause untraced: which record of the chain node 2 lacks, and whether any node it syncs with holds it (an input never received, or one held but not served).
