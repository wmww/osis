# A dependent thing is carried unlike an independent one
> Summary: A dependent thing has no sync ID, so it travels only under the units that hold it and by Dependent entry; held from two units with no common reader, writes on it never cross, while a strong to it from another unit brings its independent's whole unit. The same thing independent behaves neither way. Needs a design change.
> Priority: normal
> Tags: tess-call, sync, spec, engine

Rule broken: issues/behaviour-depends-on-own-keys.md. D a dependent of independent X; D' the same thing independent (X its only holder, by the record grant). Faces, checked by unlanded probes (osis-sync `holding.rs`, one world per case, dependent then independent):
- **Writes cross units only by a bridge** (spec/sync-set.md §2 Carriers). T1 and T2 each read X and hold D by strongs; X's unit does not. Alice reads T1 only, Bob T2 only. Alice's write on D never reaches Bob: `bob after Some("v1")`; on D' it does (`Some("v2")`, by D''s own sync ID). The two holder groups of D read different states for good.
- **A strong to D brings X's whole unit** (Dependent entry). Bob reads T2 (read on X), T2 holds D, X holds E. Bob reads X and E: `bob e Some("e"), bob x Some("x")`; with D', both `None`. A locator to a dependent of a public thing gives a stranger the public thing's whole unit the same way.
- **A strong from a sync holder to D follows nothing**, while D' comes kept unread (issues/sync-only-reference.md; osis-sync `stubs::a_strong_to_a_dependent_of_a_thing_held_at_sync_enters_nothing_*`).
- **A unit lacking D's record never holds D** (issues/differential-classes.md, A dependent no reader of its unit can bridge).
- **Dependents held from node roots** (argued): two nodes of one account each holding D only from their own node root hold it in their local parts, under no sync ID, and never sync it; D' syncs by its own sync ID.

Root: D has no address of its own (notes/sync-unit-scope.md, One root). What reaches it is a function of which units happen to hold it. Things already tried and rejected: carrying D under its independent's sync ID whatever holds it (notes/mint-admins.md: release disagrees between nodes); one unit per independent thing (notes/sync-unit-scope.md).

For Tess. Options:
1. A dependent referenced from outside its independent's unit is promoted (needs an admin of D; a writer's strong would leave it waiting, so writes still diverge until one acts).
2. A strong to a dependent of X from a unit that is not X's counts as one to X's unit's carriage of D: X's sync ID carries D while any unit carrying it is held. Release then needs X's readers to know of outside strongs, the reason option 1 of notes/mint-admins.md was rejected.
3. No dependent things in the model: every thing gets its own secrets and sync ID, and the cost work moves to making that cheap (issues/many-sync-ids-cost.md).
