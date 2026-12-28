# Public keys copied into a rival void an honest succession
> Summary: Whoever holds a replaced key of an actor makes honest successions count for nothing, or puts its own keys back in beside them, by giving their public keys again on a line of its own: four ways, by four rules of spec/actors.md §2.
> Priority: critical
> Tags: security, perm

Replayed in osis-perm: `hand::repro_keys_given_again_void_no_succession`. roles-model has the same rules, so the differential does not see it. Successions are judged by keys alone, so every node that holds both is hit, also one that went by the honest one for long. Trust does not help: a succession that counts for nothing is no rival. Below K1 → K2 is "signed with K1, gives K2", and the honest line is K0 → K1 → K2 → K3. Whom K3 left out is back in, as K2 is current again.

1. **A key given for another level.** With K0's write key, a lower succession that gives K2 for read. K2 is then known a round before its own succession counts, as no admin key, so K2 → K3 "is signed with a key that is no key of F of that level".
2. **A way on which the key was had.** With K0's admin key, K0 → {X, read K3}, then X → K2. K2 → K3 now "gives a key that F had before it on the way to it".
3. **A set that comes of another it is signed for.** Rivals K1, and L1 → L2 → L3, joined by {K1, L3} → J. With K1: K1 → X, X → L3 and X → Y. The set with L3 comes of K1's, so J is not counted as replacing K1's; the made-up line alone does, and a node comes to Y beside J.

4. **A circle.** Of a line K0 → J → K → L → Z, whoever holds K0 and L, both replaced, makes K0 → K, K0 → N, L → N and N → J. The set with K now comes of what L gave, so K → L is not counted as replacing it, and K is current again. That needs the commit ID of N → J below that of K → L, which whoever makes it gets by trying a few.

## Direction
The principle: what somebody gives adds sets and takes none away. A succession that counts goes on counting whatever other successions come. Not built; roles-model has to change with it. A small model (random stories of up to 6 honest successions and 6 made up) says what the rules need for it:
1. A succession waits until each key it is signed with is known **at the level asked**.
2. "Had on the way" is asked of **every** way. A set is reached without key G where it does not hold G and, for each key its succession is signed with, some set with that key is reached without G. A succession counts where, for each key it is signed with, some such set is reached without the keys it gives, and it replaces every set that is. Asked set by set, a copy above an honest set still voids what comes after: 27 of 60,000 stories, against none.
3. A set is left out as one another comes of only where **every way** to some other key the succession is signed with goes through it, or for a lower one, through whole successions that replace each it came of.
4. **Circles**: an edge that closes a circle is not left out. The sets of a circle are current together, until something outside it replaces one of them. With that Z stays current in the case above; with today's exception K is back though 1 to 3 hold. Two rivals that give way to each other are no circle by 2, and both stay current until the next succession takes both. While L is current still, who holds it can make K and J current beside it, as it could give any keys.
5. A lower set stands while one of the whole sets it came of does.

**Left open by these**: 3 of 60,000 stories. Whoever holds a key of a lower set that a whole succession took without naming it goes on from there: the node still goes by that lower line, and by a copy of its own key made there it comes to a rival it had not picked. A node would have to stop going by the lower successions of a set that a whole one it goes by replaces, but those named.

## Beside it: what is left of the cost
A key given again on ever longer lines (`Build::late`) costs each succession up to the square of the actor's successions, in small steps: 0.1 s for 150 of them (1 MB) in all, 13 s for 1000. It comes of the exceptions of §2, one per pair of sets, and of their being asked in turn, so that where keys go round in a circle the order of commit IDs decides. A rule that asked them of the keys (key K2 comes of K1 where any succession signed with K1 gives it) would make this linear, but would have to say what holds in a circle, which two rivals that give way to each other at once make honestly.

A thing's admin owes a word against each rival of an actor, for each thing that actor did (spec/actors.md §5.4), so n rivals made by one revoked behind it cost n vouches: 3 s for 200, 12 s for 400.
