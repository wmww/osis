# A node opened again after a failed write catches up in 150 s, not 60
> Summary: In one random history a node whose store failed a write, opened again, has what it reads only 150 s of model time later, past the bound of one redial (`REDIAL_MS`). Untraced.
> Priority: normal
> Tags: sync, osis, tests

`promises_hold_of_any_history_plain` fails on it, each time, in about a second:

`OSIS_WORLD_START=483178619808 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored promises::promises_hold_of_any_history_plain`

- The history: `Mint(1), Write(1, 0, 1), Write(1, 0, 1), Share(1, 0, 2, Admin), Lose(1), Share(1, 0, 0, Admin), Write(0, 0, 0), Share(1, 0, 2, Write), Device(0, 2, Fail), Quiet`.
- The assertion, in `World::quiet`: `node 0, back, caught up on 5PpeyFF_5sF9gyz73vmOTqcAyKyJvRQX in 150000 ms, past 60000`.
- It is no fault of a recent change of the dials: `4d5252c47b` and the commit before it both fail so.

To find: what the wait is on, a dial or the stall clock, after the connections that the closed node left. Either a dial comes later than it should, or `BACK_MS` holds a node to less than the spec promises.
