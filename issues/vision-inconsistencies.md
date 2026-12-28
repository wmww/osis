# Where the project and vision/ disagree
> Summary: Each place where spec or code diverges from vision/, or where vision contradicts itself or leaves a word undefined, with where the difference comes from. Waiting on Tess's vision edits.
> Priority: normal
> Tags: notes, spec

An entry that needs a decision has its own issue.

**Differences**
- **Network-wide resolution** (forks.md): an end by an outside admin may open again (issues/fork-ends-when-a-party-is-revoked-everywhere.md). A party revoked "by themselves" ends a fork by a leave dated before its own revoke, not by an ordinary one: who left long after a revoke nobody contested would so bring back whom they revoked.
- **How a node acts** (abstract-model.md, Permissions): a node also acts as the actor of a link it redeems, not only by the roles its node root has.
- **Deputize** (abstract-model.md): vision has three levels, the spec one flag, may-grant (issues/deputize.md).
- **History, purge and expiry**: vision is ahead of spec and code (issues/purge-history-expiry.md).
- **Purging everything replaced** (abstract-model.md, Purge): vision says what "has been replaced before the purge". Nodes cannot all date that alike, so the purge also marks the deltas current then: once replaced, they go at once and never enter history.
- **A delta replaced in part** (abstract-model.md, History): vision speaks of whole deltas. One can be half replaced, and its replaced part leaves history on its own (issues/history-of-a-half-replaced-delta.md).

- **What is fixed in a thing** (abstract-model.md, Thing): vision says nothing but its tid. An expiry set when it is made (spec/history.md §11) cannot be changed either, and stays so: vision is to say it. A link's target is fixed today too; whether it should be is open. What actors with keys change: issues/vision-and-opaque-actors.md.

**Contradictions in vision**
- "Node state converges once they sync the same set of commits" (abstract-model.md, Commit) is not so for nodes on different sides of a fork (forks.md).

**Words**
- Needed and without a word in vision, with the one the project uses:
  - one read key sealed to one actor: a **seal**;
  - lowering or revoking another's grant, as one act with a list of what its writer had received: a **lowering** and its **list**;
  - what an act gives and what it takes away, judged apart, as only takings can fork: a **giving**, a **taking**;
  - an actor that a new seed is not sealed to, as its own keys open by an old one: **left out**;
  - what nodes sync under one name: a **unit**, being a thing's own, the **thing unit**, what a blind store syncs, the **kept unit**, or an actor's keys, the **key unit**.
- *Revoke* and *revocation* are both used for the act. The project says *revoke*.
- *Pending* is a forked thing awaiting a choice. The spec also uses it for a commit that cannot be judged yet.
- Used and not defined: *minted*, *creation record*, *valid* and *invalid*, *preserved* against *accessible* deltas, *admin-only data*.
- Two words for one thing: a thing *not accessible* and *pending*.
