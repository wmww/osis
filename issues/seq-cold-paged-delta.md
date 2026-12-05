# seq_cold paged delta differs from the whole state's
> Summary: osis-engine `engine::pages::tests::seq_cold_edits_keep_placement_plain_spec_crdt_6_1` fails at seed 551368494830, step 99: an edit on the cold (paged) sequence makes another delta than on the whole state. Cause not studied; seen failing at the commit making heads from current epochs, unrelated to it.
> Priority: normal
> Tags: crdt, tests

Replay: `OSIS_SEQ_COLD_START=551368494830 OSIS_SEQ_COLD_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact engine::pages::tests::seq_cold_edits_keep_placement_plain_spec_crdt_6_1` (`OSIS_SEQ_COLD_SHRINK=1` shrinks it). Listed in tools/known_failures.txt (rate). Fix with a hand-written reproducer (notes/principles.md, Never pin a seed).
