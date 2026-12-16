# A roster not shown reads as an empty one
> Summary: `grants(t)` is empty both for a thing nobody holds a role on and for one whose roster this node is not shown, and `actors` lists nothing behind an actor whose roster is not shown, so a caller reads "nobody" where the node cannot know.
> Priority: normal
> Tags: api, osis

- `Osis::grants`: a blind store, a stranger and a thing not known here all read an empty map.
- `Osis::actors`: an organization with members this node does not see looks like one with none. `set_role(t, x, None)` then returns `Ok` though x may still reach t through it (its doc says so). The app's "who can see" names the organization, not that others may be behind it.

Direction: `grants` of a roster not shown fails (`UnknownThing`, or `Permission` needing read), its listener delivers the same, and `ActorRole` says whether what is behind the actor is shown. Best done once who sees whom inside an actor is settled (notes/priorities.md, Now, 4). Callers that rely on the empty map: `Filter::Grants` listeners that start before the thing is read (pairing's wait on the link's thing in libs/account), tests in core/osis/tests/it/sharing.rs.
