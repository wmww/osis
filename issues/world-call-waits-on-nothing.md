# A world call waits on nothing due within an hour
> Summary: promises::promises_hold_of_any_history_plain seed 738743883591 fails at origin/main 6490af3bde: an API call the world drives never completes and no wake within an hour moves it on. Cause untraced.
> Priority: normal
> Tags: sync, tests

Failing assertion (run): core/osis/src/net.rs:615 `manual net: a call waits on nothing due within an hour`, seed 738743883591 (replay: `OSIS_WORLD_START=738743883591 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored promises_hold_of_any_history_plain`), after 101 steps, the script ending `... Advance(3518271), Device(3, 3, Crash), Write(2, 0, 0), Run, Write(2, 0, 1), Quiet`. It fails the same at 6490af3bde (the world driver's fork step just changed) and with verdicts-13's sync change on top: not caused there.

Direction: find which call hangs (`OSIS_SYNC_TRACE`, notes/test-harnesses.md) and what it waits for that no step makes due: a wait whose input is not a stamped read, or a driver script state (a fork step's parties cut off) that leaves a call nothing to wait on. Then a focused test of the waited thing.
