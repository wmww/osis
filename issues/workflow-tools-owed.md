# Tool and harness fixes owed
> Summary: Fixes to test harnesses and tools that agents asked for and that are too large for a quick fix: failure messages and dumps that name what failed, a quiet check that misses stuck states, a generator census. Ordered by how much time each cost.
> Priority: low
> Tags: tests, tools

1. **Failure messages and dumps that name the cause.** Each cost one or more probe builds:
   - sync's quiet-check dumps and the rotation property's failing-history log name things by tid while the script names them by index: print both;
   - the order harness: name the failing check beside its text (`applied differs` was read as a walk disagreement for an hour), and a step-to-pack map (finding a step's pack means decoding headers);
   - `Engine::why_role` could say why `units::class_of` gave its class; a blob-to-units dump beside `why_kept` (the storage-as-fresh tests name a leaked row, not who holds it);
   - the missed-wake panic: whether the wait is due (drain missing, not dependency missing);
   - `Effects` causes: the key, not only the table, and whether a moved read came from the settle's own rollback;
   - the sync trace: an entry that stays NotOpen shows `+entry` without `+commit` and nothing says why;
   - a held-in-part placement reports misses and bail-outs as bare bools.
2. **Quiet checks that miss stuck states**: the differential's `World::parks` check (`Node::lost_parks`, core/sync/src/store/follow.rs) counts an entry lost only when its commit is known, it waits and it is not parked; an entry that never unwrapped (`Opened::NotOpen`) has no commit known, so the main parking failure is invisible to it, and faulted convergence runs never reach the check. Parking itself is tested directly. A stronger predicate (a non-own entry, no commit known, unparked, whose wrap opens under none of `Engine::opening_secrets_of(thing)`) matches many entries in histories that converge: classify them (log the `Opened` each entry last gave) to decide whether the check can be made real or should go (it costs a full scan per step).
3. **Generator census and a no-room knob**: which of a model's generators write a shape took a temporary panic in `World::put`; the sync harness has no knob holding pushes back, so a test cannot tell an at-once lost-access drop from release's pass wait.
4. **Smaller items**:
   - The engine's rotation flow unit tests live in the lib binary, so each test edit rebuilds it: move them to `tests/it/` (issues/test-time.md, Properties and builds). A test helper reading a holder's boxes from `secrets.0` beside the rotation helpers (grants and re-seals record no box records).
   - `tools/mutate.py`: per-mutation logs naming their mutation; no credit for a catch by a test failing with or without the mutation.
   - `World::view` shows a node's pending commits and what each waits on (`MissingChain`, keys).
