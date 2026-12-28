# How far back a revoke reaches
> Summary: Study, not a design: the ways to make what users see independent of compaction when a revoke can take back writes, what each looks like to a user, and the questions left for Tess. No rule keeps all three wishes but at a price already ruled out, or by letting two revoked parties write on.

The rule stays as it is: a write counts if received before the revoke's claimed time (issues/content-rules.md, Larger questions). This study asked for more, that compaction never matter at all. Its model, one register with every schedule of up to eight steps run with and without compactions: `git show 59680c80e1:notes/studies/revoke-reach-model.py`, and the whole text beside it.

## The three wishes
1. A write others already took in can be cancelled later, as if it had never been made;
2. replaced data is dropped;
3. what a user sees does not depend on whether or when a node compacted.

**They collide at one point: a node drops data that was replaced by a write that can still fall.** Bob writes `a`. Mallory replaces it with `m`. Carol's node drops `a`. Then `m` is cancelled. A node that kept everything shows `a`; Carol's shows nothing.

So `a` may go only if `m` stands in every future. **Either every party able to take `m` back has signed that it received it, or the witnesses the rule accepts can write after their own revoke, for good** (proved: those witnesses and the author can produce the same signatures after all of them were revoked, and nobody can tell). The mirror holds too: a node that drops a *refused* write depends on it never becoming valid, and a new grant brings such writes back only where some node still holds them.

| | when replaced data may go | price |
|---|---|---|
| **Hold** | once every node that could still take the replacing write back has signed that it received it | storage waits for absent nodes: ruled out by zero growth |
| **Keep** | never, while anyone could be revoked | storage grows with every rewrite: ruled out |
| **First receipt** | once one other writer has signed that it received it | a write a writer took in never falls, so two revoked parties together can write for ever by backdating |

First receipt would do away with content lists, addenda, snapshots that turn invalid and the own cover, for a receipt per write. It is not taken.

## A valid witness, and fetching back
The remaining kind gives up a part of 3: a revoked party's write stands while the revoke lists it or a writer not revoked took it in before hearing of the revoke; a node drops replaced data only under a valid write it took in itself, and fetches it back when that write falls. It gives in more places than hoped (modelled):
1. **`m` stands only because Carol compacted.** Carol, revoked and not knowing, takes in `m` and compacts; Alice receives the snapshot before hearing of Carol's revoke and vouches for it. As an addendum, Carol's word would have come too late.
2. **`m` falls only because Carol compacted.** Dave revokes Carol, who holds Mallory's honest `m`. As a commit he takes it in and is its witness; inside the revoked Carol's snapshot he gets nothing he may trust.
3. **`a` is gone though a node that had it lives**: it was only at a reader, whom Mallory reached first; or only in a revoked node's snapshot.
4. **Among admins**: Alice revokes Mallory, Carol refuses `m` and drops it, Dave revokes Alice. Her revoke falls, and `m` is valid but gone.

And a write made after the revoke counts if it reaches a standing writer before that writer hears: the claimed time decides nothing.

## Also tried
- **A cancelled write leaves a hole**: it still replaces what it replaced. Then a revoked Mallory can blank anything older than her revoke for ever.
- **A time bound** on how far a revoke reaches: nodes disagree on when a revoke arrived, and one offline longer than that is either ignored or breaks it.
- **A snapshot says when its writer received each write**: fixes a write that reaches a writer who has not heard, not a witness revoked in turn.
- Role writes alone can be judged again for ever, as none is dropped. But content is judged from roles, so no clean split follows.

## Only Tess can answer
1. Is a revoke that two revoked parties together can ignore for ever (First receipt) acceptable?
2. If not, which part of 3 may give? The witness rule gives it in the four places above.
3. May a write made after the revoke count, where it reaches a writer who has not heard? Both rules left need it.

Not studied: merging types, purge and expiry, blind stores, forks.
