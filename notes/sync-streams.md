# Sync: streams
> Summary: osis-sync's `streams` module: what is kept per source, when entries are wanted and fetched, reports and caught up, no entry sent twice, refusals and full stores, reading a unit from the start.

Spec: spec/sync-streams.md §3-§5. Retired model: NetStream (notes/testing.md, Retired models). Principle and state: the module doc of core/sync/src/streams/mod.rs.

**One rule for state**: what a connection is doing goes with the connection. What the peer has, and where this node stands in its log, is the peer record's. So a reconnect touches nothing per unit.

## Known and wants
- **A row per entry a source shows** and this node does not hold (spec/sync-judgement.md §4 Rows), with no bound per source (issues/resource-limits.md).
- **Wants** are verdicts per entry with a row. Under a unit this node reads, a blob the engine already knows is wanted by nothing here: read judges its commit. Wanting it would fetch back, for ever, an entry read had let go.
- Messages apply at once, without waiting for their bodies.
- The first sync of a unit ends once the source's listing was read to its end and nothing of it is left to fetch.

## Fetching bodies
From one source at a time per blob, and once per blob whatever units carry it. A server sends no blob the requester holds under any unit. A failure at one source places the want at another.

## Reports and caught up
- A pull names the last cursor received and reports nothing. Only an Applied reports, after the message applied.
- Each message gets a freshly sealed cursor, so an Applied names one message. Equal bytes would also tell a polling peer that the log had not moved.
- At most `REPORT_WINDOW` messages are unreported, counted alike by both sides.

## Sends counted
No entry crosses a connection twice (spec/sync-streams.md §4 Reports). Both sides count the same sends, from a point in the log checked on that connection.

## Refusals, full and room marks
- A refusal stands only on its ground. For a bad stamp it ends when the grants that refused it move or the entry comes again. Role entries are fetched before all else, and a stamp waits for its own source's, so no stamp is judged by grants its source knows to be old.
- **Full**: nothing is kept per refused entry. Each source that offered something refused gets one mark, and the unit is read again from the start there once room comes. Keeping refused IDs is unbounded, and one mark for the unit would read it again at every source. Per cap that refused, the node keeps the least room a refused entry needs and the latest expiry of one. The marks are owed once that room is there or that expiry passed. One source's is owed once its stream deletes an entry this node neither holds nor held: it may be one refused.

## Pulled from the start
A unit is read from the start at every source when this node keeps it again, or comes to hold it differently (spec/sync-opens.md §5 Positions). At one source, when that source's log began anew.

## Units no longer shared
A source's word on a unit lasts exactly as long as it shares that unit. An away source keeps it.

Not built: issues/sync-unbuilt.md.
