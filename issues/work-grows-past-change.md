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
- issues/perm-eval-cost.md: the path walk replays role history from the earliest key touched, over components that never split.
- issues/cert-epoch-walks-per-change.md: every giver's evidence again each change, O(givers²) over a life.
- A removal's state page loads grow with the thing's earlier rotations (unconfirmed, seen probing engine `scale::removing_a_node`; first a counting test at 0, k and 10k rotations).
- issues/rotation-names-grow.md: every rotation names every lowering ever (rule).
- issues/long-aspect-cost.md: removal list, validity flips and open on a long aspect.
- issues/start-cost-grows-with-held.md: a start re-judges every held body.
- issues/memory-per-commit.md: live heap linear in commits held.

With holders:
- issues/holder-key-churn.md: a removal from m holders costs the network m² (rule); a joiner judges every member's role commits first.

Coarse reruns:
- issues/derived-state-recomputed.md (engine memos, sync read, status, grants watches, failed addenda, stub covering), issues/resource-limits.md (fork listing), issues/sync-unbuilt.md (Coarse wake).

With units and things:
- issues/many-units-cost.md: work per unit held at a reconnect or first sync (a first Hit, ephemeral presence relisted each connection, an attach).
- issues/many-things-cost.md: one more thing minted rereads sync bodies of home's record under every unit, and `holds.0` compaction is O(n) per snapshot.
- issues/plain-class-per-thing.md: a removal from A re-judges the class of every thing minted with A that has no grants of its own (all unchanged): the closure follow pushes a re-judgement per thing where it could pull the class through A's row.
- issues/record-chain-depth-cost.md: one actor under a chain of d costs O(d) (role walk, derived epochs, records up the chain).
- Keys taken in by tenure: a hop's tenure reads its holder's own grant writes on the thing (`Timeline::held_on_by`), so judging the epochs' rotation paths costs in proportion to the epochs (`scale::tenure_judgements_read_the_holders_writes`, linear). What is left is the epochs view rerunning whole on every grant write of a hop's thing (`Core::epochs`, `view_epochs`): every epoch is judged again, not those whose inputs moved. A memo per rotation commit would need a stamp per (thing, holder) and on the keysets and records its writes' boxes name; it is the same coarse rerun as the view's own, and moves with it. `seal_caps` likewise reruns over every holder of a thing on each grant write there (each holder's own writes alone): a joiner taking n grant writes on one thing does O(n²) (uncounted; `scale::role_history_join_is_linear` would show it).
- A cascade over holders d deep walks O(d²) keysets: `rotation::walk_from` walks each thing's whole sub-lattice of holders instead of taking each holder's own verdict, so `ensure_rotated` on the top of a lattice counts `rotation: keysets walked` growing about d² (cause guessed from the code).

Whole loads:
- issues/paged-state-loaded-whole.md, issues/crdt-seq-linearization-cost.md (O(n) fallbacks).

## Not a problem (here)
- Constant factors, Later: per-thing bytes (notes/thing-cost.md, Open), issues/index-check-not-per-transaction.md (a debug check).
- Work in proportion to a change's own size, however large.
- Reads waiting on applies (issues/ui-thread-waits-on-node.md) and bounded input (issues/resource-limits.md): other promises.

## What deciding needs
- Tess: which growth the design allows where notes/test-scale.md (Cost goals) is not yet exact, for example whether a rotation's one box per holder counts as the change, and what a removal may cost across m holders.
- Which kind-1 rules change in the spec (names, evidence, removal lists, box fetches).
- For kinds 2 and 3, a scale check per face (notes/test-scale.md, Scale checks) as an ignored repro naming its issue, so each is measured rather than guessed.

## Question for Tess
The cost goals, one question for this issue, issues/start-cost-grows-with-held.md and issues/removal-list-cost.md. Which costs may grow with what is held rather than with what changed (notes/test-scale.md, Cost goals)? A node start re-judges everything it holds (making it cost only what changed is a multi-crate job); a removal keeps 34 B per listed commit of the removed party for good, k times over for k removals; a rotation writes one box per holder. For each: allowed and stated, or a goal to build to?
