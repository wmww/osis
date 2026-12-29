# A join a node does not go by leaves a set current there for good
> Summary: Where a succession replaces two sets and a node goes by a rival of it at one, the other set stays current at that node, though it is current on no line. The next honest succession does not end that, commits by the newest keys are hidden there, and whoever seals to the actor replaces keys without end.
> Priority: critical
> Tags: perm, keys, spec

Five honest successions of an actor F, at a node outside F:
1. Ann and Ben replace F's first keys apart: A and B. The node hears of both at once and goes by both.
2. Ben replaces B by B2 (another revoke). The node goes by that.
3. Cat, who has not heard of B2, joins A and B: C. At B the node had B2 first, so it does not pick C there, and by the last rule of spec/actors.md §3.3 (picked at each set it replaces) does not go by C at all.
4. A is still current there: no succession the node goes by replaces it.
5. Whoever has heard all joins B2 and C: D. The node goes by D at B2. C it never came to, so A stays.

What follows:
- **Honest successions settle** (spec/actors.md, Properties) does not hold: the node has A and D as current, and what is signed with D's key is hidden there, as at A it goes by nothing that D came of. `hand::repro_the_next_succession_ends_a_fork_beside_a_join`.
- **Rest** (§8) does not hold: after 3 the node seals a key of another actor to F's current keys as it sees them, A's among them. A is current on no line, so that key is due at once, and so is each one after it. `honest::repro_a_node_rests_beside_a_join_it_does_not_go_by`.

Both hold where a succession is gone by once it is picked at one set. But then whoever holds replaced keys of a line makes its own key current by a join, which is why the rule is there (`names::what_one_gives_takes_nothing_away`). So the rule of §3.3 has to change, and nothing in core/perm alone mends it.

`honest_revokes_settle_loops` with `RUNS=20000` meets it as "a judge does not take one still in": 2 of 19,787 runs. The joins there replace what one that gave way gave.
