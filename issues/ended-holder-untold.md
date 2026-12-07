# An ended holder is never served what ends it
> Summary: An ended open is served the rotations superseding its epoch and their certificates, judged now and told again as they grow (built). Ends that are no rotation of S's thing are not served: a write dropping a grant by its frontier after an unrelated rotation (a single-use link race's loser), a removal that went alone before another node's rotation, a link whose every source refuses its claim. The holder keeps its stale view, or follows the thing, for good.
> Priority: normal
> Tags: sync, keys, perm

## Cause
spec/sync-opens.md §6 serves an ended member only the ending entries of its epoch (rotations of S's thing superseding it and their certificate blobs), and spec/crypto.md §5 wraps what gives an epoch under the epoch it supersedes. Both cover the end that is a rotation of S's own thing. An end that is not one is logged under an epoch the holder lacks, or as no entry of S at all, so nothing can serve it to the holder.

Direction (notes/convergence-design.md, Rules 3; model core/test/tla/converge `Routes`): any write ending H's grant or credential is served to H under a credential it holds, judged per entry now. What is unbuilt is the readability half, which `Routes.tla` assumes: see the first face.

## Faces
### A single-use link race's loser
When the sharer's finalization flips a single-use link race, the redeemer its frontier drops (the winner by its own view) never holds the finalization. Staged in osis-sync `links::race_flipped`; ignored tests `links::a_single_use_race_flipped_by_the_finalization_reaches_its_loser` (`links.rs` "node 2: {... account of n2: Read ...}") and `links::a_single_use_race_flipped_by_the_finalization_reads_again`. Cause checked (`World::view` of K at each node): node 0 holds R1 (its rotation for L's self-removal by node 1's redemption, boxing node 1's account, not node 2's) then F (the finalization: `roles.0` only, no rotation). Node 2's only credential is the epoch its redemption gave, superseded by R1, so each peer serves it R1's ending entries, and node 0's delete of node 2's join never reaches node 2, which keeps that join must-hold and its grant on K by its view. The same holds for any may-grant grant made concurrently with an unrelated rotation and then dropped by its granter's removal. The other party (which lost by its view and wins) is handled: notes/links.md, Race flip.

Why serving alone does not fix it (checked from the spec): F is wrapped under R1's epoch, which node 2 lacks, and F's writer cannot wrap for node 2: it never held node 2's grant G2 when it wrote F. A later node holding both judges that F drops G2, but keeps G2 only while it gives something (spec/permissions.md §5.1 What a node keeps), so it forgets who F ended. A fix needs both: a trace of a dropped grant's holder and boxes kept while a write ends it (beside piece 2's rows: a role commit giving nothing drops its bytes, not its row, notes/convergence-design.md), and an entry of F's grant-class part readable under the newest epoch G2's holder holds (an ending copy). That is a new entry kind: the required set, Duplicates (spec/sync-compaction.md §1) and losses as needed (spec/sync-judgement.md §2) must name it, and notes/growth.md gets a row. Needs a design pass before building.

Rejected: the sharer leaving L's self-removal's departure to the finalization (an unrelated rotation in between breaks it again); accepting H's stale roster view.

### A removal that went alone
A removal whose author cannot carry the rotation goes alone (spec/permissions.md §3 Required rotation), wrapped under the epoch then current, which the removed holder H holds. The rotation another node makes later supersedes that epoch and is served to H; the removal is not, being no rotation. H sees a rotation not boxing it while its grant stands by its view: a left-out holder waiting for a re-seal that never comes. Guessed from the spec. Serving every write that ends the grant of a holder of the epoch (judged now) would reach H here without the ending copy, since the removal is readable under H's epoch.

### A link every source refuses
spec/links.md §2 Redeem ends a link once every route of K's unit failed, one refusing L's claim; only the role-history end is built (`Engine::link_ended`), and only before the join. A joined link ended before any source took its join (finalized, or its single use taken by another redeemer) whose sources all refuse L's claim is followed for good (its row, L and the sharer dialed at the redial pace). Also a face of issues/waits-on-a-designated-node.md.
