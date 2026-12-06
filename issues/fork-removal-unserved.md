# A store on a fork keeps S after its removal on the other fork
> Summary: osis-sync `deposits::a_store_on_a_fork_is_moved_past_its_removal_spec_sync_store_6` passes only at seed 0, where nodes 0 and 2 hold nothing of S either (it checks nothing); at any other draws node 1 still holds S's entries and its Sync entry after the heal: its head stays on node 0's fork and the removal on node 2's never reaches it.
> Priority: normal
> Tags: sync, tests

- **Seen** (checked, by run): fails at `OSIS_SYNC_SALT=1` to `7` and with 1 to 5 store draws planted (notes/testing.md, Store draws): deposits.rs:685, "removed, node 1 holds nothing of S". At that point nodes 0 and 2 judge one head and hold S as readers (8 entries); node 1's engine head is another, it keeps S unread, its roster still gives its account Sync, and its store holds 8 entries. At seed 0 no node holds S at the end (sync holder `None` at all three), so the final check passes vacuously.
- **Cause**: not traced. spec/sync-store.md §3 (every head epoch counts) and §6 (a store moves) say node 1 is served the removal once healed.
- **Wanted**: the test also checks that nodes 0 and 2 still hold S at the end (no vacuous pass), and the rule that leaves node 1 on its fork, as a constructed test failing without the fix.
