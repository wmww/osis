# seq_cold_edits_keep_placement fails a seed: written in place
> Summary: The engine property `seq_cold_edits_keep_placement_plain` fails seed 789176011059 at step 67 (`written in place`), on main now and at the property's first commit: a received Insert and Delete changes the paged skeleton.
> Priority: normal
> Tags: engine, tests

The property is disabled whole on this. Replay (3 s): `OSIS_SEQ_COLD_START=789176011059 OSIS_SEQ_COLD_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact engine::pages::tests::seq_cold_edits_keep_placement_plain`. `OSIS_SEQ_COLD_SHRINK=1` takes 15 minutes and keeps most steps.

Step 67 is a received delta built on the older replica, on no broken cycle; `write_touched` returns a new skeleton where the property expects the pages written in place. Untraced whether such a delta may move the skeleton (the property too strict) or the follow places it wrongly. Compare the skeleton before and after step 67 first.
