# A naming ended while away lists its open again
> Summary: a unit leaving the sync set (or a sharing point no longer covering it) while no connection holds a record, the peer's statement naming it there, marks that open to be listed again at the next take (`Open::relist`), O(smaller set) per open touched, not O(changes): the held-set log keeps no entry of a unit that left, so its gone statement cannot go past the found position.
> Priority: low
> Tags: sync, keys-rethink

spec/sync-opens.md §4 Held-set log says so, and §4 Cost counts it. A gone statement past the found position needs the log to remember the unit after it left, which spec/sync-set.md §3 (a unit's name stays nowhere once it left) rules out as a row keyed by the unit's name. Options: a tombstone keyed by something that tells nothing (a per-record handle the peer's statement carries), or a log entry per sharing point naming no unit (the open lists again only where a gone unit was named there, as now, but its other units stay found by their own positions). Not designed; why membership wants statements past the found position: notes/sync-opens.md, Membership as a function.
