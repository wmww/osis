# Priorities
> Summary: What the coordinator works on, in order: the primary workstream (forks as a filter), the jobs beside it (main working, vestigial machinery, the spec rewrite, adversarial review, the gate), what is in progress and queued, what waits until later, and the rules for using the list. Core only for now.

## How to use and maintain
- **The target** (Tess): a prototype that works, is simple, and has every big design decision made. Speed and hardening come after.
- **One primary workstream** at a time, the top of The work; the other items run beside it, about half the agents on workflow and cleanup (notes/agents/coordinator.md, Job mix). Up to four agents, reviewers included.
- **Every change**: a worker builds it, a fresh reviewer reviews it, the gate runs, it merges. About an hour or two for a big job, half an hour for a small one.
- **Don't fix what is about to change**: where main's failures sit in code an active refactor or design job drops or rewrites, do that job rather than patch the old code.
- **Simplify at agent cost freely**; bring Tess only trade-offs touching what she cares about (API-visible behaviour, promised properties, significant performance), each with alternatives.
- **Failures are indicators, not the oracle** (Tess): look for the big-picture design or spec problem a run of failures points at and address that; a design is judged by its principles holding, not by a test count. The priority is the problems current tests can't find; a fix falls out of making the whole correct. Tests green while still broken is much worse than tests red: never fix a failure by narrowing an oracle or patching the one case.
- Keep items a few lines with pointers; detail lives in notes and issues. Update this note when a job starts, lands or a finding reorders the list.

## The work
1. **Forks** (primary; forks stay the answer to double-spend; fork handling must not leak into other subsystems): notes/forks-principle.md, built through exclusion; switching (piece 6) then stores by every side (piece 5) left, by its Build plan.
2. **Convergence** (issues/diverged-while-held.md): notes/convergence-design.md (every refusal a standing judgement, re-judged when its inputs move; rows for entries shown); what is left of piece 2, then piece 3 (inputs first).
3. **Reads never wait on sync** (issues/ui-thread-waits-on-node.md): notes/snapshot-reads-design.md; pieces 1-3 built, 4-7 left.
4. **Main passing and basically working**: zero known failures (tools/known_failures.txt), no ignored test without a live reason. Queued: the other adversarial findings (issues/keeper-learns-past-promise.md), the differential's remaining classes (issues/differential-classes.md).
5. **Vestigial or over-complex machinery** (cleanup): what exists only for something since removed, and mechanisms more complex than what they serve. Done lately: dead refactor leftovers, KEM-key-due, evidence pieces and kept-unit copies. Queued: derivation in one hop (issues/derivation-one-hop.md), the memo extension behind chain costs (issues/record-chain-depth-cost.md).
6. **Spec rewrite** (tooling step in progress; the prose after the fork design settles, so it is written once on the simpler base): simple, as short as it can be without being dense, organised so an agent finds the rule it needs and understands it. Problems found may be fixed; the new spec need not match the old in every meaning. Reviewed against the current spec for lost substance, but a review never adds back carve-outs. Changes to API-visible behaviour or significant performance that are not clear improvements go to Tess; a spec change that adds implementation complexity is a warning sign. Plan: issues/spec-rewrite.md.
7. **Adversarial review** of the big changes, concept and spec level: done for the dependent-things refactor and the opens redesign, each finding filed as an issue; next derived versus boxed roles (any observable difference between the mint admin and another admin is a bug), then forks once built. Each finding is fixed, investigated, dismissed with a reason, or brought to Tess.
8. **The gate under 10 minutes** (workflow, ongoing): selection by crate dependency is built (sync, engine, perm changes gate in 131-444 s); coverage where it finds bugs, never drifting above the limit. issues/test-time.md.

## Later
Slimmer things (notes/slim-design.md, notes/thing-cost.md: about 1.1 KB per unshared thing beyond content, the format's, not the design's); the design topics below once forks and the spec rewrite land: convergence (issues/diverged-while-held.md), who sees the roster (issues/roster-shown-past-promise.md), work in proportion to change (issues/work-grows-past-change.md), no designated node (issues/waits-on-a-designated-node.md), what the model promises and the build lacks (issues/readers-see-readers.md, issues/history-less-grant.md, issues/zero-growth.md, issues/addenda-gaps.md).

## Parked on Tess
Questions for Tess are issues tagged `tess-call` (`grep -l tess-call issues/*.md`): the vision edits (issues/vision-inconsistencies.md), recovery (recovery-design), connection-lived data, client auth, schema discovery and templates, sync defaults, picked numbers, settings, and the app and workflow items. Bring them one at a time with the trade-off.
