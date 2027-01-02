# osis-perm: a kept reading goes astray, and one still in is locked out
> Summary: Two faults that large runs of today's osis-perm show, for the model of its rebuild to face: a perm that took commits in one by one can read a grant otherwise than one given the same commits at once, and with things that have roles on each other, one still in can end up with no key.
> Priority: normal
> Tags: perm, keys

Not traced, and not to be mended here: this perm goes (issues/design-pass.md). What each says of the rules is for `core/test/actor-model`. Delete this with the old perm, once the model has met both.

## 1. Kept as commits come and go, it reads otherwise
**Seen** in 3 of 17,575 stories of `honest::what_is_made_up_moves_nothing_large`, by a check that is not on main, where the test passes. It is on the local branch `idle-memory-trial`. In a clean task worktree:
```
tools/bin-at idle-memory-trial OUT -p osis-perm
RUNS=20000 tools/heavy OUT --ignored --nocapture what_is_made_up_moves_nothing_large
```
The worlds are the same at each run (seed 5). It fails, with the shortest story under `== trial: P` and, above, what a perm given all again reads (`WHY`).
- **Asserted**: a perm given the role commits of one thing and of what is behind it reads each act on that thing as the node's own perm does.
- **Read otherwise**: the first grant on a thing, given by an actor whose keys were replaced since. The node's perm says `Falls`. The one given the commits afresh says `Stands`, and has two hidden commits fewer.
- **Which is astray** (run): the node's perm, with its commits taken out and given again, says `Stands` too. Trust and the successions gone by are the same in all. So the kept one is not a function of what is held, and a restart would change what the node reads. Which of the two the spec gives was not checked.

**The rule concerned**, as far as can be told: whose a commit by a replaced key is, by words and answers (spec/actors.md §4, §5.3), and what is judged again as these come (notes/perm.md, Keeping a reading).
**For the model**: two nodes with the same commits, times of receipt and sides read alike, whatever the order. `live.rs` holds perm to that in random worlds and did not meet this in 30,000.

## 2. One still in is locked out
**Seen** on main: `RUNS=20000 tools/heavy cargo test -p osis-perm --test it -- --ignored honest::honest_revokes_settle_loops` (seed 3) fails, in 2 of 19,764 stories. At `RUNS=700` it passes.
- **Asserted**: after all have synced, whoever has a role on a thing with an actor can sign as that actor at that level. Said: "one still in is locked out at Read", and "at Write".
- **Read otherwise**: such a node holds no current key of the actor for that level.

**The story it prints**: P0, P1 and P2 are people; X and Y are things with an actor each. P2 and P0 are admins of X, and Y's actor writes it. P1 and X's actor are admins of Y. Acting as X's actor, P2 revokes P1 on Y and replaces the keys. P0, who has not heard of that, revokes X's actor on Y.
**The rule concerned**, as far as can be told: who gets the seals of a new key where two things have roles on each other and revokes cross (spec/actors.md §7, §8), the case of nested actors in the design pass, Steps, 1. Guess: P0's revoke does not name P2's, so that falls and P1 is in again, while P2 sealed the new keys to nobody and is out.
