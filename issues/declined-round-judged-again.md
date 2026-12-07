# A memo prune lands in the growth test's late window
> Summary: osis-sync `growth::a_declined_grant_returns_storage_to_a_fresh_worlds` fails at growth.rs:889 ("read's judgements per round grow"): the amortized prune of the store's blob-table removal stamps (`Table::prune`) falls in round 10 and moves one judgement; not growth, but the test compares windows with no room for it.
> Priority: normal
> Tags: sync, tests

- **Seen**: per round `read: judged` without readable ends `[138, 144, 116, 146, 144, 116, 146, 144, 116, 146]`, with them `[144, 150, 122, 152, 150, 122, 152, 150, 122, 154]` (salt 0). Readable ends add 6 a round, flat (the removal's readable end: per role commit). The windows (rounds 2-4, 8-10) were equal before, so any extra in the late window fails.
- **Cause** (checked by run): in round 10 the store's blob table (`store: blobs`) prunes its removal stamps, which it does once every 65 removals; readable ends add blob removals per round, so the prune now lands in round 10 (and 15 at 16 rounds). It moves one more judgement of the account key commit's certificate copy under a fixture unit (counted twice: `read: judged <- store: blobs` 12 to 16). With that table's prune disabled the test passes. Amortized per removal, not per round of history.
- **Wanted**: either `flat_work` made to compare work net of amortized prunes (or windows each holding one), or the prune made to move no reader the `bucket_only` rule in `Effects::find_due` should spare (why it moved this one is not traced).
