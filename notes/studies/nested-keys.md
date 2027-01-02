# Keys of actors behind each other: is there a simpler rule?
> Summary: Study, not a design: why seeds sealed to actors make rings, what sealing to people would reveal and cost, which wish could be given up, and four changes to the rules of core/test/actor-model that were tried. No new foundation does better. The four take out three rules, the provisional one on another side's end among them, close the leaks found by it, end the case that never rests, and bound what one act costs.

F is an actor behind which is X, H one behind which is Y. **Run** = in a copy of core/test/actor-model with notes/studies/nested-keys.patch (`V`: which changes; `ONLY=Theirs`: without that rule). **Argued** = not run. The faults: issues/keys-between-nested-actors.md.

## Why there is a question at all
Whoever holds a key of H acts as H, and that is meant: outsiders judge H by its keys alone (notes/studies/actor-keys.md, Principle). So a key is both what opens and what proves a role. Where H has a role on X and F on Y, a leak of one leaks the other, and new keys of one are worth nothing while the old ones of the other still open them. No way to seal takes that away. Two more things make it hard, and each has rules of its own:
- **A node cannot always replace what it sees is open**: it only reads Y, or does not read it.
- **Who is in may be open**, and two sides may share an actor.

## Sealing to people, not to actors
F's seeds go to the people behind H, each by a key of their own. Argued:
- **By name**, X shows everybody on it who is behind H. vision/permissions.md, Privacy, rules that out. And who is on X and not behind H cannot know whom to seal to.
- **By a key made for the thing** and certified by H's keys, as a path key is: no name is shown, only how many nodes there are. But the certificate is made with H's keys, so whoever has these certifies a key of their own. The ring is back, in what is signed.
- **It costs** a seal per node for each change, over a kilobyte each, in place of one per actor. And who is let in on Y is not in X until somebody on X seals to them.

So it moves the ring and does not take it out.

## Giving up a wish
- **New keys go to H at once, due or not** (indirect revocation is best effort). In a ring that never closes: each new key is opened by way of the last. Run: without `Sound`, `two_things_with_roles_on_each_other_come_to_rest` does not rest.
- **No roles in a ring.** Two things whose people are let in on each other are such a ring, and two admins apart can make one that neither sees. Nobody could say which grant falls.
- **Keys move only for what every side agrees on**: who is in is then the same at every node with the same commits, and rest is plain. But whoever was put out makes up an old revoke of the admin who did it, and from then on no later revoke by that admin moves a key. Argued; too dear.
- **Each act moves each actor's keys once, by name**: a succession names the acts it was made for, and only an act that it does not name makes it due. Rest is plain by counting. But who is not behind H may go by a rival of who is out, and seals to it again with each change; that rival is named by then, so nobody mends it. Argued. Whether a key is good has to be asked of what it is open to, not of why it was made.
- **While both sides of a fork behind H have sealed F's keys, H gets no new ones.** This one is worth its price (below).

## The rule, with four changes
**A key is good while nobody opens it who is out, by the node's own reading, directly or through other actors. Whoever finds one that is not replaces it, and with it all that lead to it. New ones are sealed only to good ones.** The rest is when to seal later, and forks:

1. **All at once.** Due is also each key that leads to one that is due, where the node may replace both. Each is replaced at the highest level that is due.
   - Before, for 3, 4 and 5 actors with roles at random, the worst one act cost 7, 13 and 21 successions; now 3, 4 and 5. Run, 100 layouts of each.
   - It makes rest something to argue from: what was replaced leads to nothing due, so only a new act, or a key that somebody else replaces, makes it due again.
2. **Left out until its keys change.** Who is not behind H seals F's keys to it where H was let in since, or where H's keys have changed since. Run: closes case 3 of the issue.
3. **Given by two sides.** A seal to another side's end is due like any. Where the keys on F's line were sealed to an end of H by somebody on another side of a fork of Y, whoever is behind H leaves H out of F's new keys until that fork ends. So each side replaces F's keys once and it ends there.
   - **What goes**: `Theirs`, `Only`, and with them the question of who is in on some side of a fork, which was asked of each actor that a key is sealed to.
   - **What it closes**: all of case 2 of the issue. Run.
   - **The price**: who is in X by H alone gets no new keys of F's while Y is forked and people of both sides write X. Run: in the story of `who_has_no_side_seals_nothing`, somebody is left without a key. Mallory can bring it about by a made-up side only where a writer of X goes by her end of H. That writer's user picks an end, or an admin of X grants to these people by themselves, or Y's fork is ended.

4. **Nobody adds to what another side left out.** Where who made an end of H left F out by a lowering that is in a fork and does not count here, no seal for F is added to it. Run: closes case 1 of the issue.
   - **What goes**: `Pending`. Who is undecided behind H would add just such seals, and that was all it was for (run: `who_has_no_side_seals_nothing` rests without it).
   - **The price**: F has no new keys of H's until the fork ends, or until somebody to whom it is in makes the next.

3 and 4 are one thought: **who is in question between two sides that share an actor's keys gets no new ones until that fork ends.**

### What it was tried on
- The stories of both files: as wanted, but for two in `tests/stories.rs` that state what goes: that leaving out `Theirs` or `Pending` never rests, and that who has no side has a key.
- 923 plays of honest people, some lost (`plays`): 13 had not finished after 150 s each, and **it is not known that these rest**. Those looked at were not going round: several people had each replaced every actor's keys before hearing of the others, and were joining these. All others rest. One leaves somebody without an admin key who is undecided behind another actor, until their user picks (`SEED=610`; change 1 alone does it, today's rules do not).
- 700 plays with two who lie: what stays is made by a liar who is in, is case 5 of the issue, or is a key that nobody left may replace. 4 did not finish.
- The plays say little of forks. With today's rules they find one of the stories of the issue with honest people, and only where given minutes. The stories carry the rest.

### What stays
`Aside`, `Lasts`, `Hands`, `Each`. The story of each of the first three still tells it from its absence (run with changes 1 to 3, and `Theirs` in). They are about one thing's own fork, or about keys that nobody in holds, and not about rings. Nothing was found that covers them together.

## For the spec
- Keep that a seal is to **all current keys together** (spec/actors.md §7). The model lets any one open it. Run with all together: who hears of two rivals at once seals nothing that either opens.
- Say of data keys what is said of seeds: the same writers, the same two sides, the same question. Not modelled.
- Keep the third bullet of Due in spec/actors.md §8, or show that keys are kept back (case 6). With it, rest has to be tried again.
