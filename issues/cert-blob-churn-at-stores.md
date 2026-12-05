# Work grows with rounds since every writer deletes at stores
> Summary: Three osis-sync count tests fail since deletes went to a bag's writers (spec/sync-store.md §6 Delete): read's judgements per round grow, certificate blobs logged grow with n at an idle reconnect, and a quiet start commits once in a store. Guessed cause: any writer now deletes a certificate blob it judges losing, where before only a holder of the sealer's write delete key could, so certificate blobs are deleted and logged again.
> Priority: normal
> Tags: sync, tests

- Failing (checked, by run): `growth::a_declined_grant_returns_storage_to_a_fresh_worlds_spec_sync_set_3` (growth.rs:887, "read's judgements per round grow with the rounds played: rounds 2-4 514, the last three 516"); `idle::an_idle_reconnect_sends_reads_and_judges_the_same_at_10n_spec_sync_streams_4` (idle.rs:76, "certificate blobs 3 at n, 21 at 10n"); `read::a_start_after_a_session_finds_nothing_owed_at_n_and_10n_spec_sync_judgement_3` (read.rs:2875, "(engine, store) commits per node's quiet start: [(0, 0), (0, 1), ...]").
- Cause guessed, not traced: `live::delete_item` signs for every blob with the head write key; certificate blobs' Delete rule (spec/sync-store.md §6 Certificate blobs) needs a winner of its kind at that source. Next: count Deletes of record blobs per round in the idle test.
