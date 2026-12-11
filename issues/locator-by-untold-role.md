# A locator redeemed by an untold role reaches nothing
> Summary: A node whose account was granted a role on a thing without being told redeems a locator of it (or of a thing under it): the redeem stays pending or ends, and the node never holds or reads the target, against spec/links.md §5 Redeeming a locator (opens the sharing point it names by its own things' claims). Two reproducers, both ignored here. Untraced.
> Priority: normal
> Tags: sync, osis

Reproducers (each ignored on this issue):
- osis-sync `public::a_locator_opens_the_sharing_point_it_names_by_the_redeemers_role`: node 0 grants node 1's account read on X untold, X strongs D; node 1 redeems D's locator, which names X. Fails at public.rs:376 `read by the locator` (left `None`). After the run node 1 holds no sync role on X or D, D's creation is unknown there, `redeem` still answers `Pending`. Replay: `cargo test -p osis-sync --test it -- --ignored --exact public::a_locator_opens_the_sharing_point_it_names_by_the_redeemers_role`.
- osis-chat `a_member_joins_and_syncs_through_a_relay_holding_from_its_node_root`: `chat::relay` grants the host's account sync on the chat and its link's K (untold); the host redeems Alice's locators of both with its node root as joiner. Each redeem returns, but chat.rs:223 fails `the relay keeps the chat and K` (the closure holds neither). Replay: `cargo test -p osis-chat --test it -- --ignored a_member_joins_and_syncs_through_a_relay_holding_from_its_node_root`.

Cause unchecked. In the first, `OSIS_SYNC_TRACE=all` shows node 1 sending `Units { kind: Open }` for X and node 0 asking `Head` of it, then nothing that grants node 1 a role. Check first whether the redeemer's open of the named point carries its account's claim keys at the Head answer's head (spec/sync-opens.md §4), and whether node 1 ever learns its own grant from that open. Related symptom, maybe one cause: issues/regranted-locator-unanswered.md (a re-granted reader's locator redeem ends at once).
