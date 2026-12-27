# Where the project and vision/ disagree
> Summary: Each place where spec or code diverges from vision/, or where vision contradicts itself or leaves a word undefined, with where the difference comes from. Waiting on Tess's vision edits.
> Priority: normal
> Tags: notes, spec

An entry that needs a decision has its own issue.

**Differences**
- **What a pending actor blocks** (forks.md, Indirect effects): vision blocks access "through it". The spec holds a thing pending however the node reads it (spec/validity.md §5.2). Agents' decision: otherwise a node with a grant of its own acts by one side and seals the forked actor there.
- **Either of a pair may settle their fork for everyone** (forks.md, Harm scope): not so at nodes that hold no side. To be brought in line, if a withdrawal of one's own revoke holds: issues/one-of-a-pair-concedes.md. vision's example, a party revoked "by themselves", cannot be an ordinary leave: one who left long after a revoke nobody contested would so bring back whom they revoked.
- **Network-wide resolution** (forks.md): not built, and its model has two gaps (issues/fork-ends-when-a-party-is-revoked-everywhere.md).
- **A link's thing names its target** (permissions.md, Permissions unit): vision says the unit carries nothing on what the actor has roles on. A link's thing K is an actor, its creation record names the target (spec/links.md §1), and the unit holds the record. So whoever knows K's tid learns the target's. The field could be sealed for K's readers instead: only a joiner's leave reads it.
- **What another writer's word saves** (permissions.md, Revocation): vision says writes the remaining writers had synced by the revoke stay valid. In the spec that holds for content alone, not for grants and revokes. The spec looks wrong here: issues/revoke-undoes-grants-on-things-not-synced.md.
- **Every key has a public half** (crypto.md, Sealing keys): vision gives one only to thing actors' keys. The spec gives one to every thing's key (spec/keys.md §1 `kem`), so a writer that has not heard a thing became an actor can still seal to its next key.
- **How a node acts** (abstract-model.md, Permissions): a node also acts through keys it holds (a link's, or an unlinked account's), not only through roles its node root has.
- **Deputize** (abstract-model.md): vision has three levels, the spec one flag, may-grant (issues/deputize.md).
- **History, purge and expiry**: vision is ahead of spec and code (issues/purge-history-expiry.md).
- **Purging everything replaced** (abstract-model.md, Purge): vision says what "has been replaced before the purge". Nodes cannot all date that alike, so the purge also marks the deltas current then: once replaced, they go at once and never enter history.
- **A delta replaced in part** (abstract-model.md, History): vision speaks of whole deltas. One can be half replaced, and its replaced part leaves history on its own (issues/history-of-a-half-replaced-delta.md).

- **What is fixed in a thing** (abstract-model.md, Thing): vision says nothing but its tid. An expiry set when it is made (spec/history.md §11) cannot be changed either, and stays so: vision is to say it. A link's target is fixed today too; whether it should be is open.

**Contradictions in vision**
- "Node state converges once they sync the same set of commits" (abstract-model.md, Commit) is not so for nodes on different sides of a fork (forks.md).

**Words**
- Needed and without a word in vision, with the one the project uses:
  - one read key sealed to one actor: a **seal**;
  - lowering or revoking another's grant, as one act with a list of what its writer had received: a **lowering** and its **list**;
  - what an act gives and what it takes away, judged apart, as only takings can fork: a **giving**, a **taking**;
  - an actor that a new key is not sealed to, as its own keys open by an old one: **left out**;
  - a thing's mint admin, that one's mint admin and so on: the **record chain**;
  - the units beside the permissions unit: a thing's own, the **thing unit**, and what a blind store syncs, the **kept unit**.
- *Revoke* and *revocation* are both used for the act. The project says *revoke*.
- *Pending* is a forked thing awaiting a choice. The spec also uses it for a commit that cannot be judged yet.
- Used and not defined: *minted*, *creation record*, *valid* and *invalid*, *preserved* against *accessible* deltas, *admin-only data*.
- Two words for one thing: a thing *not accessible* and *pending*.
