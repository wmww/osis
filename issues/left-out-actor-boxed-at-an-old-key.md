# A writer boxes an actor left out at a key the removed party opens
> Summary: Where T and M read each other, the rotation that removes A from T leaves M out until M has a new key. A writer of T that holds this rotation and has not heard that T reads M boxes M at M's old key, which A opens: A reads what is written after its removal. The wait for a complete pass only makes it rarer.
> Priority: normal
> Tags: security, keys, engine

## Smallest example
Nodes D (admin of T and M), B (writer of T), A (reader of T). M reads T.
1. D grants T read on M. A hears of it, B does not. M's key m0 is now sealed to T's key t0, which A holds.
2. D removes A from T. The commit makes T's key k and leaves M out, as m0 leads back to t0 (spec/keys.md §6 Left out). D then rotates M to m1 and boxes M at k, in commits of their own.
3. B gets the first of these commits and loses D. It holds the removal, and by what it holds M lacks a box at k and m0 is M's current key, leading back to nothing. It boxes M at k, sealed to m0.
4. A opens m0 by t0, then k, then what D writes under k.

Checked in the engine's key world (core/engine/tests/it/keys.rs) with no pass in flight, the state a node is in once its passes have ended. The ears fail it: "party 1 opens Part(..) of T, made by #3 ..: in the reading of None it does not read it then, nor since". With B not acting, or once B was served all D has of M's permissions unit, A opens nothing.

## Cause
Whoever holds k's record holds the removals on T its writer held (spec/commits.md §2 Basis). Nothing tells it what that writer held of the actors that read T. The key marks closed actors alone, so one left out for leading back looks like one whose box was forgotten.

Today the writer waits for a complete pass, which hears M's permissions unit from any peer that comes back within `PASS_WAIT_MS`. After that the box goes out all the same. So a rule that adds boxes sooner (issues/stranded-after-lost-nodes.md) makes this common, and needs this solved first.

## Direction
Not modelled. A rotation names, for each actor it leaves out, the keys of that actor it found leading back, and nobody seals this key to one of them. A re-seal then waits for a key of the actor made since, whatever the writer has heard, and no wait is needed for safety. Still open under it: a rotation by a writer that lacked M's keys, and so has nothing to name.
