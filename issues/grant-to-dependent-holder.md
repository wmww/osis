# A grant to a dependent holder needs a promotion the granter may not make
> Summary: spec/permissions.md §3 makes a thing independent before it is granted a role, but a granter need not be an admin of the holder, so it may be unable to promote it. What should happen is open, and it is one face of issues/dependent-carriage.md: a dependent holder on a chain has no unit for its role data.
> Priority: normal
> Tags: tess-call, perm, keys, spec

A granter needs admin (or may-grant) on the target only; the holder can be anything, a dependent thing of someone else's among them. A holder must be independent (spec/permissions.md §3, "A thing that is to be granted a role on anything becomes independent first"; notes/engine-roles.md: the grant makes "the rotations it may" on the holder first), since sealing to a holder seals at its keyset and a dependent thing has none. Nothing says what happens when the granter may not promote the holder.

Also, a dependent holder B on a chain A -> B -> C would have no unit of its own, so a node reading through B could not keep B's role data current from B's unit (spec/sync-set.md §2 Sync set, holders it reads through): the role-data counterpart of a dependent thing's content having no address.
