# Tests ignored until their setups tell grantees
> Summary: About 40 engine and osis-sync tests are ignored (`holding: told by a locator ...`): they entered granted things by the grant signal core no longer sends, and their setups do not yet tell the grantee by a locator; the held-model differential has no locators either, and the chat relay test's host finds no holder to answer its locators.
> Priority: normal
> Tags: tests, engine, sync

Core tells no grantee of a grant (notes/key-holding.md): a grantee enters by being told (a locator it redeems or follows) or by a reference it already syncs. The harnesses stand in for the telling:
- engine `LocalPeer::tell_peer` (from `know_all` and `pass_fires`): the grantee follows the granter's locator and refers to the thing by a weak from its node root, which gives its stub as the grant signal's held weak did; `pass_fires_to` follows only.
- osis-sync `World::told`/`tell` (redeems node `i`'s locator at each node of the holder) and the history step `Grant` (follows, then holds by a strong). `give` tells nobody.
- held-model's first entry has `Locator` steps, but `history::Model::of` fills no `net.locators`: a node following a locator is not in the model, so a differential history where a node follows one disagrees.

Ignored, by cause (run with `tools/ignores.py holding`):
- Setups that deliver commits by hand without telling the grantee (engine `apply::keys`, `rotation::{tests, tests_cut, tests_members}`, `flows`, `receive`, `validity`, `write`): fixed as in `order.rs` (`Played::told`) and `setting.rs` (`Base::told`), each following the granter's locator before the grant arrives (a locator followed after the grant arrived enters nothing until the closure next changes; check whether that is a bug of its own).
- `listing::purge_by_author_any_order_spec_perm_6`: the debug index check finds the live `secrets` index unlike one loaded afresh. Guessed: a harness weak plus a followed locator moves the index on a path the reload does not; possibly a real engine bug, replay first.
- `copies::a_copied_world_goes_on_as_the_original`: a copy's memo work differs from the original's (followed locators are in memory: `Engine::test_copy` copies them, an open does not).
- `thing_cost::what_a_thing_costs`: the dependent reader stores 1749 rows, over its 1500 bound; re-measure.
- osis-sync `grants`, `growth` (storage returns to a fresh world's), `holding`, `inbox` (stores moved on), `keep`, `opens`, `read`, `retention`, `stubs`, `flows`, `differential`: told by `World::told` (a strong at once) where they expected a stub before the strong, or not told at all.
- osis-chat `a_member_joins_and_syncs_through_a_relay_holding_from_its_node_root_spec_sync_set_2`: the relay host redeems Alice's locators of the chat and K and gets `Network("link: no holder answered")`; plan job 2 (dogfood cut-over) owns the host's entry.
