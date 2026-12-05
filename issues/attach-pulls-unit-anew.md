# Attaching a thing: no count test
> Summary: An attach of a thing held before (its minting known, so something of it may have been forgotten) pulls anew only the attached thing's own units, never the enclosing one (core/engine/src/sync/units.rs `refetch`, spec/sync-judgement.md §3 Dropped bodies); no default test counts an attach at n and 10n yet.
> Priority: low
> Tags: sync, engine, tests

A face of issues/work-grows-past-change.md. Before thing units an attach re-listed the whole enclosing unit (83 KB at 4 members, 141 KB at 40); now every part on a thing is a body under its thing unit, so the referrer's units are not pulled (guessed flat, unmeasured).

Tests to add: an attach at n and 10n members of the enclosing unit and of the attached thing, in default tests (as sync `growth::a_thing_another_node_makes_pulls_nothing_anew_*` for makes).
