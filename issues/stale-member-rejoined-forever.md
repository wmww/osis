# A member one side dropped is joined again forever
> Summary: In `keep::a_head_blocked_whole_is_served_spec_sync_store_3`, after node 2's self-removal blocks node 1's head whole, node 2 holds T's kept unit as a member toward node 1 that node 1 no longer shares; node 2 joins it every `RESYNC_MS` (each join answered "not shared"), so the run never goes quiet (storm at the cap). Lost and the re-find of a lone open cross.
> Priority: normal
> Tags: sync, tests

Seen once the stub thing unit at keepers and the re-find of a lone open (spec/sync-opens.md §5 Opening) are both in (each alone passes). Cause guessed, from the trace (`OSIS_SYNC_TRACE=1,2`, world 3): node 2 Hits T's sharing point again after its holding moved; node 1, its open of it alone, finds its units again and names the kept unit (store class); node 2 answers by naming it as a reader and node 1 joins on that page, then drops the kept unit's entries (its head blocked whole, a Lost naming no cursor). Node 2, holding a Lost of its own due for S, takes that Lost as the answer to its own (`Opens::lost`, `lost_due`) and closes nothing, then joins from node 1's answer page: a member only node 2 holds. Its join is answered "not shared", and spec/sync-streams.md §4 Joining says to join again `resync_ms` later while S stays a member: a timer that never ends.

End state at the cap (members): node 2 holds T's thing unit and kept unit via T toward node 1; node 1 holds the thing unit only via two other sharing points, no open of T. Two rules are open: a member one side holds that the other answers "not shared" must close (not rejoin forever), and a received Lost taken as an answer must not leave a member joined after it from a page sent before it.

Fails: `keep::a_head_blocked_whole_is_served_spec_sync_store_3` ("storm: past the cap of 2000 deliveries", node 1 stepped most).
