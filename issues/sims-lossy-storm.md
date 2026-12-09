# Sims: a storm under loss beside a peer holding every request
> Summary: The sims' `lost_and_repeated_messages` scenario storms at seed 29 (full size): node 0 makes about 14,800 deliveries in one run while node 2 holds every request open over a lossy network. Untraced; `sims::scenarios_hold_their_closure_plain` is disabled on it.
> Priority: normal
> Tags: sync, tests

Replay: `OSIS_FULL=1 OSIS_SYNC_START=29 OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact sims::scenarios_hold_their_closure_plain` (the failing scenario is named after the panic). The gate's random offsets reach such a seed now and then, so the whole property is disabled (notes/gate.md, Failures) and comes back once this is fixed.

The script up to the storm: `Lies(2, Hold)`, `Lossy(Loss { drop: 100, dup: 100, delay: 300, delay_ms: 5000 })`, `Write(0, 0)`, `Run`, `Write(1, 0)`, `Run`; it storms in the last run, node 0 stepping most with no wake set and nothing in flight at the panic (`storm: past the cap of 15000 deliveries`, harness/mod.rs). Fails the same before the five sims became one property (each scenario then its own test). Trace the loop by hand (notes/test-harnesses.md, Storms and oracle fixes): print the two rules undoing each other at node 0.
