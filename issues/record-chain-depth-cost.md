# Work grows with a record chain's depth
> Summary: A new actor under a chain of d actors, each minted with the last as admin, costs a role walk linear in d, as its answer names everyone who holds a role up the chain.
> Priority: low
> Tags: engine, perm, performance

`View::roles_to` reads the new actor's mint admin, then that one's actors, up the whole chain. A thing's roles derived from its mint admin's would read one hop, but callers vary the time and leave out grants, and the answer itself is as long as the chain. Keys are not part of it: an actor is always sealed, so a derivation is one hop (spec/keys.md §2).
