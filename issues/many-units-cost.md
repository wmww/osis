# What a node pays for holding many units
> Summary: Work per unit held at a reconnect, a first sync or a grant: what is left after an idle reconnect was made flat, and what nobody has counted.
> Priority: low
> Tags: sync, engine, performance

A face of issues/work-grows-past-change.md. Counted now: core/sync/tests/it/idle.rs (an idle reconnect is flat), first.rs (each blob of a first sync fetched once), growth.rs (a grant). `idle::flat` compares every counter of an idle reconnect and of a small commit.

## Known
- **Two nodes dialing each other at once**: the reconnect reads the log's bounds about a hundred times more when the reader's dial is the one kept (`idle::an_idle_reconnect_*` passes within its slack). Start from who reads those rows ("store rows read" of `osis_base::costs`).
- **Every handled input** scans several time indexes for the next wake (`Store::next_wake`). Keep the next wake instead.
- **A first sync** sends a frame per unit each way, where a page would do.
- **Lost access, credentials and stranded** read whole role timelines for each unit still followed.
- **Ephemeral presence** is listed again on every connection, though only the peer's restart loses it, so the peer must be able to show that it restarted. And when one ephemeral part falls, the live entries of every unit on the connection are asked again, which a writer can cause at will by purging its own: ask for one unit's only.

## Not counted
Making n things at once; sharing a tag of n; revoking one reader from a thing that reads n others, each of which rotates; a first sync through a blind store alone, or interrupted; an attach, against the size of the attached thing and of the unit it joins.

Not checked since 6a60e13953.
