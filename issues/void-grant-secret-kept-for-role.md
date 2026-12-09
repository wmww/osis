# A void grant's secret stays held for a role
> Summary: A grantee that took a read secret from a grant before learning the grant is void (its author was concurrently lowered) keeps that secret held for its role, though it holds no role on the thing; spec/keys.md §9 and §15 disagree on whether it should become reading-only, go, or stay.
> Priority: normal
> Tags: engine, keys, security, tess-call

Shape: `rotation::tests_property::a_grant_reaching_its_grantee_before_its_lowering_leaves_it_reading`. Peer 0 lowers admin A of M to reader; A, unaware, grants X read of M; X receives the grant before the lowering and takes M's read epoch for its role. After the lowering arrives X has no role on M, yet `RoleEpochs::held()` (checked, not reading-only) still yields that epoch at X. Checked by the test's world; whether X's node then shows M's values to its user is unchecked.

Spec:
- §9 Reading-only secrets: a box whose commit is held and not applied in full and valid gives its secret for reading only; a secret is held for its role only from an applied valid box. A's grant commit is invalid at X once the lowering is held, so by §9 X holds the secret for reading only, or drops it (the secret "goes when that commit ... is judged bad").
- §15 What tells it: a grant that never applied ends nothing, and its grantee "keeps the secrets its boxes gave, which give again once a write makes that grant stand". This does not say whether they are kept for the role meanwhile.

Direction: make §15 say what the void grant's secrets are while it is void (reading-only fits §9 and the "give again" wording), then have the engine re-judge a bound secret whose only source box turned invalid. Security effect is small: the bytes stay with X either way, and A, still a reader, could hand them on (issues/keys-strict-model-leaks.md); the difference is whether an honest X shows content it has no role for.
