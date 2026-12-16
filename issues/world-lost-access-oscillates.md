# A node that lost read keeps dropping and taking back its read secrets
> Summary: Two world seeds storm: a node lowered from read to sync loses access again every round. It drops its read secrets, opens the thing's role entries again, pulls the unit from the start, and has the secrets back. The loop is traced, the rule that gives them back is not.
> Priority: normal
> Tags: sync, engine, tests, keys-rethink

Replay: `OSIS_WORLD_START=518402525865 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (and 518402525853), about 10 minutes each; then the printed script by `promises::replay_a_world_script_by_hand`. It fails with `manual net: a storm`. With `OSIS_NODE_TRACE=all` the node logs `lost access ...: secrets dropped read[..], sync kept` each round.

Look at: `retention::forget::forget` (what a loss forgets) against `redeliver::judge`'s `retaken` and `take_claims`; spec/keys.md §15, No secret taken back.

Likely the loop described in issues/removed-holds-what-never-held-lacks.md: secrets derived or claimed again from old boxes before the entries that end the role are judged. Then its fix waits on Tess's answer there.
