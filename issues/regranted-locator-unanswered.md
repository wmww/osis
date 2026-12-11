# A removed reader granted again cannot redeem a locator
> Summary: Admin A grants node B read on T, B redeems A's locator (its node thing the joiner) and reads; A removes B; A grants B read again and hands a new locator: B never learns its role on T, and the redeem gives up after the follow time (`Network("link: no holder answered")`). Untraced.
> Priority: normal
> Tags: sync, osis

Reproducer: osis `sync::a_reader_removed_and_granted_again_redeems_a_locator` (ignored on this issue). `promises::a_reader_granted_again_reads_by_a_locator` passes since the world made every node every other's contact (03f4b9b8b5): the same history in the world before that fails at HEAD too.

What is known: B still holds T by its first redeem's strong, so T is a reached stub (its record held, no role, no secret of the current epochs). The redeem follows the locator (`holds_by_strong` false, so it is no early `Done`). B dials A and they exchange about ten messages after the regrant, then the connection closes; B never reaches T, and gives up when `FOLLOW_LINK_MS` passes. A fresh B (no stub, no old proofs of T) reaches T by the same locator.

Check first what B's open of T shows (spec/sync-opens.md §4 Admissible): it holds proofs of T's old epochs, and only while none is of a current epoch at A does it test its own things' claim keys at A's head; then whether A answers that open with B's new role entry (spec/links.md §5 Redeeming a locator).
