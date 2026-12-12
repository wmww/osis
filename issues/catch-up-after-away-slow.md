# A node back takes minutes to sync a thing it removed on or another keeps blind, or never does
> Summary: An admin that removed a reader and lowered a writer to sync while offline, back online with every node up, is synced on the thing (`wait_synced(Thing(t))`) only after 120 s of simulated time (four redial pauses); in two world tests, and in world driver seeds 981291186672 and 981291186678 on a thing another node keeps in a blind store (no removal), the wait never ends with every node up and the network idle. Cause untraced.
> Priority: normal
> Tags: sync, tests

**Seen**: osis `promises::an_admin_back_from_removing_away_is_synced_within_a_redial` (ignored on this issue: 120 000 ms, bound `REDIAL_MS`). Never ends (`ManualNet::drive`: "a call waits on nothing due within an hour") at node 0 on t in `promises::every_operation_completes_with_no_peer_online` and `promises::a_node_hearing_only_its_removal_dials_on_for_the_grant_behind_it`.

**Check**: the world's `quiet` bounds each node back (`World::back`) by catching up on each thing it reads; Interim: things with a node removed or lowered (granted again since or not), or kept in a blind store, are skipped (world/mod.rs, naming this issue).

**Guess**: the lowered node's connection closes as sharing nothing once it keeps t only in a blind store, and the admin waits on its redials; for the never-ending case, a unit whose other holder is one the admin can no longer dial.
