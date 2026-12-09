# A removal re-judges the class of every plain thing under its mint admin
> Summary: A removal from A makes the node closure re-judge `class_of` for every thing minted with A that has no grants of its own (all unchanged), so the removal's work grows with those things. `scale::removing_a_node_is_flat_in_unshared_things` is disabled on this issue.
> Priority: normal
> Tags: engine, sync, performance

Failing (core/engine/tests/it/scale.rs, `removing_a_node_is_flat_in_unshared_things`): "removal with things: the remover: closure: classes: 14 at n, 104 at 10n: grows with the data". Also growing at 10 and 100 things: perm: roles walked 77 to 437, epochs 16 to 106, effects: candidates 20 to 110; every re-judged class comes out unchanged.

Cause (checked): `sync::units::class_of` is the walk alone: the node's role on the thing (`rotation::role_here`) and the secrets it holds of it (`Core::epochs`). For a thing with no grants of its own both read A: its effective roster goes through A's, its epochs derive from A's (spec/keys.md §3 Derived epochs). A removal from A really changes each such thing's roster and derived epochs; only the node's own role and which secrets it holds for its role stay as they were. So the closure follow (`Follow::cls`, an `Effects`) finds every one due and re-judges it. A cutoff keyed by the thing cannot help: it still re-derives each one.

Direction (design work for the verdicts line, notes/verdicts-design.md): a plain thing takes its class from its mint admin with no per-thing work. Likely shape: ask for a plain thing's class on demand through A's row, pulled when asked, rather than the closure follow pushing a re-judgement per thing. There must be one derivation. A second derivation checked against the walk (an earlier `Core::admin_holds` row) left out side roles (`Core::side_role`) and gave Stub where the walk, the spec's rule (spec/sync-set.md §2 Node closure), gave Kept.
