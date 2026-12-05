# A thing read only by derivation is never judged lost
> Summary: A node reading D only through D's mint admin M (derived epochs) keeps D's content after D's record grant goes below read while it still reads M: lost access never judges D, since its secrets are derived, not held.
> Priority: normal
> Tags: security, engine

Cause (checked): `rotation::lost::over_held` reads the secrets stored for D (`ix.secrets`), and the loss candidates are that table's keys; a derived epoch is computed from M's secrets in `Core::epochs` (`view_epochs`, `add_derived`) and stored nowhere. So with M still readable nothing judges D lost and `retention::forget` never runs on it. The derived epochs stop being current (`record_grant_gives`), so nothing new is written under them, but the old ones stay held in the view and keep opening D's content written before the lowering.

Spec: spec/permissions.md §3 Lost access: the node drops D's read secrets and every local unit it can no longer read; No secret taken back: it takes a role secret of D only while its roles on D give it. Deriving is taking.

Seen: `holding::a_mint_admins_readers_read_a_thing_no_more_once_its_record_grant_goes_spec_sync_set_2` (core/sync/tests/it/holding.rs:705): "back false, refiled false: node 0 reads T2 no more", `Some(Str("t2"))` for `None`; `holding::a_reader_down_a_chain_lowered_to_sync_reads_the_thing_no_more_spec_permissions_3` (holding.rs:841), "Alice reads T2 no more", the same through a chain. In the engine, peer 1 of `rotation::tests_derived::lowering_the_record_grant_ends_derivation_*` still reads D's earlier value after `drop_lost_secrets` (not asserted there).

Not this: content written after the lowering. A lowering with its rotation supersedes every listed salt, a self-removal leaves the departure uncovered so a rotation is due before anything is encrypted, and derived epochs of a role the record grant no longer gives are not current: the engine test covers all three.

Fix shape: a derived secret of D counts as taken only for roles the node may take on D (`lost::may_take_role`), and the loss judgment counts D's content held under derivation while D is not readable, with D among the candidates (a held thing whose mint admin's secrets the node holds).
