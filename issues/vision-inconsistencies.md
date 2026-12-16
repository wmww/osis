# Where the project and vision/ disagree
> Summary: Each place where spec or code diverges from vision/, or where vision contradicts itself or leaves a word undefined, with where the difference comes from. Waiting on Tess's vision edits.
> Priority: normal
> Tags: notes, spec

Tess is rewriting the parts on keys and permissions (issues/keys-permissions-rethink.md). An entry that needs a decision has its own issue.

**Differences**
- **What a pending actor blocks** (forks.md, Indirect effects): vision blocks access "through it". The spec holds a thing pending however the node reads it (spec/validity.md §5.2). Agents' decision: otherwise a node with a grant of its own acts by one side and boxes the forked holder there.
- **Network-wide resolution** (forks.md): not built, and its model has two gaps (issues/fork-ends-when-a-party-is-removed-everywhere.md).
- **What removing a holder promises** (abstract-model.md, Permissions): vision says nothing on its earlier writes or what it may still read.
- **Node root** (abstract-model.md): the project says **node thing**. And a node also acts through keys it holds (a link's, or an unlinked account's), not only through roles its node thing holds.
- **History, purge and expiry**: vision is ahead of spec and code (issues/purge-history-expiry.md).
- **Purging everything replaced** (abstract-model.md, Purge): vision says what "has been replaced before the purge". Nodes cannot all date that alike, so the purge also marks the deltas current then: once replaced, they go at once and never enter history.
- **A delta replaced in part** (abstract-model.md, History): vision speaks of whole deltas. One can be half replaced, and its replaced part leaves history on its own (issues/history-of-a-half-replaced-delta.md).

- **What is fixed in a thing** (abstract-model.md, Thing): vision says nothing but its tid. The creation record also fixes an expiry that destroys the thing and a link's target (spec/data-model.md §1, spec/history.md §11); neither can be changed later. The mint admin it names is no such thing: its grant can be taken away.

**Contradictions in vision**
- "Node state converges once they sync the same set of commits" (abstract-model.md, Commit) is not so for nodes on different sides of a fork (forks.md).

**Words**
- *Pending* is a forked thing awaiting a choice. The spec also uses it for a commit that cannot be judged yet.
- Used and not defined: *minted*, *creation record*, *valid* and *invalid*, *preserved* against *accessible* deltas, *admin-only data*.
- Two words for one thing: a commit's *signer* and *author*; a thing *not accessible* and *pending*. The tid is defined twice.
