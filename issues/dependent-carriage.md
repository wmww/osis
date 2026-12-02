# A dependent thing is carried unlike an independent one
> Summary: A dependent thing has no unit, so it travels only under the units that hold it and by Dependent entry; held from two units with no common reader, writes on it never cross, while a strong to it from another unit brings its independent's whole unit. The same thing independent behaves neither way. Direction: carried alike, at near-zero per-thing cost (to design).
> Priority: normal
> Tags: tess-call, sync, spec, engine

Rule broken: issues/behaviour-depends-on-own-keys.md. D a dependent of independent X; D' the same thing independent (X its only holder, by the record grant). Faces, checked by unlanded probes (osis-sync `holding.rs`, one world per case, dependent then independent):
- **Writes cross units only by a bridge** (spec/sync-set.md §2 Carriers). T1 and T2 each read X and hold D by strongs; X's unit does not. Alice reads T1 only, Bob T2 only. Alice's write on D never reaches Bob: `bob after Some("v1")`; on D' it does (`Some("v2")`, by D''s own unit). The two holder groups of D read different states for good.
- **A strong to D brings X's whole unit** (Dependent entry). Bob reads T2 (read on X), T2 holds D, X holds E. Bob reads X and E: `bob e Some("e"), bob x Some("x")`; with D', both `None`. A locator to a dependent of a public thing gives a stranger the public thing's whole unit the same way.
- **A strong from a sync holder to D follows nothing**, while D' comes kept unread (issues/sync-only-reference.md; osis-sync `stubs::a_strong_to_a_dependent_of_a_thing_held_at_sync_enters_nothing_*`).
- **A unit lacking D's record never holds D** (issues/differential-classes.md, A dependent no reader of its unit can bridge).
- **Dependents held from node roots** (argued): two nodes of one account each holding D only from their own node root hold it in their local parts, under no unit, and never sync it; D' syncs by its own unit.

Root: D has no address of its own (notes/sync-unit-scope.md, One root), so what reaches it depends on which units happen to hold it. Keeping is not the problem: a node keeps D, dependent or not, while its own strong references reach D (vision/abstract-model.md, Reference graph); nothing is kept or synced for having an admin.

Constraint (Tess): a dependent thing's overhead is a design property, not later optimization. Millions of things churning under one admin, with no grants or granular sync, must cost close to their content (a minimal thing about 50 bytes); today's ~1.4 KB is far off, and no per-thing head, steps, role entries or sync state of its own is affordable.

Direction, to design: dependence decides where keys come from and what per-thing state a thing has; it never decides who holds it (strong references) or whether its writes reach the other nodes holding it. Candidate: a dependent's writes travel under its independent's tid as a channel, sharing that unit's head, steps and keys, while each node keeps only the dependents its own references reach and peers exchange only those (selective sync within a unit, no keeping by admin). Open: how peers learn which of X's dependents each other holds without per-dependent state, and the cases in the list above (a strong from a sync holder, node roots).
