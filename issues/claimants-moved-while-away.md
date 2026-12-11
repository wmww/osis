# A claimant through a third node's thing opens no stub
> Summary: A claimant through a third node's thing opens nothing even connected (untraced). Its first half, a record taken after the claimants moved never testing P, is fixed: the claimants advance `changed_at`.
> Priority: normal
> Tags: sync

The same class as the take's HeadMoved (spec/sync-opens.md §5 HeadMoved), on the asking side. `Opens::moved_creds` marks a non-advancing change `retest` on live connections only; a take tests from `acked_pos`, and `changed_at(P)` did not move. Claim keys of heard heads are connection-lived by design (spec/sync-opens.md §3), claimants are not.

Case: B a stub of P (removed, or reached by a strong), offline from A; B comes to hold H while A already grants H on P. On reconnect neither side has a change of P past the record's `acked_pos`, A's filter adds nothing, so B never tests H's claim at A's head.

First half done: the things whose claims a node tests (`Creds::claimants`) are in the credentials' digest, so their move advances `changed_at(P)` and a record taken later tests P (spec/sync-opens.md §3 `changed_at`). Left: the second half below.

A focused test tried in core/sync/tests/it/stubs.rs (U strongs X, granted sync; X grants node 2's R read; node 1 granted read on R by node 2, then meets node 0) fails even with no partition: node 1 is answered Head of X by node 0 and still never opens X by R's claim. Trace that first: a claimant held through a third node's thing may not open a stub at all.
