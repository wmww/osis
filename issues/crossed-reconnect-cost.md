# Two nodes dialing each other at once costs more than one
> Summary: When both ends of an idle reconnect dial together, one connection is dropped after its first messages, and the reconnect costs more work when the reader's dial is the one kept. Not per thing held.
> Priority: low
> Tags: sync, performance, tests

Seen in `idle::an_idle_reconnect_*`, which passes within its slack. The lost connection costs its first four messages, since the pair is known only once both have proven who they are. The extra rows are reads of the log's bounds at each settle, about a hundred more when the reader's dial survives. Keeping those bounds cached does not help, as something commits at nearly every tick.

Open: what the reader does as the dialer that it does not do as the listener. Start from `OSIS_SYNC_TRACE=0,2` and `costs::by_caller` on "store rows read".
