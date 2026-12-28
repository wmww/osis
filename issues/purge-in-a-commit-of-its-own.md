# A purge request in a commit of its own
> Summary: Proposal: a commit that purges writes nothing else. A grantee without history would see the purge alone, where today it sees the whole header of every commit that ever carried one, and the rule that a request is a body apart would go.
> Priority: low
> Tags: security, sync, api, tess-call

A purge request goes to whoever holds the thing, an actor granted without history among them (spec/keys.md §10 A purge request). Its header names every other thing and aspect the commit wrote. In a commit of its own it names what is purged and nothing else, and needs no body of its own (spec/sync-judgement.md §1 Bodies; `per_unit/bodies.rs`, `per_unit/units.rs`). A destruction has its own commit already.

**For Tess**, the cost: writing a value and purging the old one become two writes, one of which others may see first. `purge_on_replace` covers the common case.
