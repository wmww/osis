# Where the project and vision/ disagree
> Summary: Each place where spec or code diverges from vision/, or where vision leaves a word undefined, with where the difference comes from. Waiting on Tess's vision edits.
> Priority: normal
> Tags: notes, spec

An entry that needs a decision has its own issue. vision/forks.md is being rewritten, so what the project does about forks (spec/validity.md §5) is compared with nothing now.

**Not built yet, vision is ahead**
- **Path keys** and several authors in one commit (crypto.md, abstract-model.md, Commit): issues/path-keys.md, issues/multi-actor-commits.md. Where the design would differ from vision: notes/studies/path-keys.md, Against vision/crypto.md.
- **Deputize** has three levels, the spec one flag, may-grant (issues/deputize.md).
- **Purge**: issues/purge-history-expiry.md.
- **Removing an owned actor** (abstract-model.md, Owned actor): vision lets an admin do so at any time. Built, an actor ends only as its thing is destroyed or expires (spec/actors.md §9), and the API has no call for it.

**Differences that are meant**
- **Purging everything replaced** (abstract-model.md, Purge): vision says what "has been replaced before the purge". Nodes cannot all date that alike, so the purge also marks the deltas current then: once replaced, they go at once and never enter history.
- **A delta replaced in part** (abstract-model.md, History): vision speaks of whole deltas. One can be half replaced, and its replaced part leaves history on its own (issues/history-of-a-half-replaced-delta.md).
- **What is fixed in a thing** (abstract-model.md, Thing): vision says nothing but its tid. An expiry set when it is made (spec/history.md §11) cannot be changed either. A link's target is fixed today too; whether it should be is open.

**Vouches, if notes/studies/whose-commit.md is built** (waits on Tess: its questions)
- **When a commit arrived** (permissions.md, Vouches): vision has it decide only who may vouch. Taken so for role commits, a revoke is hidden until its vouch comes, and who it revoked is admin meanwhile and can make that last. The design lets what a node had go on counting until the actor has said what it keeps.

**Words**
- Needed and without a word in vision, with the one the project uses:
  - one data key sealed to one actor: a **seal**;
  - lowering or revoking another's grant, as one act with a list of what its writer had received: a **lowering** and its **list**;
  - what an act gives and what it takes away, judged apart, as only takings can fork: a **giving**, a **taking**;
  - an actor that a new seed is not sealed to, as its own keys open by an old one: **left out**;
  - what nodes sync under one name: a **unit**, being a thing's own, the **thing unit**, what a blind store syncs, the **kept unit**, or an actor's keys, the **key unit**.
- *Revoke* and *revocation* are both used for the act. The project says *revoke*.
- Used and not defined: *valid* and *invalid*, *preserved* history (perf.md) against *accessible*, *admin-only data*.
