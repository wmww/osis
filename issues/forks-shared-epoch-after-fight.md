# A side's writes under an epoch that names nothing of the fight reach the other side's grantee
> Summary: A grant or re-seal boxes the forked holder into an epoch whose rotation commit names nothing of the fight; that side's writes under it then read as shared, and the other side's own grant hands them, through history, to the party the first side removed. Cause checked; the rule (a box put later naming what its epoch does not is stale) is designed and modelled, not built.
> Priority: normal
> Tags: security, engine, keys, spec

Cause (checked: the replay below, and `ForkGrant` `FG_waits`): an epoch is sorted by side from its rotation commit's names alone, and a box put at it by a later commit gives it a side's reader that no write under it names. Story: a fight on t (b removes a; a removes b, stamped earlier). Bob, on b's side, grants t read on y2, boxing b's keyset of t into an epoch made without t, and writes under it. On a's side the epoch is taken in, Carol's rotation carries it in its history, and a grant of t made on a's side (Carol's own, or the one notes/forks-principle.md, Roles and keys, asks of that side) gives a what Bob wrote.

Failing assertion (core/engine/src/rotation/tests_forks.rs:393): "seed 245: the party removed on a side (0) opens (…, Read, Epoch { n: 2 … }), a write's epoch made there", by the history of epoch 3, which boxes t at a's keyset. Replay: `OSIS_FORKS_START=245 OSIS_FORKS_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact rotation::tests_forks::fork_stories_keep_sides_apart_large`.

The rule and its build steps: notes/forks-principle.md (A box put later; Build plan, piece 4). Spec gives no value yet: spec/keys.md §5 Stale takes the clause in the note's Spec draft when it is built.

For Tess (notes/forks-principle.md, Choices made): the rule reads fork lowerings, so a writer that has not heard of the fight still writes under such an epoch; the form with no fork words closes that and costs a rotation on most grants with history.
