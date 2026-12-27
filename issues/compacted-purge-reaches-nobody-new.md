# A purge request that was compacted reaches nobody who did not have it
> Summary: Once a snapshot of a thing's `purge.0` covers a purge request, no node is given the request any more. One that was away for the purge of a value kept for good comes back and reads that value on, though spec/history.md §8 (Lasting) says the request's header stays under every unit.
> Priority: normal
> Tags: security, sync, engine, purge

Test: osis-sync `retention::a_purge_reaches_one_away_for_long` (ignored on this). Node 0 keeps history forever, writes "secret", purges it while node 2 is away, and snapshots `purge.0`. Node 2 comes back 100 days later: it reads "secret", node 0 the value before it, and node 2 does not hold the request.

It wants a snapshot of `purge.0`, which the spec allows any writer. Automatic compaction did not write one within 13 purges of one aspect; whether it ever does is not checked.

**Seen**: node 0 holds the request, never forgets it (`retention::lasting`), and still lists an entry of its body. Read, not traced: `read::judge::classify` lets a covered body go, and `Engine::bodies_as` adds a lasting header only where no entry without an end is listed, a covered or dropped body among them. So the header-only entry is never made: osis-sync's default tests never reach that line, and breaking what feeds it (`purge_one`'s note of a permanent delta, the things `bodies_as` asks of) fails no test. Adding it where every part of the body is dropped is not enough, as here the body is held.

**Direction**: what a unit must hold of a lasting commit is decided in one place: its body while it is required, else its header. Or `purge.0` is never compacted, as `addenda.0` is not, at the cost of a body per request for good.
