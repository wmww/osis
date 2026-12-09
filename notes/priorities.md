# Priorities
> Summary: The coordinator's one plan for core: how to use it, the work in order (forward lines of work, then the standing workflow and cleanup jobs), what waits for Tess, pending tool cleanups, and what not to build. In-flight agents are not listed here; the coordinator tracks them and git shows what landed.

## How to use and maintain
- **The target** (Tess): an alpha: a core that works, is simple, and has every big design decision made, in roughly its final design. Speed and hardening come after.
- **Four agents**, about half forward progress and half cleanup and workflow; a review counts as the kind of work it reviews (notes/agents/coordinator.md, Job mix). One worker owns a line of work end to end; one reviewer reads it at the end.
- **Re-read, don't follow**: reorder as things land and findings come in; a sequence written long ago is a guess. Spinning that points at a bigger problem pauses the work for Tess.
- **Don't fix what is about to change**: where a failure sits in code an active refactor drops or rewrites, do that refactor rather than patch the old code.
- **Simplify at agent cost freely**; bring Tess only trade-offs touching what she cares about (API-visible behaviour, promised properties, significant performance), each with alternatives.
- **Failures are indicators, not the oracle** (Tess): look for the design problem a run of failures points at. Count bugs, never failing tests: an untraced failure is at least one bug. A fix states why the design was broken in a way that holds whether or not the test exists; making a test pass without that is worse than leaving it red. Fixing a conceptually wrong test is fine; tweaking one until it passes is not.
- Keep items a few lines with pointers; detail lives in notes and issues.

## The work
1. **Forks** (primary; forks stay the answer to double-spend and must not leak into other subsystems): notes/forks-principle.md, notes/store-sides-design.md. Built and reviewed: exclusion, switching, store sides end to end, spec/validity.md §5 rewritten, the path clause (judged as each step stood at the grant). Open for Tess: a rotation through a grant from the other side gives its rotator keys there (issues/forks-rotation-through-cross-side-grant.md); the Fable study recommends keeping "no gain by a fight" (notes/forks-principle.md property 7) with an Established condition along the rotation's path. For Tess: which sides a store serves (issues/store-sides-found.md; modelled, recommendation keep enumerating).
2. **Verdicts** (notes/verdicts-design.md): every verdict a memo whose inputs the memo system records. Built: pend, drop, handed, forgotten marks, names, may-write and carriers tables; the State/Work split and the `Reads` trait; "replaced" as valid and dead. A review with the gate covers 357bbe9681..a1b6693b77. Next (Build order 3): page-grain state reads from store rows, then the none (purge-on-replace) verdict and the rest of retention, timeline stamps with addenda and validity, sync remnants, timers; convergence piece 3 and the record-blob face fold in as verdict reads; issues/untested-rules.md's apply, retention and undo plants settle as their code is replaced.
3. **Open bugs**: a void grant's secret stays held for a role at its grantee (issues/void-grant-secret-kept-for-role.md: held for opening only once its role is not given, by the agreed rule, in flight); purged content shown as history once the last purge-on-replace setting drops (issues/history-settings-dropped-early.md); a lossy storm in the sims, failing on old code too, so the sims property is disabled (issues/sims-lossy-storm.md); minting cost growing with what the node holds, which disabled a kit scroll test (issues/many-things-cost.md).
4. **Role inputs in bodies** (notes/role-inputs-design.md): judgements read role state and headers only, so role-class bodies drop like content; the build is in flight, model first.
5. **Reads never wait on sync** (notes/snapshot-reads-design.md): pieces 4-7 on the same memo system; its wake timer is verdicts' timers piece, built once. Check notes/engine.md's "a read never judges at a time before the writer's" (a read can after the wall clock goes back).
6. **Carve-outs** (1 and 11 built and reviewed; 2 dropped; 3 dropped; 4, 5, 6 built and reviewed; 7 and 10 with Tess; 28 built, under review; 25, 26, 27 not built (each needed by a property); 16 built (one upkeep at each pass end), 14, 15, 17, 18 kept; issues/spec-rewrite.md §3; the prose rewrite is done, the spec's remaining density is in these 28 rules): design jobs, one worker per related group (grant write kinds 1, 2, 10, 11; key upkeep 14-17; lost access 18; history 20-23), model-light, Tess for the marked ones.
7. **Work in proportion to change**: the worst of issues/work-grows-past-change.md.
8. **No designated node**: relay via deposited copies, tip add and overlooked holder tests, deposit eviction, ended link (issues/waits-on-a-designated-node.md).
9. **Before alpha**: an adversarial review across keys, forks and convergence; the privacy session with Tess (below).

Standing workflow and cleanup jobs, run beside the work:
- **Test speed** (repeat): the costliest tests first (`tools/pertest.py top`, issues/test-time.md), fixed a few at a time (notes/principles.md, Slow tests are fixed, never turned down): each bug test shrunk to its case, setup shared, random tests rebuilt around the cases that find bugs, wrong complexity in osis fixed. Nuke and rewrite sets of tests around their properties, or nuke redundant ones: less test code and runtime each round. The gate is about 555 s (stages side by side, d7ebefa541); its tail is two properties.
- **Debug checks proportional to change**: the whole index check runs where the engine's own work covers its history (`Engine::whole_check_due`); per transaction it is not yet (issues/index-check-not-per-transaction.md).
- **Models earn their keep** (notes/principles.md, Model before building): TLA audited (design-only ones deleted; converge, forks, NetStream and NetShared kept until their work lands). Rust: crdt-model and roles-model kept (cheap); held-model measured (issues/held-model-earns-nothing.md: no unique catch in 123 planted faults), its narrowing with Tess.
- **Vestigial or over-complex machinery**: what exists only for something since removed. Queued: derivation in one hop (issues/derivation-one-hop.md), the memo extension behind chain costs (issues/record-chain-depth-cost.md), the order gaps (issues/order-gaps.md).

## Waiting on Tess
Questions for Tess are issues tagged `tess-call` (`grep -l tess-call issues/*.md`), brought one at a time with the trade-off. The privacy session before alpha: issues/keeper-learns-past-promise.md, issues/roster-shown-past-promise.md, issues/readers-see-readers.md, issues/per-thing-headers.md; and issues/p2p-own.md (relay behind NAT). Others: the vision edits (issues/vision-inconsistencies.md), recovery, connection-lived data, client auth, schema discovery and templates, sync defaults, picked numbers, settings, the app and workflow items.

## Pending
- `wt` 0.7.0 is installed at user scope; sessions started before it run 0.6.1. Once a fresh coordinator session runs 0.7.0, drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

## Later
Slimmer things (notes/slim-design.md, notes/thing-cost.md: about 1.1 KB per unshared thing beyond content, the format's, not the design's); what the model promises and the build lacks (issues/history-less-grant.md, issues/zero-growth.md, issues/addenda-gaps.md).

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
