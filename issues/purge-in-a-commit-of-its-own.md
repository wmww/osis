# A purge request in a commit of its own
> Summary: Proposal, not built: a commit that purges writes nothing else. It would show a grantee without history the purge alone, where today it sees the whole header of every commit that ever carried one, and would take out the rule that a request is a body apart.
> Priority: low
> Tags: security, sync, api, tess-call

A purge request goes to whoever holds the thing, an actor granted without history among them (spec/keys.md §10 A purge request). Its header goes with it whole, and names every other thing and aspect the commit wrote.

With requests in commits of their own the header names what is purged and nothing else. The request then needs no body of its own beside the commit's other parts (spec/sync-judgement.md §1 Bodies), nor its handling in the engine (`per_unit/bodies.rs`, `per_unit/units.rs`). A destruction has its own commit already.

The cost is in the API: a `Write` that purges could hold purges alone, so writing a value and purging the old one are two writes, one of which others may see first. `purge_on_replace` covers the common case.

issues/per-thing-headers.md would hide the other things in every header, at a much greater cost.
