# vision/abstract-model.md's Actor text is out of date
> Summary: An actor is now a thing that has the actor aspect (`actor.0`, spec/crypto.md §3 Actors), a trait set by its admins; only an actor is granted a role. vision/abstract-model.md still defines an actor as a thing which authorizes an action, and its Holder paragraph predates the rule. Waits on Tess's edit of vision/.
> Priority: normal
> Tags: tess-call, naming

What is no longer correct in vision/abstract-model.md:
- Line 25, **Actor**: "a thing which authorizes an action". An actor is a thing with the actor aspect; what authorizes a commit is its path (the thing it is signed as and the things it lists), and a thing on a path need not be an actor (one signed as through a key grant, a mint admin acting by its record grant).
- Line 45, Holder paragraph, "Holders may be other things, keys or the public": by grants only actors (and keys and the public) hold roles; any thing still holds admin on what it mints by its record grant.
