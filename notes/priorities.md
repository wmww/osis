# Priorities
> Summary: The path to a working, simple osis prototype with every big design decision made: what is on it, in order, with its issues and notes; what waits until after (optimization, hardening, bugs that reshape nothing); how coordinators use the list. Core only for now.

## How to use and maintain
- **The target** (Tess): a prototype that works, is simple, and has every big design decision made. Not an MVP: serious bugs may remain. Speed and hardening come after, with earlier commits to fall back on.
- **While the design is incomplete** (Tess): a big change goes ahead only if it simplifies, improves behaviour at least marginally, and does not clearly contradict a likely direction. One that fails any of these is held, and work stops on it until Tess and the coordinator have a plan.
- **On the path**: design decisions, the structural changes they imply, what the model promises that is not built, and bugs that may cascade into a design change. **Off the path**: optimization and cost passes, hardening, and bugs that reshape nothing, unless very minor or in code a job is changing anyway. Their issues stay open, unworked (Later).
- The primary workstream (notes/agents/coordinator.md, Job mix) takes the top unfinished item; coordinators may reorder locally (an item blocked, two that collide, a cheap one that unblocks a bigger one), but while Tess is away follow this list.
- Keep items big-picture, a few lines each with pointers; detail lives in issues and notes. Delete an item when done; reorder when a finding reshapes the order (say why in the commit) or when Tess sets direction.
- Structure first: main need not work between pieces; tests need not match the old ones 1:1. Cleanup and workflow jobs run beside the list.

## The path
1. **Forks** (design with Tess): grants and keys bound to a fork side, storage under a fork. Proposal: issues/forks.md; notes/disputes.md. Waits on Tess: whether "one side per party" (notes/write-path.md F6) holds against a writer that hides its side, or is restated as "a write counts wherever its writer is valid unless it shows a side". Per-thing headers are their own design (issues/per-thing-headers.md).
2. **The open model questions** (Parked on Tess, The model): each decides design; bring them one at a time.
3. **Dependent things** (design topic, Tess: a pass later): being dependent changes behaviour, not only cost, because a dependent thing has no address; its near-zero overhead is a design property, not Later. issues/dependent-things.md (faces: carriage, the public's read, dependent holders, the mint admin); notes/thing-sync-study.md.
4. **Convergence** (design topic): nodes lacking data another node still holds, with nothing making them fetch it; gone at every node alike is fine. issues/diverged-while-held.md (faces: drops on a judgement that changes, stores and grantees never reached, the sync rewrite's unbuilt convergence rules, the differential's classes).
5. **Who sees the roster** (design topic): readers shown rosters giving no role, removed holders opening later grants, a limit written as a rule in spec/sync-hostile.md §2. Tess: hold the promise or accept a weaker one. issues/roster-shown-past-promise.md.
6. **Work in proportion to change** (design topic): work growing with history, holders, units or total data; which growth the design allows and which spec rules change. issues/work-grows-past-change.md. Constant factors stay Later.
7. **No designated node** (design topic): holders waiting with no bound for one node with a particular power. issues/waits-on-a-designated-node.md.
8. **What the model promises and the build lacks**: sharing without readers learning each other (issues/readers-see-readers.md, Tess: should be possible); grants without history through holders (issues/history-less-grant.md, model first); storage that does not grow with writes or churn (issues/zero-growth.md); a removed node's purges and addenda (issues/addenda-gaps.md).
9. **Workspace cleanup** beside the rest (Tess: a priority): notes state the design plainly, issues current, terms consistent, spec slimmed once the design lands.

## Later
Off the path until the prototype's design is complete; issues stay open. Slimmer things (notes/slim-design.md, notes/thing-cost.md; entry rows built, the next jobs there); reads never waiting on applies (issues/ui-thread-waits-on-node.md, designed to its snag, which meets issues/memory-per-commit.md); constant-factor cost (issues/work-grows-past-change.md lists them under Not a problem); test time (issues/test-time.md); owed tests that guard no open design (issues/sync-tests-owed.md, drop-rejoin-robust); the long tail of engine, sync, crdt, store, perm and keys bugs (issues/store-stamp-revert-uncharged.md among them).

## Failing on main
Tests failing on main wait for the structural work; each has its issue and a line in tools/known_failures.txt.

## Parked on Tess
Questions for Tess are issues tagged `tess-call`, by kind:
- **The model**: what a sync holder opens beyond role entries (sync-holder-sees: role commit headers, the role-entry wording); deletes by a lowered writer at stores (lowered-writer-deletes-at-stores: both options broken, a design pass later); writes through a destroyed holder stamped after its destruction (destroyed-holder-write-authority); a late purge of a replacer bringing back a body dropped under its cover (covered-drop-final).
- **Parked by Tess**: connection-lived data (connection-lived-data: is keeper lifetime orthogonal to memory/disk storage? four questions and the wording of the properties it changes); recovery past a thing's admins (recovery-design).
- **Product and API**: client auth (client-auth), schema discovery and templates (schema-discovery, schema-templates), core aspects in the schema (schema-docs-need-internals), two sync defaults (sync-tess-calls: dial hints on, a store showing what it keeps), picked numbers (magic-number-review). Settings (settings) has her direction but is not core-first.
- **App and workflow**: accessibility (app-accessibility-off), unused theme patterns and fonts (kit-unused-theme-vocabulary), `wt` fixes to forward (notes/complaints/upstream-wt.md), a C allocator for tests (test-time, Levers that need Tess).
