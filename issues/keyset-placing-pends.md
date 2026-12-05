# Commits listing keys a rotation places pend where the rotation has not arrived
> Summary: Since keysets place interim delete keys (heads, notes/dependence-proposal.md Build order 2a), every rotation moves the keys a write lists, so a node receiving a write before the rotation placing its keys holds it pending (Miskeyed), and a re-judge can oscillate; eight osis-engine tests built on the old order fail, one hangs (ignored).
> Priority: normal
> Tags: engine, tests

spec/crypto.md §7 (interim): a listed level-1 or level-3 key is right once a held valid keyset body ordered before the commit places it. With steps only admin-issued `sync.0` writes placed keys, so a writer's or a KEM-key rotation left the listed keys alone; now each one moves them (`Core::listed_keys`: the newest current epoch's keyset).

Failing (cause checked for the first, guessed for the rest from their messages: a delivery order or held set missing the placing rotation):
- osis-engine `apply::keys::tests::a_parked_commits_box_opens_once_its_opener_is_held_spec_crypto_4` (keys.rs:1702, `Pending(.., UnknownCreated(..))`)
- osis-engine `closure::a_take_up_costs_what_the_opener_opens_spec_sync_set_2` (closure.rs:565, `(0, 41) at n, (0, 54) at 10n`)
- osis-engine `disputes::a_part_never_received_dropped_as_invalid_is_fetched_once_valid`, `late_choice_brings_back_what_the_default_dropped_spec_permissions_5_1`, `a_part_missing_again_that_turns_invalid_drops_as_invalid`, `a_creation_a_kept_removal_waits_for_is_kept_spec_permissions_5_1`
- osis-engine `keys::rotation_out_of_order_spec_crypto_4` (keys.rs:88)
- osis-engine `validity::differing_copies_join_by_copy_order_alike_spec_perm_5_2` (validity.rs:1585, `Pending(.., Miskeyed(..))`)
- After a `keys.0` compaction (a joining node lacks the replaced keyset bodies that placed the keys its commits list): osis-engine properties `rotation::tests_carried::rotation_judged_alike_by_a_node_joining_after_compaction_plain_spec_crypto_4` (every seed), `own_lowering_keyset_held_by_a_node_joining_after_compaction_plain_spec_crypto_4` (seeds 0-3).
- Hangs, ignored: osis-engine `sides::tests::a_remover_sides_with_its_own_counter_removal_spec_permissions_5_1` (a placing cycle guessed: notes/dependence-proposal.md Build order 2a).

Fix: each test hands the receiver the rotation placing the keys, or the design drops per-blob delete keys (notes/dependence-proposal.md, Questions for Tess), which ends key checks.
