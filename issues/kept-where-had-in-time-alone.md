# A node goes on counting what it alone had in time
> Summary: Who had an act or a text in time against the succession it goes by counts it for good, also where it may say nothing for it and nobody else had it. Its reading then differs from everybody's, with no fork shown, and where it adds seals by its reading others replace keys for them without end.
> Priority: normal
> Tags: perm

Tests: `honest_revokes_settle_large`, `honest_revokes_settle_gone`. Smallest story: Ann and Ben are admins behind F, which has admin on T. Ben, as F, revokes Zed from T. Ann, who has not heard of it, lowers Ben to read and replaces F's keys. Ben's revoke reaches her late: it is hidden to her and to all others, rightly. Ben had it in time, so at his node Zed is out for good. Before, the lowering's list told him it fell.

A second, rarer (1 or 2 of 20,000 runs), of a text and an admin: Ann revokes Zed, and Ben, who has not heard, replaces F's keys for another revoke. Zed, who has not heard either, writes as F. Ben has the text in time against his own succession, not against Ann's, which is dated earlier. He goes by his own, and once the two come together goes on counting it. Whoever had Ann's first does not, and nobody may say they had it in time against hers.

35 of 19,758 random runs of honest people end so. In 3 of them nodes never rest: he seals a read key to an actor that has a role by his reading alone, that makes the key due for the others, they replace it, he seals the next.

Direction, a design question: that a node counts what it had in time is there so that a succession hides nothing from who merely reads. It could end, for a node that may not speak for the act, once an admin of T has spoken against the succession, as a hidden act then matters no more for those who never read T (spec/actors.md §5.3). Then an admin that holds a hidden role commit it has nothing to say for has to say that once, by a vouch that names nothing. Not built.
