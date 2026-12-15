# Priorities
> Summary: The coordinator's plan: the work now (getting the project into shape for a new attempt at alpha), then the list that attempt starts from, the questions waiting on Tess, and what not to build.

## Now: getting into shape
Tess is rethinking keys and permissions and writing the result into vision/ (issues/keys-permissions-rethink.md). Until that lands the job is not features or bugs. It is to leave code, spec and notes small, clear and easy to change, whatever design comes:
1. **Understand**: how the pieces fit, where faults come from (notes/studies/bug-causes.md), written where a reader will look.
2. **Cut**: code, tests, rules and notes nothing needs. `tools/loc.py` at the start: core 120,839 lines and 142,140 of tests. Total volume goes down, never up.
3. **Fewer concepts**: vision's words first; a named concept that is undefined, redundant or used once goes.
4. **Structure**: crates and abstractions that make sense under any keys design; shared systems in place of hand-kept state (the memo system is the example).

Rules for this phase:
- Behaviour stays much the same. A small change is fine where the code gets better; a new problem is recorded.
- Leave what the rethink will replace: claims, step keys, opens by credential, certificate epochs, stubs, lost access, fork sides. Cut around it, polish nothing inside it.
- A large refactor gets a design first; Tess sees it only where it is dramatic and not plainly better.
- Nothing is built at *Removed is never held*. Branches `never-held-2` (wt23), `never-held` (wt20), `forks-model` (wt2) and `joint-properties` (wt3) are kept, local to this machine.

Everything below is the list the next attempt starts from; nobody works on it now.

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
1. **Keys and epochs**: an epoch's rotation commit taken by a backdated re-write (issues/backdated-rewrite-takes-an-epoch.md, model in `ForkIntake` first); Carried checked against what reaches readers (issues/carried-logging-unbuilt.md); secret status as a verdict (issues/void-grant-secret-status.md) rides on Removed is never held.
2. **Opens**: the rest of issues/opens-as-a-verdict.md (memo key per record and P, the verdict still written in the record, issues/opens-cost-per-epoch.md); a claimant through a third node's thing opens nothing (issues/claimants-moved-while-away.md, untraced); a node wanting a thing opens it on its own proof (issues/granted-strong-target-unfound.md, recommended fix); issues/record-own-statements.md's rest.
3. **Forks** (vision/forks.md; rules in spec/validity.md §5, principle in notes/forks.md "Judging sides together"): ported and built: held first per seed, cannot stand beside, exclusion, telling (`deciding` plus `countered`), the counter-removal as a side of one fork, the writer's check judged with its lowering trusted, the rotation duty (spec/keys.md §13). Left: stores judging by an epoch's own side (issues/store-sides-found.md, in flight at handoff), then the store readings' cost (issues/store-readings-rejudge-whole-node.md); a default side by own admin (issues/default-side-by-own-admin.md); a fork's network-wide end (Tess); the held-first mismatch (issues/spec-code-gaps.md).
4. **Verdicts** (built; issues/verdict-remnants.md): `relinked`; one driver for the end's tables; plain things' class on demand (issues/plain-class-per-thing.md).
5. **Convergence faces left** (pending copies follow one rule: notes/pending.md; parked commits wait on Tess) (issues/diverged-while-held.md): a purging setting dropped before a body written under it arrives; the restamped refused entry's test; issues/covered-drop-final.md; the Convergence rows of issues/sync-unbuilt.md.
6. **The peer-fault boundary's rest**: a local sync write's transaction end sets a faulting table key aside (issues/local-engine-calls-without-set-aside.md); the last store failures read as answers (issues/store-failures-swallowed.md).
7. **Removal**: Removed is never held is paused for Tess (Waiting on Tess 1); a removal's list with no bound (issues/removal-list-cost.md, cost goals); its result names what it dropped (issues/removal-result.md).
8. **Spec and code agree**: issues/spec-code-gaps.md (links Redeem) and issues/stated-path-certificates.md.
9. **Reads never wait on sync** (issues/ui-thread-waits-on-node.md): engine views finished, then osis and kit on views.
10. **No designated node** (issues/waits-on-a-designated-node.md).
11. **Work in proportion to change**: issues/many-things-cost.md (measured: sync bodies of the account's record rerun per unit each make, the one unbounded cause; cover judgment re-decoding the root; snapshot page reuse later, a spec change); issues/memory-per-commit.md; the rest of issues/work-grows-past-change.md after Tess's cost goals.
12. **Open bugs** (owners first: these fail on main and were landed over): issues/roles-model-defeat-dropped.md (roles-model's own `defeat dropped` in 5 worlds), issues/honest-run-stranded-left-out.md (world seed 266925897497); then issues/daemon-pair-join-unanswered.md (failed once in a gate under load, landed over with `--fixed` without being shown on main: owner first), issues/waits-skip-kept-units-carrying.md, issues/differential-classes.md, issues/rotations-first-or-last-pends.md, issues/field-rows-too-large.md, issues/seq-cold-written-in-place.md, issues/keep-alive-never-sheds.md, issues/keep-alive-rewrite-after-drop.md, issues/told-grantee-storage.md, issues/public-role-stale-certificate.md, issues/stale-role-entries-while-wants-unanswered.md, issues/superseded-entries-at-blind-stores.md, issues/batch-removal-check-mid-batch.md.
13. **Dogfood on main** (notes/dogfood.md: no channel runs; contact add no longer strands), then **the adversarial review** across keys, forks and convergence (begun: issues/leaving-node-trusts-one-reader.md).

## Tests
One line of work, owned end to end, beside the work above (notes/test-design.md, Target, in its order): measure the properties step 1 left; grow the promise board (70 of 75 passing, 1 disabled on an issue, 4 not testable: `tools/promises.py`) and move what the sync `World` and `LocalPeer` still hold onto the world harness (notes/test-design.md, The world); planted faults as an audit of a rewritten module; ask of each gate check on tests what it has caught. Slow tests are fixed, never turned down (notes/principles.md); the gate is CPU-bound (issues/test-time.md).

Standing beside it:
- **Debug checks proportional to change**: per transaction the whole index check is not yet (issues/index-check-not-per-transaction.md).
- **Models earn their keep** (notes/principles.md, Model before building): the fork TLA models go as their designs are built; crdt-model and roles-model stay.
- **Vestigial or over-complex machinery**: derivation in one hop and the memo extension behind chain costs (issues/record-chain-depth-cost.md), the order gaps (issues/order-gaps.md).

## Waiting on Tess
The one list of questions for Tess, most important first, each framed as the choice and its cost. Keep it in step with the `tess-call` tag (`grep -l tess-call issues/*.md`).
1. **Removed is never held: the build is paused** (issues/removed-holds-what-never-held-lacks.md; notes/never-held.md). Tess chose "no secret before a pass judges the roster". The model (core/test/tla/keys/NeverHeld.tla) found a rule that keeps it at one pass and holds every property; five build rounds have not landed it (branch `never-held-2`, wt23: 17 tests failing under real sync, one hang). Meanwhile a storm fix added seal rows (`bs/`) that are a marker and grow under a flood of invalid role commits; they go only with this rule. The choice: keep building this rule as modelled, or step back to the approach (e.g. what "secrets for reading only" costs everywhere it reaches). The void-grant rule (a judged-void grant keeps nothing, issues/void-grant-secret-status.md) rides on the same mechanism.
2. **Privacy, one session before alpha** (issues/roster-shown-past-promise.md): hold or weaken Who sees the roster and What a blind store learns (issues/blind-store-learns-past-promise.md); a per-thing hide-readers setting, yes or no (issues/readers-see-readers.md); per-thing headers, and what a hostile writer putting two entries for one thing should mean (issues/per-thing-headers.md); the dial-hint and filter defaults (issues/privacy.md).
3. **Cost goals** (issues/work-grows-past-change.md, Question): which costs may grow with what is held rather than with what changed: a node start re-judging all it holds (issues/start-cost-grows-with-held.md), a removal keeping 34 B per listed commit of the removed party for good (issues/removal-list-cost.md), a rotation writing one box per holder.
4. **Resource limits** (notes/resource-limits-design.md, Questions for Tess; issues/resource-limits.md): four questions before the volume bound can be built: convergence when a node declines a payer over its level, deferral on things the user chose, whether a removed party's unlisted commits give, admins uncharged.
5. **Tombstones** (issues/zero-growth.md): set and map removals stay final only with a tombstone per removal kept for good; a causal context (a crdt-model change) or a weaker finality where history is not kept.
6. **A fork's network-wide end** (issues/fork-ends-when-a-party-is-removed-everywhere.md; vision-inconsistencies): only a party removing itself ends a fork for good, or any removal ends it and a fork may reopen.
7. **Promises a hostile party bends**, each: accept and restate, or keep looking:
   - A leaving node drops its own writes on one reader's word, so a hostile reader can lose them (issues/leaving-node-trusts-one-reader.md; lean: weaken the promise).
   - About one world in a million, a write that applies nowhere decides which of two removals applies (issues/walk-open-readings.md, item 4; lean: accept, restate No gain).
8. **Parked commits** (issues/parked-kept-for-good.md): under the one pending rule a withdrawn commit an older build cannot read leaves like any pending commit; spec/versioning.md asks nodes to keep and relay what they cannot read. Does an older build owe a longer relay than the writers' own?
9. **Fork state as data** (issues/fork-state-on-the-node-thing.md): fork state as an aspect of the node thing, read and heard like any data, a side chosen by writing it; removes `forks()` and maybe `choose_side`, makes a node-thing write an input to the walk, and reads unlike sync status (which stays a call).
10. **Reads on committed views** (issues/ui-thread-waits-on-node.md, For Tess): a shred completes once reads open at it end; reads during a sync round show the state before it.
11. **Vision edits**: each entry of issues/vision-inconsistencies.md (eight: terms, stubs, sync unit, what a pending actor blocks, network-wide resolution, what removal promises, a node's role).
- Parked by Tess: what ephemeral means (issues/connection-lived-data.md, issues/ephemeral-signals.md).
- Not before alpha: recovery (issues/recovery-design.md), picked numbers (issues/magic-number-review.md), push (issues/push-wake-ups.md), schema templates (issues/schema-templates.md).

## Pending
- **Removed is never held: paused** after five build rounds (model holds; the build keeps finding failures under real sync). Branch `never-held-2` in wt23 (local, head a4f97c0de9; claimed: do not release) holds step 2 with 17 failing tests listed in issues/removed-holds-what-never-held-lacks.md. Undecided ends when a pass hears the unit out (sources caught up, exchange settled), not at the complete pass's away-peer wait. Resume only after Tess has seen where it stands.
- tools/policy.py reads untracked files (a stale untracked generated test map in a reused worktree failed two gates). Not simply tracked-only: policy_test plants untracked files on purpose so a fresh, not yet added file counts; the fix is a worktree left clean of untracked files when it is claimed (`tools/claim`), or the generator writing under an ignored path.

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
