# No node-wide resource bounds
> Summary: osis bounds memory and storage per input, per connection and per thing at most, never node-wide: many connections, records, units or ephemeral commits grow a node's memory with their number. What a later design must give, and what a parked design taught.
> Priority: low
> Tags: security, sync, engine

Inputs are validated (`MAX_*` wire and decode bounds, notes/decode-bounds.md) and storage rules of the model stand (deposit budgets, peer budget, the unread caps, `RECORD_BUDGET`); nothing bounds a node's total memory. The places that grow with connections, units or held state are the per-connection state of transport and sessions, peer filters, streams' per-source rows, deposits and opens maps, loose records, blob waits, memos, and ephemeral commits a node reads.

**What a later design must give.** A node operator sets one budget per resource (node configuration data); every holding is charged to some payer at a place in one structure, and past the budget the node sheds by one fair rule (which connection, source or entry goes, and how it is told), the same everywhere, with defaults derived from the configured total, never picked per place (notes/arbitrary-values.md). An honest peer on a slow link, and an honest group sharing with many peers, must keep making progress however many strangers connect.

**Lessons from the parked design** (fair shares over a payer tree, plus step slots for progress; reviewed three times, broke each time):
- Slow honest links: slots held by slow links starve fast ones, and timing them out drops honest peers.
- Share cost: computing max-min shares over a changing graph costs more than the change.
- Capture: whoever can mint payers cheaply under a place (records, joiners, grantees) captures its share.
