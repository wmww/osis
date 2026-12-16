# A node that lost a role keeps what a never-held node lacks
> Summary: Breaks *Removed is never held* (notes/principles.md): a removed node still holds a few role commits of the thing. Content and keys go.
> Priority: low
> Tags: security, sync, keys, tests

`World::removed_never_held` (core/osis/tests/it/world/never_held.rs, `driver::NEVER_HELD`, off) compares a node that lost a role with a twin that never had it. Four tests are ignored on this issue, and all four still fail, each by role commits held more: `a_removed_reader_holds_what_a_node_never_granted_does`, `a_reader_that_left_holds_what_a_node_never_granted_does`, `a_holder_of_a_thing_removed_holds_what_one_never_granted_does`, `a_reader_of_a_holder_removed_holds_of_its_thing_what_one_never_granted_does`. Which rule keeps each is untraced.

Some of it serves a purpose: a node passes on the write that ended its role (spec/sync-opens.md §6), and keeps its side of a fork. So the question is which of these the twin should be allowed to lack, then whether the rest goes.

Why forgetting everything failed before: a peer that had not heard of the removal served the old grant again, the node read, lost and forgot, without end. Now a peer serves by its own roster and is shown the removal first, so that reason should be gone; check it with two peers, one behind.
