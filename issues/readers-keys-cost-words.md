# A reader's new keys make everybody vouch again
> Summary: Where an actor with only read on a thing changes keys, or goes, the thing's own actor replaces its write and read keys together, so all it ever wrote needs words again on every thing. Replacing the read key alone would hide nothing and need none.
> Priority: normal
> Tags: security, performance, keys, perm, spec

G has read on A, whose actor is F. Each time G replaces its keys, a node behind F writes a lower succession, two `seeds.0`, a rotation of A and a vouch or two on each thing F wrote. Measured: 8 commits and 55 KB with two things, 20 commits and 124 KB with eight, each time (engine `attack::a_readers_new_keys_cost_the_others_little`). G can do so as often as it likes. An honest reader's lost node costs the same once.

**Cause**: spec/actors.md §2 Lower gives new write and read keys together, though §8 Due tells for each level by itself.

**Direction**: a succession signed with a write key that gives a new read key alone. The write keys stay, and as no commit is signed at read, nothing is hidden and no word is owed. What F reads still gets new keys before its next write.

**Beside it**: each rival succession that one revoked behind an actor makes costs a node with admin on a thing a vouch for what the actor did there (spec/actors.md §5.4): 200 rivals 3 s, 400 12 s, at a node outside the actor (engine `attack_more::a_flood_of_successions_costs`).
