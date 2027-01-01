# A join by a locator takes a redial where its link delivers
> Summary: In the world test a node redeems a locator from a node it can reach, and joins only after 30 s, a redial: seed 756295316449 of `promises_hold_of_any_history_plain`, on main before the change that met it.
> Priority: normal
> Tags: sync, tests

Replay: `OSIS_WORLD_START=756295316449 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored promises_hold_of_any_history_plain`. Fails as `node 2 joined bOxjfDINPWh0YhtN_ChHn_ZORgya9aBS by node 3's locator in 30000 ms, past 0`, on the last step of 26, a `Fork`. Every hold is released before the redeem, so the link delivers.

Seen at 6a4da7ed59 and c7f8113f28. Untraced. A guess: the opens rebuilt just before (one name sought on a connection, who dials under a name does not stand for it) leave the redeemer's name unsought on a connection already up, until the next dial.
