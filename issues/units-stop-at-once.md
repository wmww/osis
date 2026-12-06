# A node lowered from read to sync keeps none of its own writes in its kept unit
> Summary: a node whose held thing moves from read to kept unread (its record grant lowered to sync by its own node) logs its own role commits on the thing only under the thing unit, which stops, and never under the kept unit (spec/sync-judgement.md §6 Read and unread move: the kept unit starts from what the node held), so readers needing them may never get them. One ignored osis-sync test fails so.
> Priority: normal
> Tags: sync, engine

`holding::a_mint_admins_later_reader_reads_nothing_its_record_grant_lowered_to_sync_no_longer_gives_spec_sync_set_2` fails at holding.rs `to Some(Sync): Alice reads T2 no more`. Cause checked by probes: node 2 mints T2 under T0, grants Alice sync on T2 and lowers T0's record grant to sync. Its three role commits on T2 (the grant, its rotation, the lowering) are logged under T2's thing unit alone, which then stops with no source and is shredded. Nodes 0 and 1 cannot share that unit with node 2 anyway: they place T2 under T0's open, where T0's sync role on T2 does not cover its thing unit at read, and node 2 places it under T2's own open (a sharing point by the grant they lack). Node 1 does hold T2's kept unit at readers, shared with node 2 as a store, but node 2's kept unit holds none of the three: the engine computes bodies only under units it reads (`Engine::sync_bodies_read`), so nothing logs an own commit under a kept unit held unread.

Spec: the node "keeps what it held of the thing's readable closure as the thing's kept unit" (spec/sync-judgement.md §6), so the three should be there, deposited where it cannot stamp.

Tried and dropped (a patch noting a read-to-kept move in `Closure::left`, so the thing unit waits to stop as a release's):
- the thing unit read beside the kept unit unread until released: the kept unit still gets none of the three;
- both units read until released (the kept unit as at a reader): the test passes, but `keep::a_reader_moves_a_store_departed_before_it_kept_s_unread_spec_sync_opens_6` (node 1 stopped: 2 entries kept), `public::a_node_keeping_a_thing_unread_takes_the_publics_claim_at_its_head_spec_sync_store_3` and `deletes::a_reader_keeps_no_bytes_of_what_it_makes_again` fail: a kept unit declared reader during the wait is no store, so a store move or the public's claim at its head never applies.

Direction: the kept unit unread from the move on, and the engine logging the bodies it holds of the thing's readable closure under it at the move (deposits where it cannot stamp); the thing unit waiting to stop as a release's.
