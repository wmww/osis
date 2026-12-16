# Sync faults the retired random tests found, untraced
> Summary: A storm under message loss beside a peer that answers nothing (with its script), and an engine "Corrupt" seen once at the end of a history.
> Priority: normal
> Tags: sync, engine, tests

**Storm.** Three accounts, loss with duplicates and delay, node 2 holding every request open: node 0 made about 14,800 deliveries in one run. On a world of three accounts with three nodes, its cap raised: `New(0)`, `Grant(0, 0, 1, Gives::Writes)`, `Grant(0, 0, 2, Gives::Syncs)`, `Run`, `w.lie(2, Some(Lie::Hold))`, `Lossy(Loss { drop: 100, dup: 100, delay: 300, delay_ms: 5000 })`, `Write(0, 0)`, `Run`, `Write(1, 0)`, `Run`. Seed 29 stormed last, but any change of bytes moves the seed: try several. Then find the two rules undoing each other at node 0 (notes/test-harnesses.md), and write a test of the trigger.

**Corrupt.** "a verified delta failed to decode again" at the end-of-history check, decoding a stored streamed delta (`apply::atomic::stream_stored`), with store faults on all three nodes. Not seen since 78d1462a33; `tools/bin-at 78d1462a33` builds it.

Not checked since 41c18af109.
