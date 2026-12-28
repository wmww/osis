# Superseded ephemeral entries stay at blind stores until they expire
> Summary: Each edit of an ephemeral value leaves its old entry at blind stores until it expires, as readers forget a superseded commit at once and cannot name its entries to delete. A cursor rewritten often fills the store's ephemeral limit.
> Priority: normal
> Tags: sync, engine

Checked: a value made and edited three times leaves four entries at the store, two commits at readers. The spec says so (spec/sync-compaction.md §2).

Direction: a node dropping a part as superseded keeps the entry's blob ID while a store shows it, and deletes it there once the newer entry is held there. Test: entries at the store after n and 10n edits. issues/spec-rewrite.md, 24, would end the rule instead.

Also: when a snapshot in memory falls, this node should lift its own deletion marks of what it had dropped under it, or a relisted entry is not fetched again. `Streams::ephemeral_again` only asks again.

Not checked since 01e506afcb.
