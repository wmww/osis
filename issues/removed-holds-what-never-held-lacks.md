# A node that lost a role holds what a never-held node lacks
> Summary: Breaks Removed is never held (notes/principles.md): after its removal, leave or lowering, a node keeps the thing's record, role commits, content headers and the store's entries of the thing unit, all of which a node never given the role lacks. The world check `World::removed_never_held` fails on every shape and on most driver seeds.
> Priority: normal
> Tags: security, engine, sync, spec, tests

## What the check finds
`World::removed_never_held` (core/osis/tests/it/world/never_held.rs) compares, at quiet, each node that lost a role on a thing and has heard it with a twin: a node joined then with the same contacts, holding the same things by its node thing's strong, given its roles now and never more. Every named test and 12 of 16 driver seeds (0-15) fail, all one class (cause checked by reading the engine):
- **Removed or left (role none)**: the node keeps the thing's role commits (`created.0`, `roles.0`, `keys.0`, `secrets.0` headers), the headers of content commits it read (its own among them), and its store's entries of the thing unit (blob IDs, wraps, sizes); the twin, following the thing as a stub that nobody serves, holds nothing. promises.rs: `a_removed_reader_holds_what_a_node_never_granted_does`, `a_reader_that_left_holds_what_a_node_never_granted_does`; through a holder thing that was removed (`a_holder_of_a_thing_removed_holds_what_one_never_granted_does`) the same.
- **Lowered to sync**: the node keeps the thing's creation record commit (`created.0`), which a node only ever given sync never takes (`a_reader_lowered_to_sync_holds_what_a_blind_store_does`). Store entries, opened entries and secrets match.

## Cause
Lost access is written to keep what "perm judges others' writes by" and what "no secret gave": `forget::KEPT` (record and role-class aspects of an erased thing), "a commit of which it holds the header alone stays" (spec/keys.md §15 Lost access), "one forgotten with lost access keeps [its own entries]" and "a node that dropped a body keeps knowing its entries" (spec/sync-judgement.md §4 Restart and forgetting, Dropped bodies). Each is a marker kept "to know", which Close leaks; don't shrink them rules out.

## Direction
Lost access makes the node hold what a never-held node in its position holds, by dropping and fetching again, not by keeping: on a loss to none the thing goes as at a release (spec/history.md §12 A released thing: "then unknown, as at a node that never held it"), headers, role commits and its store's entries of the thing unit included, and it is followed again as a stub from nothing; on a lowering to sync, what the sync role does not open (the record) goes the same way. What a held thing needs (evidence of a unit it syncs, keys) is kept by the needed rule as at any node. Then routes past the drop can be judged: what a stub is served afterwards (spec/sync-opens.md §4 Covers, `stub_covering_now`, roster-shown-past-promise), readable excerpts and certificate epochs (cert-epoch-walks-per-change) reaching a removed node through later service.

## Interim
The driver runs the check under `driver::NEVER_HELD`, off; the four named tests are ignored on this issue.
