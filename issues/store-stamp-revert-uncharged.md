# Stamp charging is re-judged at a head move for only some entries
> Summary: At a node keeping S unread, entries stamped under an epoch that stopped counting (head moved back) stay uncharged: `follow::charge_unvouched` re-checks only entries that open, and `Store::charge_unvouched` checks against the head alone. At a reader, a current writer's stamped entry that never opens stays uncharged while it verifies under the head, and one stamped under a newer head stays charged after the head catches up. One cause: charging is re-judged at a head move only for some entries, against the head alone. The rule (spec/sync-store.md §5 Peer budget, §6 Stamp), readers and stores alike: a stamp counts while its epoch counts.
> Priority: normal
> Tags: sync, security

spec/sync-store.md §6 Taking a stamped entry: a stamp counts while the epoch whose write key it verifies under counts; one held under an epoch that stopped counting is charged as unstamped to its bringer, or not kept when that peer is gone.

No test: the one written for it (a removal moving the head off the removed admin's rotation) lost its premise, as a removal leaves a rotation its admin made before it valid (spec/sync-store.md §3 Head). A test owes a rotation that loses validity (§6 Taking a stamped entry): node 1, keeping S unread, takes entries stamped under it past its peer budget, then learns what voids it; the control keeps it valid. The cause below was checked by reading and that test's run (its entries stayed, 15480 bytes against a 4000 budget).

Cause, two parts:
- `follow::charge_unvouched` (core/sync/src/store/follow.rs) charges only entries whose commit pends, gives nothing, or that carry loose records. An entry a store never opens (any data entry of S kept unread) has no commit there and is skipped, so no head move re-checks it. The same filter at a reader: At a reader, below.
- `Store::charge_unvouched` (`unvouched`, `head_vouch`) vouches a stamp only under the head's write key: spec/sync-store.md §5 Peer budget's reader rule. Reached for a store's entries, it would charge every honest rotation's old stamps too, against §6 ("stamps already taken stay valid across rotations"). Both need "verifies under an epoch that counts". The kept verdict (`rows::Vouch`, notes/sync-store.md Stamp verdicts) names the write key the stamp verified under, so the entries to charge to `brought` (or drop) at a head move are those whose verdict names no head write key.

Before fixing: §5 (vouches only under the head) and §6 (counts while its epoch counts) read as two rules for entries that give nothing held; say in the spec which holds for a reader and which for a store, or make them one.

## At a reader
- **Stamped entries that never open**: a reader keeps a current writer's stamped entry that does not open (an epoch it may get later) uncharged while the stamp verifies under the head; `charge_unvouched` charges only carriers of pending commits and loose records at a head move, so such junk is bounded only by the writer's writes until another writer deletes it or its removal moves the head.
- **Newer-head stamps stay charged**: an entry stamped under a head newer than the reader's is charged at arrival and stays charged after the reader's head catches up (until it gives something held).
