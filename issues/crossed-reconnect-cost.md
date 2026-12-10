# A crossed idle reconnect costs more by which end's dial survives
> Summary: In `history::shared(n)` both ends of the idle reconnect of node 0 and node 2 dial at once (their redials fall due together); the pair rule keeps one connection by the challenges, which can differ between the n and 10n worlds, and the reconnect costs more settle ticks when the reader's dial survives, plus the losing connection's Hello, Prove, Ping and Resume. Nothing is read per member; `idle::an_idle_reconnect_*` passes within its slack.
> Priority: low
> Tags: sync, performance, tests

## What is known
- Not per member. The extra rows are streams' `Store::log_bounds` reads (one per followed connection per settle tick, and per message in `track`): more settle ticks when the reader's dial survives. With the crossing taken away (only node 0 dials) both sizes read the same; crossed, about 100 more rows when the reader's dial survives, more than the test's slack (members + 64).
- The losing connection costs its Hello, Prove, Ping and Resume before the pair rule closes it at `Resumed` (spec/sync-opens.md §1 One connection per pair): the pair is known only once the record is.
- The listener cannot hold its own dial back at the accept: a dialer's transport key is ephemeral (`Input::Up` `peer`), so who dialed is known only from the proofs.
- Caching the log's bounds in the sync store until a durable commit does not help: some module commits durably at nearly every tick.

## Open
Which work the reader does as the surviving connection's dialer that it does not do as its listener (the trace shows the same frames, mirrored, and one more Want round at 10n: both nodes ask each other for eight bodies counting as never received, two at a time, spec/sync-judgement.md §4 Asked by ID). Start from `OSIS_SYNC_TRACE=0,2` on the test and `costs::by_caller` on "store rows read", node by node.
