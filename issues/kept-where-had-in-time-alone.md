# A node goes on counting what it alone had in time
> Summary: Who had an act or a text in time against the succession it goes by counts it for good, also where it may say nothing for it and nobody else had it. Its reading then differs from everybody's, with no fork shown, and where it adds seals by its reading others replace keys for them without end.
> Priority: normal
> Tags: perm

**Rule to finish (from vision/permissions.md, Vouches):** local arrival time only makes a commit eligible to be vouched for (and held temporarily while no witness has spoken against the succession on `T`, without sealing new keys on it)—never permanently valid without a vouch.

**By the rules of issues/simplify-successions.md** an admin's answer ends it: of 37,000 random honest runs one, with a node gone for good, still ends so (`honest_revokes_settle_gone`, counted and not failed). Finish wiring answers in the engine, ensure no node seals keys based on an unvouched in-time commit, and trace that remaining 1/37,000 divergence. Below is how it was before.

Smallest story: Ann and Ben are admins behind F, which has admin on T. Ben, as F, revokes Zed from T. Ann, who has not heard of it, lowers Ben to read and replaces F's keys. Ben's revoke reaches her late: it is hidden to her and to all others, rightly. Ben had it in time, so at his node Zed is out for good.

A second, rarer (1 or 2 of 20,000 runs), of a text and an admin: Ann revokes Zed, and Ben, who has not heard, replaces F's keys for another revoke. Zed, who has not heard either, writes as F. Ben has the text in time against his own succession, not against Ann's, which is dated earlier. He goes by his own, and once the two come together goes on counting it. Whoever had Ann's first does not, and nobody may say they had it in time against hers.

**Reach**: 35 of 19,758 random runs of honest people end so. It takes an act that reached a node before the succession's date, and nobody left who had it so and may speak for it. It gives nobody a role at any other node. In 3 of the runs nodes never rest: he seals a data key to an actor that has a role by his reading alone, that makes the key due for the others, they replace it, he seals the next.

**What a date takes** (spec/actors.md §4.2) mends none of it: here the date is honest and the act came before it. Once an actor is out of a thing, what came after a succession's date and before it may add cases, as more is then had by a node alone.

**What waits differs too** (by reading): a signal's fire by replaced keys, of a thing that keeps no history, is told and dropped where it came before the succession, and waits for a word where it came after. Reads are alike.

## Directions, neither modelled
1. **Rest first, by a writer's rule**: a node adds no seal to an actor whose role hangs on an act that needs a word against a succession, has none, and for which the node may say none. The replacing without end stops, and no reading changes.
2. **The reading itself**: what a node had in time ends to count there, where it may not speak for it, once an admin of T has spoken against the succession, as a hidden act then matters no more for those who never read T (spec/actors.md §5.4). An admin that holds a hidden role commit it has nothing to say for would say that once, by a vouch that names nothing. This gives up part of Had in time stays (spec/actors.md, Properties), and does not reach the second story, where the one who counts it is an admin.
