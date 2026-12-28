# A thing synced with a blind store alone reads as not connected
> Summary: `status` gives a thing the worst state of the units carrying it. A writer connected to a server that keeps the thing in a blind store has no source of its thing unit, so the thing shows `NotConnected` though all of it is held there, and a grant or `sync --thing` waits out its timeout.
> Priority: normal
> Tags: sync, cli

Checked with real daemons, here and on main before: a and s connected, s keeping chat C in a blind store, no other member up. What a posts reaches s at once and b later, while a's `osis status` says `C NotConnected` for as long as it is alone with s, and `osis sync --thing C` exits 6. The server says `Synced`. So a user with an always-on server is told the opposite of what is so.

Direction: spec/sync-status.md §3 says "worst state over the units carrying it"; what a user asks is whether each own commit is held elsewhere and each source connected is caught up, whichever unit carries it there. A unit that another carrying unit's source stands in for would count for nothing.

Beside it: `Status::connected` counts the client that asks, so a node alone says `connected 1` through its daemon.
