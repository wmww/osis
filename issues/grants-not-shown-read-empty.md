# `grants` reads as empty where a thing's grants are not shown
> Summary: `grants(t)` is empty both for a thing nobody holds a role on and for one whose grants this node is not shown.
> Priority: low
> Tags: api, osis

A blind store, a stranger and a node that does not know the thing all read an empty map from `Osis::grants`. Direction: it fails as `set_role` does there (`UnknownThing`, or `Permission` needing read), and its listener delivers the same. Callers that rely on the empty map: `Filter::Grants` listeners that start before the thing is read (pairing's wait on the link's thing in libs/account), tests in core/osis/tests/it/sharing.rs.

For an actor there is nothing to hide: its grants are anyone's who knows its tid (vision/permissions.md, Privacy), and whoever reads a thing it has a role on holds them. `grants` still shows an actor's to its readers alone, so a user cannot see who gets at t through it.
