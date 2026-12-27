# Priorities
> Summary: What is next: simplify the keys branch and land it, the order of work after that, what an alpha still needs, the questions waiting on Tess, and what not to build.

**The target** (Tess): an alpha: a core that works, is simple, and has every big design decision made, in roughly its final design. Speed and hardening come after. No scenario stands for it: any scenario is far easier to pass without a sound build of the model.

Reorder as things land and findings come in. Where a failure sits in code that a job here rewrites, do that job rather than patch the old code.

## Now: the keys branch
`ballast-simple-keys`: one read key a thing, actors, and grants that are judged by what they say. Nothing else is built beside it.

1. **Simplify**: an actor's grants are open to whoever knows its tid, and what hid them goes (vision/permissions.md; issues/permissions-unit.md).
2. **Read the rules once more to cut them**: spec/keys.md, spec/commits.md §2 and spec/sync-judgement.md §2, for what the simplification made needless (issues/keys-rules-audit.md).
3. **Land it.** It lands without waiting for Tess once all of this holds on the final code:
   - the gate passes;
   - by hand, two running apps create, share, remove and join again by a link, and the dogfood script passes whole;
   - every promise in notes/promises.md is tested and passes, or is disabled on a named issue;
   - a fresh reviewer has read what changed in serving, opens and stores as an attacker would, and says yes to "would you let this sync your own data?";
   - the engine's tests catch at least what main's do, for planted faults the tests were not written knowing (issues/simple-keys-build.md has the last count).

Runs and reviews from before the simplification do not count. **Stop and bring it to Tess** when a rule needs something vision/ does not say or contradicts, when a promise would have to be weakened, or when a piece to be cut turns out to be needed and keeping it adds a mechanism.

Once landed: delete issues/simple-keys-build.md and the local branches kept for it on the machine that runs it (`never-held`, `never-held-2`, `forks-model`, `joint-properties`, `roster-served-model`).

## After landing, in this order
1. **Vision's words**, in one pass with nothing else in flight: revoke (issues/rename-removal-to-revoke.md), seal (issues/rename-boxed-and-actor-key-to-seal.md), node root (issues/rename-node-thing-to-node-root.md), and grants for roster, the aspect included (vision/permissions.md).
2. **Cleanup** of what the keys branch rewrote (notes/agents/standing-jobs.md).
3. **Which acts of a removed actor stand**, one rule for two critical faults that users meet with nobody hostile. Study and model it, and build nothing yet: Tess is rethinking the privacy of roles, which may change what removal and grants promise.
   - A removal undoes what the removed actor granted on things the remover does not sync (issues/removal-undoes-grants-on-things-not-synced.md).
   - Two admins removing one actor apart make a fork (issues/two-removals-of-one-actor-fork.md).
4. **Post-quantum crypto and 192-bit tids** (issues/post-quantum-crypto.md, issues/crypto-crates-safety.md): early, as it changes every format and size. Crates, then signatures and tids, then the transport.
5. **The rest of who may do what**, one line of work: deputize (issues/deputize.md), then the public as a normal actor (issues/public-as-normal-actor.md), then the walk's open readings (issues/walk-open-readings.md).
6. **Purge and history to vision** (issues/purge-history-expiry.md).
7. **Snapshots that say too much**: one that keeps a removed writer's late write (issues/snapshot-keeps-late-removed-write.md), one that alters another's words (issues/false-copies-loop-covers.md).
8. **Structure**: issues/structural-guards.md, issues/core-structure.md.

## Toward alpha
There may still be design work to do with Tess before an alpha, and what comes of it can reorder everything here.

- **Dogfood for real** (notes/dogfood.md), on current main: nearly every fault so far was found by agents and tests, not by use.
- **Every promise tested** (notes/promises.md).
- **What strangers can add up to**: storage, records, dials (issues/resource-limits.md, issues/dial-candidates.md, issues/stall-rule-reads-one-connection.md).
- **Work in proportion to change**: a node start first (issues/start-cost-grows-with-held.md), then issues/many-things-cost.md and issues/memory-per-commit.md.
- **Two nodes that cannot dial each other** (issues/p2p-own.md).
- **Reads never wait on sync** (issues/ui-thread-waits-on-node.md).
- **Open faults that stand by themselves**: issues/field-rows-too-large.md, issues/waits-skip-kept-units-carrying.md, issues/close-leaves-adminless.md, issues/daemon-pair-join-unanswered.md, issues/diverged-while-held.md, issues/sync-unbuilt.md.

Not before alpha: recovery, waking phones, schema templates, slimmer things (notes/thing-cost.md, Open).

## Waiting on Tess
None blocks the keys branch. Most important first; each issue gives the choice and its cost.
1. **Retained copies**: a removal may let the removed party keep a read-only copy (spec/keys.md §13). Vision does not ask for it. Keep it, or always erase?
2. **What may cost more with what is held** (issues/work-grows-past-change.md): removing someone, changing keys. Allowed, or a goal to build to?
3. **How much others can make a node store** (notes/resource-limits-design.md, Questions for Tess).
4. **Deleted entries leave a trace for good** (issues/zero-growth.md): accept it, or pay for removing it?
5. **When a fork ends for everyone** (issues/fork-ends-when-a-party-is-removed-everywhere.md): the removed party can reopen it as vision has it.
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
- Dropping addenda, or "No gain by a fork".
