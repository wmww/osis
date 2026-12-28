# A may-grant grant raises an actor that has sync
> Summary: By spec/validity.md §1.3 a may-grant grant stands only where the grant it is on gives nothing. osis-perm asks only whether it gives read, so an actor with sync is raised to read or write by whoever may only add actors.
> Priority: low
> Tags: perm, tests

Run: a key actor with write and the flag grants write to one that an admin had granted sync. `Paths::applies` says true, and `last_role` gives write. With read in place of sync it says false. The spec is right: sync is a role, and "adds an actor" is what the flag allows.

Cause: `Need::Role(Role::Read)` for the condition in core/perm/src/paths/judge.rs (`holds`, `waits`, `trusted`, `unfounded`), where `Role::Sync` is meant. roles-model has no sync, so no comparison sees it: a hand test has to.

No gain to a hostile party: it could add a key actor of its own instead. Gone if issues/spec-rewrite.md, 50, is done.
