# A write under an epoch whose rotation commit is held invalid is taken in
> Summary: spec/keys.md §9 has an epoch wait until its rotation commit is held valid, and spec/commits.md §4 has a write naming a waiting epoch wait; the engine marks an epoch with no valid keyset body "unrecorded" and lets writes naming it in, reading them by a secret held for reading only. Only the fork case is closed (`Core::keyset_excluded`).
> Priority: low
> Tags: engine

Cause checked: `rotation::members::set_waiting` marks a random epoch with no `own` intro unrecorded, and `apply::named_waits` reads only `waiting` (plus `keyset_excluded`, a keyset held only invalid naming a defeated lowering). So where a removed admin rotated before hearing of its removal and a writer wrote under that epoch, a node holding the removal takes the write in and reads it with the reading-only secret its box gave, though spec/keys.md §9 (Reading-only secrets) says nothing under such a secret is shown.

Direction: decide which the model wants. Either every epoch whose keyset is held only invalid waits (the spec as written: the race writer's write then waits for good, its writer alone reading it), or the spec names an epoch with an invalid rotation commit and no defeated name as unknown. Untested either way.
