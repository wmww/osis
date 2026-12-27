# The kept open reading differs from one from scratch after a commit goes
> Summary: In one generated world osis-perm, once a held commit is forgotten, keeps two acts as settled that reading all it holds afresh leaves undecided. Untraced; main had it before the change that found it.
> Priority: normal
> Tags: perm

`paths::live::kept_as_from_scratch_and_as_the_model_large` with `OSIS_PERM_SEED=4411`. Alone: `WORLD=66017100052 cargo test -p osis-perm --test it -- --ignored --exact paths::live::kept_in_world`:

`held [0, 9, 10, 1, 8, 2, 6, 12, 5, 11, 4] trust {3, 5, 6} came [] gone [3]: open true: (part, from scratch, kept) [(0, [Open, None], [Stands, None]), (8, [None, Open], [None, Falls])]`

Spec/validity.md (Properties, Determined) wants the reading from scratch. A fork can so stay unshown at a node that forgot a role commit, until it opens again. The fault is in how `Reading::update` opens acts when one goes, not in the rule.
