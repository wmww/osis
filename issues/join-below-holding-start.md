# A join below where the server began holding S is not answered from the start
> Summary: spec/sync-streams.md §4 Joining answers a join whose cursor is below where the server last began holding the unit from the start; not built: no store row records where a unit's holding began, so a requester keeping its place across the server's drop and resync of S keeps presence of entries the server dropped.
> Priority: normal
> Tags: sync

A member left and joined again on one connection joins from the requester's own place (spec/sync-opens.md §6 Positions). Where the server dropped S (a shred) and synced it again meanwhile, its log re-lists S's entries past the old place, so nothing is skipped, but the requester's `known` keeps entries the server no longer holds until a listing from the start replaces it. Needed: a store row per unit with the log position its holding began (written as it enters the sync set, gone with its shred), read where the server answers a Pull (`streams::serve`) beside the deletion horizon.
