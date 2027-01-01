# Replaced ephemeral values stay until they expire
> Summary: Each edit of an ephemeral value leaves its old entry at blind stores until it expires, and a value rewritten whole at an aspect's root keeps every rewrite at every node. A cursor rewritten often fills a store's ephemeral limit.
> Priority: normal
> Tags: sync, engine, osis

- **At blind stores**: readers forget a superseded commit at once and cannot name its entries to delete (counted: a value made and edited three times leaves four entries at the store, two commits at readers; spec/sync-compaction.md §2 says so). Direction: a node dropping a part as superseded keeps the entry's blob ID while a store shows it, and deletes it there once the newer entry is held there.
- **At an aspect's root**: `osis_crdt::ops::replace` writes a reset, and `Fragment::supersedes` refuses a part with one (counted: 20 rewrites of the root hold 20 commits, at a map key 2). Direction: write the value again without a reset. A register can; a map or list needs a write into its records.
- When a snapshot in memory falls, this node should lift its own deletion marks of what it had dropped under it, or a relisted entry is not fetched again. `Streams::ephemeral_again` only asks again. Not checked since 01e506afcb.

issues/spec-rewrite.md, 24, would end the rule in place of both mends.
