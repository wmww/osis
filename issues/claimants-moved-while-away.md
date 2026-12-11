# A stub's claimants moving while no connection holds a record never ask Head there
> Summary: A node holding no secret and no head sync key of P asks Head again when the things whose claims it tests move (`Creds::claimants`, moving no `changed_at`), but only on connections up at the move; a record taken later never tests P again, so its peer is never asked. Untraced in a test.
> Priority: normal
> Tags: sync

The same class as the take's HeadMoved (spec/sync-opens.md §5 HeadMoved), on the asking side. `Opens::moved_creds` marks a non-advancing change `retest` on live connections only; a take tests from `acked_pos`, and `changed_at(P)` did not move. Claim keys of heard heads are connection-lived by design (spec/sync-opens.md §3), claimants are not.

Case: B a stub of P (removed, or reached by a strong), offline from A; B comes to hold H while A already grants H on P. On reconnect neither side has a change of P past the record's `acked_pos`, A's filter adds nothing, so B never tests H's claim at A's head.

Direction: a change moving no `changed_at` must still reach a record taken later, without per-P state per record and without asking every stub's Head at each take (O(stubs), rejected in notes/sync-opens.md, Head and HeadMoved). One shape: claimants moves advance `changed_at` after all, and the take's HeadMoved/test path covers it. issues/opens-as-a-verdict.md (step 4) takes that shape: every durable input of a node's tests of P advances `changed_at(P)`. First write the focused test.

A focused test tried in core/sync/tests/it/stubs.rs (U strongs X, granted sync; X grants node 2's R read; node 1 granted read on R by node 2, then meets node 0) fails even with no partition: node 1 is answered Head of X by node 0 and still never opens X by R's claim. Trace that first: a claimant held through a third node's thing may not open a stub at all.
