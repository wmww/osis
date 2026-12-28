# Public keys copied into a rival void an honest succession
> Summary: Whoever holds a replaced key of an actor makes honest successions count for nothing, or puts its own keys back in beside them, by giving their public keys again on a line of its own: three ways, by three rules of spec/actors.md §2.
> Priority: critical
> Tags: security, perm

Replayed in osis-perm: `hand::repro_keys_given_again_void_no_succession`. roles-model has the same rules, so the differential does not see it. Successions are judged by keys alone, so every node that holds both is hit, also one that went by the honest one for long. Trust does not help: a succession that counts for nothing is no rival. Below K1 → K2 is "signed with K1, gives K2", and the honest line is K0 → K1 → K2 → K3. Whom K3 left out is back in, as K2 is current again.

1. **A key given for another level.** With K0's write key, a lower succession that gives K2 for read. K2 is then known a round before its own succession counts, as no admin key, so K2 → K3 "is signed with a key that is no key of F of that level".
2. **A way on which the key was had.** With K0's admin key, K0 → {X, read K3}, then X → K2. K2 → K3 now "gives a key that F had before it on the way to it".
3. **A set that comes of another it is signed for.** Rivals K1, and L1 → L2 → L3, joined by {K1, L3} → J. With K1: K1 → X, X → L3 and X → Y. The set with L3 comes of K1's, so J is not counted as replacing K1's; the made-up line alone does, and a node comes to Y beside J.

## Direction
A smallest change of the rules, not built; roles-model has to change with it:
1. A succession waits until each key it is signed with is known **at the level asked**.
2. It replaces each set with such a key **but those on whose way a key that it gives was had**, and counts for nothing only where none is left.
3. A set is left out as one that another comes of only where, for some key it is signed with, **every** set with that key comes of it.

Each asks of one set what is now asked of all together, so what somebody else gives adds sets and takes none away.

## Beside it: what is left of the cost
A key given again on ever longer lines (`Build::late`) costs each succession up to the square of the actor's successions, in small steps: 0.1 s for 150 of them (1 MB) in all, 13 s for 1000. It comes of the exceptions of §2, one per pair of sets, and of their being asked in turn, so that where keys go round in a circle the order of commit IDs decides. A rule that asked them of the keys (key K2 comes of K1 where any succession signed with K1 gives it) would make this linear, but would have to say what holds in a circle, which two rivals that give way to each other at once make honestly.

A thing's admin owes a word against each rival of an actor, for each thing that actor did (spec/actors.md §5.4), so n rivals made by one revoked behind it cost n vouches: 3 s for 200, 12 s for 400.
