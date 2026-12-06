# The engine owes un-making as a close
> Summary: spec/permissions.md §1 Close is in the spec, roles-model `paths-close` and osis-perm (closing parts in the walk, destructions and record expiries closing their thing, the timeline's roster after a closing part), but the engine gives no `actor.0` false part to the walk, still makes an un-made thing an actor again on `actor.0` true, carries no closing parts as evidence, and its timeline views (roster, effective roles) ignore a record's `expires`.
> Priority: normal
> Tags: engine, perm, security

Finding 5 of notes/adversarial-review-1.md. Design: notes/write-path.md (Closes); model: core/test/roles-model/src/paths/close.rs; perm: notes/perm-paths.md (Closes).

Owed:
- `apply::validity::read`: an `actor.0` part writing false is `PartKind::Close` (the reading is a function of the index: index which commits write it false).
- `Core::is_actor`: false once a closing part of the thing applies, whatever `actor.0` says; the writer refuses `actor.0` true on a closed thing.
- Evidence of a commit carries the closing parts on its path's holders (spec/permissions.md §4): `evidence`, `per_unit`.
- Timeline views (`Timeline::edges_at`, `now`): a holder past its record's `expires` holds nothing there (graph `View` reads `ts`; capping `until` in `now` is wrong: the finalize duty reads it). Then `rotation::tests_members::destroying_a_holder_ends_access_through_it_spec_crypto_4` can assert the roles through T end.
- Engine tests: a write through an un-made or destroyed holder stamped after its close is invalid at every node; un-making is final.
