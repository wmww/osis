# A reader is told it is stranded beside a writer that owes it a box
> Summary: A writer holding a thing's key adds a reader's missing box only once its complete pass of the thing ends, up to `PASS_WAIT_MS` while another peer is away. Meanwhile the reader, connected to it, cannot read new changes and is told nobody who could help is online. Found by `promises_hold_of_any_history_plain`. Needs a change of rule.
> Priority: normal
> Tags: sync, keys

Replay: `OSIS_WORLD_START=125196728380 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`. No device is lost there: `Lose(2)` cuts one connection. 30 s later the two meet again and the reader reads on.

## Smallest example
Three nodes; 0 and 1 know only 2.
1. Node 2 mints T, grants 1 read, then 0 admin. It goes offline once 0 opens T's key, before 0 has node 1's permissions unit.
2. Node 0's passes end by `PASS_WAIT_MS`. To it, 1 does not read T (spec/keys.md §4 Due), so its next write rotates T without a box for 1.
3. Node 1 is off. Node 2 comes back, takes the new key from 0 and owes 1 a box (`keys_stand` says one). Node 0 goes offline.
4. Node 1 comes back and connects to 2. It gets the rotation without a box, its pass ends at once, and it is told it is stranded. Node 2 adds the box only when its own pass stops waiting for 0.

## Cause
Checked: the code does what the spec says, and two rules do not fit together.
- spec/keys.md §6 Re-seal: a writer adds the box when a pass of the thing ends (`keys_owed` in core/engine/src/keys/act.rs), and that pass waits for every recorded peer away.
- spec/sync-status.md §4: the reader's own pass, with only that writer to hear, ends first.

## Direction
Blocked by issues/left-out-actor-boxed-at-an-old-key.md: there a box added without hearing the absent hands a key made in a removal to the party it removed.

With that solved: a missing box is added once a pass over the sources connected now has ended (what a leave waits on already, spec/sync-set.md §3 Release), at once with none. Rotations, history and snapshots go on waiting for the complete pass.

One case to settle with it. A key k has no box for reader A, its author lacking A's making. An admin that has not heard of k removes A. A writer that has k and not the removal boxes A at k, and A opens what was written under k, which it never could before. Checked in the engine's key world; its ears allow it, since A read the thing by all that k's author and the boxer held. The complete pass makes this rarer too, and does not prevent it.

A trial that added boxes with no wait at all passed the seed's history and 16 others. It broke one test, engine `keys::a_writer_that_opens_no_current_key`, which counts on the wait. The direction itself is not built. A short race may be left, where the reader's pass ends before the writer's pass over its connected sources.

Rejected: keeping the notice back while such a writer is connected. The reader would still wait up to `PASS_WAIT_MS` to read. Excusing it in the world (`World::may_strand`) hides that wait.
