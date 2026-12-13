# No role may be granted on a node thing
> Summary: spec/sync-set.md §1 says a node grants no thing a role on its node thing, and `flows::grants::grant_history` refuses one ("no thing is granted a role on the node thing"). notes/principles.md (Things are all made of the same stuff) says no kind of thing is restricted in what may be granted on it. One of them changes.
> Priority: low
> Tags: engine, spec

Cause (checked): the writer's check in `grant_history` (`target == tx.core.tid()`), stated as spec/sync-set.md §1 Node thing: "A node grants no thing a role on N, so N's content is read by its keys alone". Its reason there: a node reaching N follows it as a stub, and N holds the node's strongs (`holds.0`), clients and settings pointer, which nothing else should read.

Failing test: osis `promises::a_node_thing_is_shared_like_any_thing` (ignored on this issue): `w.share(0, party(0), 1, Read)` fails `Invalid("no thing is granted a role on the node thing")`.

Direction: either the node thing is an ordinary thing whose private aspects stay private by their own roles (its strongs and settings pointer then belong on a thing only its keys read, and N may be shared like any thing), or the principle names the node thing's restriction as a concept of its own (like a key that signs). Needs Tess's call.

Decision (coordinator): drop the refusal (notes/principles.md, Things are all made of the same stuff). Nothing grants on the node thing by default, so its strongs stay private unless a user or app grants a role on it, which shares what it holds as any grant does.
