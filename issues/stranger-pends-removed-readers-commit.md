# A stranger to a removed reader pends its commit for good
> Summary: Admin 0 grants node 1 read on T and removes it, then grants node 2 write; nodes 1 and 2 are strangers (neither reads the other's home). At quiet node 2 holds a commit authored by node 1 pending `MissingChain(node 1)`, for good. Untraced.
> Priority: normal
> Tags: engine, sync, tests

Reproducer: osis `it` `promises::a_removed_readers_commits_leave_no_stranger_pending` (ignored on this issue), failing at world/check.rs `nothing_pends`: `node 2 pends at quiet: [(CommitId(..), MissingChain(<node 1>))]`. Found by the world driver once contacts were drawn (notes/test-design.md, The world): with every node a contact of every other, node 2 reads node 1's home and so its record. The driver skips such pends, at a node not reading the removed node's home, under an Interim mark in `nothing_pends`.

Cause unchecked. Which commit node 1 authored is unknown (node 2 holds no header for it). Questions: whether node 2 should receive it at all (a removed reader's commit carried under T), whether T should carry node 1's record for it (spec/sync-judgement.md certificates), and whether spec/commits.md §4's "kept only while something carries it" should forget it. A commit pending for good is a leak (promise `close-leaks`).
