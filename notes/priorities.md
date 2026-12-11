# Priorities
> Summary: The coordinator's one plan for core: how to use it, the work in order (the builds the design studies settled, then the lines already under way), the test work, what waits for Tess, and what not to build. In-flight agents are not listed here; the coordinator tracks them and git shows what landed.

## How to use and maintain
- **The target** (Tess): an alpha: a core that works, is simple, and has every big design decision made, in roughly its final design. Speed and hardening come after. No scenario stands for it: any scenario is far easier to pass without a sound build of the model, so a target one invites shortcuts.
- **Four agents**, about half forward progress and half cleanup and workflow; a review counts as the kind of work it reviews (notes/agents/coordinator.md, Job mix). One worker owns a line of work end to end; one reviewer reads it at the end.
- **Re-read, don't follow**: reorder as things land and findings come in. Spinning that points at a bigger problem pauses the work for Tess.
- **Don't fix what is about to change**: where a failure sits in code an active refactor drops or rewrites, do that refactor rather than patch the old code.
- **Simplify at agent cost freely**; bring Tess only trade-offs touching what she cares about (API-visible behaviour, promised properties, significant performance), each as the situation in a user's terms with its options.
- **Failures are indicators, not the oracle** (Tess): look for the design problem a run of failures points at. Count bugs, never failing tests. A fix states why the design was broken in a way that holds whether or not the test exists.
- Keep items a few lines with pointers; detail lives in notes and issues.

## The work
Toward an alpha candidate: every big design decision made, built in roughly its final form, working. The bar for a candidate: dogfood runs on current main and is used; every promise on the board is tested or disabled on a named issue; the adversarial review is done.
1. **Decisions open**: the privacy session with Tess (Waiting on Tess; three of the four promises broken at the root); stores by an epoch's own side (issues/store-sides-found.md); whether a node opens a thing it wants on its own proof (issues/granted-strong-target-unfound.md).
2. **Epochs and opens**: one rule for which epochs take a write in, the vouched and backdated faces (issues/vouched-epoch-taken-in-before-its-rotation-commit.md, issues/backdated-rewrite-takes-an-epoch.md, issues/writer-rotation-picks-readers.md); opens judged from the credentials proven (notes/opens-verdict-design.md, issues/opens-as-a-verdict.md), which the re-grant faces wait on (issues/claimants-moved-while-away.md, issues/older-proofs-served-out-one-by-one.md).
3. **Forks** (vision/forks.md): the pending state (issues/no-order-takes-the-backdaters-side.md), then a default side by own admin (issues/default-side-by-own-admin.md). Network-wide resolution waits on its gaps (issues/fork-ends-when-a-party-is-removed-everywhere.md).
4. **Verdicts** (notes/verdicts-design.md, Build order, Left): timeline grain, then validity and addenda; sync's remnants and the record-blob face; timers.
5. **The peer-fault boundary's rest**: a local sync write's transaction end sets a faulting table key aside (issues/local-engine-calls-without-set-aside.md); large values' chunk reads (issues/store-failures-swallowed.md).
6. **A removal's list** (issues/removal-list-cost.md): no bound, looked up by seeking.
7. **Secret status** (notes/secret-status-design.md, issues/void-grant-secret-status.md): a void grant keeps nothing; re-enables four tests.
8. **Reads never wait on sync** (notes/snapshot-reads-design.md): engine views finished, then osis and kit on views.
9. **No designated node** (issues/waits-on-a-designated-node.md).
10. **Work in proportion to change**: the worst of issues/work-grows-past-change.md (minting cost growing with what is held, issues/many-things-cost.md).
11. **Open bugs**: issues/regranted-on-a-fork.md (full-breadth seeds, the driver's Interim keeping them out), issues/stranger-pends-removed-readers-commit.md (the mirror shape), the hand worlds on issues/differential-classes.md, issues/redeemable-reads-no-keyset.md, issues/rotations-first-or-last-pends.md, issues/live-bound-passed-while-down.md, issues/field-rows-too-large.md, issues/seq-cold-written-in-place.md, issues/keep-alive-rewrite-after-drop.md, issues/carried-logging-unbuilt.md.
12. **Notifications** (notes/notifications-design.md, issues/notifications-unbuilt.md) once Tess answers its questions.
13. **Dogfood on main** (notes/dogfood.md), then **the adversarial review** across keys, forks and convergence.

## Tests
One line of work, owned end to end, beside the work above (notes/test-design.md, Target, in its order): measure the properties step 1 left; grow the promise board (45 of 74 passing, 3 disabled on issues, 26 untested: `tools/promises.py`) and move what the sync `World` and `LocalPeer` still hold onto the world harness (notes/test-design.md, The world); planted faults as an audit of a rewritten module; ask of each gate check on tests what it has caught. Slow tests are fixed, never turned down (notes/principles.md); the gate is CPU-bound, 300-530 s for a change reaching the engine (issues/test-time.md).

Standing beside it:
- **Debug checks proportional to change**: per transaction the whole index check is not yet (issues/index-check-not-per-transaction.md).
- **Models earn their keep** (notes/principles.md, Model before building): the fork TLA models go as their designs are built; crdt-model and roles-model stay.
- **Vestigial or over-complex machinery**: derivation in one hop and the memo extension behind chain costs (issues/record-chain-depth-cost.md), the order gaps (issues/order-gaps.md).

## Waiting on Tess
Questions for Tess are issues tagged `tess-call` (`grep -l tess-call issues/*.md`), brought one at a time with the trade-off. Not yet tagged as one: a void grant keeping nothing (issues/void-grant-secret-status.md), to mention when its build starts. The privacy session before alpha: issues/blind-store-learns-past-promise.md, issues/roster-shown-past-promise.md, issues/readers-see-readers.md, issues/per-thing-headers.md; and issues/p2p-own.md (relay behind NAT). Others: the vision edits (issues/vision-inconsistencies.md), recovery, connection-lived data, client auth, schema discovery and templates, sync defaults, picked numbers, settings, the app and workflow items.

## Pending
- tools/policy.py reads untracked files (a stale untracked notes/testing-map.md in a reused worktree failed two gates): it should judge tracked files only (`git ls-files`).

## Later
Grants without history through holders (issues/history-less-grant.md); the leaks that block nothing (issues/keys-strict-model-leaks.md), each fixed where a practical way appears; slimmer things (notes/slim-design.md, notes/thing-cost.md); what the model promises and the build lacks (issues/zero-growth.md, issues/addenda-gaps.md).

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
