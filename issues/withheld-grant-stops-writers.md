# A withheld grant part stops every writer of a thing
> Summary: Whoever holds a role on a thing can sign a role commit there and hand out its header alone: no node can tell what it says, so nobody rotates the thing, or what reads it, for good, also after its author is removed.
> Priority: critical
> Tags: keys, security, engine

A node that holds a role commit without its `roles.0` part cannot tell whom it ended (spec/commits.md §2 Untold). It then makes no rotation and no box on that thing, nor on anything the thing reads (`State::writes_keys`, `Reading::gap`). Any role is enough, plain read included. The removal of the author carries no rotation either, so from then on nothing can be written. A peer that serves an honest commit without the part does the same until another peer brings it.

Reading the part as absent once a pass has ended is no fix. A removed party that is a writer's only peer would serve the header of its own removal with the key made after it. The writer would box it at that key, or carry that key in the history of a new one, and it would read what others wrote since.

Direction: let the writer rotate, and keep from the new key what the unknown part may forbid. While a held end cannot be told, add no box at, and carry in no history, a key whose commit reaches it. A fresh key then gives a party that may be gone only what this writer writes, as if it had not heard. The withheld keys join the history once the part arrives. It needs `RoleLog::newest` and `counts` to give a basis with an untold commit in it.
