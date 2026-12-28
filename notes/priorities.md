# Priorities
> Summary: What is next: checking the permissions units, the critical faults of revoke, the order of work after that, what an alpha still needs, the questions waiting on Tess, and what not to build.

**The target** (Tess): an alpha: a core that works, is simple, and has every big design decision made, in roughly its final design. Speed and hardening come after. No scenario stands for it: any scenario is far easier to pass without a sound build of the model.

**Simple before complete** (Tess): what is now worked for is a project that is simple, coherent and easy to understand (notes/agents/coordinator.md, Job mix). A guarantee that takes convoluted rules to keep is questioned before it is built.

Reorder as things land and findings come in. Where a failure sits in code that a job here rewrites, do that job rather than patch the old code.

## Now
Main has the keys design and permissions units: one read key a thing, actors whose grants are open to whoever knows their tid, and grants judged by what they say. Known bugs, critical ones too, do not hold a landing (Tess): they are filed and worked on.

1. **Vouches** in place of addenda (notes/studies/vouching.md; built on the branch `vouch-build`): what a revoked admin or writer did falls, but for what the revoke's list or another's vouch names. One party of a fork ends it for everyone by a leave dated before its own revoke. With it, a new grant brings back no write that a revoke dropped (spec/validity.md §2.5 goes): a revoked writer can date a write as it likes, so none can be told from one made while revoked. Nobody vouches by hand: what fell is granted or written again the ordinary way.
2. **What a sealing commit rests on** (notes/studies/seal-basis.md): a role commit that seals names what its author held of the actors too. It closes the leak of a new key to a revoked party but where things read each other in a loop, which stays as it is, an open issue. The hour's wait for a missing seal goes with it.
3. **Less of everything**: code, tests, spec and notes, area by area, by reading whole and asking what each part is for. In hand: core/crdt's weight, core/sync. Then core/engine, once 1 and 2 have landed; then spec/commits.md, keys.md, permissions.md and validity.md, as was done for the rest of spec/.
4. **Vision's words** in the code, with nothing else in flight (issues/deprecated-terms.md).
5. **Check the whole again** after that: two running apps and the dogfood script by hand; a stranger reads the engine and sync as an attacker would; notes/promises.md line by line.

**Bring it to Tess** when a rule needs something vision/ does not say or contradicts, when a promise would have to be weakened, or when a fix adds a mechanism.

## Then, in this order
1. **Cleanup** of what the keys design rewrote (notes/agents/standing-jobs.md), and its rules read once more to cut them: spec/keys.md, spec/commits.md §2, spec/sync-judgement.md §2 (issues/keys-rules-audit.md).
2. **Post-quantum crypto and 192-bit tids** (issues/post-quantum-crypto.md): early, as it changes every format and size. Crates, then signatures and tids, then the transport.
3. **The rest of who may do what**, one line of work: deputize (issues/deputize.md), then the public as a normal actor (issues/public-as-normal-actor.md), then a list naming a snapshot not held (issues/list-naming-a-snapshot-not-held.md).
4. **Purge and history to vision** (issues/purge-history-expiry.md).
5. **Snapshots that say too much**: one that keeps a revoked writer's late write (issues/snapshot-keeps-late-revoked-write.md), one that alters another's words (issues/false-copies-loop-covers.md).
6. **Structure**: issues/structural-guards.md, issues/core-structure.md.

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
1. **Four simplifications**, each with what is advised: a store gives people the benefit of the doubt while a fork is open (issues/store-serves-by-no-side.md); a thing whose making as an actor falls has no role until one of its admins makes it an actor again (notes/studies/vouching.md); a revoke always erases, no copy retained (spec/keys.md §13); no fire replaces another in core, as vision has it (spec/history.md §7).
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
