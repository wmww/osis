# Work grows with history, holders, units or total data
> Summary: Broken at the root: Work in proportion to change (spec/sync.md §2; notes/principles.md, Fast by construction; notes/test-scale.md, Cost goals). About thirty places do work that grows with a thing's history, its holders, the units or things a node holds, or a whole state, rather than with what changed. This asymptotic class is a design property: at scale (a long chat, many members, millions of things) it decides whether osis works at all. Constant-factor costs are optimization, Later, and not this issue. The umbrella of the faces below.
> Priority: normal
> Tags: tess-call, performance, engine, sync, spec

## Root cause (as far as known)
Three kinds, mostly separate causes:
1. **Rules whose inputs are history or holders by spec**: a rotation's names, evidence taking every grant write, a removal's list, every reader fetching every box. Only a spec change helps.
2. **Derived values rerun coarsely**: memos keyed wider than what they read, wakes on any role change, no durable memo across a start.
3. **Whole loads** where pages or per-unit structures were meant.

## Faces
With history:
- issues/perm-eval-cost.md: the path walk replays role history from the earliest key touched.
- issues/member-until-walks-history.md: per ended member, every certificate copy, each change.
- issues/cert-rank-walks-per-change.md: every giver's evidence again each change, O(givers²) over a life.
- issues/removal-cost-grows-with-rotations.md: unconfirmed.
- issues/rotation-names-grow.md: every rotation names every lowering ever (rule).
- issues/long-aspect-cost.md: removal list, validity flips and open on a long aspect.
- issues/start-cost-grows-with-held.md: a start re-judges every held body.
- issues/memory-per-commit.md: live heap linear in commits held.

With holders:
- issues/chain-holders-cost.md: holders² × roster per grant.
- issues/holder-key-churn.md: a removal from m holders costs the network m² (rule).
- issues/chat-add-cost.md: a joiner judges every member's role commits first.

Coarse reruns:
- issues/grants-watch-wakes-on-every-role.md, issues/derived-state-recomputed.md, issues/read-rejudges-per-delivery.md, issues/status-lacking-count.md, issues/failed-addendum-retried-every-tx.md, issues/opens-hit-index-cost.md, issues/dispute-scan-cost.md, issues/sync-unbuilt.md (Coarse wake).

With units and things:
- issues/many-units-cost.md: work per unit held at a reconnect or first sync.
- issues/many-things-cost.md: making one thing follows the account's whole certificate.
- issues/attach-pulls-unit-anew.md: an attach costs the size of what it joins.

Whole loads:
- issues/node-sequences-not-paged.md, issues/snapshot-tables-partial-read.md, issues/durable-decode-bound.md, issues/crdt-seq-linearization-cost.md (O(n) fallbacks), issues/eph-parity.md (relisted each connection).

## Not a problem (here)
- Constant factors, Later: issues/enclosing-unit-commit-cost.md, per-thing bytes (notes/slim-design.md, notes/thing-cost.md), issues/new-unit-judgements-vary.md and issues/copied-world-memo-runs.md (work that varies, not grows), issues/index-check-rebuild-cost.md (a debug check), issues/eph-node-cost-bounds.md.
- Work in proportion to a change's own size, however large.
- Reads waiting on applies (issues/ui-thread-waits-on-node.md) and bounded input (issues/resource-limits.md): other promises.

## What deciding needs
- Tess: which growth the design allows where notes/test-scale.md (Cost goals) is not yet exact, for example whether a rotation's one box per holder counts as the change, and what a removal may cost across m holders.
- Which kind-1 rules change in the spec (names, evidence, removal lists, box fetches).
- For kinds 2 and 3, a scale check per face (notes/test-scale.md, Scale checks) as an ignored repro naming its issue, so each is measured rather than guessed.
