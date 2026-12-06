# Tests shaped by grant fires
> Summary: osis-chat's relay test keeps a setup that relied on a fire announcing each grant, and some passing tests' comments still describe grant fires or signal stubs.
> Priority: low
> Tags: tests, sync, engine

- osis-chat `a_member_joins_and_syncs_through_a_relay_holding_from_its_node_root_spec_sync_set_2` (ignored): the relay host redeems Alice's locators of the chat and K and gets `Network("link: no holder answered")`; the dogfood cut-over owns the host's entry.
- Comments describing grant fires or signal stubs in passing tests: engine `retention/mod.rs` (`his grant's fire comes with the last`), `rotation/tests_cut.rs` (`N is told of its grant by its signal`), `tests/it/{receive.rs, scale.rs (twice), flows.rs, closure.rs}`. Each says what the setup does now, or the test goes if it checked the fire.
