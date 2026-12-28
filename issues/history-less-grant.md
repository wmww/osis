# Grants without history reach one thing deep
> Summary: An actor granted M without history still reads all earlier content of every thing with a sealed key M reads, and none of a derived one until somebody freezes it.
> Priority: normal
> Tags: security, spec, perm, keys

Why such grants are as they are: notes/history-less-grant.md.

N is granted Org without history, and Org reads D. Where D is sealed, N opens its seals by Org's current key, and D's history gives N all of D's past. Where D's key derives from Org's, N reads its present only, until anyone outside Org is granted D. So what N reads depends on how D's keys are kept, against "Same thing, other cost" (spec/permissions.md, Properties).

Decide first what "without history" should mean through an actor. If it should hold: a mark on Org's new key that it follows such a grant, and D sealing to that key only in a rotation that itself starts anew (spec/keys.md §8). Model it first; the retired NoHistory.tla is a start (`git show c4f50a4a23^:core/test/tla`).

Test: `a_grant_without_history_gives_none_of_the_actors` (osis-engine, attack.rs), an account's new reader and what its actor read before.
