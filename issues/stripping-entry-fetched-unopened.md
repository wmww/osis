# An entry with purged data may be fetched and dropped without end
> Summary: A node fetches an entry that carries a part it lacks, even if it also carries purged data. If it then cannot open it, the entry must leave, and is fetched again. Guessed from the code, never seen.
> Priority: low
> Tags: sync, purge

`read/judge.rs`: `would_leave` says no to any blob that gives a missing part, before asking whether it carries something purged. `body` drops a held blob that does. The rule assumes that what is fetched opens. The same loop through a spare copy was seen and closed.

It cannot just wait unopened, as its bytes hold what a purge took. Direction: fetch it only where it would open now, which needs the wrap the source shows it under; or leave a tombstone until a new secret of the unit arrives.
