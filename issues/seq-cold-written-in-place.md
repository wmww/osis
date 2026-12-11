# seq_cold_edits_keep_placement fails a seed: written in place
> Summary: The engine pages property `seq_cold_edits_keep_placement_plain` fails seed 789176011059 at step 67 (`written in place`): a received Insert and Delete changes the paged skeleton. Fails the same at the property's first commit (c5d3ef1f1f): no landing broke it, a new gate offset found it.
> Priority: normal
> Tags: engine, tests

Disabled whole (notes/gate.md, Failures). Replay: `OSIS_SEQ_COLD_START=789176011059 OSIS_SEQ_COLD_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact engine::pages::tests::seq_cold_edits_keep_placement_plain` (shrink with `OSIS_SEQ_COLD_SHRINK=1`, about 15 minutes; it keeps most steps).

Known: the same seed fails at step 67 at c5d3ef1f1f, 3da99848c4, fceff7ce4a and main. Step 67 is a received delta (built on the older replica, two ops: an Insert and a Delete), on no broken cycle; `write_touched` returns `Some(Some(_))`, a new skeleton, where the property expects the pages written in place. Untraced: whether such a delta may legitimately move the skeleton (the property too strict) or the follow places it wrongly. Check first what in the skeleton differs before and after step 67.
