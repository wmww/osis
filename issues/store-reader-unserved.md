# A side's reader not served through a store at some seeds
> Summary: osis-sync `disputes::a_store_serves_every_side_of_a_fight_plain` at full size fails 6 of 40 seeds: a reader lacks a write of its own side after quiet, though the store's head holds both sides' write keys; cause not found.
> Priority: normal
> Tags: sync, tests, security

Failing (checked, `OSIS_FULL=1`): seeds 12, 18, 24, 27, 29, 38, each `seed N: node 4 holds its side's write ...` (seed 38: node 3), core/sync/tests/it/disputes.rs, the reader assertion. Replay: `OSIS_SYNC_START=12 OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored disputes::a_store_serves_every_side_of_a_fight_plain`. The gate's small size (seeds 0..4) passes.

At seed 12 the store's served head holds both sides' head write keys (a's and b's, as nodes 0 and 1 judge them), so the stamps are not the cause. Guessed: an open between the reader and the store left outdated, as seed 2 was before a member opened by any head sync key counted as of the head (`Creds::heads`); check the members on both ends at quiet as that chase did (notes/forks-principle.md, The store).
