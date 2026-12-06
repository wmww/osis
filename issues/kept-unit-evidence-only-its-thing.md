# A kept unit carries its thing's certificates only
> Summary: A reader of T served by a keeper alone pends a closure thing D's commit written by a node on no path T's writers write along: T's kept unit lacks that commit's evidence (the writer's record, its account's grant), because the engine derives a kept unit's certificates as T's thing unit's (`evidence::kept` joins each read thing with itself alone; `bodies_at` filters them by `outside`). spec/permissions.md §4 Evidence of a unit wants the evidence of every body under the unit.
> Priority: normal
> Tags: engine, sync

Checked: osis-sync `keep::a_reader_served_by_a_keeper_alone_judges_a_closure_things_other_writers_*` (ignored on this issue) fails at core/sync/tests/it/keep.rs:423, "node 2 reads node 4's write by T's kept unit": node 2 holds the commit pending as `MissingChain(node 4's tid)`. Node 4 is paired after node 2 is cut off from every node but the keeper.

Cause (consistent with the failure, not traced line by line): certificates are derived per read thing (`Certified` keyed by `Tid`, `Engine::certified_of(c, t)`), over an evidence derivation whose unit for `t` is `{t}` (`core/engine/src/evidence/kept.rs`). A kept unit shares its thing unit's certificates, so the evidence of a body on D reaches the bag only where T's certificates happen to name it too.

Fix direction: the derivation's units keyed by `Unit`, a kept unit read here (`kept_at_readers`) a unit of its own with its readable closure as scope; `Certified`, `CertRecords` and the walk keyed alike (a kept unit has no walk's cut, spec/permissions.md §4 Copies).

Design context: notes/evidence-design.md.
