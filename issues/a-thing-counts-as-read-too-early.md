# A thing counts as read before a node had its grants
> Summary: osis-perm counts a thing as read at the end of the first batch in which its record is held and nothing makes it pending, whether or not the node has a role there. Whoever gives somebody new the record in one message and the grants in a later one makes them skip the question a hidden role commit asks: they read the thing without those grants, and are asked nothing.
> Priority: normal
> Tags: security, perm, engine

**The story.** Ann lets in F, and F, by keys replaced since, lets in Ben, which nobody has vouched for. Nell is new to T. Given all at once, T is pending for her, and she is asked. Given T's record first and the rest in the next batch, T is not pending, though the same grant matters.

**The cause is code against a clear rule.** A thing **has been read** by a node that had read or above there by its own reading at the end of a batch (spec/actors.md §5.4). `Perm::end_batch` counts everything whose record is held and that is not pending. The mend is small but no single line: osis-perm is not told which actors the node has, so the engine has to say on which things it reads.

**The engine does end batches so** (checked): a node with a strong to T that takes T's first commit, which has the record, as a delivery of its own counts T as read, before any grant. A delivery is one message (`driver::handle`), so whoever serves Nell T, revoked or not, can split it so at will.

It waits with the rules on hidden role commits (issues/design-pass.md, 1), which may take the question away.
