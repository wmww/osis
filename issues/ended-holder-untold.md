# An ended holder is never served what ends it
> Summary: A removal reaches its removed party because the removal is the rotation, wrapped under the epoch it supersedes, and ended members are served that epoch's ending entries. Other ways a holder's grant or credential ends are not served to it: a write dropping a grant by its frontier after an unrelated rotation (a single-use link race's loser), a rotation of a derived epoch's mint admin, ending entries that grow after the end was told, a link whose every source refuses its claim. The holder keeps its stale view, or follows the thing, for good.
> Priority: normal
> Tags: sync, keys, perm

## Cause
spec/sync-opens.md §6 serves an ended member only the ending entries of its epoch (rotations of S's thing superseding it), and spec/crypto.md §5 wraps what gives an epoch under the epoch it supersedes. Both cover the end that is a rotation of S's own thing. An end that is not one (a frontier drop, a finalization carrying no rotation, a rotation of another thing the epoch derives from, a refusal) is logged under an epoch the holder lacks, or as no entry of S at all, so nothing can serve it to the holder.

Direction (notes/convergence-design.md, Rules 3; model core/test/tla/converge `Routes`): generalise what makes a removal reach its removed party: any write that ends H's grant or credential (a removal, a frontier drop, a finalization, a derived epoch's base rotating) is readable by H, wrapped (or its grant-class part copied) under the newest epoch of the thing H holds, and service to an ended member depends on what each entry is, never on when it was logged. One rule for every way a grant ends.

## Faces
### A single-use link race's loser
When the sharer's finalization flips a single-use link race, the redeemer its frontier drops (the winner by its own view) never holds the finalization. Staged in osis-sync `links::race_flipped`; ignored tests `links::a_single_use_race_flipped_by_the_finalization_reaches_its_loser` (`links.rs` "node 2: {... account of n2: Read ...}") and `links::a_single_use_race_flipped_by_the_finalization_reads_again`. Cause checked (`World::view` of K at each node): node 0 holds R1 (its rotation for L's self-removal by node 1's redemption, boxing node 1's account, not node 2's) then F (the finalization: `roles.0` only, no rotation). Node 2's only credential is the epoch its redemption gave, superseded by R1, so each peer serves it R1's ending entries, and node 0's delete of node 2's join never reaches node 2, which keeps that join must-hold and its grant on K by its view. The same holds for any may-grant grant made concurrently with an unrelated rotation and then dropped by its granter's removal. The other party (which lost by its view and wins) is handled: notes/links.md, Race flip.

Rejected: the sharer leaving L's self-removal's departure to the finalization (an unrelated rotation in between breaks it again); accepting H's stale roster view.

### A derived epoch's mint admin rotates
An open by a proof at a derived sync epoch of D ends when D's mint admin M rotates, which writes no entry in D's units (spec/crypto.md §4 Derived epochs: nothing re-boxes it), so the ended member is served nothing and a holder behind never learns D's head moved. Read from the spec only: a reader of D follows M and is likely fine; a store keeping D unread through a derived epoch is the case to check.

### Ending entries that grow after the end
An entry logged while it was no ending entry of an ended member's epoch (a fork's rotation whose body came before the rotation was held) becomes one once the rotation is held, but the server tells nothing: the stream passed it. Guessed from `Streams::served_ended` and `Opens::set_member`: an ended member is told ended again only when its open's credential is replaced, not when `Engine::ending_mark` moves. Carrying `ending_mark` in what decides a member's service (`Ended`, judged in `judge_open`) would do it.

### A link every source refuses
spec/links.md §2 Redeem ends a link once every route of K's unit failed, one refusing L's claim; only the role-history end is built (`Engine::link_ended`), and only before the join. A joined link ended before any source took its join (finalized, or its single use taken by another redeemer) whose sources all refuse L's claim is followed for good (its row, L and the sharer dialed at the redial pace). Also a face of issues/waits-on-a-designated-node.md.
