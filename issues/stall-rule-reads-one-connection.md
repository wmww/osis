# The stall rule counts bytes, not progress
> Summary: A peer counts as stalled when its connection moves no bytes (spec/sync-streams.md §1). So a hostile peer that keeps sending holds up every wait on it, and an honest one busy fetching from a third node is cut off.
> Priority: low
> Tags: security, sync, spec

Both by reading, not run.
- **A peer that keeps moving is never stalled.** One that pulls from the start again and again, or answers with "more" for ever, keeps a unit from being caught up for as long as it stays. That holds `wait_synced`, deletes and complete passes.
- **An honest requester** reports only once the bodies it owes are in. If it fetches them elsewhere, its connection is quiet and is closed. Nothing is lost but a reconnect.

Direction: judge a peer by progress on what it owes, in work and not in time, so a slow first sync is not caught. A source that never ends its stream stops counting for a pass. A requester may say that it is still applying.
