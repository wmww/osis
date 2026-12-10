# Handoff
> Summary: For the next coordinator, from Davit (Dec 8-10): what the project is doing and why, what is built, what is in flight, the questions waiting on Tess, the risks and design concerns that may need a change of strategy, and the workflow lessons. notes/priorities.md is the plan; this note is the context to re-evaluate it.

Read notes/agents/coordinator.md, notes/principles.md and notes/priorities.md first. Re-evaluate the plan rather than follow it.

## Where the project is
The goal is an alpha: a core that works, is simple, and has every big design decision made. Three big redesigns ran this stretch, plus a large test and workflow cleanup.
- **Forks** (notes/forks-principle.md, notes/store-sides-design.md): built and reviewed end to end. A side is a reader's answer; defeated lowerings' dependants wait; stores judge by every side through one view (`sides::Readings`), roles per side as a memo over the walk, heads/keys/lineage from trials, no third path. The path clause (taken in for keys is transitive along the stated path) is built. Open: a rotation through a grant across sides gives its rotator keys (issues/forks-rotation-through-cross-side-grant.md; Tess question 4 below).
- **Verdicts** (notes/verdicts-design.md): every refusal, drop, wait and want becomes a memo whose inputs the memo system records; a verdict reading anything unstamped does not compile (`engine::reads::Reads`, `Judge` over `&State`). Built: pend, drop, handed, forgotten marks, names, may-write, carriers, purge on replace, history cursors, kept references, freed. Left: a pass's end as a stamped fact (then re-snapshots and needed), timeline grain, validity (addenda waits on Tess), the sync remnants, the record-blob face, convergence piece 3, the timer feed (one runner exists: `Node::next_wake`; only change what feeds it).
- **Role inputs** (notes/role-inputs.md): built and reviewed. Key and certificate judgements read role state and headers only; role-class bodies drop under covers like content, with two bounded keeps.
- **History** (spec/history.md §3): a body is in history only while every setting in force since its replacement kept it; leaving is final; growing revives nothing; a late setting fetches back. Built and reviewed.
- **Snapshot reads** (notes/snapshot-reads-design.md): store views built (piece 5); engine views (piece 6) in flight; reads judge time from the view and the read's clock, never by running the writer.
- **Peer budget deleted** (all charging and guessed re-pulls; every role commit brought is held; unbounded junk is issues/resource-limits.md, low).
- **Carve-outs** (issues/spec-rewrite.md §3, the list of spec rules suspected of being special cases): 8 built, about 14 kept because each turned out load-bearing, 3 with Tess. The spec's prose rewrite was already done; its remaining density is in the rules themselves.
- **Tests**: held-model, 13 TLA models, the random sync differential, the crdt properties, the exhaustive order property and many duplicate tests are gone (tens of thousands of lines); failing tests are disabled on issues, never excused (the known-failures machinery is gone). The gate is about 10 minutes (stages side by side; GUI/Android only for GUI changes). Code lands only after the gate passes.

## In flight when this was written
Check git and `wt list`; each worker reports at milestones.
- Verdicts (pass end as a stamped fact, re-snapshots, needed, then the rest above).
- Snapshot reads piece 6 onward (read-side expiry rebuild must be the same function the writer uses).
- One step time is built (notes/engine.md, The time inside a judgement). Left: a failing sync step still closes every connection, peers and clients alike (issues/step-failure-closes-every-connection.md, with the direction).
- Test architecture (notes/test-design.md, target and every miss): osis-sync already has a cheap layer per module behind its traits; 72 fresh plants caught 36 (opens and deposits weakest, 2 of 8). Next: fill the layers weakest first, one test per decision its spec section states, re-plant, delete the world tests each layer makes redundant; then cut the order harness (caught nothing alone in about 100 plants); then measure the sim sweep.
- Queued, not started: three untraced bugs the old differential found, now minimal hand worlds disabled on issues/differential-classes.md.

## Waiting on Tess
Each is written up in its issue with a recommendation.
1. **Made by right** (issues/spec-rewrite.md §3 item 10): should a device paired offline by an admin removed at the same time get its earlier writes back on re-grant? Lean no (closes a backdating hole).
2. **Frontier over 64 MiB** (item 7): keep the leave-out into addenda, accept such removals fail, or page large lists. Lean page.
3. **Which sides a store serves** (issues/store-sides-found.md): keep enumerating (recommended) or rotations state their side.
4. **Fork key intake** (issues/forks-rotation-through-cross-side-grant.md): keep "no gain by a fight" (notes/forks-principle.md property 7) with an Established condition along the rotation's path (recommended), or drop the rule. Related, worth raising: a node seeing both lowerings at once sides with the backdater by default; property 7 exists only because of that default.
5. **Addenda** (item 9): keep (recommended; offline collaboration), possibly the smaller form without addenda vouching for addenda; or drop the property. Blocks the verdicts validity table.
6. **A void grant's secrets** (notes/secret-status-design.md, issues/void-grant-secret-status.md): drop after a pass like a removed node (recommended) or keep for opening. Blocks the secret-status build, which replaces four rounds of patches.
Plus the standing privacy session before alpha (keeper, roster, readers-see-readers, per-thing headers) and p2p relay.

## Risks and design concerns
Ranked by how much they threaten an alpha in its final design.
1. **Keys is the least trusted subsystem.** Most real bugs this stretch were there (rotation leak scares that were wrong oracles, the void-grant status spinning four rounds, the fork key-intake hole, arrival-order-dependent intake). Its rules interact heavily (left-out records, re-key, Stale, blocked, floors, derived epochs, freezing, claims, opening-only secrets, lost-access waits), and the carve-out work found each load-bearing, so the complexity is real under the current model; the accepted-leaks list (issues/keys-strict-model-leaks.md) grows. If anything needs a model-level redesign before alpha it is this. The secret-status model is the first step; then an adversarial review of keys as a whole rather than more point fixes.
2. **Forks complicate keys.** Forks themselves came out sound, but nearly every keys bug involved them (opening-only secrets, grants across sides, the path clause, the walk voiding an honest removal). Concerns: the cliff at seven or more fights on one thing; the default of siding with the backdater (see Tess question 4) may be the root of several key rules.
3. **Hand-kept derived state was the dominant bug source.** Every review found the same shape: two copies of a rule that drifted, a cache gone stale (`class_of`'s admin cache), an action fired on an event that replays differently at load (the deleted reading-only action), the wall clock against the step's time. Verdicts, one step time and deleting caches remove these classes; until finished, expect more. When a new bug shows one of these shapes, fix the structure, not the case.
4. **Coverage is weaker than a green gate suggests.** Planted faults: osis-sync 4 of 18 caught, engine apply/retention 6 of 14, keys 8 of 10, crdt 36 of 50 (issues/untested-rules.md lists the rest). No property caught a fault the default tests missed. The reference check is one-sided (catches reading too much, not too little). Disabled tests, each at least one bug: the three differential hand worlds, the sims (issues/sims-lossy-storm.md: the whole sims property is off), the void-grant tests, two scale tests.
5. **Work still grows past change** (issues/work-grows-past-change.md): minting cost grows with the node's size (a kit test disabled), node removal is per plain thing again (correctness chosen over the old cache; direction: pull a plain thing's class through its mint admin), rotation cascades O(depth²), role keyset tombstones about 50 B per rotation per role (issues/zero-growth.md).
6. **Open correctness bugs** besides the above: purged content can show as history once the last purge-on-replace setting drops (issues/history-settings-dropped-early.md); carried logging is unbuilt in production (issues/carried-logging-unbuilt.md).

## Workflow lessons
- **The box is the limit.** It is saturated most of the time; total throughput is capped by CPU, not agent count. Cutting test CPU helps every agent at once. Planted-fault measurement costs about 550-1,400 CPU-s per fault even scoped (`tools/mutate.py` runs only the tests that reach a plant and yields the lock to waiting gates).
- **Agents run out of context at about 400-600k tokens**; a long line passes through several fresh workers. Keep design notes current so each handover is cheap; tell workers not to stop on length alone.
- **Workers reach for local fixes** (a load flag, a test hook, a second index, a cache, a narrower copy of a rule). Reject them at review; ask for the structural form.
- **Gate before landing code**: twice main went red from code landed on crate tests alone. Reviews still find real bugs in landed work, so main carries them until review; review long lines at seams, not only at the end.
- **Ask whether it should run before making it faster** (the GUI/Android steps ran on every core change for no current reason, and were parallelised before anyone asked).
- **My own mistakes**: three rule decisions made too fast without checking them against the stated properties (a claims generalisation that broke lost access, accepting a skipped half of the path clause, a fetch-back premise). Workers caught all three. Check a rule against the properties, or a model, before deciding it.
- **One worker owns a line of work end to end**, continued by message; one reviewer reads it at seams. Split only truly independent work.
- **Fable agents** were used, with Tess's leave, for fork design problems only; they were worth it (store sides, no-keys property, secret status). Otherwise opus.
