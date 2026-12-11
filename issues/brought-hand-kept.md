# `Core::brought` is kept by hand at each forgetting
> Summary: `Core::brought` (a minting arrived while the node held none, nothing of it forgotten since) loses an entry at four hand-written forgetting sites; a forgetting path that misses it leaves a strong arriving later pulling nothing anew, so what was forgotten is never fetched again.
> Priority: low
> Tags: engine

## Cause
The "nothing forgotten since" half is a fact about history, not the held state, so no verdict derives it: `retention::forget`, `apply::unindex_unreceived`, `apply::unreceive_outside` and `apply::carriers::forget` each remove the entry by hand, and nothing checks that every way content of a thing is forgotten is among them. The pass half is read from `State::flights` (pruned at each pass end), and an open starts it empty (a strong then pulls anew: safe).

## Direction
Record the forgetting as a stamped fact (a per-thing forgotten mark the forgetting step writes once, in the one place content leaves) and read `brought` as arrival place with no mark since, so a new forgetting path cannot skip it; or a debug check that every thing in `brought` has had nothing of it forgotten since its place.
