# An idle reconnect lands in one of two branches, 24 stream rows apart, whatever the units
> Summary: `idle::an_idle_reconnect_sends_reads_and_judges_the_same_at_10n_spec_sync_streams_4` fails at idle.rs:92 "with a node keeping them unread: store rows read <- streams 349 at n, 373 at 10n" (allowed: 8 more). Not a cost per unit: the reconnect of nodes 0 and 1 takes one of two branches, 4 settle rounds (24 stream rows) apart, chosen by the world's draws, on epoch-serve as on this branch; which n lands in which differs between them.
> Priority: normal
> Tags: sync, tests

Cause checked (a probe over n = 1, 2, 5, 10, 20, 40 things, `reconnect(&mut w, 0, 1)` after `reconnect(&mut w, 0, 2)`):
- this branch: streams rows 349, 349, 373, 373, 373, 373 (settle rounds 48 or 52);
- origin/epoch-serve (4ff89f2c8f): 373, 373, 349, 349, 373, 373.

The extra rows are three more `Store::log_bounds` reads (by `push`, `scan_unpushed`, `log_end`) at node 0, one per extra input; the counters that move are mostly swapped between nodes 0 and 1 (`deposits: offer agreed`, `status: held elsewhere <- opens: reports`, `read: acts`), as when the other connection of the two dialed at once survives. The test's bound (8 rows, "a settle round more or fewer") is below that branch difference, so it passes or fails by which branch n and 10n draw. Direction: settle which connection survives the simultaneous dial so the branch is a function of the two nodes, not the draws (then the bound holds), or find why the losing branch costs two more rounds a side.
