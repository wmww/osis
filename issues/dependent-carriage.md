# A dependent thing can be held with no unit in common
> Summary: Holders of a dependent thing D share a unit carrying D only when D's independent reaches D by its own strongs; otherwise D is carried by the units that happen to reach it, linked only by nodes reading two of them, and writes on D stop crossing. The cases (split units, the local part, locators, sync-only referrers) are one case; none of options (a)-(d) yet meets every constraint.
> Priority: normal
> Tags: tess-call, sync, spec, engine

Rule broken: issues/behaviour-depends-on-own-keys.md. D a dependent thing, I its independent (first independent up its record chain), D' the same thing independent. Constraints (Tess): sync and keeping follow strong references alone, never adminship or the mint admin's unit; a dependent thing's per-thing overhead is near zero (minimal thing about 50 bytes; no head, steps, role entries or sync state of its own).

## The condition
A unit carries D while its thing's strongs reach D through things it opens, and only once a node holding D another way logs D there (a bridge, spec/sync-set.md §2 Carriers). Every reader of D' syncs D''s own unit, so every reader of a unit carrying D' is a bridge for it. D has no unit of its own: its writes reach a holder only along a chain of units carrying D, linked by nodes reading two of them. Every reader of D can read I, and Dependent entry brings I's unit by any strong it reads, so I's unit is common to all holders, but carries D only while I's own strongs reach D. Two nodes hold D with no unit in common exactly when they hold it from different units (the local part counting as a one-node unit) and no chain of bridges links those, I's unit included.

## Cases
**1. Split units.** T1 and T2 each open D (read I, or sit up D's record chain) and reach it; I does not. Alice reads T1 only, Bob T2 only: Alice's writes never reach Bob (probe: `bob after Some("v1")`, D' gives `Some("v2")`). How it arises, every way a unit's contents or its readers change:
- a write adding the second strong (its writer bridges only while it reads both);
- a grant letting T2 open a D it already referenced (nothing is logged under T2 until a bridge does it);
- I dropping its strong, a thing on that path dropping, T losing read on I, a destroyed holder or keyless grant ending a chain;
- the last node reading both units releasing D or losing a role;
- promotion of a thing between D and I, making that thing D's independent, whose unit may not reach D;
- a unit reaching D that no bridge ever logged (issues/differential-classes.md, A dependent no reader of its unit can bridge): its readers hold nothing.

Who can act: no node can see it. A node sees only its own units and nothing tells it who else reads them. The writer of the second strong needs only write on T2 and read on I, so it is often no admin of D; releases and role losses have no actor at all.
- (a) Only I and I's dependents may strongly reference D, and D is carried under I's unit alone, so every holder shares it. Costs: dependence enters the model (a strong allowed to D' is refused for D); writer and readers must hold D's record to check, so a strong written from a bare tid cannot be judged; promoting a thing between D and I turns valid strongs invalid; node roots and locators must hold I whole. Rejected variant: I's unit carries every D any strong reaches. I's readers cannot see strongs from outside the unit (notes/sync-unit-scope.md, problem 1), and it is carriage by the mint admin.
- (b) Promote D at the second strong: the writer may not be an admin and cannot see the first unit. Removals and releases leave no one to trigger it. Promoting at every strong from outside I's dependents is (a) with promotion as the way out, and needs an admin.
- (c) D roots a unit: a head, sync position and store rows per dependent at each holder and in each exchange (issues/many-units-cost.md). The overhead property forbids that unless all of it derives from I's state, and no derivation is known. Rooting only some dependents needs a trigger, and this case has none. It removes the root cause of the rejected unit model's failures (a dependent with no address).
- (d) No dependents: every thing pays independent cost (about 1.4 KB today), unless independent things become near free, which is (c)'s problem.

**2. The local part.** D held from node roots: two nodes of one account each hold D only from their own root, or one from its root and the other by a unit. The local part has no unit, so it is case 1 with a unit only one node syncs. It arises by `hold`, by minting into the root, and by redeeming a locator (case 3). The node itself can see that it holds D under no unit it shares, but it is an admin of D only sometimes.
- (a) Root strongs to D hold I's unit and need I to reach D, else they are refused: this holds more than was asked.
- (b) Promote on hold: a reader cannot.
- (c) A D held from a root roots a unit: the cost is per root strong, not per thing, but case 1 remains.
- (d) As in case 1.

**3. A locator to D.** The redeemer follows I's unit and strongs D from its root. It gets D only while I's unit reaches D; otherwise it never holds D's record and gets nothing. The locator's maker need not be an admin. Promoting D at making breaks the locator instead (issues/public-read-through-holders.md). Cases 2 and 1 together.

**4. A sync-only referrer.** G holds sync on I, and G strongly references D. The strong is not followed (issues/sync-only-reference.md); for D' a reader of G gets D''s unit kept unread. Holding D here needs I's whole unit kept unread, or (c). Under 1(a) such a strong is refused. Its answer follows from case 1's.

Related, not a split: Dependent entry brings I's whole unit for one strong (probe: `bob e Some("e")`; D' gives `None`). It is the over-carriage side of the same root.

Not cases: a grant on D (D becomes independent first, spec/permissions.md §3); a node keeping a unit unread (the walk stops there for D and D' alike); destroying I or D (alike); an adminless D (issues/behaviour-depends-on-own-keys.md, fixable locally).

## What decides
Case 1. It arises from ordinary writes by non-admins and from releases, no node can see it, and often no one may promote. That rules out (b) as a general answer and leaves (a), (c) at near-zero cost (method unknown), or (d). Cases 2 to 4 follow from whichever is chosen. Root: D has no address of its own (notes/sync-unit-scope.md, One root).
