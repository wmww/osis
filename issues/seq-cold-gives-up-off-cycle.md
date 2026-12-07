# Paged placement gives up off a broken cycle
> Summary: `seq_cold_edits_keep_placement_plain` fails on main at some seeds: the paged placement gives up on an edit that writes on no node of a broken cycle, so it falls back to the whole state where it should not.
> Priority: normal
> Tags: engine, crdt, tests

`engine::pages::tests::seq_cold_edits_keep_placement_plain` at `OSIS_SEQ_COLD_START=947323210937 OSIS_SEQ_COLD_SEEDS=1` (osis-engine lib, `--ignored`) panics at step 143: "gave up on the pages off a broken cycle". `run_ops` returned no result for a delta `on_cycle` says touches no broken cycle: either the paged run gives up on a case it should handle, or `on_cycle` misses one (a fallback listed in issues/crdt-seq-linearization-cost.md). `OSIS_SEQ_COLD_SHRINK=1` shrinks it.
