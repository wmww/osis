# Superseded ephemeral entries stay at blind stores until they expire
> Summary: Each edit of an ephemeral value leaves its old entry at blind stores until it expires, since readers forget a superseded commit at once and so cannot name its entries to delete. A cursor rewritten often fills the store's ephemeral limit.
> Priority: normal
> Tags: sync, engine

Checked by a probe: a value made and edited three times leaves four entries at the store, two commits at readers. The spec says they stay (spec/sync-compaction.md §2).

Direction: a node dropping a part as superseded keeps the entry's blob id only while a store shows it, and deletes it there once the newer entry is held there. Then state follows what stores hold, not how often the value was edited. Test: entries at the store after n and 10n edits.

Also: when a snapshot in memory falls, this node should lift its own tombstones of what it had dropped under it, or a relisted entry is not fetched again (spec/sync-compaction.md §1). `Streams::ephemeral_again` only asks again. It needs a world test.

Not checked since 01e506afcb.
