# Sync: streams
> Summary: osis-sync's `streams` module: what is kept per source, when entries are wanted and fetched, reports and caught up, what goes back and forth, refusals and full stores, reading a unit from the start.

Spec: spec/sync-streams.md §3-§5. Retired model: NetStream (notes/testing.md, Retired models). Principle and state: the module doc of core/sync/src/streams/mod.rs.

**One rule for state**: what a connection is doing goes with the connection. What the peer has, and where this node stands in its log, is the peer record's. So a reconnect touches nothing per unit.

## Known and wants
- **A row per entry a source shows** and this node does not hold (spec/sync-judgement.md §4 Rows), with no bound per source (issues/resource-limits.md).
- **Wants** are verdicts per entry with a row. Under a unit this node reads, a blob the engine already knows is wanted by nothing here: read judges its commit. Wanting it would fetch back, for ever, an entry read had let go.

## Fetching bodies
From one source at a time per blob, and once per blob whatever units carry it. A server sends no blob the requester holds under any unit. A failure at one source places the want at another.

## Reports and caught up
- A pull names the last cursor received and reports nothing. Only an Applied reports, after the message applied.
- Each message gets a freshly sealed cursor, so an Applied names one message. Equal bytes would also tell a polling peer that the log had not moved.
- **Only the peer's own log says what it holds.** So each node shows a peer what it took from it, without the bytes: some 130 bytes and an Applied per edit. Taking a report as proof instead would need the count tied to a place in the peer's log, or a peer restored from a copy counts as holding what it lost.
- A message is applied as it comes, so none is ever waiting at the requester.
- **Bytes once a connection**: what went inline goes inline no more until the peer's log showed it and then showed it gone. At a first contact one blob is listed under several units before the peer can show it. One announced without bytes and lacked is fetched.

## Refusals and full stores
- A refusal stands only on its ground. For a bad stamp it ends when the grants that refused it move or the entry comes again. Role entries are fetched before all else, and a stamp waits for its own source's, so no stamp is judged by grants its source knows to be old.
- **Full**: nothing is kept per refused entry, as that is unbounded. The node keeps the least room a refused entry needs and the latest expiry of one. Once that room is there, that expiry passed, or a source's stream deletes an entry this node does not hold (it may be one refused), the unit is read again from the start at every source.

## Pulled from the start
A unit is read from the start at every source when this node keeps it again, comes to hold it differently, or is full for it no longer. At one source, when that source's log began anew, or when the unit is shared there again: what is shared no more leaves nothing behind.
