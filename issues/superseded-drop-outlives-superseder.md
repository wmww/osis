# A superseded part stays dropped when its superseder turns invalid or is purged
> Summary: spec/sync-compaction.md §2 Superseded parts drops a part for good (spec/history.md §1, "for good once ... superseded"), so once its superseder turns invalid (a removal not listing it) or is purged, a node that dropped the part reads without it while a node that never held the superseder still reads it: divergence until the part expires.
> Priority: normal
> Tags: engine, spec, sync, tests

Repro: `validity::a_superseder_turning_invalid_brings_back_what_it_superseded` (ignored): Bob puts ephemeral `k` = one, then two; a reader holds both (drops one), Alice only one and removes Bob. After sync Alice reads one, the reader nothing; both hold the same valid commits.

Cause: the drop's reason is the superseder held valid, but `retention::drops::other_stands` keeps a superseded drop standing whatever the superseder does, and `forget_if_spent` forgets the dropped commit at once, so nothing fetches it back. The same holds for a superseder purged (spec/history.md §8) before the superseded part expires.

Direction: a superseded drop stands while some superseder of it is held valid and not gone, as a cover's does; when none is, the part is missing again and fetched (as spec/sync-compaction.md §1 A snapshot turning invalid does for covered entries: forget the node's delete tombstones, ask peers for live ephemeral entries again). Forgetting must keep what that needs (the header and `superseded_by`) until the superseded part expires. Update spec/history.md §1 and spec/sync-compaction.md §2 to say so.
