# Two histories with a fork end with a node told it is stranded
> Summary: Seeds 475716234101 and 623275088345 of `promises_hold_of_any_history_plain` end with a `Stranded` notice nobody should get. Untraced. A third seed that ended so was a missing seal waiting for a pass, and is mended.
> Priority: normal
> Tags: sync, keys

Replay: `OSIS_WORLD_START=475716234101 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`, and the same with 623275088345. "manual net: node … notified Stranded(…) unexpected: an honest run notifies nothing". Both are longer runs with a fork.

First to check: whether the thing is in a loop, where a missing seal still waits for a complete pass (spec/keys.md §6 Re-seal), and whether the reader's own pass ends before the writer added the seal (spec/sync-status.md §4).
