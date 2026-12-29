# Priorities
> Summary: What is next: what is left of actors with keys, the order of work after that, what an alpha still needs, the questions waiting on Tess, and what not to build.

**The target** (Tess): an alpha: a core that works, is simple, and has every big design decision made, in roughly its final design. Speed and hardening come after. No scenario stands for it: any scenario is far easier to pass without a sound build of the model.

**Simple before complete** (Tess): what is now worked for is a project that is simple, coherent and easy to understand (notes/agents/coordinator.md, Job mix). A guarantee that takes convoluted rules to keep is questioned before it is built.

Reorder as things land and findings come in. Where a failure sits in code that a job here rewrites, do that job rather than patch the old code.

## Now
**Paused**: Tess is changing the design in vision/, and much of the rules of actors will change with it. Until that is written, chase no fault here and build nothing. This branch has opaque actors: what holds, what does not and where the faults come from is in notes/opaque-for-tess.md, the open rules in issues/simplify-successions.md.

When vision/ has changed: read it against spec/actors.md and spec/validity.md, say which of the open faults its changes end, and only then build. A fresh attack on the whole comes before any merge. The switch to deputize waits until this is on main.

**Bring it to Tess** when a rule needs something vision/ does not say or contradicts, when a promise would have to be weakened, or when a fix adds a mechanism.

## Then, in this order
1. **The corners vouches leave** (notes/vouches.md, Known corners).
2. **The rest of who may do what**, one line of work: deputize (issues/deputize.md), then a list naming a snapshot not held (issues/list-naming-a-snapshot-not-held.md).
3. **Purge and history to vision** (issues/purge-history-expiry.md).
4. **Snapshots that say too much**: one that keeps a revoked writer's late write (issues/snapshot-keeps-late-revoked-write.md), one that alters another's words (issues/false-copies-loop-covers.md).
5. **Structure**: issues/structural-guards.md, issues/core-structure.md.

## Toward alpha
There may still be design work to do with Tess before an alpha, and what comes of it can reorder everything here.

- **Dogfood for real** (notes/dogfood.md), on current main: nearly every fault so far was found by agents and tests, not by use.
- **Every promise tested** (notes/promises.md).
- **What strangers can add up to**: storage, records, dials (issues/resource-limits.md, issues/dial-candidates.md, issues/stall-rule-reads-one-connection.md).
- **Work in proportion to change**: a node start first (issues/start-cost-grows-with-held.md), then issues/many-things-cost.md and issues/memory-per-commit.md.
- **Two nodes that cannot dial each other** (issues/p2p-own.md).
- **Reads never wait on sync** (issues/ui-thread-waits-on-node.md).
- **Open faults that stand by themselves**: issues/field-rows-too-large.md, issues/close-leaves-adminless.md, issues/daemon-pair-join-unanswered.md, issues/diverged-while-held.md, issues/sync-unbuilt.md.

Not before alpha: recovery, waking phones, schema templates, slimmer things (notes/thing-cost.md, Open).

## Waiting on Tess
None blocks the work above. Most important first; each issue gives the choice and its cost.
1. **Three simplifications**, each with what is advised: a store gives people the benefit of the doubt while a fork is open (issues/store-serves-by-no-side.md); a revoke always erases, no copy retained (spec/keys.md §13); no fire replaces another in core, as vision has it (spec/history.md §7). And four items of the public API that no app uses: `WeakOsis`, the six cases of `DerivedFrom` as one, `history_holds_targets`, and the filters `in_effect` and `authors` of listing commits.
2. **What may cost more with what is held** (issues/work-grows-past-change.md): revoking someone, changing keys. Allowed, or a goal to build to?
3. **How much others can make a node store** (notes/resource-limits-design.md, Questions for Tess).
4. **Deleted entries leave a trace for good** (issues/zero-growth.md): accept it, or pay for removing it?
5. **When a fork ends for everyone** (issues/fork-ends-when-a-party-is-revoked-everywhere.md): the revoked party can reopen it as vision has it.
6. **A leaving node trusts one reader** to have its last writes (issues/leaving-node-trusts-one-reader.md): promise less?
7. **A link's target** is fixed when the link is made. Should it be changeable?
8. **Vision edits** (issues/vision-inconsistencies.md).

Smaller ones carry the tag `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, or a request and accept exchange for first contact.
- A list on an actor of what it has roles on, or a grant that needs its actor's consent: grants belong to the thing they are on.
- Reachability tied to who admins what.
- A "person" concept: accounts are not people.
- A rank among admins, or any authority above them.
- Forks: a store keeping one side; a peer or a rotation stating its side to a store; a node following another's choice of side; a grant waiting whole on the other side.
- Dropping "No gain by a fork".

## Parked
Bundles in /home/ai, each restored by `git fetch FILE 'refs/heads/*:refs/heads/old/*'`: osis-old-branches, osis-old-study-branches, and osis-old-branches-2, which has `exact-sides` (sides of a fork asked one by one, with a bound).
