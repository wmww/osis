# Epochs build: tests failing on branch binnacle-epochs-build
> Summary: Build step 2b (derived epochs, actors) on branch `binnacle-epochs-build`, rebased on heads (2a): engine lib green; 5 engine, 1 osis, 56 osis-sync tests fail and 9 osis-sync tests hang, causes untraced; not landed.
> Priority: critical
> Tags: engine, sync, tests

Causes are guessed from messages unless marked. Run osis-sync with `--skip` for the hangs to get the rest.

## osis-engine (beside tools/known_failures.txt's keyset-placing ones)
- `flows::until_link_backdated_grant_void_spec_perm_7` (flows.rs:1205)
- `scale::removing_a_node_spec_permissions_8` (scale.rs:2136, "A's profile re-keyed once")
- `validity::a_path_opened_by_a_mint_admins_read_secrets_waits_once_they_are_lost_spec_wire_4` (validity.rs:5061)
- `validity::one_path_in_the_clear_only_where_it_shows_no_reader_another_roster_spec_wire_4`, `validity::the_engine_states_one_path_for_a_creation_spec_wire_4`: a creation by a holder of its mint admin states a split path; the commit writes the new thing and the mint admin's `holds.0` (checked), and `clear_tells_nothing` refuses the clear form for that pair.

## osis
- `sharing::minting_under_a_thing_rotates_it_not_spec_crypto_4` (sharing.rs:314): minting a thing with admin G rotates G once per mint (checked: 4 role commits for 3 mints); guessed a leftover of KEM key due (rotation::kem) treating G as a holder needing keys.

## osis-sync: hangs
- `first::a_blob_is_fetched_once_per_holding_whatever_units_carry_it_spec_sync_streams_4`
- `first::a_first_sync_of_n_units_takes_the_same_round_trips_spec_sync_streams_4`
- `first::a_new_reader_logs_no_copy_of_what_its_source_holds_spec_sync_judgement_3`
- `first::a_node_holding_an_entry_of_s_has_its_head_logged_spec_sync_streams_4`
- `first::what_a_reader_fetches_and_drops_does_not_grow_spec_permissions_4`
- `growth::a_declined_grant_returns_storage_to_a_fresh_worlds_spec_sync_set_3`
- `holding::a_reader_reads_down_a_chain_of_standing_record_grants_spec_sync_set_2`
- `keep::a_reader_moves_a_store_departed_before_it_kept_s_unread_spec_sync_opens_6`
- `keep::a_removed_sync_holder_gets_nothing_past_its_removal_spec_sync_opens_4`

## osis-sync: failures
- `again::a_head_move_after_a_restart_logs_again_once_more_spec_sync_judgement_4`: assertion `left != right` failed: node 1's head moved
- `delete_keys::a_purge_author_other_than_the_signer_keys_level_2_spec_crypto_7`: called `Result::unwrap()` on an `Err` value: Permission { tid: Tid, ne
- `deposits::a_store_behind_is_moved_by_another_store_with_no_reader_online_spec_sync_store_6`: assertion `left == right` failed: node 1 moved
- `delete_keys::a_lowered_writers_old_keys_keep_its_writes_out_of_an_unread_store_spec_permissions_6`: assertion `left != right` failed: false: the head moved
- `deposits::a_removed_admins_step_moves_no_store_holding_the_removal_spec_sync_store_6`: assertion `left == right` failed: node 1 on node 0's head
- `deposits::a_removed_store_is_moved_past_a_step_rotating_more_than_its_removal_spec_sync_opens_6`: removed, node 1 holds nothing of S
- `deposits::a_deposit_after_a_removal_while_away_goes_nowhere_spec_sync_deposits_1`: assertion `left == right` failed: node 2 stands at the new head
- `deposits::invalid_role_entries_fill_only_their_bringers_budget_at_a_store_spec_sync_store_5`: node 1 holds the removal
- `grants::a_claims_sync_secret_opens_the_boxes_it_unlocks_in_its_own_transaction_spec_sync_store_3`: assertion `left == right` failed: Bob keeps T unread
- `grants::a_removed_reader_given_sync_again_keeps_the_epoch_its_claim_gave_spec_permissions_3`: assertion `left == right` failed: Bob keeps T unread
- `grants::a_reader_granted_again_reads_again_spec_sync_set_2`: assertion `left == right` failed: lowered false: Bob reads again
- `grants::an_open_at_a_store_costs_at_most_linear_in_holders_spec_sync_store_3`: the locator reaches Bob
- `grants::a_rotation_boxing_more_holders_than_a_page_lets_each_in_at_a_store_spec_wire_5`: assertion `left == right` failed: 8 entries in 4 pages of 2
- `grants::a_removal_from_a_reader_reaches_the_writer_with_its_new_keyset_spec_permissions_3`: assertion `left == right` failed: Bob reads what came after
- `grants::a_self_removal_from_a_reader_reaches_the_writer_as_its_new_keyset_spec_permissions_3`: assertion `left == right` failed: Bob reads what came after
- `growth::rotations_keep_keysets_flat_spec_commits_5`: assertion `left == right` failed: node 1 keeps each new sync secret of
- `grants::a_link_joiners_write_reaches_another_reader_spec_commits_4`: assertion `left == right` failed: node 1 reads node 2's write
- `growth::record_blobs_at_a_store_stay_flat_across_rotations_spec_permissions_4`: assertion `left == right` failed: the store holds the writer's record 
- `holding::a_bridge_carries_a_dependent_into_another_unit_spec_sync_set_2`: Alice reads T1 through Bob's bridge
- `holding::a_direct_removal_saying_retain_keeps_a_copy_that_reads_spec_permissions_3`: assertion `left == right` failed: a copy of T kept: J4W8BzgkxBsaupmCuL
- `growth::a_head_move_relists_nothing_between_a_reader_and_a_store_at_n_and_10n`: assertion `left != right` failed: the store's head moved
- `deposits::stamps_under_a_step_that_stopped_counting_are_charged_at_a_store_spec_sync_store_6`: node 1 holds the removal
- `holding::a_reader_judges_its_removal_by_a_signer_new_to_it_spec_crypto_5`: assertion `left == right` failed: Alice reads T0 no more
- `holding::a_mint_admins_readers_read_a_thing_no_more_once_its_record_grant_goes_spec_sync_set_2`: assertion `left == right` failed: back false, refiled true: node 0 rea
- `holding::a_reader_lowered_to_sync_keeps_its_sync_epochs_as_a_load_reads_them_spec_permissions_3`: assertion `left == right` failed: kept unread
- `holding::a_reader_down_a_chain_lowered_to_sync_reads_the_thing_no_more_spec_permissions_3`: assertion `left == right` failed: Alice reads T2 no more
- `holding::a_thing_made_beside_its_strong_opens_once_held_spec_sync_judgement_1`: assertion `left == right` failed: held first true: Alice reads Z
- `holding::the_last_reader_lowered_to_sync_keeps_the_store_for_a_later_reader_spec_sync_judgement_6`: assertion `left == right` failed
- `holding::lowering_the_only_path_to_sync_keeps_the_thing_unread_spec_permissions_3`: assertion `left == right` failed: she keeps it unread at sync
- `holding::a_thing_left_by_one_view_is_logged_again_by_one_still_holding_it_spec_sync_set_3`: assertion `left == right` failed: node 0 deleted X's value at node 1
- `holding::an_ended_way_found_keyless_drops_its_copy_spec_permissions_3`: assertion `left == right` failed: a copy of T0 kept: MeRmDpFew-q74bbLv
- `holding::a_thing_read_through_one_unit_and_kept_unread_directly_spec_sync_set_2`: assertion `left == right` failed: Alice reads T2 no more
- `keep::a_reader_moves_a_removed_store_it_never_showed_its_step_spec_sync_opens_6`: node 1 stopped: 14 entries kept
- `keep::a_reader_behind_catches_up_by_its_older_proof_then_opens_whole_spec_sync_opens_6`: assertion `left == right` failed: node 2 caught up
- `keep::a_reader_moves_a_removed_store_past_its_keys_spec_sync_opens_6`: node 1 stopped: 14 entries kept
- `opens::a_stopped_store_granted_again_reads_spec_sync_judgement_6`: assertion `left == right` failed: Bob reads T
- `public::a_node_keeping_a_thing_unread_takes_the_publics_claim_at_its_head_spec_sync_store_3`: assertion `left == right` failed: X kept unread
- `opens::an_until_passing_while_away_serves_nothing_after_it_spec_sync_opens_6`: node 1 took the write
- `public::a_stranger_redeems_a_locator_after_a_rotation_spec_crypto_4`: assertion `left == right` failed: read by the locator
- `opens::a_removal_while_away_serves_nothing_after_it_spec_sync_opens_6`: node 1 took the write
- `public::the_public_granted_again_is_read_again_spec_permissions_3`: assertion `left == right` failed: control: P lost with the public
- `opens::a_removal_after_a_restart_serves_nothing_after_it_spec_sync_opens_6`: node 1 took the write
- `retention::a_released_things_unit_write_stays_off_its_mint_admins_unit_spec_sync_store_2`: node 1 holds u's sync.0 write CommitId(c509fb4da53bbe61..)
- `stubs::a_holder_on_no_chain_is_no_stub_spec_sync_set_2`: called `Result::unwrap()` on an `Err` value: UnknownThing(Tid)
- `stubs::a_public_thing_referenced_is_read_by_the_referrers_reader_spec_sync_set_2`: called `Result::unwrap()` on an `Err` value: UnknownThing(Tid)
- `stubs::a_record_weaks_its_mint_admin_where_the_public_holds_a_role_spec_sync_set_2`: called `Result::unwrap()` on an `Err` value: UnknownThing(Tid)
- `stubs::a_reference_at_sync_keeps_the_thing_unread_spec_sync_set_2`: called `Result::unwrap()` on an `Err` value: UnknownThing(Tid)
- `stubs::a_strong_to_a_dependent_of_a_thing_held_at_sync_enters_nothing_spec_sync_store_2`: called `Result::unwrap()` on an `Err` value: UnknownThing(Tid)
- `stubs::a_strong_where_the_public_syncs_keeps_the_thing_unread_spec_sync_set_2`: called `Result::unwrap()` on an `Err` value: UnknownThing(Tid)
- `stubs::a_three_hop_chain_is_read_by_its_far_holders_stub_spec_sync_set_2`: called `Result::unwrap()` on an `Err` value: UnknownThing(Tid)
- `stubs::a_two_hop_chain_is_read_by_its_holders_stub_and_ends_at_its_removal_spec_sync_set_2`: called `Result::unwrap()` on an `Err` value: UnknownThing(Tid)
- `stubs::a_weak_brings_a_stub_kept_current_spec_sync_set_2`: called `Result::unwrap()` on an `Err` value: UnknownThing(Tid)
- `stubs::a_weak_in_held_history_brings_a_stub_spec_data_model_8`: called `Result::unwrap()` on an `Err` value: UnknownThing(Tid)
- `stubs::a_weak_where_the_public_syncs_brings_a_stub_spec_sync_set_2`: called `Result::unwrap()` on an `Err` value: UnknownThing(Tid)
- `stubs::an_unsignalled_grant_holds_nothing_spec_sync_set_2`: called `Result::unwrap()` on an `Err` value: UnknownThing(Tid)
- `holding::a_reader_removed_as_a_sibling_grants_on_a_dependent_reads_it_no_more_spec_permissions_3`: storm: past the cap of 2000 deliveries in one run (counted from the la
