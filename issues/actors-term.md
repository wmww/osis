# "Actor" names two things
> Summary: The spec now calls a thing that may be granted roles an actor (spec/crypto.md §3 Actors), but vision/abstract-model.md defines an actor as a thing that authorizes an action, and notes/terms.md forbids "actor" for a kind of thing. A mint admin that is no actor still authorizes actions through its record grant, so the two meanings disagree.
> Priority: normal
> Tags: tess-call, spec, naming

- What is no longer correct: vision/abstract-model.md's Actor definition, and its Holder paragraph ("holders may be other things, keys or the public"): by grants, only actors hold roles now; any thing still holds roles by its record grant.
- Choice for Tess: keep "actor" for the kind (vision and notes/terms.md change), or pick another word for it in the spec.
- notes/terms.md (Actor, Dependent/Independent thing, Its independent) follows the choice.
