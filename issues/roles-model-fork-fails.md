# The roles model fails its fork check in a few random worlds
> Summary: At one start seed, 4 random worlds of roles-model fail the check `fork`: trusting the forks a node is shown does not read as trusting the honest removals. The model alone, not the engine's walk. Untraced.
> Priority: normal
> Tags: tests, perm

Replay (about 350 CPU-s): `OSIS_ROLES_START=210336658553 tools/heavy cargo test -p roles-model --lib -- --ignored --exact paths::tests::random_worlds_hold_large`. First world: index 210336661354, "trusting the forks shown {} does not read as trusting the honest removals". `paths --only K` prints a world alone (core/test/roles-model/README.md).

Either a fork goes unreported there, against spec/validity.md §5.3, or the model's wanted answer is wrong: which, is not checked.

Of the two maps a failure prints, the first counts the failed checks; the second also shows cases the model only notes.
