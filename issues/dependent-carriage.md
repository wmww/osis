# A dependent thing is carried unlike an independent one
> Summary: A dependent thing has no unit, so it travels only under the units that hold it and by Dependent entry; held from two units with no common reader, writes on it never cross, while a strong to it from another unit brings its independent's whole unit. The same thing independent behaves neither way. Direction: a dependent is carried by its own tid as an independent is; its keys alone differ.
> Priority: normal
> Tags: tess-call, sync, spec, engine

Rule broken: issues/behaviour-depends-on-own-keys.md. D a dependent of independent X; D' the same thing independent (X its only holder, by the record grant). Faces, checked by unlanded probes (osis-sync `holding.rs`, one world per case, dependent then independent):
- **Writes cross units only by a bridge** (spec/sync-set.md §2 Carriers). T1 and T2 each read X and hold D by strongs; X's unit does not. Alice reads T1 only, Bob T2 only. Alice's write on D never reaches Bob: `bob after Some("v1")`; on D' it does (`Some("v2")`, by D''s own unit). The two holder groups of D read different states for good.
- **A strong to D brings X's whole unit** (Dependent entry). Bob reads T2 (read on X), T2 holds D, X holds E. Bob reads X and E: `bob e Some("e"), bob x Some("x")`; with D', both `None`. A locator to a dependent of a public thing gives a stranger the public thing's whole unit the same way.
- **A strong from a sync holder to D follows nothing**, while D' comes kept unread (issues/sync-only-reference.md; osis-sync `stubs::a_strong_to_a_dependent_of_a_thing_held_at_sync_enters_nothing_*`).
- **A unit lacking D's record never holds D** (issues/differential-classes.md, A dependent no reader of its unit can bridge).
- **Dependents held from node roots** (argued): two nodes of one account each holding D only from their own node root hold it in their local parts, under no unit, and never sync it; D' syncs by its own unit.

Root: D has no address of its own (notes/sync-unit-scope.md, One root), so what reaches it depends on which units happen to hold it. Keeping is not the problem: a node keeps D, dependent or not, while its own strong references reach D (vision/abstract-model.md, Reference graph); nothing is kept or synced for having an admin.

Direction: dependence decides only where keys come from; carriage does not depend on it. D is synced by its own tid, kept by references, exactly as an independent thing, its keys still derived from its mint admin's. Open: what the per-thing sync state of a dependent must hold (head, steps, role entries, the credential to open it, all derivable from its independent's?), so that it costs close to its content (Tess: a minimal thing should be about 50 bytes; notes/priorities.md, Later, for the cost work).
