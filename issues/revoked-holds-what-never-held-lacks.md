# A node that lost a role keeps what a never-held node lacks
> Summary: Breaks *Revoked is never held* (notes/principles.md): a revoked node still holds a few role commits of the thing. Content and keys go.
> Priority: low
> Tags: security, sync, keys, tests

`World::revoked_never_held` (core/osis/tests/it/world/never_held.rs; `driver::NEVER_HELD`, off) compares a node that lost a role with a twin that never had it. Four tests are ignored on this issue, and all still fail, each by the thing's `created.0` commit and one to three role commits: `a_revoked_reader_holds_what_a_node_never_granted_does`, `a_reader_that_left_holds_what_a_node_never_granted_does`, `an_actor_of_a_thing_revoked_holds_what_one_never_granted_does`, `a_reader_of_an_actor_revoked_holds_of_its_thing_what_one_never_granted_does`. Which rule keeps each is untraced.

Some of it has a purpose: a node passes on the write that ended its role (spec/sync-opens.md §6), and keeps its side of a fork. So decide which of these the twin may lack, then whether the rest goes.

Forgetting everything failed before: a peer that had not heard of the revoke served the old grant again, without end. Now a peer serves by its own grants and is shown the revoke first; check that with two peers, one behind.
