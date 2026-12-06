# A crossed idle reconnect costs more by which end's dial survives
> Summary: In `history::shared(n)` both ends of the idle reconnect of node 0 and node 2 dial at once (their redials fall due together); which connection the pair rule keeps follows the challenges, so it differs between the n and 10n worlds, and the reconnect costs about 100 store rows more over the nodes when the reader's dial survives. No row is read per member: the difference is settle ticks. `idle::an_idle_reconnect_sends_reads_and_judges_the_same_at_10n_spec_sync_streams_4` fails (idle.rs:92 "with a reader: store rows read <- streams 295 at n, 335 at 10n"). Cause traced to ticks, not to which rule makes them.
> Priority: normal
> Tags: sync, performance, tests

## What is known
- Not per member. Per call site (a backtrace per counted row), the streams rows are `Store::log_bounds` reads, one row each, in streams' `push` and `track` for every followed connection at every settle tick, and in `track` per message. 295 at n and 335 at 10n are 118 and 134 ticks-times-connections; the rest of streams' rows are equal at both sizes.
- With the crossing taken away (the locator's peers not kept as dial hints, so only node 0 dials) streams reads 234 rows at both sizes. Crossed, node 0's dial surviving (n): 295; node 2's (10n): 335. Over all modules the nodes read 1544 and 1648 rows with `log_bounds` taken out of streams' count: about 100 more when the reader's dial survives, more than the test's slack (members + 64).
- The losing connection costs its Hello, Prove, Ping, Resume and Digest before the pair rule closes it at `Resumed` (spec/sync-opens.md §1 One connection per pair): the pair is known only once the record is.
- The listener cannot hold its own dial back at the accept: a dialer's transport key is ephemeral (`Input::Up` `peer`), so who dialed is known only from the proofs.
- Caching the log's bounds in the sync store until a durable commit does not help: some module commits durably at nearly every tick.

## Open
Which work the reader does as the surviving connection's dialer that it does not do as its listener (the trace shows the same frames, mirrored, and one more Want round at 10n: both nodes ask each other for eight bodies counting as never received, two at a time, spec/sync-judgement.md §3 Asked by ID). Start from `OSIS_SYNC_TRACE=0,2` on the test and `costs::by_caller` on "store rows read", node by node.
