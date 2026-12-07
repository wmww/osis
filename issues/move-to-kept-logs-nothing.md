# A move from read to kept unread logs nothing under the kept unit
> Summary: A node whose read on T falls to sync (T kept unread from then on) logs none of what it held of T's readable closure under T's kept unit, against spec/sync-judgement.md §6 (Read and unread move); the thing unit, now a stub, carries only role entries. So T's content reaches no node through its kept unit.
> Priority: normal
> Tags: engine, sync, tests

Checked: osis-sync `holding::repro_a_move_to_kept_unread_logs_what_was_held_under_the_kept_unit` (ignored on this issue) fails at "node 1: T2's kept unit holds T2's content": after the lowering, both of Bob's nodes hold T2's content commit and hold T2's kept unit unread with no entry in it.

Nothing logs a held body under a kept unit held unread: a keeper only stores what a source serves it, and a reader logs under a kept unit only while it reads (`kept_at_readers`). Direction: at the move, the node logs under the kept unit, stamped under its head, what it held of T's readable closure (deposits where it cannot stamp), and the thing unit waits to stop as a release's (spec/sync-set.md §3). A first try that kept the thing unit read until released broke keep and deletes tests (a kept unit declared reader during the wait is no store).

`holding::a_mint_admins_later_reader_reads_nothing_its_record_grant_lowered_to_sync_no_longer_gives` does not test this: Alice learns the lowering through T0's unit carrying T2's stub with the record grant's writes, whatever T2's kept unit holds.
