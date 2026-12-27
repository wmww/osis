# Grants without history reach one thing deep
> Summary: A grant from now on works on the thing itself. An actor granted M without history still reads all earlier content of every thing with a sealed key M reads, and none of a derived one until somebody freezes it.
> Priority: normal
> Tags: security, spec, perm, keys

Why grants without history are as they are: notes/history-less-grant.md.

N is granted Team without history, and Team reads document D. Where D is sealed, its sealed keys are sealed to Team's current key, which N opens, so D's history gives N all of D's past. Where D's key derives from Team's, N reads D's present only, until anyone outside Team is granted D: that freezes D's key, and N then reads the past. So what N reads depends on how D's keys are kept, against "Same thing, other cost" (spec/permissions.md, Properties).

To decide first: what "without history" should mean through an actor. If it should hold, the direction is a mark on Team's new key that it follows such a grant, and D sealing to that key only in a rotation that itself starts anew (spec/keys.md §8). Model it first; the retired NoHistory.tla is a start (`git show c4f50a4a23^:core/test/tla`).
