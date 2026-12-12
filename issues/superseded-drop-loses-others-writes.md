# Dropping a superseded part loses others' later writes into its records
> Summary: a superseded part that creates a map entry (a fresh `Put`) takes with it every other writer's write into that entry, even one stamped after the superseder: such a write reads in the full join and is lost wherever the superseder is held. Convergent, but not the read the commits give.
> Priority: normal
> Tags: crdt, engine, spec, tess-call

Repro (crdt level): A puts `k = {a: 1}` (p, ts 10), then `k = {a: 2}` afresh (q, ts 20); W, holding p but not q, sets `k.a = 3` (ts 30) into p's entry. `q.supersedes(p)` holds. p ⊔ q ⊔ W reads `k.a = 3`; q ⊔ W reads `k.a = 2`. The same with a register value (`k = 3` lost to `k = 2`) and with a field only W writes (`k.b` gone).

Cause: the rule (spec/sync-compaction.md §2) is judged by the two parts alone, and a dropped part's records vanish with every write others made into them (spec/crdt.md §5.6 Live: a record without its creation is hidden). A removal of q's entry by a writer who never held p is the same kind: p does not read again (notes/ephemeral.md accepts that one). `superseded_parts_change_no_read` (crdt-model) checks the full join's read, but its writers never build ops on a state with a part dropped, and in 8000 seeds it did not meet this case.

Options, for Tess: (1) accept it: superseding is part of the semantics (a later own rewrite of a key ends others' concurrent writes into the old entry), stated in spec and the model test's oracle changed from the full join to that; (2) a superseded part may create no record (an entry, set or bag element) either: then a fresh `Put` rewrite never sheds and only edits by `Set` do, so the cursor case (notes/ephemeral.md) must rewrite by `Set` into one entry.
