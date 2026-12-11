# A removed reader granted again cannot redeem a locator
> Summary: Admin A grants node B read on T, B redeems A's locator (its node thing the joiner) and reads; A removes B; A grants B read again and hands a new locator: B never learns its role on T, and the redeem gives up after the follow time (`Network("link: no holder answered")`). Also a regranted node whose redeem returns may still never read. Untraced.
> Priority: normal
> Tags: sync, osis

Reproducer: osis `sync::a_reader_removed_and_granted_again_redeems_a_locator` (ignored on this issue). `promises::a_reader_granted_again_reads_by_a_locator` passes only because in `World::new` every node reads every other's home, so B reaches A without the locator.

The world driver meets it at about one seed in ten, under two Interim marks: a regranted node's redeem may fail (`driver::play`), and a regranted node reaches no holder by a locator (`World::reached_by`), so such a node linked to the admin by no contact is not judged by the checks of reaching. A second face, where the redeem returns but B still never reads, shows at full breadth with the locator mark taken out (replay: `driver::replay(seed, 3, script)`):
- seed 102: `[Mint(0), Share(0, 0, 2, Read), Remove(0, 0, 2), Quiet, PowerLoss(2), Share(0, 0, 2, Read), Write(0, 0, 0), Offline(2)]`: node 2 reads nothing at quiet.
- seed 153: `[Mint(0), Share(0, 0, 2, Write), Write(0, 0, 0), Remove(0, 0, 2), Offline(2), Share(0, 0, 1, Write), Lower(0, 0, 1), FailWrite(1, 0), Write(2, 0, 0), Share(0, 0, 1, Write)]`: node 1, lowered to sync and granted write again, reads nothing.
- seed 118: `[Mint(2), Mint(2), Write(2, 1, 0), Share(2, 1, 1, Write), Remove(2, 1, 1), Quiet, Share(2, 1, 1, Write), Mint(1), Mint(1), Share(1, 3, 2, Read)]`: node 1, granted thing 1 again, reaches its admin only by thing 3's locator and reads nothing of thing 1.

What is known: B still holds T by its first redeem's strong, so T is a reached stub (its record held, no role, no secret of the current epochs). The redeem follows the locator (`holds_by_strong` false, so it is no early `Done`). B dials A and they exchange about ten messages after the regrant, then the connection closes; B never reaches T, and gives up when `FOLLOW_LINK_MS` passes. A fresh B (no stub, no old proofs of T) reaches T by the same locator.

Check first what B's open of T shows (spec/sync-opens.md §4 Admissible): it holds proofs of T's old epochs, and only while none is of a current epoch at A does it test its own things' claim keys at A's head; then whether A answers that open with B's new role entry (spec/links.md §5 Redeeming a locator).
