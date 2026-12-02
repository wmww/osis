# Tests shaped by grant fires
> Summary: Two tests keep a setup that relied on a fire announcing each grant (osis-sync `differential::quiet_waits_out_a_pass_begun_while_it_waits_spec_sync_status_1`, osis-chat's relay test), and some passing tests' comments still describe grant fires or signal stubs.
> Priority: low
> Tags: tests, sync, engine

- osis-sync `differential::quiet_waits_out_a_pass_begun_while_it_waits_spec_sync_status_1` (ignored): with the grantee told (`Grant` step) no pass begins while `World::run`'s quiet waits (`0 waits`); the grant's fire was what began one. It needs another event that starts a pass on node 3 while it waits for peers it cannot reach, or goes if `World::run`'s pass waiting is covered elsewhere.
- osis-chat `a_member_joins_and_syncs_through_a_relay_holding_from_its_node_root_spec_sync_set_2` (ignored): the relay host redeems Alice's locators of the chat and K and gets `Network("link: no holder answered")`; the dogfood cut-over owns the host's entry.
- Comments describing grant fires or signal stubs in passing tests: engine `retention/mod.rs` (`his grant's fire comes with the last`), `rotation/tests_cut.rs` (`N is told of its grant by its signal`), `tests/it/{receive.rs, scale.rs (twice), flows.rs, closure.rs}`. Each says what the setup does now, or the test goes if it checked the fire.
