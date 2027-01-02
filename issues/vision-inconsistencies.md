# Where the project and vision/ disagree
> Summary: Each place where spec or code is otherwise than vision/ says, or where vision uses a word it does not define or lacks one, with where the difference comes from. Waiting on Tess's vision edits.
> Priority: normal
> Tags: notes, spec

An entry that needs a decision has its own issue. vision/forks.md says itself that it is being rewritten, so what the project does about forks is compared with nothing. What the rebuild of actors asks of vision on vouches, answers and grants: issues/design-pass.md, Updates needed in `vision/`.

**Vision is ahead, not built**
- **Path keys** (crypto.md) and **several authors in one commit** (abstract-model.md, Commit): issues/design-pass.md. Where the design would differ from vision: notes/studies/path-keys.md, Against vision/crypto.md.
- **Deputize** has three levels, the spec one flag, may-grant: issues/design-pass.md.
- **Purge**: issues/purge-history-expiry.md.
- **Removing an owned actor** (abstract-model.md, Owned actor): an admin may do so at any time. Built, an actor ends only as its thing is destroyed or expires (spec/actors.md §9), and the API has no call for it.
- **Any actor's keys for whoever has its ID** (permissions.md, Privacy): a node that deals with the actor does not say so to one who shares nothing with it. issues/api-and-the-model.md, 5.

**Differences that are meant**
- **Purging everything replaced** (abstract-model.md, Purge): vision says what "has been replaced before the purge". Nodes cannot all date that alike, so the purge also marks the deltas current then: once replaced, they go at once and never enter history.
- **A delta replaced in part** (abstract-model.md, History): vision speaks of whole deltas. One can be half replaced, and its replaced part leaves history on its own (issues/history-of-a-half-replaced-delta.md).
- **What is fixed in a thing** (abstract-model.md, Thing): vision says nothing but its tid. An expiry set when it is made (spec/history.md §11) cannot be changed either.

**Words**
- **A role on an actor**: vision has nodes hold roles on actors. The project says who has a role on the thing behind an actor, and so may act as it. To everybody else an actor shows its keys and nothing that reads as a role.
- Needed and without a word in vision, with the one the project uses:
  - one data key sealed to one actor: a **seal**;
  - lowering or revoking another's grant, as one act with a list of what its writer had received: a **lowering** and its **list**;
  - what an act gives and what it takes away, judged apart, as only takings can fork: a **giving**, a **taking**;
  - an actor that a new seed is not sealed to, as its own keys open by an old one: **left out**;
  - what nodes sync under one name: a **unit**, being a thing's own, the **thing unit**, what a blind store syncs, the **kept unit**, or an actor's keys, the **key unit**.
- *Revoke* and *revocation* are both used for the act. The project says *revoke*.
- Used and not defined: *valid* and *invalid*, *preserved* history (perf.md) against *accessible*, *admin-only data*.
