# An ended holder is never served what ends it
> Summary: A write deciding a holder's grant that lies under an epoch the holder lacks never reaches it: a single-use link race's loser and winner (the finalization lies under a rotation neither holds), a removal gone alone (logged under the covering rotation's epoch), a may-grant grant dropped by its granter's lowering; also a link whose every source refuses its claim. Designed, premises checked, prototyped: readable ends (notes/convergence-design.md, Routes). Unbuilt.
> Priority: normal
> Tags: sync, keys, perm

## Cause
spec/sync-opens.md §6 serves an ended member the rotations superseding its epoch and the certificate blobs at the sync epochs they supersede. A write deciding H's grant that is no rotation reaches H only as such a certificate blob, and certificate copies exist only for parts outside the unit's scope (spec/sync-judgement.md §1 Certificate blobs). On the unit's own thing T, the write's body is its one entry, under the epoch its writer chose: where H lacks that epoch, nothing H opens carries the write.

Design: notes/convergence-design.md, Routes (readable ends: the walk's cut of a role commit on T goes also as a certificate copy at its certificate epoch; the commit giving H its grant has the write in its evidence and is wrapped under an epoch H held; a dropped grant commit kept while what drops it is held; the spent key takes those copies). Model core/test/tla/converge `Routes`. Build order 5.

## Premises
Checked at the end of osis-sync `links::race_flipped` (node 0 the sharer, node 1 the winner, node 2 the loser; probes on branch `davit-conv-ends2`, links::probe_race_flipped_views on that branch):
- **F lies under an epoch neither redeemer holds.** F (the finalization, `roles.0` on K only) is wrapped under n4, the epoch of R1 (node 0's rotation for L's self-removal by node 1's redemption, superseding both n3 forks). Nodes 1 and 2 hold n1, n2 and both n3 forks (secrets and roles secrets), not n4; both hold F's body blob, unopened.
- **The winner takes n4 only after F.** Node 1 holds R1's box to its account at n4, but its grant is void by its view (node 2's earlier redemption carries L's self-removal), so the box gives nothing (spec/permissions.md §3 No secret taken back). A copy at the newest epoch boxed to the holder would be at n4.
- **The winner keeps its older epochs while its grant is void.** Engine: `rotation::lost::loss_seen` sees no loss (no ended or lowered grant of its own reaching K), so node 1 keeps n1-n3. Open: spec/permissions.md §3 Lost access has no such gate; under the spec's wording node 1 would drop them after a pass and nothing could reach it. Spec or engine must change to agree; the design needs the engine's reading.
- **F's certificate epoch is an epoch both hold.** At node 0 F's certificate epoch is n2 (`cert_epochs`): node 1's redemption commit (a commit giving epochs, wrapped under n2) has F in its evidence, F writing hop L on its path.
- **The served set already carries a copy at that epoch**: to node 2's open ended at n3 (n2 is superseded through n3 by R1: the `cert_epochs` arm of `Engine::ends_epoch`), and to node 1's stub open at node 0.
- **Node 0 drops the loser's redemption commit** (it holds node 1's, not node 2's, at the end): in general the copy's epoch rests on the dropped grant commit, so it must be kept (Kept). Here node 1's commit gives the same epoch, so the prototype passes without it.
- **A removal gone alone** (engine probe rotation::tests_members::probe_alone_premises on the branch): right after it its author's `encrypt_blocked` is true; once the admin rotates for it, its certificate epoch (the epoch H's grant commit is wrapped under) is one H holds, and its body would be wrapped under the new epoch.

Not checked: a staging where only the dropped grant commit gives the epoch (Kept argued from spec/permissions.md §4 and `RTC_forget`); that a commit giving epochs keeps its `secrets.0` part held after later rotations everywhere it must (held here); the copy's evidence closure readable at its epoch.

## Prototype
Branch `davit-conv-ends2` (not to land): Engine::own_copy_parts (on the branch) and a `CopyOf { thing: T, walk: true }` body in `bodies_for`/`blob_body`, wrapped as the walk's (sync roles secret) at the certificate epoch; only for role commits with no rotation of T; no Kept, no spent-key change. Both `links::a_single_use_race_flipped_by_the_finalization_reaches_its_loser` and `..._reads_again` pass. Two osis-sync tests fail with it: `deposits::a_store_on_a_fork_is_moved_past_its_removal` (deposits.rs:674 "removed, node 1 holds nothing of S") and `first::what_a_reader_fetches_and_drops_does_not_grow` (first.rs:191 "fetched and not kept"): copies a removed store or a reader holds and does not judge as the rule wants; the builder judges them.

## Faces
### A single-use link race
When the sharer's finalization F flips a single-use link race, both redeemers need F and neither opens it. The loser (node 2, its join dropped by F's frontier) keeps its join must-hold and its grant by its view; the winner (node 1, void by its view) never gets its grant back. Staged in osis-sync `links::race_flipped`; ignored tests `links::a_single_use_race_flipped_by_the_finalization_reaches_its_loser` (`links.rs` "node 2: {... account of n2: Read ...}") and `..._reads_again` (links.rs:562 "node 1: {...}"); both also fail `race_flipped`'s quiet check (holders 1 and 2 keep node 2's join must-hold, node 0 lacks it). F's writer cannot wrap for the loser: it never held the loser's join.

### A removal that went alone
A removal whose author cannot carry the rotation goes alone (spec/permissions.md §3 Required rotation); its author encrypts nothing under the thing until a rotation covers it, and that rotation leaves H out, so the removal lies under an epoch H lacks. H is served the rotation and sees itself left out while its grant stands by its view, waiting for a re-seal that never comes. The same holds for any may-grant grant made beside a rotation that missed it and then dropped by its granter's lowering.

### A link every source refuses
spec/links.md §2 Redeem ends a link once every route of K's unit failed, one refusing L's claim; only the role-history end is built (`Engine::link_ended`), and only before the join. A joined link ended before any source took its join (finalized, or its single use taken by another redeemer) whose sources all refuse L's claim is followed for good (its row, L and the sharer dialed at the redial pace). Also a face of issues/waits-on-a-designated-node.md.
