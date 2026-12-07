# A connected peer that never answers a naming holds waits with no bound
> Summary: A peer that keeps its connection up but never answers this node's namings (or never acknowledges new credentials) stays "to be waited for" (spec/sync-set.md §3) for as long as it stays connected. Passes are bounded by `PASS_WAIT_MS` and an `until` loss by `LOST_HEARD_WAIT_MS`, but read's repairs and store deletes (`Status::heard_out_or_alone`) and an own self-removal no source holds yet (`removal_done`) have no bound. spec/sync-hostile.md §2 says the stall rule closes such a connection, but Units and their answers are pushes, which the stall rule (spec/sync-streams.md §1) does not cover.
> Priority: normal
> Tags: security, sync, spec

Checked by `opens::a_naming_unanswered_on_a_connection_is_waited_for`: answers dropped, the wait stands until the connection closes. The ack clause (`acked_pos` below `changed_at`) gave the same exposure before the naming clause.

Wanted: one rule that ends a wait on a connected peer that leaves a naming or statement unanswered, e.g. the stall rule extended to an open's unanswered pages, so spec/sync-hostile.md §2 holds as written.
