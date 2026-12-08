# No node-wide resource bounds
> Summary: One cause: holdings are bounded per input, per connection and per thing at most, never charged to a payer within a node-wide budget, so many connections, records, units or ephemeral commits grow a node's memory with their number, and where a fixed cap exists the cheapest party wins it: past `RECORD_BUDGET` a party proving fresh node things (free, sharing nothing) evicts every honest peer's record (repro below). What a later design must give, and what a parked design taught.
> Priority: normal
> Tags: security, sync, engine

Inputs are validated (`MAX_*` wire and decode bounds, notes/decode-bounds.md) and storage rules of the model stand (deposit budgets, peer budget, the unread caps, `RECORD_BUDGET`); nothing bounds a node's total memory. The places that grow with connections, units or held state are the per-connection state of transport and sessions, peer filters, streams' per-source rows, deposits and opens maps, loose records, blob waits, memos, and ephemeral commits a node reads.

**What a later design must give.** A node operator sets one budget per resource (node configuration data); every holding is charged to some payer at a place in one structure, and past the budget the node sheds by one fair rule (which connection, source or entry goes, and how it is told), the same everywhere, with defaults derived from the configured total, never picked per place (notes/arbitrary-values.md). An honest peer on a slow link, and an honest group sharing with many peers, must keep making progress however many strangers connect.

**Lessons from the parked design** (fair shares over a payer tree, plus step slots for progress; reviewed three times, broke each time):
- Slow honest links: slots held by slow links starve fast ones, and timing them out drops honest peers.
- Share cost: computing max-min shares over a changing graph costs more than the change.
- Capture: whoever can mint payers cheaply under a place (records, joiners, grantees) captures its share.

## Stranger records evict honest ones
Past `RECORD_BUDGET` the least recently used record no connection holds goes, whoever it belongs to, so a party proving fresh node things evicts every honest peer's record: honest peers become first contacts (a reconnect costs O(shared) work, not O(change)), and what was waited for on them (spec/sync-set.md §3) or owed to them goes. Cause checked by a repro: `opens::repro_a_stranger_record_evicts_an_honest_one` (osis-sync `it`, ignored): "a stranger's record evicted the honest one". A 20 000-entry filter makes a 26 KB stranger record; at the format's largest filter (2^22 entries, about 10 MB) a few dozen such connections pass the 256 MiB default. spec/sync-opens.md Records states this as a limit, but nothing in the model wants it: a record that shares nothing competes with one holding opens. The eviction drops the record's members (sources of S, waits, complete passes and own self-removal "out" judged on them), owed acts, `acked_pos` and its spent credentials. Fix: records charged to who pays for them, so a record holding no open competes only with other strangers.
