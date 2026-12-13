# Sync faults the retired random sync tests found
> Summary: Untraced sync faults from the retired random differential and sims: a storm under loss beside a peer holding every request (a script), and an engine Corrupt once seen at the end of a history.
> Priority: normal
> Tags: sync, engine, tests

They are faces of issues/diverged-while-held.md.

## A storm under loss beside a peer holding every request
A sync `World` of three accounts storms under loss with dup and delay while node 2 holds every request open: node 0 made about 14,800 deliveries in one run. Found by the sync sims (now gone). The script, on an `oracle_world(seed, 3, 3)` with `w.cap = STORM_CAP`: `New(0)`, `Grant(0, 0, 1, Gives::Writes)`, `Grant(0, 0, 2, Gives::Syncs)`, `Run`, then `w.lie(2, Some(Lie::Hold))`, `Lossy(Loss { drop: 100, dup: 100, delay: 300, delay_ms: 5000 })`, `Write(0, 0)`, `Run`, `Write(1, 0)`, `Run`. It stormed at seed 29 in the last run, node 0 stepping most with no wake set and nothing in flight at the panic (`storm: past the cap of 15000 deliveries`, harness/mod.rs). Whether a seed storms moves with any byte change: play the script in a scratch test over several `oracle_world` seeds (notes/sync-test-harness.md, Scripts, shrinking, replay), then trace the loop by hand (notes/test-harnesses.md, Storms and oracle fixes): print the two rules undoing each other at node 0. The fix gets a hand-written test of the trigger.

## An engine Corrupt at the end of a history
"end of history: Some(Corrupt(\"a verified delta failed to decode again\"))": the end-of-history check decoding a stored streamed delta again (`apply::atomic::stream_stored`) failed, at a full-size seed of the differential at 78d1462a33 (store faults `Disk(3, 23, Crash)`, `Disk(4, 18, Fail)`, `Disk(2, 6, Fail)`); not reached since. An engine invariant break until shown otherwise; `tools/bin-at 78d1462a33` builds the binary that reached it.
