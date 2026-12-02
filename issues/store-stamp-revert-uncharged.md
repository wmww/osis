# A store keeps stamps under a step that stopped counting uncharged
> Summary: At a node keeping S unread, entries stamped under a step that stopped counting (head moved back) stay uncharged: `follow::charge_unvouched` re-checks only entries that open, and `Store::charge_unvouched` checks against the head alone. The rule (spec/sync-store.md §5 Peer budget, §6 Stamp), readers and stores alike: a stamp counts while its step counts.
> Priority: normal
> Tags: sync, security

spec/sync-store.md §6 Taking a stamped entry: a stamp counts while the step whose write key it verifies under counts; one held under a step that stopped counting is charged as unstamped to its bringer, or not kept when that peer is gone.

Fails (cause checked by reading and the run): osis-sync `deposits::stamps_under_a_step_that_stopped_counting_are_charged_at_a_store_spec_sync_store_6`, core/sync/tests/it/deposits.rs:952, `node 1 keeps node 2's entries, their step counting no more, within node 2's budget: 15480 bytes` (budget 4000). Node 1 holds the removal and its head left node 2's step; every entry stamped under that step stays.

Cause, two parts:
- `follow::charge_unvouched` (core/sync/src/store/follow.rs) charges only entries whose commit pends, gives nothing, or that carry loose records. An entry a store never opens (any data entry of S kept unread) has no commit there and is skipped, so no head move re-checks it. The same filter is issues/sync-unbuilt.md's "Stamped entries that never open" at a reader.
- `Store::charge_unvouched` (`unvouched`, `head_vouch`) vouches a stamp only under the head's write key: spec/sync-store.md §5 Peer budget's reader rule. Reached for a store's entries, it would charge every honest forward step's old stamps too, against §6 ("stamps already taken stay valid across new steps"). Both need "verifies under a step that counts". The kept verdict (`rows::Vouch`, notes/sync-store.md Stamp verdicts) names the earliest step bearing the stamp's key and leaves exactly when no step of the path bears it (`entries::unvouch_from`, per cut): the entries it leaves are the ones to charge to `brought` (or drop), and no other entry needs a check, but one: `take_stamp` under a head the served path does not hold yet keeps no verdict, so give it one when the path reaches that step, or check it at the cut.

Before fixing: §5 (vouches only under the head) and §6 (counts while its step counts) read as two rules for entries that give nothing held; say in the spec which holds for a reader and which for a store, or make them one.
