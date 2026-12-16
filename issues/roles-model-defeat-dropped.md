# roles-model's rules fail in a few random worlds
> Summary: `paths::tests::random_worlds_hold_large` fails in a few worlds at five start seeds, by the checks `defeat dropped` and `fork`, under the spec's rules for forks. The model alone, not the walk. Untraced.
> Priority: normal
> Tags: perm, tests, keys-rethink

Replay: `OSIS_ROLES_START=266925897483 cargo test -p roles-model --lib -- --ignored --exact paths::tests::random_worlds_hold_large` (about 290 CPU-s), also 277180937547. It prints each world: "trusting 18 drops lowerings [49], signed with authority, undefeated".

At 418424417372, `defeat dropped` in 2 worlds, the first at index 418424427438: "trusting 20 drops lowerings [51]". At 684624923454 in 1, index 684624924088: "trusting 16 drops lowerings [44]".

At 210336658553, `fork` in 4 worlds, the first at index 210336661354: "trusting the forks shown {} does not read as trusting the honest removals". Whether it has the same cause is not checked.

Of the two maps a failure prints, the first counts the failed checks; the second also shows cases the model only notes.

Not checked: which side spec/validity.md §5.4 gives. §5.2 says a fork's seeds never take what a failing removal takes, and `defeat_failures` reads that as `seeds_once` does.
