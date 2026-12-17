# A guessed path shows whether its grant exists
> Summary: A writer of T, once removed from X, learns whether X holds a role on M, and shows it to T's holders, by stating a path [X, M] in a role commit of T that its next rotation names: whoever holds M serves the grant as evidence of it, though the path gave nothing at its first hop.
> Priority: normal
> Tags: security, sync, perm

X (Bob's account) is in the team M, and M is on T. Mallory writes T by a grant of her own and was in X once. X's grant on M came later and was never used. Mallory signs a statement on T along [X, M] and a rotation of T naming it. The statement gives nothing by itself, but gives as what the rotation names, so T's units carry its evidence: every grant its path states (spec/sync-judgement.md §2 Evidence), X's on M among them. She and all who read T then hold it. With no such grant the statement and the rotation pend for good: either way she knows.

Seen in an engine world: node 4, T's reader alone, reads `Write` for X on M, and so does the removed node 1. A content body so stated shows nothing: an invalid body goes and nothing names it. The guesser needs a grant write once made to it on X, or the path pends at its first hop; a path from a thing of its own pends at the first hop it has no grant on.

**Direction**: a path is judged and shown no further than its first grant that gives nothing at the commit's place. A part is unjudgeable for want of a grant only where each before it on the path gives a role there, and its evidence ends with the first that gives none. What must hold: when a write on that first grant comes or falls later, the part is judged again and waits for the rest (spec/commits.md §4 Unjudgeable, spec/validity.md §3). In the code: `State::rests_on` (closure/evidence.rs) and `Reach` (apply/validity.rs). Any new kind of evidence, such as a key's boxes, needs the same: shown only for what whoever signed it could make.
