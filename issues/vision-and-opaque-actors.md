# What of vision/ does not fit opaque actors
> Summary: Where vision/ and the design of notes/opaque-actors.md say different things, for Tess to change should this branch go on.
> Priority: normal
> Tags: notes, tess-call

- **permissions.md, Privacy, Permissions unit**: grants on actors are no longer seen by anybody but those with a role there. What anyone may sync of an actor is its keys and their changes.
- **permissions.md, Grants**: a tid alone is not enough to grant to; the granter needs the actor's key unit, from something shared, a profile or a link.
- **permissions.md, Revocation**: which old writes stay after a revoke inside an actor goes by who had them in time and says so.
- **permissions.md, Indirect grants; abstract-model.md, Permissions**: roles through actors hold as before for who may do what, but nobody judges a path of actors. A write is judged by the last actor of it.
- **abstract-model.md, Actor**: three types become two: an actor, which has keys, and the public. A thing has an actor of its own, with a tid of its own; a node root and a link's key are actors.
- **crypto.md, Key actor, Sealing keys, Commit**: every actor has keys that are replaced when one behind it is revoked. They are no part of a read key. A commit is signed by its author's keys, and by who made it, sealed for those behind the author. It states no path.
- **forks.md, Harm scope**: writers may cause a fork of an actor's keys. **Network-wide resolution**: an actor's other admins cannot end a fork of its keys for people outside it.
