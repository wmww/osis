# An honest world run notifies Stranded (left out)
> Summary: `promises::promises_hold_of_any_history_plain` fails on main at OSIS_WORLD_START=266925897497: a node is notified Stranded (did LeftOut) in an honest run. Untraced.
> Priority: normal
> Tags: sync, keys, tests

Replay: `OSIS_WORLD_START=266925897497 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (7 s). Fails at core/osis/src/net.rs:719: "manual net: node … notified Stranded(… did: LeftOut …) unexpected …: an honest run notifies nothing (`ManualNet::expect`)", after 75 steps (a fork and a switch among them: `Fork(0, 2, 3, 95313)`, `Switch(1, 0)`). Fails at 946f638d4b too. Related: issues/waits-on-a-designated-node.md (relay of a Stranded report).
