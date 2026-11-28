# A grant signal's stub is a second stub rule
> Summary: the fire's weak brings X's stub whatever the inbox's unit's role on X: an extra clause in spec/sync-set.md §2 Stubs, not a reading of the signal's values. It would fall out if the values counted as the sync-only cut they already are in code; what that changes, to model first.
> Priority: normal
> Tags: engine, sync, tess-call

**The rule.** spec/sync-set.md §2 Stubs ends its list with "or the reference is a held grant signal's fire on T naming X" (code: `units::stubs_by`, `fired`). Every other weak brings X's stub only where T's keys open X, U's role on X is sync or above (a sync-only cut counting), or X's record names U's thing. Reading the values gives core X's sync ID and a holder naming it (spec/sync-opens.md §4); it says nothing about what a weak brings. So this is a second stub rule beside the general one, kept because a weak to a thing U holds no role on brings nothing (checked: engine and spec).

**How it would fall out.** The engine already holds the values as a sync-only cut of X under the inbox I naming the holder H (`CutFrom::Fire`), and then excludes them from the cut's role (`Core::logged_cuts`, used by `cut_holders` and `cut_named`). Counted like any cut, I's unit holds sync on X, the general weak rule brings the stub, and both the clause and the exclusion go. What that changes (guessed, not modelled):
- A strong to X in a unit holding sync on I (the local part, the account's unit) keeps X unread once a claim gives the node a sync secret of X. That needs a real grant, so it is likely what users want.
- H becomes a chain holder the cut names: H's stub is followed where H's sync ID is known. One more sync ID per fire, bounded by the fires I's setting keeps, as X's already is.
- An external fire's sender stands where a cut's logger (a writer or depositor of I) stands for that judgement. That is the question for Tess: may a fire the inbox's settings admit stand where a writer's cut does?

**Next.** Model signals-as-cuts in held-model `closure::entry` (a signal adds `named` and the unit's sync role, not a stub), check its properties and controls, then decide. Until then the clause stays the one signal-specific stub rule, tested by `flows::tests_signals::a_signals_values_give_no_role_*`.
