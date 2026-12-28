# One below admin goes on reading by a grant or revoke that nobody else counts
> Summary: Who had an act in time against a succession counts it for good, also where it may not speak for it any more and nobody else had it. Its reading of the roles then differs from everybody's, with no fork shown, and where it adds seals by its reading others replace keys for them without end.
> Priority: normal
> Tags: perm

Smallest story (osis-perm `tests/it/honest.rs`): Ann and Ben are admins behind F, which has admin on T. Ben, as F, revokes Zed from T. Ann, who has not heard of it, lowers Ben to read and replaces F's keys. Ben's revoke reaches her late: it is hidden to her and to all others, rightly. Ben had it in time, so at his node Zed is out for good. Before, the lowering's list told him it fell.

35 of 19,758 random runs of honest people end so. In 3 of them nodes never rest: he seals a read key to an actor that has a role by his reading alone, that makes the key due for the others, they replace it, he seals the next.

Direction, a design question: that a node counts what it had in time is there so that a succession hides nothing from who merely reads. It could end, for a node that may not speak for the act, once an admin of T has spoken against the succession, as a hidden act then matters no more for those who never read T (spec/actors.md §5.3). Then an admin that holds a hidden role commit it has nothing to say for has to say that once, by a vouch that names nothing. Not built.
