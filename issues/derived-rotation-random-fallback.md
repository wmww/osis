# A derived role's rotation falls back to random
> Summary: A rotator of a derived role holding no current, unblocked epoch of the mint admin M rotates it random (`rotation::derive_from` derives nothing, `osis_keys::rotate_leaving_out` draws random); spec/crypto.md §4 Derived epochs says it waits for M's epochs. Harmless for secrecy (the random epoch is boxed to M, stale once M rotates) but a role every holder of which is through M then holds a random epoch.
> Priority: low
> Tags: engine, keys

Cause read from the code, not run. Waiting means the callers of `rotation::cut_into` rotate a subset of the roles asked for, or are not due at all for such a role (`rotation_due`). Whether D is an actor is read as it is now (`Core::is_actor` in `rotation::role_boxed`), not as a sticky fact of the history: un-making D is issues/destroyed-holder-write-authority.md's to make final.
