# seq_cold_edits_keep_placement fails a seed: written in place
> Summary: The engine pages property `seq_cold_edits_keep_placement_plain` fails seed 789176011059 at step 67 (`written in place`, pages.rs:3490). Untraced; fails on main.
> Priority: normal
> Tags: engine, tests

Disabled whole (notes/gate.md, Failures). Replay: `OSIS_SEQ_COLD_START=789176011059 OSIS_SEQ_COLD_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact engine::pages::tests::seq_cold_edits_keep_placement_plain` (shrink with `OSIS_SEQ_COLD_SHRINK=1`). Seen by the merge gate at 0e456de095 on a change touching no engine code.
