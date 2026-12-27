# A sync step lands once, however much it settles
> Summary: A step ends only when every module is settled, and lands once at its end. So a removal reaching many things is one landing: a crash before it undoes all of it, a node stopped each time before the end never finishes, everything else waits for the lock, and what the step shreds is erased only at the end.
> Priority: normal
> Tags: sync, store, performance

Counted (osis-sync world, things of one value held by one account; engine and sync commits in the largest landing):

| things | first sync | letting all go |
|---|---|---|
| 300 | 906 + 2405 | 616 + 1825 |
| 1000 | 3020 + 8005 | 2030 + 6032 |

Both are one step at either size. A first sync is bounded by what one reply brings (`WINDOW`). Letting go, an expiry of many things, and what an open owes are bounded by nothing: 50,000 things are some 400,000 commits in one landing. Memory in the store is bounded, as what is staged spills.

Before a step staged, each commit stood by itself, so a crash cost one of them and the first thing let go was erased first. Nothing promises that erasing before the step's end, but a phone that stops the app after some seconds may never get there.

Direction: a step that has staged much ends early, at the end of a round, and asks for its next wake at once. It lands what it did and sends its outputs. What a round leaves must then be a state the next step, or an open, goes on from: a start already does that for a crash between steps. The bound is on the work staged, not on time.
