# An honest world run notifies Stranded (left out)
> Summary: `promises::promises_hold_of_any_history_plain` fails on main at OSIS_WORLD_START=266925897497: a node is notified Stranded (did LeftOut) in an honest run. Untraced.
> Priority: normal
> Tags: sync, keys, tests, keys-rethink

Replay: `OSIS_WORLD_START=266925897497 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (7 s). Fails at core/osis/src/net.rs:719: "manual net: node … notified Stranded(… did: LeftOut …) unexpected …: an honest run notifies nothing (`ManualNet::expect`)", after 75 steps (a fork and a switch among them: `Fork(0, 2, 3, 95313)`, `Switch(1, 0)`). Fails at 946f638d4b too. Seed 817707996021 fails the same way after 11 steps: `[Mint(2), Share(2, 0, 1, Write), Lose(3), Write(2, 0, 0), Write(2, 0, 1), Hold(3, 7, 0), Share(2, 0, 3, Admin), Write(3, 0, 0), Write(3, 0, 1), Fork(0, 2, 1, 125625), Quiet]`. Related: issues/waits-on-a-designated-node.md (relay of a Stranded report).
