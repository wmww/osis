# Priorities
> Summary: The coordinator's plan: the keys branch now, the order of work after it lands, the list toward an alpha candidate, the questions waiting on Tess, and what not to build.

## Now: land the new keys design
Branch `ballast-simple-keys`: one read key a thing, actors, rosters served by what they say (vision/crypto.md, vision/abstract-model.md Permissions; spec/keys.md). Where it stands: issues/simple-keys-build.md §0. Nothing else is built beside it.

It lands when all of this holds:
1. **Ordinary use works by hand**: two running apps create, share, remove and join again by a link; the dogfood script passes whole, its relay included (issues/relay-refuses-a-joined-member.md).
2. **Every promise** in notes/promises.md is tested and passes, or is disabled on a named issue.
3. **The security review says yes** to "would you let this sync your own data?": all of osis-sync read as an attacker would (issues/sync-security-review.md), and the guards run where the worlds run: the ear, the AEAD ledger, loops that end, reopening (issues/structural-guards.md).
4. **The rules are read once more to be cut**: what later fixes made needless in spec/keys.md, spec/commits.md §2 and spec/sync-judgement.md §2.
5. **The engine's tests catch at least what main's do** for the same planted faults (they did when last measured), and the gate passes.

It is worth landing only as a clear improvement: less code, fewer rules, and main's faults that it fixes: one nonce used for several history entries, and deleted content left in the store file (both filed on main as critical).

## Next, in this order, each alone
1. **Vision's words**, in one pass while nothing else is in flight: revoke (issues/rename-removal-to-revoke.md), seal (issues/rename-boxed-and-actor-key-to-seal.md), node root (issues/rename-node-thing-to-node-root.md). With it, every issue tagged `keys-rethink` is judged again: closed by the new design, or restated in its terms.
2. **Post-quantum crypto and 192-bit tids** (issues/post-quantum-crypto.md, issues/crypto-crates-safety.md). Early, because it changes every format and every size. Crates first, then signatures and tids, then the transport.
3. **Who may do what**, one line of work on the walk and grants, modelled and attacked before it is built:
   - two admins revoking one actor apart is no fork (issues/two-removals-of-one-actor-fork.md): a user meets this with nobody hostile;
   - the public as a normal actor (issues/public-as-normal-actor.md);
   - may-grant that cannot be passed on, beside today's that can (once vision has it);
   - rings of revocations as forks (issues/walk-open-readings.md, 4; issues/roles-model-defeat-dropped.md).
4. **Purge and history to vision** (issues/purge-history-expiry.md): purge itself, history by parts, `changed` out of the API. History's window and expiry per delta are built.
5. **Two open questions of design that block promises**: which writes a revocation may cancel, so that nothing a user sees depends on compaction (notes/studies/removal-reach.md); and a snapshot that alters another's words (issues/false-copies-loop-covers.md), which waits on the first.
6. **Guards and structure that wait**: one driver for a transaction's end, acts counted beside ballast (issues/structural-guards.md); the engine's remaining tangles (issues/core-structure.md).

## Then, toward an alpha candidate
The bar: dogfood runs on current main and is used; every promise is tested; every big design decision is made and built in roughly its final form.
1. **Dogfood for real** (notes/dogfood.md): nearly every fault so far was found by agents and tests, not by use.
2. **What strangers can add up to**: storage, records, dials (issues/resource-limits.md, issues/dial-candidates.md, issues/stall-rule-reads-one-connection.md).
3. **Work in proportion to change**: a node start that does not judge everything again (issues/start-cost-grows-with-held.md), then issues/many-things-cost.md and issues/memory-per-commit.md. vision/perf.md asks for tens of millions of things on a node.
4. **Two nodes that cannot dial each other** (issues/p2p-own.md).
5. **Reads never wait on sync** (issues/ui-thread-waits-on-node.md).
6. **Open faults that stand by themselves**: issues/field-rows-too-large.md, issues/waits-skip-kept-units-carrying.md, issues/close-leaves-adminless.md, issues/leaving-node-trusts-one-reader.md, issues/daemon-pair-join-unanswered.md, issues/diverged-while-held.md, issues/sync-unbuilt.md.

## What the last stretch taught
- Wrong rules, not slips, were about half of past faults (notes/studies/bug-causes.md). A rule is modelled with a liar in the model, and read by someone who did not write it, before it is code.
- What finds faults: reading as an attacker, histories that play features together, and the ear. A test written from a rule passes where the rule is wrong (notes/test-design.md).
- A fault met twice is removed by its type or its checker, not fixed a third time.

## How to use and maintain
- **The target** (Tess): an alpha: a core that works, is simple, and has every big design decision made, in roughly its final design. Speed and hardening come after. No scenario stands for it: any scenario is far easier to pass without a sound build of the model, so a target one invites shortcuts.
- **Four agents**, about half forward progress and half cleanup and workflow; a review counts as the kind of work it reviews (notes/agents/coordinator.md, Job mix). One worker owns a line of work end to end; one reviewer reads it at the end.
- **Re-read, don't follow**: reorder as things land and findings come in. Spinning that points at a bigger problem pauses the work for Tess.
- **Don't fix what is about to change**: where a failure sits in code an active refactor drops or rewrites, do that refactor rather than patch the old code.
- **Simplify at agent cost freely**; bring Tess only trade-offs touching what she cares about (API-visible behaviour, promised properties, significant performance), each as the situation in a user's terms with its options.
- **Failures are indicators, not the oracle** (Tess): look for the design problem a run of failures points at. Count bugs, never failing tests. A fix states why the design was broken in a way that holds whether or not the test exists.
- Keep items a few lines with pointers; detail lives in notes and issues.

## Waiting on Tess
Most important first; each issue gives the choice and its cost. None blocks the keys branch.
1. **Which writes a revocation may cancel** (notes/studies/removal-reach.md): of the coherent answers only one is left, that a write another writer took in stands for good. Its price: two revoked parties can go on vouching for each other.
2. **May-grant that cannot be passed on**, beside the one that can: vision's words for it.
3. **What is fixed in a thing**: vision says only its tid; today also an expiry and a link's target (issues/vision-inconsistencies.md).
4. **What may cost more with what is held** (issues/work-grows-past-change.md): removing someone (a list kept for good), changing keys (a box per holder). Allowed, or a goal to build to?
5. **How much others can make a node store** (notes/resource-limits-design.md, Questions for Tess): may a node refuse a busy writer past its fair share, though it then no longer has everything?
6. **Deleted entries leave a trace for good** (issues/zero-growth.md): accept the growth, remember writers instead, or let a long-gone node bring an old entry back? vision/perf.md (Zero growth) promises none and leaves the deeper cases open.
7. **When a fork ends for everyone** (issues/fork-ends-when-a-party-is-removed-everywhere.md): vision ends it once a party is removed on every side, but the removed party can then reopen it. Fine, or only when a party leaves by itself?
8. **A leaving node trusts one reader** to have its last writes (issues/leaving-node-trusts-one-reader.md): promise less?
9. **What ephemeral means** (issues/connection-lived-data.md, issues/ephemeral-signals.md). Parked by Tess.
10. **Writes an old build cannot read** (issues/parked-kept-for-good.md): pass them on only while their writer shows them, or longer?
11. **Fork state as data** on the node thing, in place of a call of its own (issues/fork-state-on-the-node-thing.md)?
12. **Reading while sync works** shows the state before the round (issues/ui-thread-waits-on-node.md). Fine?
13. **Vision edits**: issues/vision-inconsistencies.md.

Not before alpha: recovery (issues/recovery-design.md), three picked durations (issues/magic-number-review.md), waking phones (issues/push-wake-ups.md), schema templates (issues/schema-templates.md), the two privacy defaults (issues/privacy.md).

## Later
*Removed is never held* judged again under the new design (issues/removed-holds-what-never-held-lacks.md); grants without history through actors (issues/history-less-grant.md); a party that reads on until the actors above it rotate (issues/removed-party-reads-until-actors-rotate.md); slimmer things (notes/thing-cost.md, Open); what the model promises and the build lacks (issues/zero-growth.md, issues/addenda-gaps.md).

Local branches kept on the machine that runs the keys branch: `never-held`, `never-held-2`, `forks-model`, `joint-properties`, `roster-served-model`. They go once it has landed.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact.
- Outsiders verifying a thing's keys or head without reading it.
- A list on an actor of what it has roles on (grants belong to things).
- No grant list with the actor, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
- Dropping addenda; dropping "No gain by a fork".
- A store keeping one side; a peer or a rotation stating its side to a store; a node following another node's or an account's choice of side.
- A grant waiting whole on the other side of a fork (keys would feed the walk; no fixpoint).
- A rank among admins, or any authority above them.
- A removal's list by counters or hash-chained tips.
