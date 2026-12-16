# Where the project and vision/ disagree
> Summary: Each place where spec or code diverges from vision/, or where vision contradicts itself or leaves a word undefined, with where the difference comes from. Waiting on Tess's vision edits.
> Priority: normal
> Tags: notes, spec

Tess is rewriting the parts on keys and permissions (issues/keys-permissions-rethink.md). An entry that needs a decision has its own issue.

**Differences**
- **Actor chain** (implementation.md, Terms): the spec calls it a commit's **path**, and its first thing need not be an actor. Ahead of vision, from Tess's actor decision.
- **Dependent and independent thing** (implementation.md, Terms): neither exists. Every role's epochs are derived or random (spec/keys.md §3). Tess adopted it.
- **Stubs** (implementation.md): vision says a weak reference syncs a stub. In the spec a weak one brings nothing. A stub is a thing's role entries, followed where a strong reference's target is not yet readable, up a record chain, and for holders (spec/sync-set.md §2). Agents' decision: a stub carried inside another unit made some things behave differently.
- **Sync unit** (implementation.md): a closure is a unit only for a node that keeps it in a blind store. Readers sync each thing under its own address (spec/sync.md §1). Agents' decision.
- **What a pending actor blocks** (forks.md, Indirect effects): vision blocks access "through it". The spec holds a thing pending however the node reads it (spec/validity.md §5.2). Agents' decision: otherwise a node with a grant of its own acts by one side and boxes the forked holder there.
- **Network-wide resolution** (forks.md): not built, and its model has two gaps (issues/fork-ends-when-a-party-is-removed-everywhere.md).
- **What removing a holder promises** (abstract-model.md, Permissions): vision says nothing on its earlier writes or what it may still read.
- **Node root** (abstract-model.md): the project says **node thing**. And a node also acts through keys it holds (a link's, or an unlinked account's), not only through roles its node thing holds.
- **Purge on replace** (abstract-model.md, History): vision bakes it into commits, as it does expiry. The spec reads it from the settings a node holds (spec/history.md §3), so it holds only at a node holding the purging setting. Agents' design, made before vision said so (issues/content-rules.md, 1).
- **Kinds of history** (abstract-model.md, History): vision offers "a duration after a commit". The spec has that only for fires, and for values offers keep until a time T, which vision does not name (spec/history.md §3, §7). Agents' design.

**Contradictions in vision**
- "Node state converges once they sync the same set of commits" (abstract-model.md, Commit) is not so for nodes on different sides of a fork (forks.md).

**Words**
- *Pending* is a forked thing awaiting a choice. The spec also uses it for a commit that cannot be judged yet.
- Used and not defined: *minted*, *creation record*, *valid* and *invalid*, *preserved* against *accessible* deltas, *admin-only data*.
- Two words for one thing: a commit's *signer* and *author*; a thing *not accessible* and *pending*. The tid is defined twice.
