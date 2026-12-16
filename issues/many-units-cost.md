# What a node pays for holding many units
> Summary: Work per unit held at a reconnect, a first sync or a grant: what is left after an idle reconnect was made flat, and what nobody has counted.
> Priority: low
> Tags: sync, engine, performance

A face of issues/work-grows-past-change.md. Counted now: core/sync/tests/it/idle.rs (an idle reconnect is flat) and first.rs (each blob of a first sync fetched once). `idle::probe_counts` and `first::probe_first` (ignored) print every counter.

## Known
- **A commit copied into every unit**: an account's role commit is copied as a certificate into each unit the account has a role in. Read's row of a commit's blobs walks them all for each unit, so granting the next thing costs work for every unit the grantee's account is in (osis-sync `growth::granting_costs_read_what_the_grant_changed`, ignored here). Missing: an index of a unit's own blobs of a commit.
- **The first Hit of a connection** indexes every credential shown on it, since a Hit names no unit (`opens/mod.rs`, `index_all`). Option: a Hit carries the filter value it matched, and the record keeps a map from value to unit. That moves the cost to each change of a unit, for every record.
- **A peer's filter is read whole** when it reconnects (`records::filter_values`). Keeping it costs up to 4 million entries in memory per record.
- **Two nodes dialing each other at once**: one connection is dropped after its first four messages, and the reconnect reads the log's bounds about a hundred times more when the reader's dial is the one kept (`idle::an_idle_reconnect_*` passes within its slack). Open: what the reader does as the dialer that it does not do as the listener; start from `costs::by_caller` on "store rows read".
- **Every handled input** scans five time indexes for the next wake (`Store::next_wake`). Keep the next wake instead.
- **A first sync** sends a frame per member each way, where a page would do. Store rows and checks per member need a third size to tell linear from square.
- **Lost access, credentials and stranded** read whole role timelines for each unit still followed.
- **Ephemeral presence** is listed again on every connection, though only the peer's restart loses it. And when one ephemeral part falls, the live entries of every unit on the connection are asked again, which a writer can cause at will by purging its own. Direction: ask for one member's only. To list only after a restart, the peer must be able to show that it restarted.

## Not counted
- Making n things at once, and sharing a tag of n.
- Removing one reader from a thing that reads n others: each of them rotates.
- A first sync through a blind store alone, or interrupted.
- An attach, against the size of the attached thing and of the unit it joins.

Not checked since 6a60e13953.
