# A frontier-dropped redeemer never learns it was dropped
> Summary: When the sharer's finalization flips a single-use link race, the redeemer its frontier drops (the winner by its own view) never holds the finalization: it was overlooked by the rotation for L's departure, which ended its open members, and the finalization, carrying no rotation, is logged after that rotation under an epoch it lacks. It keeps its grant on K by its view for good.
> Priority: normal
> Tags: sync

Staged in osis-sync: `links::race_flipped` (node 2 redeems first, cut off; node 1 later, reaching node 0, then loses by its view; node 0's finalization duty, held off by its complete pass waiting for an offline sibling, finalizes holding node 1's join alone). Ignored test: `links::a_single_use_race_flipped_by_the_finalization_reaches_its_loser_spec_permissions_7` (`links.rs` "node 2: {... account of n2: Read ...}"). The other party (node 1, which lost by its view and wins) is fixed: it keeps the link's peers while its join may stand (spec/permissions.md §7 First contact).

Cause checked (`World::view` of K at each node): node 0 holds R1 (its rotation for L's self-removal by node 1's redemption, boxing node 1's account, not node 2's, unknown to it) then F (the finalization: `roles.0` only, no rotation). Node 2 holds R1, not F, and no open member of K's unit: its only credential is the epoch its redemption gave, superseded by R1, so each peer serves it up to R1 (spec/sync-opens.md §6). Not caused by deleting the link-race clauses (80efd88f65): at its parent the test fails alike.

The general shape: a holder H overlooked by an epoch e (spec/permissions.md §3 Overlooked) whose grant a later write drops by its frontier (§5.1), that write coming after e's rotation and carrying none. A removal normally reaches its removed party because the removal is the rotation, wrapped under the epoch it supersedes; here the dropping write is past H's end and under an epoch H lacks, so nothing can serve it to H. The same holds for any may-grant grant made concurrently with an unrelated rotation and then dropped by its granter's removal.

**Question for Tess**: how should H learn? Options seen:
1. A sharer node due to finalize L leaves L's self-removal's departure to the finalization (no eager rotation first), so F is the rotation and H, holding the superseded epoch, is served it. Narrow: an unrelated rotation in between, or a write-role joiner rotating, breaks it again, and the sharer may not encrypt under K until it finalizes.
2. Accept it: H reads nothing new (no secret of the current epoch), so only its roster view is stale. Its grant stays on its own view and it keeps following K, for good.

Direction (Binnacle, no model question): neither option. Generalise what makes a removal reach its removed party: any grant write that ends H's grant (a removal, a frontier drop, a finalization) is readable by H, wrapped (or its grant-class part copied) under the newest epoch of the thing H holds, so a peer can serve it to H up to H's end. One rule for every way a grant ends.
