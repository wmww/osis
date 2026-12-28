# `grants` reads as empty where a thing's grants are not shown
> Summary: `grants(t)` is empty both for a thing nobody holds a role on and for one whose grants this node is not shown (a blind store, a stranger, an unknown thing).
> Priority: low
> Tags: api, osis

Direction: it fails as `set_role` does there (`UnknownThing`, or `Permission` needing read), and its listener delivers the same. `Filter::Grants` listeners that start before the thing is read rely on the empty map (pairing, in libs/account).

An actor's grants are anyone's who knows its tid (vision/permissions.md, Privacy), yet `grants` shows them to its readers alone, so a user cannot see who gets at t through it.
