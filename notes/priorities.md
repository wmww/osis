# Priorities
> Summary: The coordinator's one plan for core: how to use it, the work in order (the builds the design studies settled, then the lines already under way), the test work, what waits for Tess, pending tool cleanups, and what not to build. In-flight agents are not listed here; the coordinator tracks them and git shows what landed.

## How to use and maintain
- **The target** (Tess): an alpha: a core that works, is simple, and has every big design decision made, in roughly its final design. Speed and hardening come after. No scenario stands for it (notes/handoff.md, What Tess holds to).
- **Four agents**, about half forward progress and half cleanup and workflow; a review counts as the kind of work it reviews (notes/agents/coordinator.md, Job mix). One worker owns a line of work end to end; one reviewer reads it at the end.
- **Re-read, don't follow**: reorder as things land and findings come in. Spinning that points at a bigger problem pauses the work for Tess.
- **Don't fix what is about to change**: where a failure sits in code an active refactor drops or rewrites, do that refactor rather than patch the old code.
- **Simplify at agent cost freely**; bring Tess only trade-offs touching what she cares about (API-visible behaviour, promised properties, significant performance), each as the situation in a user's terms with its options.
- **Failures are indicators, not the oracle** (Tess): look for the design problem a run of failures points at. Count bugs, never failing tests. A fix states why the design was broken in a way that holds whether or not the test exists.
- Keep items a few lines with pointers; detail lives in notes and issues.

## The work
Keys and forks keep their promises and their shape (notes/handoff.md, How the project stands): the work is to build what the studies settled, finish the lines under way, and make the tests say what works.
1. **Removal rules** (issues/spec-rewrite.md items 9, 10): addenda in the smaller form, applied only in place of made by right, roles-model brought to the spec on snapshots (issues/roles-model-disagrees.md). Spec, osis-perm, roles-model and engine together. First, because the verdicts validity table waits on it.
2. **Fork key intake** (issues/forks-rotation-through-cross-side-grant.md): an epoch whose rotation runs through a grant not taken in for keys waits. Its reproducer is disabled on the issue.
3. **A removal's list** (issues/removal-list-cost.md): no bound, looked up by seeking; the writer looks up by thing and author.
4. **Secret status** (notes/secret-status-design.md, issues/void-grant-secret-status.md): sources recorded, status derived, a void grant keeps nothing. It replaces four rounds of patches and re-enables four tests.
5. **No side, and stores by an epoch's own side** (issues/no-order-takes-the-backdaters-side.md, issues/store-sides-found.md): one model of both first (`ForkUndecided` and `ForkNamed` are each alone), then the engine test the store design rests on, then the builds. The first changes the API (a thing disputed here and not writable) and needs Tess's vision edit.
6. **Verdicts** (notes/verdicts-design.md): next is any pass's end as a stamped fact, then needed (Build order 3), timeline grain, validity once item 1 lands, the sync remnants, the record-blob face, convergence piece 3, the timer feed (one runner exists, `Node::next_wake`; only what feeds it changes).
7. **Reads never wait on sync** (notes/snapshot-reads-design.md): left are `role_on` on views, read-side expiry, the other osis reads on `View`, then osis and kit on views.
8. **Open bugs**: the three hand worlds disabled on issues/differential-classes.md; issues/history-settings-dropped-early.md; issues/keep-alive-rewrite-after-drop.md; issues/step-failure-closes-every-connection.md; issues/carried-logging-unbuilt.md; the lossy storm (issues/sims-lossy-storm.md), unless the world harness below replaces the sims first; minting cost growing with what the node holds (issues/many-things-cost.md).
9. **Work in proportion to change**: the worst of issues/work-grows-past-change.md.
10. **No designated node**: relay via deposited copies, tip add and overlooked holder tests, deposit eviction, ended link (issues/waits-on-a-designated-node.md).
11. **Before alpha**: an adversarial review across keys, forks and convergence; the privacy session with Tess (below).

## Tests
One line of work, owned end to end, beside the work above (notes/test-design.md, Target, in its order): delete the order harness and the properties shown redundant; design the generated promise board and the one world harness, then build them; fill osis-sync's module layers and delete the world tests they cover; planted faults as an audit of a rewritten module; ask of each gate check on tests what it has caught. Slow tests are fixed, never turned down (notes/principles.md); the gate is about 555 s and CPU-bound, about half of its hold in properties (issues/test-time.md).

Standing beside it:
- **Debug checks proportional to change**: per transaction the whole index check is not yet (issues/index-check-not-per-transaction.md).
- **Models earn their keep** (notes/principles.md, Model before building): the fork TLA models go as their designs are built; crdt-model and roles-model stay.
- **Vestigial or over-complex machinery**: derivation in one hop (issues/derivation-one-hop.md), the memo extension behind chain costs (issues/record-chain-depth-cost.md), the order gaps (issues/order-gaps.md).

## Waiting on Tess
Questions for Tess are issues tagged `tess-call` (`grep -l tess-call issues/*.md`), brought one at a time with the trade-off; the open ones from the studies are in notes/handoff.md, Still with Tess. The privacy session before alpha: issues/keeper-learns-past-promise.md, issues/roster-shown-past-promise.md, issues/readers-see-readers.md, issues/per-thing-headers.md; and issues/p2p-own.md (relay behind NAT). Others: the vision edits (issues/vision-inconsistencies.md), recovery, connection-lived data, client auth, schema discovery and templates, sync defaults, picked numbers, settings, the app and workflow items.

## Pending
- `wt` 0.7.0 is installed at user scope; sessions started before it run 0.6.1. Once a fresh coordinator session runs 0.7.0, drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.
- `ForkUndecided` and `ForkNamed` are not in core/test/tla/run.sh: list their instances there when item 5's model work starts (core/test/tla/forks/README.md has each expected result).

## Later
Grants without history through holders (issues/history-less-grant.md); the leaks that block nothing (issues/keys-strict-model-leaks.md), each fixed where a practical way appears; slimmer things (notes/slim-design.md, notes/thing-cost.md); what the model promises and the build lacks (issues/zero-growth.md, issues/addenda-gaps.md).

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
- A weaker keys promise for removals from a holder; dropping addenda; dropping "No gain by a fight".
- A store keeping one side; a peer or a rotation stating its side to a store; a node following another node's or an account's choice of side.
- A grant waiting whole on the other side of a fight (keys would feed the walk; no fixpoint).
- A rank among admins, or any authority above them.
- A removal's list by counters or hash-chained tips.
