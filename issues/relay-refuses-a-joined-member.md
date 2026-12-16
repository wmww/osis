# A member who joins and leaves at once never shares the thing
> Summary: A store refuses what a joined member writes until the thing shows the member's account used; and a connection cut as a join ends leaves the two sharing nothing for good. Both are fixed on local branches, not landed.
> Priority: critical
> Tags: sync, perm

Found by the dogfood rehearsal with both binaries: a shared node keeping a chat and its link's thing K in a blind store, an admin, and a member who joins by the link for their account. `osis-chat join` ends as the join is written, cutting its connection.

- **Refused writes**: the store held no log of the member's account. Logs are named where a thing shows its actor used (branch `simple-keys-logs`).
- **Nothing shared after the cut**, with that in: branch `simple-keys-api-cut`, one commit on `simple-keys-logs`. Three causes in osis-sync's opens, each needed, shown by `a_store_shares_what_a_newcomer_took_up_from_it_whenever_cut`: the kept unit a store names in its answer to a want was not recorded; a Show lost with its connection counted as shown; a want that ended while its answer was on the way was never taken back.

With both, the rehearsal passes: join, posts both ways, restarts, removal, a join by a new link. Land the first, then pick the second onto it.
