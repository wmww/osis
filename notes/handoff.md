# Handoff
> Summary: For the next coordinator, from a review session with Tess (Dec 10): how the project stands, what the design studies settled and what is left to build from them, what Tess holds to, what still waits on her, the risks, and the workflow lessons. notes/priorities.md is the plan; this note is the context to re-evaluate it.

Read notes/agents/coordinator.md, notes/principles.md and notes/priorities.md first. Re-evaluate the plan rather than follow it.

## How the project stands
- About 330,000 lines of Rust in core, 145,000 of them tests; the spec is about 111,000 words against about 1,900 of vision. Code size has been flat since Dec 1: the weeks before this were rework and deletion.
- Nothing runs for real: dogfood is not in use, the sims property and a few dozen tests are disabled on issues or untraced, four promises are broken at the root (notes/promises.md), and planted faults show the tests blind to much of osis-sync.
- **Keys and forks are about as simple as their promises allow.** Six studies looked for a simplification (below) and found targeted changes, no large one. The promises behind the cost (admins are equals so fights fork; things hold roles on things and keys follow; any writer may rotate; grants without history; epochs derived from the mint admin) are fixed points for Tess. So the way to a working core is finishing and testing, not another redesign of keys or forks.
- Built and reviewed, as before: forks (exclusion, switching, store sides, the path clause), role inputs, history by setting timeline, most of verdicts and of snapshot reads, one step time. Each design note says what is left.

## To build from the studies
Each is a design to build, in its issue with the model or measurement behind it. None is built.
- **A removal keeps what the remover had received and what a remaining writer whose own edits still count had received before it.** Addenda stay, in the smaller form (no addendum vouches for an addendum: no fixpoint), and "made by right" goes for applied only (issues/spec-rewrite.md items 9, 10). Measured in roles-model. This unblocks the verdicts validity table.
- **"No gain by a fight" stays**, so its open hole is fixed as designed (issues/forks-rotation-through-cross-side-grant.md).
- **A removal's list has no cap** and is looked up by seeking; its writer's scan is far too wide (issues/removal-list-cost.md).
- **A void grant keeps nothing** (issues/void-grant-secret-status.md; notes/secret-status-design.md).
- **A node with no order between two lowerings takes no side** until its user chooses: it writes nothing in the fight's reach and shows only what every side agrees on (issues/no-order-takes-the-backdaters-side.md; modelled, `ForkUndecided`).
- **A store judges each operation by the side its own epoch names**: no enumeration, no `SIDES_MAX` (issues/store-sides-found.md; modelled, `ForkNamed`, resting on one claim not yet tested).
- **The strict keys promise stays.** A weaker one (a party removed from a holder reads on until that holder's knowing rotation reaches the writer) would delete left-out records, Re-key and most of blocked through holders, about 50 spec lines and 1,000-1,500 of code; Tess refused it: a removed party reading new content is a bug. Names, covers, carried lowerings and key access are needed under any honest promise.
- **Grants without history** cost about 11% of the keys spec and 7-13% of its code, behind gates: not worth revisiting. Holding through holders is wanted and no part of the alpha (issues/history-less-grant.md).
- **Tests**: the target is rewritten around promises, one world harness and deletion (notes/test-design.md, Target).

## What Tess holds to
- **No target scenario for the alpha.** Any scenario is far easier to pass without a sound build of the model, so a target one invites shortcuts. The goal is a solid implementation of the abstract model.
- **vision/ is unfinished and she is extending it.** Much of the spec came from things she told sessions; much was invented by agents and may not matter. Point out contradictions between vision and the design as they come up, never as a long list.
- **A removed party reading or acting on new content is a bug.** Such a bug may block nothing and wait; that never makes it part of the design. No note or issue calls one accepted.
- **An arbitrary cap is a bug** (`SIDES_MAX`, `MAX_LIST_BYTES`), more so where a hostile party can push toward it.
- **Core has no accounts**: no rule follows an account's choice or special-cases one way of using things.
- **Admins as equals is not reopened**: the last rank design looked good and smuggled in permanent control by the first admin.
- **Bring her decisions, not consequences**: the situation in a user's terms, the options, what each costs. Where she does not care, take the simpler design.
- **Deleting large amounts of test code**, with or without a replacement, is welcome where it leaves a clearer picture of what works.

## Still with Tess
- The vision edits: a node may take no side (issues/vision-inconsistencies.md); and vision says nothing of what removing a holder promises, for its earlier writes or for what it reads after, the two promises settled above.
- Store sides: readers of a side that has not rotated since a fight cannot open at stores until it rotates (issues/store-sides-found.md, Costs). Not yet put to her as a call.
- A removal kept whole for good at 34 B per listed commit, again at each later removal of the hop (issues/removal-list-cost.md, Left).
- A void grant keeps nothing: she raised no objection; mention it when the build starts.
- Where she saw test or simulation runs taking hours: the lock log shows gates holding 4-11 minutes, about a third of them failing and run again, and nothing longer.
- The privacy session before alpha (keeper, roster, readers-see-readers, per-thing headers) and p2p relay, as before.

## Risks
1. **Keys stays the least trusted subsystem**, and the studies added to it (the fork key-intake fix, secret status, no side). The leaks in issues/keys-strict-model-leaks.md are bugs with no practical fix known. An adversarial review of keys, forks and convergence together is still owed before alpha.
2. **Three designs touch the same rules.** No side, the store's own-side judging and the fork key-intake fix all read what an epoch names, blocked and left-out records. Model the first two together before building either.
3. **Hand-kept derived state was the dominant bug source**: two copies of a rule that drifted, a stale cache, an action replayed differently at load, the wall clock against the step's time. Verdicts, one step time and deleting caches remove these classes; when a new bug shows one of these shapes, fix the structure, not the case.
4. **A green gate says little.** Planted faults: osis-sync 4 of 18 caught, engine apply and retention 6 of 14, keys 8 of 10, crdt 36 of 50. No property caught a fault the default tests missed. Disabled: the three differential hand worlds, the sims, the void-grant tests, two scale tests. roles-model disagrees with the spec in one place and fails one honest world (issues/roles-model-disagrees.md).
5. **Work still grows past change** (issues/work-grows-past-change.md): minting, node removal per plain thing, rotation cascades, keyset tombstones, and now the remover's scan.
6. **Open correctness bugs**: purged content shown as history once the last purge-on-replace setting drops (issues/history-settings-dropped-early.md); carried logging unbuilt (issues/carried-logging-unbuilt.md); a rewrite checking the keep-alive flag before a drop can commit after it (issues/keep-alive-rewrite-after-drop.md); a failing sync step closes every connection (issues/step-failure-closes-every-connection.md).

## Workflow lessons
- **Study before proposing.** Three recommendations made from reading alone in this session were wrong (dropping addenda, dropping "No gain by a fight", closing the store cliff as it stood); Tess caught the first two and a model the third. Six parallel study agents, each told to try to break its idea and to mark every finding as modelled, read or guessed, settled in about half an hour what a week of patching had not.
- **Ask which promise, not which rule.** A study asking "is each rule needed for the property as written" always answers yes. State the property a user relies on, then a weaker one, and see what each needs.
- **The box is the limit.** It is saturated most of the time; cutting test CPU helps every agent at once. A planted fault costs about 550-1,400 CPU-s even scoped.
- **Agents run out of context at about 400-600k tokens**; a long line passes through several fresh workers, so keep design notes current.
- **Workers reach for local fixes** (a load flag, a test hook, a second index, a cache, a narrower copy of a rule). Reject them at review; ask for the structural form.
- **Gate before landing code**; reviews still find real bugs in landed work, so review long lines at seams.
- **Ask whether it should run before making it faster.**
- **One worker owns a line of work end to end**, continued by message; one reviewer reads it at seams.
- **Fable agents** were used, with Tess's leave, for fork design problems only. The six studies here ran on opus.
