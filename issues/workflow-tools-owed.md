# Fixes owed to test tools
> Summary: Failure messages that do not name what failed, and a few missing knobs in the harnesses, by how much time each has cost.
> Priority: low
> Tags: tests, tools

1. **Messages that name the cause.** Each gap cost a probe build:
   - sync's quiet check names things by tid, the script by index: print both;
   - the order harness: name the failing check, and which pack a step came from;
   - `Engine::why_role` should give why `class_of` gave its class; the storage tests should say who holds a leaked row;
   - the missed-wake panic: whether the wait was due;
   - `Effects` causes: the key, and whether the read moved by the settle's own rollback;
   - the sync trace: why an entry stays unopened.
2. **A census of generators**: which of a model's generators write a given shape. And a knob in the sync harness that holds pushes back.
3. The engine's rotation tests sit in the lib binary, so each edit rebuilds it. `tools/mutate.py` credits a test that fails with or without the fault.

Not checked since 0e6b4ab9a8.
