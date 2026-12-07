# A move from read to kept unread logs nothing under the kept unit
> Summary: A node whose read on T falls to sync (T kept unread from then on) logs none of what it held of T's readable closure under T's kept unit, against spec/sync-judgement.md §6 (Read and unread move); the thing unit, now a stub, carries only role entries. So T's content reaches no node through its kept unit. A spec gap: no rule says who judges and logs the kept unit at the move.
> Priority: normal
> Tags: engine, sync, tests

Checked: osis-sync `holding::repro_a_move_to_kept_unread_logs_what_was_held_under_the_kept_unit` (ignored on this issue) fails at "node 1: T2's kept unit holds T2's content": after the lowering, both of Bob's nodes hold T2's content commit and hold T2's kept unit unread with no entry in it.

## Cause (checked)
A spec gap. §6 says the lowered node "keeps what it held of the thing's readable closure as the thing's kept unit", but a reader holds T's kept unit only while a keeper founds it (spec/sync-set.md §2 Kept units at readers), so with no keeper before the move it held nothing there; and a node keeping S unread runs no judgement of what S carries and takes only stamped entries, deposits and role entries (§6 Takes). No rule has anyone log the held bodies under S.

Checked by a probe on the repro (node 2, the minting node): S's holding is `Unread` from the lowering's own step; T2's read secrets stay held about 7 deliveries more (spec/permissions.md §3 When it learns it: kept until a complete pass of each unit of T ends), then drop; T2's commits stay held throughout. So a window exists where the node holds S unread and can still open and seal T's content.

## Direction (not built)
One standing rule, stated in §6: a node keeping S unread that still holds a read secret of T judges S for its own store as a reader does (spec/sync-judgement.md §3 Own store), logging its must-hold bodies stamped where it writes S's head, else deposited (its own deposits in its own store, spec/sync-deposits.md §1 Sending); its stream class stays store. Built: the engine counts such S in `sync_bodies_read` (today only kept units held read, `ThingSync::Read`) with its scope followed (`kept_scopes`), and read's `Ground::reads` counts it.

Open before building:
- **The drop races the log.** Another's body waits for S's first sync or a pass (Own store), and the secrets drop at the end of a pass of each unit of T. Both end on the same pass, so the order within the step decides whether the sibling (node 1, whose bodies are another's) logs anything. As written the rule keys on a window (secrets still held) that Lost access timing happens to give, so it is a patch until that is settled: the sound form is that the move logs, and Lost access drops T's read secrets only once S's logging of what the node held is done (or the move logs without the first-sync wait: duplicates of a store's stamped entries are then deposits a writer never promotes and clears).
- **Content with no reader left** (the repro: T2's only admin lowered to sync): the deposits are never promoted or cleared (no writer), only expire. Whether keeping them is wanted at all is a question for the model.
- A first try that kept S read during the wait broke keep and deletes tests (a kept unit declared reader is no store); the direction above keeps it a store.
