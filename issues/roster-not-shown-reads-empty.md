# grants of a roster not shown reads as an empty one
> Summary: `grants(t)` is empty both for a thing nobody holds a role on and for one whose roster this node is not shown.
> Priority: low
> Tags: api, osis

A blind store, a stranger and a node that does not know the thing all read an empty map from `Osis::grants`. Direction: it fails as `set_role` does there (`UnknownThing`, or `Permission` needing read), and its listener delivers the same. Callers that rely on the empty map: `Filter::Grants` listeners that start before the thing is read (pairing's wait on the link's thing in libs/account), tests in core/osis/tests/it/sharing.rs.

Not a fault: `set_role(t, x, None)` is `Ok` while x still reaches t through an actor whose roster is not shown. x's own grant is gone, and `grants(t)` shows that the other actor has access.
