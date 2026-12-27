# A reader is told it is stranded beside a writer that owes it a sealed key
> Summary: A writer holding a thing's key adds a reader's missing sealed key only once its complete pass of the thing ends, up to `PASS_WAIT_MS` while another peer is away. Meanwhile the reader, connected to it, cannot read new changes and is told nobody who could help is online. Found by `promises_hold_of_any_history_plain`. Needs a change of rule.
> Priority: normal
> Tags: sync, keys

Replay: `OSIS_WORLD_START=125196728380 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`. No device is lost there: `Lose(2)` cuts one connection. 30 s later the two meet again and the reader reads on.

Seed 475716234101 ends with the same notification after a longer run with a fork. Not traced: check it once this is fixed.

## Smallest example
Three nodes; 0 and 1 know only 2.
1. Node 2 mints T, grants 1 read, then 0 admin. It goes offline once 0 opens T's key, before 0 has node 1's permissions unit.
2. Node 0's passes end by `PASS_WAIT_MS`. To it, 1 does not read T (spec/keys.md §4 Due), so its next write rotates T without a sealed key for 1.
3. Node 1 is off. Node 2 comes back, takes the new key from 0 and owes 1 a sealed key (`keys_stand` says one). Node 0 goes offline.
4. Node 1 comes back and connects to 2. It gets the rotation without a sealed key, its pass ends at once, and it is told it is stranded. Node 2 adds the sealed key only when its own pass stops waiting for 0.

## Cause
Checked: the code does what the spec says, and two rules do not fit together.
- spec/keys.md §6 Re-seal: a writer adds the sealed key when a pass of the thing ends (`keys_owed` in core/engine/src/keys/act.rs), and that pass waits for every recorded peer away.
- spec/sync-status.md §4: the reader's own pass, with only that writer to hear, ends first.

## Direction
Blocked by issues/left-out-actor-sealed-to-an-old-key.md, whose rule makes a sealed key safe whatever its writer has not heard. With it no wait is needed for safety: its model sealed keys at once.

Then a missing sealed key is added once a pass over the sources connected now has ended (what a leave waits on already, spec/sync-set.md §3 Release), at once with none. This wait only saves sealed keys that others are adding, or at keys being replaced. Two things go on waiting for the complete pass: rotations, history and snapshots; and a sealed key to an actor told of and not heard of.

A revoke the boxer has not heard is no reason to wait longer (that issue, A revoke the boxer has not heard).

A trial that added sealed keys with no wait at all passed the seed's history and 16 others. It broke one test, engine `keys::a_writer_that_opens_no_current_key`, which counts on the wait. The direction itself is not built. A short race may be left, where the reader's pass ends before the writer's pass over its connected sources.

Rejected: keeping the notice back while such a writer is connected. The reader would still wait up to `PASS_WAIT_MS` to read. Excusing it in the world (`World::may_strand`) hides that wait.
