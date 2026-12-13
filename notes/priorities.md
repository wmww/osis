# Priorities
> Summary: The coordinator's one plan for core: how to use it, the work left toward the alpha candidate, the test work, the one list of questions waiting on Tess, and what not to build. In-flight agents are not listed here; the coordinator tracks them and git shows what landed.

## How to use and maintain
- **The target** (Tess): an alpha: a core that works, is simple, and has every big design decision made, in roughly its final design. Speed and hardening come after. No scenario stands for it: any scenario is far easier to pass without a sound build of the model, so a target one invites shortcuts.
- **Four agents**, about half forward progress and half cleanup and workflow; a review counts as the kind of work it reviews (notes/agents/coordinator.md, Job mix). One worker owns a line of work end to end; one reviewer reads it at the end.
- **Re-read, don't follow**: reorder as things land and findings come in. Spinning that points at a bigger problem pauses the work for Tess.
- **Don't fix what is about to change**: where a failure sits in code an active refactor drops or rewrites, do that refactor rather than patch the old code.
- **Simplify at agent cost freely**; bring Tess only trade-offs touching what she cares about (API-visible behaviour, promised properties, significant performance), each as the situation in a user's terms with its options.
- **Failures are indicators, not the oracle** (Tess): look for the design problem a run of failures points at. Count bugs, never failing tests. A fix states why the design was broken in a way that holds whether or not the test exists.
- Keep items a few lines with pointers; detail lives in notes and issues.

## The work
Toward an alpha candidate: every big design decision made, built in roughly its final form, working. The bar for a candidate: dogfood runs on current main and is used; every promise on the board is tested or disabled on a named issue; the adversarial review is done. Decisions waiting on Tess: Waiting on Tess, below.
1. **Keys and epochs**: an epoch's rotation commit taken by a backdated re-write (issues/backdated-rewrite-takes-an-epoch.md, model in `ForkIntake` first); Carried checked against what reaches readers and stated so (issues/carried-logging-unbuilt.md); secret status as a verdict over recorded sources, re-enabling four tests (issues/void-grant-secret-status.md).
2. **Opens**: the rest of issues/opens-as-a-verdict.md (memo key per record and P, the verdict still written in the record, issues/opens-cost-per-epoch.md); a claimant through a third node's thing opens nothing (issues/claimants-moved-while-away.md, untraced); a node wanting a thing opens it on its own proof (issues/granted-strong-target-unfound.md, recommended fix); issues/record-own-statements.md's rest.
3. **Forks** (vision/forks.md): a default side by own admin (issues/default-side-by-own-admin.md); the §5.2 sides items and §1.8 the list ported from roles-model, L3 first (issues/spec-code-gaps.md); once Tess answers, stores by an epoch's own side (issues/store-sides-found.md), which the store readings' cost waits on (issues/store-readings-rejudge-whole-node.md), and a fork's network-wide end (issues/fork-ends-when-a-party-is-removed-everywhere.md).
4. **Verdicts** (notes/engine-verdicts.md, Left): sync's remnants (`moved_naming`, `relinked`) and inputs first; one driver for the end's tables; plain things' class on demand (issues/plain-class-per-thing.md).
5. **Convergence faces left** (issues/diverged-while-held.md): a purging setting dropped before a body written under it arrives; the restamped refused entry's test; issues/covered-drop-final.md; the Convergence rows of issues/sync-unbuilt.md.
6. **The peer-fault boundary's rest**: a local sync write's transaction end sets a faulting table key aside (issues/local-engine-calls-without-set-aside.md); the last store failures read as answers (issues/store-failures-swallowed.md).
7. **Removal**: a removal's list with no bound, looked up by seeking (issues/removal-list-cost.md); its result names what it dropped (issues/removal-result.md); Removed is never held once Tess answers (issues/removed-holds-what-never-held-lacks.md).
8. **Spec and code agree**: issues/spec-code-gaps.md (links Redeem) and issues/stated-path-certificates.md.
9. **Reads never wait on sync** (issues/ui-thread-waits-on-node.md): engine views finished, then osis and kit on views.
10. **No designated node** (issues/waits-on-a-designated-node.md).
11. **Work in proportion to change**: the worst of issues/work-grows-past-change.md (minting with what is held: issues/many-things-cost.md; issues/record-chain-depth-cost.md; issues/memory-per-commit.md).
12. **Open bugs**: issues/honest-runs-notify.md, issues/differential-classes.md (two hand worlds), issues/redeemable-reads-no-keyset.md, issues/rotations-first-or-last-pends.md, issues/field-rows-too-large.md, issues/seq-cold-written-in-place.md, issues/keep-alive-never-sheds.md, issues/keep-alive-rewrite-after-drop.md, issues/told-grantee-storage.md, issues/public-role-stale-certificate.md, issues/stale-role-entries-while-wants-unanswered.md, issues/superseded-entries-at-blind-stores.md, issues/late-joiner-contact-storm.md, issues/join-through-shared-node-slow.md, issues/batch-removal-check-mid-batch.md.
13. **Dogfood on main** (notes/dogfood.md: no channel runs; contact add no longer strands), then **the adversarial review** across keys, forks and convergence (begun: issues/leaving-node-trusts-one-reader.md).

## Tests
One line of work, owned end to end, beside the work above (notes/test-design.md, Target, in its order): measure the properties step 1 left; grow the promise board (70 of 75 passing, 1 disabled on an issue, 4 not testable: `tools/promises.py`) and move what the sync `World` and `LocalPeer` still hold onto the world harness (notes/test-design.md, The world); planted faults as an audit of a rewritten module; ask of each gate check on tests what it has caught. Slow tests are fixed, never turned down (notes/principles.md); the gate is CPU-bound (issues/test-time.md).

Standing beside it:
- **Debug checks proportional to change**: per transaction the whole index check is not yet (issues/index-check-not-per-transaction.md).
- **Models earn their keep** (notes/principles.md, Model before building): the fork TLA models go as their designs are built; crdt-model and roles-model stay.
- **Vestigial or over-complex machinery**: derivation in one hop and the memo extension behind chain costs (issues/record-chain-depth-cost.md), the order gaps (issues/order-gaps.md).

## Waiting on Tess
The one list of questions for Tess, each brought one at a time with its trade-off (the issue's Question for Tess). Keep it in step with the `tess-call` tag (`grep -l tess-call issues/*.md`).
- **Privacy, one session before alpha** (issues/roster-shown-past-promise.md, Question for Tess): hold or weaken Who sees the roster and What a blind store learns (issues/blind-store-learns-past-promise.md); a hide-readers setting, yes or no (issues/readers-see-readers.md); per-thing headers and two entries for one thing (issues/per-thing-headers.md); the dial-hint and filter defaults (issues/privacy.md); relaying behind NAT (issues/p2p-own.md).
- **Removed is never held**: may a node derive or claim a thing's secrets before it judged the thing's role entries whole, or wait one pass before reading a newly granted thing (issues/removed-holds-what-never-held-lacks.md, For Tess).
- **A pending fork keeps secrets**: a node pending on a fork keeps the thing's secrets and syncs it while any side gives it a role, its own reading's removal included, until its user chooses (spec/validity.md §5.2 Pending; notes/forks.md, Pending and ending): accept as built, or drop by the node's own reading, which takes a side for the user.
- **Writes gone under a cover turned invalid**: allowed (gone at every node alike) and excused by the oracle from the history, or a rule that the drop waits while the cover's writer's role is contested (issues/covered-drop-final.md).
- **A leaving node trusts one reader**: weaken the promise (lean), or fetch-back on the self-removal path (issues/leaving-node-trusts-one-reader.md).
- **Stores by an epoch's own side**: accept that a side none of whose writers rotated since cannot open at blind stores (lean: accept; issues/store-sides-found.md).
- **A fork's network-wide end**: only a party removing itself ends it, or any removal and a fork may reopen (issues/fork-ends-when-a-party-is-removed-everywhere.md).
- **An idle write deciding a removal** (about one world in a million): accept and restate No gain, or keep looking (issues/walk-open-readings.md, item 4).
- **Cost goals**: which costs may grow with what is held (issues/work-grows-past-change.md, with issues/start-cost-grows-with-held.md and issues/removal-list-cost.md).
- **Set and map tombstones**: a causal context, or a weaker finality where history is not kept (issues/zero-growth.md).
- **Reads on committed views**: a shred completes once reads open at it end; reads during a sync round show the state before it (issues/ui-thread-waits-on-node.md, For Tess).
- **What ephemeral means** (parked): issues/connection-lived-data.md with issues/ephemeral-signals.md.
- To mention when its build starts: a void grant keeps nothing (issues/void-grant-secret-status.md).
- Not before alpha: recovery (issues/recovery-design.md), picked numbers (issues/magic-number-review.md), push (issues/push-wake-ups.md), schema discovery and templates (issues/schema-discovery.md, issues/schema-templates.md), the app items (issues/kit-unused-theme-vocabulary.md, issues/app-accessibility-off.md).
- **Vision edits**: each entry of issues/vision-inconsistencies.md.
- Tagged with no question of their own: issues/store-readings-rejudge-whole-node.md (waits on store-sides-found); issues/act-as-several.md and issues/vision-inconsistencies.md recommend dropping the tag (the coordinator confirms).

## Pending
- tools/policy.py reads untracked files (a stale untracked generated test map in a reused worktree failed two gates): it should judge tracked files only (`git ls-files`).

## Later
Grants without history through holders (issues/history-less-grant.md); the leaks that block nothing (issues/keys-strict-model-leaks.md), each fixed where a practical way appears; slimmer things (notes/thing-cost.md, Open); what the model promises and the build lacks (issues/zero-growth.md, issues/addenda-gaps.md).

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
- A weaker keys promise for removals from a holder; dropping addenda; dropping "No gain by a fork".
- A store keeping one side; a peer or a rotation stating its side to a store; a node following another node's or an account's choice of side.
- A grant waiting whole on the other side of a fork (keys would feed the walk; no fixpoint).
- A rank among admins, or any authority above them.
- A removal's list by counters or hash-chained tips.
