# A node lowered, removed and granted again reads nothing
> Summary: A writer lowered to sync, then removed, then granted read again reads nothing at quiet while the admin reads its value (convergence). Untraced. The world driver grants no removed node again meanwhile (Interim in `driver::play`, `Step::Share`).
> Priority: normal
> Tags: sync, engine, tests

Reproducer: osis `it` `promises::a_writer_lowered_removed_and_granted_read_again_reads` (ignored on this issue; the driver world of seed 213656783744, shrunk from `[Mint(0), Write(0, 0, 0), Share(0, 0, 2, Write), Lower(0, 0, 2), Remove(0, 0, 2), Run, Share(0, 0, 2, Read)]`) fails `convergence: holders of .. read w:a.0 unlike: [(0, Some(..)), (2, None)]`. Found by a gate's random seed after the driver's regrant Interim was taken out; the `OSIS_FULL=1` sweep of 160 seeds had passed.

Without the lowering it passes. It may share a cause with issues/regranted-admin-locator-unanswered.md (there the redeem fails; here it succeeds and the node reads nothing). Leads: issues/lowered-to-sync-drops-at-once.md (the lowering drops at once, with no pass) and the regrant family fixed beside it (own invalid content kept; a removed node dialing its locator's peers while a strong names the target). Once this passes, take the Interim out and run `OSIS_FULL=1` over many seeds before trusting it: the sweep missed this shape.
