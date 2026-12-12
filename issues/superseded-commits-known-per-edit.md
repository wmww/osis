# Each superseded ephemeral edit stays known until its expiry
> Summary: a commit with a part dropped as superseded is kept known (header, no body) until its expiry so it can be fetched if its superseder falls: memory grows with the edits made within an expiry, not with live state (notes/ephemeral.md, What follows from memory). A superseder dropped as covered also lets the drop fall where no node may hold the part.
> Priority: normal
> Tags: engine, spec

Measured (review probe on `scale::edited_ephemeral_elements_hold_their_last_edit`'s setup): 1 make + 100 edits of one element or key hold 2 commits and know 101 at author and holder; a cursor edited 20 times a second with a 10-minute expiry keeps 12000 headers per author at every holder.

Cause: `retention::memory::forget_if_spent` keeps a commit with a superseded part until its expiry, since `drops::superseded_stands` may fall later (a superseder turned invalid or purged) and the part must then be fetched by ID.

Also, untested: `superseded_stands` counts a superseder held valid or itself dropped as superseded, not one dropped as covered. A snapshot covering the superseder (a dead expiring write covered before its expiry) makes the superseded part's drop fall; every node that got the superseder dropped the part, so it stays missing (`Missing::ToFetch`) with nothing to fetch it from until its expiry. A review probe could not get the trigger to write a memory snapshot of the aspect to show it.

Direction: drop the per-commit memory. When a superseder's part falls, re-ask peers for the aspect's live ephemeral entries (as spec/sync-compaction.md §1 A snapshot turning invalid does with a Pull with `ephemeral`) instead of keeping each superseded commit known; a superseded part is then forgotten at once, as before, and the falling of a covered superseder needs nothing. Check the blind-store side with it: entries of a superseded part deleted at a store under a superseder that later falls (spec/sync-compaction.md §2, Superseded parts; issues/sync-tests-owed.md, Built, untested end to end).
