# The stall rule counts bytes and answers, not progress
> Summary: The stall rule (spec/sync-streams.md §1) moves on bytes, within a bound, and on answers, whatever they bring. So a hostile peer can hold up every wait on it while it stays connected, and an honest one busy fetching from a third node is cut off.
> Priority: normal
> Tags: security, sync, spec

Both by reading, not run.
- **A peer that keeps moving is never stalled.** One that pulls from the start again and again, or answers with "more" for ever, keeps a unit from being caught up for as long as it stays. That holds `wait_synced`, deletes and complete passes.
- **Whoever knows a name of the node** and connects again after each stall is waited for anew, on every unit (`Opens::waited`), role or none: who it is and what it shares is not known before it says so.
- **An honest requester** reports only once the bodies it owes are in. If it fetches them elsewhere, its connection is quiet and is closed. Nothing is lost but a reconnect.

Direction: judge a peer by progress on what it owes, in work and not in time, so a slow first sync is not caught. A source that never ends its stream stops counting for a pass. A requester may say that it is still applying.
