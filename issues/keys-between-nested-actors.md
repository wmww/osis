# What the rules on an actor's keys leave
> Summary: What the rules on keys in core/test/actor-model leave, which were written anew after an attack: honest people who all write at the same moment can still replace keys for ever, not traced; who is not behind an actor goes by whichever of its rival keys they heard of first; made-up rivals cost a join each, without bound; who is told falsely that an actor's keys were bad waits; and who is in question between two sides that share an actor's keys gets none until the fork ends, which is provisional until Tess has seen it.
> Priority: critical
> Tags: keys, perm, security, tess-call

F is an actor behind which is X, H one behind which is Y, and H has a role on X. The rules: core/test/actor-model/README.md, The keys of an actor. Stories: its `tests/attack_keys.rs`. Why no other foundation does better: notes/studies/nested-keys.md.

## 1. Who is in question gets no new keys (provisional)
Ann and Olga, admins of X and of Y, put each other out of Y, neither having heard. X is not forked and F has one set of keys. Were each side to seal these to its own end of H and replace what the other sealed, it would never end. So H gets none of F's new keys until Y's fork ends. The same where the role itself is in question: F leaves Y, and F's keys change before everybody has heard of that.
- **The price**: who is in X by H alone is shut out of what is new there meanwhile, and so may an admin of Y be whom one side puts out, where somebody on that side replaces the keys. Somebody hostile can bring it about by a made-up revoke that one honest writer hears before the true one.
- **The other way**: they read on. Then whoever was an admin of Y reads X for as long as they keep a made-up fork alive, and so may somebody who is out on every side.
- **Ended** by whatever ends the fork. An admin of X can let those people in by themselves at any time.

**For Tess**: is the first the right one? And for a thing's data key, where rest does not need it: leave F out of what is written while it is in question, or have the key replaced at each turn of the two sides?

## 2. Who is not behind H may go by whoever was first
Ben is the only admin of X, and let H in before its keys changed. Mallory, put out of Y by everybody, makes a rival of H's keys from the old ones, or made it before she was put out. Ben hears hers first. Mallory opens all F's later keys, and Olga, who is in, none. A peer that picks what Ben sees can bring it about. Ben's node shows a fork of H's keys, and only his user ends it. Where both come at once, neither opens anything until he picks. Run: `who_is_not_behind_an_actor_seals_to_whoever_was_first_and_to_rivals_together`.

Ben cannot tell: notes/impossible.md, Keys that have been replaced. Where H was let in after its keys changed, no rival from older ones gets a seed, as a grant is to keys (rule 6). Where somebody behind both H and F writes X, they set it right unasked; and an admin of X who can tell ends it for good by letting H in anew.

## 3. Made-up rivals are free to make
Who is out can make rivals of F's keys from the old ones without end. Each costs those behind F one join, and changes no keys (`a_made_up_rival_changes_no_keys`). Nothing bounds how many: issues/resource-limits.md.

## 4. Said falsely that an actor's keys were not good
An admin of X who is in can leave H out of F's new keys and say that H's were not good. Who is in by H alone waits, as they would for an honest one. Nobody who is in by their own key does. Whoever holds F's keys and is behind H too sets it right unasked. Where nobody is, it ends when H changes its keys or she is put out. It is not shown. **Direction**: who is behind H can see that the keys were good, and can be told.

## 5. Who writes at the same moment can still replace keys for ever
Everybody honest, three things whose actors have roles on each other, and all write at once after each exchange: the same people make the same 15 successions of four actors again in every exchange, each of all the ends of the one before. `tests/attack_keys.rs`, `play`, `TOGETHER=1 SEED=167`, 1 of 300 such plays; minutes long, as each exchange costs more. Not traced. Whoever writes one after another rests in all plays run. It is against Why it comes to rest in core/test/actor-model/README.md, so some step of that argument, or what the model makes of it, is wrong.
