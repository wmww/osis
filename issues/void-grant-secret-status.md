# A secret's status is fixed when it is taken, not derived
> Summary: Whether a box's secret is held for a role or only for opening is fixed when the secret is taken, so a void grant's grantee ends differently by arrival order. Design: notes/secret-status-design.md (record sources, derive status from verdicts and roles; a judged-void grant keeps nothing, which reverses spec/keys.md §15). Not built.
> Priority: normal
> Tags: engine, keys

Design: notes/secret-status-design.md.

## A void grant keeps nothing
A node whose grant turned out void drops the grant's secrets after a pass, as a removed node does (Lost is dropped): keeping them lets a removed node's own offline rotation, now invalid, hand back what the drop took. Tess was told this follows from keeping the strict keys promise and raised no objection; mention it when the build starts. Cost: a grant void at its grantee that later stands (a single-use race the finalization turns) is learned only when a holder boxes the grantee again, found by its claim through the stub, as a removal later voided already is.

## Cause (checked)
`osis_keys::EpochInfo` marks a secret reading-only only by the pending or invalid commits it came from (`reading`); `set_secret` clears them. A secret taken from an applied valid box records nothing of that box, so nothing judges it again once the box's commit stops being applied valid. An action marking it reading-only when a `secrets.0` delta turned invalid was replayed by an open on secrets since taken back from a valid box (`disputes::orders_read_alike`, `fork_stories_keep_sides_apart_large` and the deleted rotation property failed on the index check): any fix by actions has an order.

## Build
- Keep every source of a held secret (commit, and the opening secret where another epoch's), applied or not; a source dropped under a cover becomes the cover. Own rotations, mintings, derivations and claims record theirs.
- Derive on the view: for its role, for opening, lost (the note's rule). Lost access's trigger becomes "a held secret no rule keeps".
- Ingest records sources without asking the roles.
- spec/keys.md §9 and §15 rewritten to the rule; issues/keys-strict-model-leaks.md's first shape says an honest grantee drops.
- Local branch `role-inputs-void-wip` (provenance from a tombstone-aware box index; 81 engine lib tests failed) is superseded: delete it.

## Tests disabled on this issue
osis-engine; `--lib` unless marked. Re-enable each with its intent corrected (the note, Tests):
- `rotation::tests_property::a_void_grantee_reads_nothing_of_the_thing_in_either_order`: A lowered to reader. Today X reached by the grant first reads `[Some(1), Some(1)]` and holds M's read epoch for its role; reached by the lowering first it reads `[None, None]` and holds it for opening. To expect: `[None, None]` and no secret, both orders.
- `rotation::tests_property::a_lowered_writers_void_grantee_reads_nothing_in_either_order`: A lowered to writer; the box part stays valid, the grant write is void. Same expectation.
- `rotation::tests_property::a_void_grants_secrets_are_opening_only_once_the_lowering_arrives`: to expect no role and no encrypting, then nothing held of M or G once the pass ends.
- `flows::single_use_loser_reads_again_once_finalized` (`--test it`): to expect the loser dropping K's and the target's secrets, and reading again once the finalization makes its redemption stand.

Then delete this issue.
