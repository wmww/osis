# Holder stubs show keepers the whole upward holder graph
> Summary: Every node follows as a stub each holder at sync or above on the roster of a thing it holds or follows (spec/sync-set.md §2 Stubs); since stubs are followed too, this repeats up every holder and record chain, so a store keeping a team doc unread follows every member account's roster, keysets and rotation timing (their device lists and churn), beyond what spec/sync.md §2 lets a keeper learn, at O(transitive holders) per node.
> Priority: normal
> Tags: security, sync, spec

A face of issues/keeper-learns-past-promise.md.

Cause checked by reading the spec, not run.

Breaks spec/sync.md §2 ("no … roles beyond T's role entries and those of its record chain") and spec/sync-store.md §2 (a sync holder learns "its roster"). The cost face is notes/carriage-design.md (Open: the holder stub bound). held-model `addresses` models stubs without epochs or privacy; no model checks what a keeper learns.

Direction: a node keeping T unread already holds its role on T, so it follows no holder stubs. A reader follows holders only until it reaches its own things (the candidate bound in notes/carriage-design.md, Open). Then state in spec/sync.md what a stub follower learns.
