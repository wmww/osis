# A node lowered then removed is never served its removal, so it never hears a grant again
> Summary: A writer lowered to sync and then removed, both before it syncs, is served the lowering's rotation and never the removal's: its sync-epoch Hit is refused as a spent credential. It keeps its view of role sync for good, so a locator redeemed later ends at once and it never dials for the grant again (convergence). Cause checked; a sync-opens fault, not a lost-access one. The world driver grants no removed or lowered node again meanwhile (Interim in `driver::play`, `Step::Share`).
> Priority: normal
> Tags: sync, tests

Reproducer: osis `it` `promises::a_writer_lowered_removed_and_granted_read_again_reads` (ignored on this issue; world seed 213656783744 shrunk to `[Mint(0), Write(0, 0, 0), Share(0, 0, 2, Write), Lower(0, 0, 2), Remove(0, 0, 2), Run, Share(0, 0, 2, Read)]`) fails `convergence: holders of .. read w:a.0 unlike: [(0, Some(1)), (2, None)]`.

Checked with a trace (both nodes' frames and engine lines):
- Node 0 writes the lowering (rotates read 1 to 2) and the removal (rotates sync 1 to 2) before node 2 syncs. Node 2's open of T is by its read-1 proof, outdated; it is served the lowering's entry alone (what supersedes read epoch 1), and served out.
- Node 2's Hit at sync level (its sync-1 proof) is then refused at node 0's `accept_hit` by the spent check (`record.spent[p].by == by`): the credential recorded spent is the one the Hit carries. The removal, which supersedes sync epoch 1, is never served (spec/sync-opens.md Properties, A removed holder: "its older sync proof is served only the superseding entries of that epoch").
- Node 2's Head of T is answered unknown unit (it has no proven role at node 0, correctly), the connection closes sharing nothing, and nothing makes it redial: the grant again is not a change it can know of, and redeeming the locator ends at once because it believes it holds sync (spec/links.md §5: it reaches the target once it holds a role).

Holding read secrets through a pass (spec/keys.md §15 When it learns it) does not help: the pass ends with read 1 served out and the removal still unheard. Direction: which credential an open closed served out records as spent when a lower credential replaced or joined it (spec/sync-opens.md §5 Opening, a credential below the open's level; §6 Served out), so a sync proof is served what supersedes its own epoch. Lead for the redeem side: issues/regranted-admin-locator-unanswered.md (seed 17740497786, a redeem that no holder answers).
