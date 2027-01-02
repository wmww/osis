# Grants without history reach one thing deep
> Summary: Who is let into the thing behind an actor without history reads all earlier content of whatever the actor reads.
> Priority: normal
> Tags: security, spec, perm, keys

Why such grants are as they are: notes/keys.md, Grants without history.

F is the actor of A, N is granted A without history, and F reads D. N gets the seed of F's current key for read, which opens the seals D's keys had to it, and so D's whole history; where D's key derives from F's, it is that very key, and everything under it since F's keys were last replaced. Only F's earlier keys are kept from N, and not even these where they are written again under A's new key (`Behind::earlier`). That is against "one granted without history reads no commit written before" (spec/keys.md, Properties), read as said of what A's actor reads.

Decide first what "without history" should mean through an actor. If it should hold: the grant replaces F's keys for read, their earlier seeds stand only under keys of A of a lower floor, and D seals to the new key only in a rotation that itself starts anew (spec/keys.md §8), which tells outsiders that F let somebody in so. Model it first; the retired NoHistory.tla is a start (`git show c4f50a4a23^:core/test/tla`).

Test: `a_grant_without_history_gives_none_of_the_actors` (osis-engine, attack.rs), an account's new reader and what its actor read before.
