# Priorities
> Summary: What is next: checking the permissions units, the critical faults of removal, the order of work after that, what an alpha still needs, the questions waiting on Tess, and what not to build.

**The target** (Tess): an alpha: a core that works, is simple, and has every big design decision made, in roughly its final design. Speed and hardening come after. No scenario stands for it: any scenario is far easier to pass without a sound build of the model.

**Simple before complete** (Tess): what is now worked for is a project that is simple, coherent and easy to understand (notes/agents/coordinator.md, Job mix). A guarantee that takes convoluted rules to keep is questioned before it is built.

Reorder as things land and findings come in. Where a failure sits in code that a job here rewrites, do that job rather than patch the old code.

## Now
Main has the keys design and permissions units: one read key a thing, actors whose grants are open to whoever knows their tid, and grants judged by what they say. Known bugs, critical ones too, do not hold a landing (Tess): they are filed and worked on.

1. **Check the whole**:
   - by hand, two running apps create, share, remove and join again by a link, and the dogfood script passes whole;
   - a fresh reviewer reads serving, opens and stores as an attacker would: "would you let this sync your own data?";
   - every promise in notes/promises.md is tested and passes, or is disabled on a named issue;
   - planted faults, against issues/untested-rules.md's last count.
2. **Faults of keys and grants**:
   - in an open fork a store serves some who have a role on no side (issues/store-serves-by-no-side.md): waits on Tess, whether the plain weaker promise will do;
   - two things that read each other: a removed party can be handed a new key (issues/left-out-actor-boxed-at-an-old-key.md). Look underneath first: what such rings cost all of spec/keys.md. issues/stranded-after-lost-nodes.md waits on it;
3. **Admins vouch for a removed admin's acts** (notes/studies/removed-acts.md), as writers do for a removed writer's content: unasked, by a role commit, for the grants and removals they had before. Admins alone, as a writer and a removed admin could else let anyone in. What no other admin had falls, and can be restored by hand. First modelled on the judgement as it is now (spec/validity.md §1, §5), with may-grant and timed grants, and attacked; then built. With it, an admin is shown which acts of a removed one still count, on the things concerned too, as a hostile admin's grants stay in by a vouch. It settles:
   - a removal undoes what the removed actor granted on things the remover does not sync, or its making of an actor (issues/removal-undoes-grants-on-things-not-synced.md);
   - of two admins removing one actor apart, the later one's list alone keeps what the earlier's named;
   - a grant kept back and named by a friend counts (issues/a-grant-kept-back-and-named-counts.md).

   Modelled with it: one party of a fork settling it for everyone by withdrawing its own removal (issues/one-of-a-pair-concedes.md), as vision/forks.md has it.
4. **Expiring grants go** (issues/drop-expiring-grants.md), once what now changes the judging of roles has landed, and before vouching is built.
5. **Vision's words**, in one pass with nothing else in flight: revoke (issues/rename-removal-to-revoke.md), seal (issues/rename-boxed-and-actor-key-to-seal.md), node root (issues/rename-node-thing-to-node-root.md), and grants for roster, the aspect included (vision/permissions.md).

**Bring it to Tess** when a rule needs something vision/ does not say or contradicts, when a promise would have to be weakened, or when a fix adds a mechanism.

## Then, in this order
1. **Cleanup** of what the keys design rewrote (notes/agents/standing-jobs.md), and its rules read once more to cut them: spec/keys.md, spec/commits.md §2, spec/sync-judgement.md §2 (issues/keys-rules-audit.md).
2. **Post-quantum crypto and 192-bit tids** (issues/post-quantum-crypto.md, issues/crypto-crates-safety.md): early, as it changes every format and size. Crates, then signatures and tids, then the transport.
3. **The rest of who may do what**, one line of work: deputize (issues/deputize.md), then the public as a normal actor (issues/public-as-normal-actor.md), then a list naming a snapshot not held (issues/list-naming-a-snapshot-not-held.md).
4. **Purge and history to vision** (issues/purge-history-expiry.md).
5. **Snapshots that say too much**: one that keeps a removed writer's late write (issues/snapshot-keeps-late-removed-write.md), one that alters another's words (issues/false-copies-loop-covers.md).
6. **Structure**: issues/structural-guards.md, issues/core-structure.md.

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
None blocks the work above. Most important first; each issue gives the choice and its cost.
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
