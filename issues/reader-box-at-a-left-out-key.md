# A reader box at a left-out key forces a rotation per box
> Summary: Reader boxes count at any key `boxes` leaves empty, and a holder left out of A keeps its key empty across rotations, so a hostile reader boxing it at its blocked (or any older) keyset forces one rotation of A per box while it stays left out.
> Priority: normal
> Tags: security, keys, engine, tests

spec/keys.md §4 Reader boxes, limit 2: a reader box counts only at a key `boxes` leaves empty. The model (core/test/tla/rotation `D0_hostile`) has no removal, so no holder there is left out, and its claim "a reader's boxes force at most one rotation per empty key" missed that each rotation leaving M out (§12 Left out) makes a new empty key for M.

What happens: M is left out of A at its current keyset k1 (a departure below M, M not yet re-keyed). A reader of A puts a reader box to M at A's current epoch naming k1 (or an older keyset: a stale box). It counts, so the epoch is blocked (§11 Encrypting under) and a writer rotates before its next write; that rotation leaves M out again, and the reader repeats. One cheap reader commit costs a rotation each time, for as long as M stays out (with no writer of M, for good). Engine `rotation::tests_left_out::repro_a_reader_box_at_a_left_out_keyset_forces_no_rotation`.

A direction: a reader box counts only while its holder is not left out of the role at a current keyset of its own (§11 Left out at, the Re-key condition), so honest reader re-seals after M re-keys still count and a box at k1 forces nothing while M is out. Care: `left_out_at` reads `departures`, which reads the counted boxes (a cycle through `readers_counted`); the model wants a removal and a left-out holder in `D0_hostile`.
