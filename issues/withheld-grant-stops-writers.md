# A withheld grant part stops every writer of a thing
> Summary: Whoever holds a role on a thing can sign a role commit there and hand out its header alone: no node can tell what it says, so nobody rotates the thing, or what reads it, for good, also after its author is removed.
> Priority: critical
> Tags: keys, security, engine

A node that holds a role commit without its `roles.0` part cannot tell whom it ended (spec/commits.md §2 Untold). It then makes no rotation and no box on that thing, nor on anything the thing reads (`State::writes_keys`, `Reading::gap`). Any role is enough, plain read included. The removal of the author carries no rotation either, so from then on nothing can be written. A peer that serves an honest commit without the part does the same until another peer brings it.

Reading the part as absent once a pass has ended is no fix. A removed party that is a writer's only peer would serve the header of its own removal with the key made after it. The writer would box it at that key, or carry that key in the history of a new one, and it would read what others wrote since.

## Rule (in the spec; the code still has Untold)
- The header names its ends (spec/commits.md §2, spec/wire.md §4 `Role`): an end is judged from the header and its path, part or no part. An unnamed write never takes a grant down.
- A commit that cannot be judged yet pends as any other, and the key of a pending commit, or of one resting on it, is frozen (spec/keys.md §1): no box at it, carried nowhere. The freeze is needed apart from this fault: a removal shown without the grant of its author's admin pended, and its key was still carried for a held section (`withheld.py`, `nofreeze`).
- A hostile only peer can hide a whole removal, so "as if it had not come" is the floor: the node boxes whom it reads as it judges at keys it makes, and hands on no key made by others after what it cannot judge.
- Model: core/test/tla/keys/withheld.py (a hostile signer, a hostile server showing nothing, the header or all of each commit): `untold` fails Live, `absent` and `nofreeze` fail NoGain, `named` passes.

## What the code must change
- **osis-commit**: `RoleHead` gains `ends: Vec<Actor>` and `closes: bool` (wire order after `beside`), the vectors, and the check of a `roles.0` / `actor.0` part against them (a removal of an unnamed actor, no write of a named one, a close not said: bad input).
- **osis-perm**: the walk takes a role commit's ends from its header and judges them with no part; a write on an unnamed actor's grant that would take it down applies nothing; a lowering whose part is missing leaves its grant unknown, and parts resting on that grant after it are unjudgeable.
- **osis-keys**: `RoleLog::add` reads "ends" from the header, never from a part; `counts` gives three answers (counts, does not, frozen) and a frozen key is left out of current, `missing`, what a header supersedes and what a history may carry; `Ring` reads what an entry carries, and whether a box opens by the keys named, from what it opened, and reports a false word as a missing box or entry.
- **engine**: `State::writes_keys` and `Reading::gap` go; a role commit held without its part applies by its header; pending spreads to the keys resting on it.
