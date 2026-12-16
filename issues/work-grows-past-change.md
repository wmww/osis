# Work grows with history, holders, units or total data
> Summary: Breaks Work in proportion to change (notes/principles.md, Fast by construction): about thirty places do work that grows with what is held or ever happened, not with what changed. The list of faces, and the cost goals that Tess has to set.
> Priority: normal
> Tags: tess-call, performance, engine, sync, spec

## Question for Tess
Which costs may grow with what is held rather than with what changed (notes/test-scale.md, Cost goals)? For each: allowed and stated, or a goal to build to?
- **A node start** re-judges everything held (issues/start-cost-grows-with-held.md). Making it cost only the change is a large job across crates.
- **A removal** keeps 34 bytes per listed commit of the removed party for good, again for each removal (issues/removal-list-cost.md).
- **A rotation** writes one box per holder, so a removal from a thing that reads many others costs the network the square (issues/holder-key-churn.md).

vision/perf.md settles part of this: a thing with hundreds of role changes must work well, so a cost that grows only with one thing's role changes or rotations is acceptable unless its constant is large, and tens of millions of things on a node must work, so a node start and everything else that grows with things held stays a goal.

## Three causes
1. **Rules whose inputs are history or holders**: the names a rotation states, evidence taking every grant write, a removal's list, every reader fetching every box. Only a spec change helps.
2. **Values rerun too widely** (issues/derived-state-recomputed.md).
3. **Whole loads** where pages were meant.

## Faces
With history:
- issues/perm-eval-cost.md, issues/cert-epoch-walks-per-change.md, issues/history-boxes-grow.md, issues/long-aspect-cost.md, issues/memory-per-commit.md.
- A removal loads more pages of state the more rotations the thing had (seen, not confirmed).

With units and things:
- issues/many-units-cost.md, issues/many-things-cost.md, issues/plain-class-per-thing.md, issues/record-chain-depth-cost.md.
- The view of a thing's epochs reruns whole on every grant write of a holder of it (`Core::epochs`), and `seal_caps` over every holder. So a joiner taking n grant writes on one thing does n² work (not counted).
- `rotation::walk_from` over holders d deep walks about d² keysets (guessed).

Whole loads: issues/paged-state-loaded-whole.md, issues/crdt-seq-linearization-cost.md.

Each face wants a count at n and 10n as a test (notes/test-scale.md), ignored on its issue until fixed. Constant factors are not this issue.
