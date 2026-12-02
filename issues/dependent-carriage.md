# A dependent thing can be held with no unit in common
> Summary: Holders of a dependent thing D share a unit carrying D only when D's independent reaches D by its own strongs; otherwise D is carried by the units that happen to reach it, linked only by nodes reading two of them, and writes on D stop crossing. The cases (split units, the local part, locators, sync-only referrers, a dependent holder) are one cause, D having no address; none of options (a)-(d) yet meets every constraint.
> Priority: normal
> Tags: tess-call, sync, spec, engine

A face of issues/dependent-things.md. D a dependent thing, I its independent (first independent up its record chain), D' the same thing independent. Constraints (Tess): sync and keeping follow strong references alone, never adminship or the mint admin's unit; a dependent thing's per-thing overhead is near zero (minimal thing about 50 bytes; no head, steps, role entries or sync state of its own).

## The condition
A unit carries D while its thing's strongs reach D through things it opens, and only once a node holding D another way logs D there (a bridge, spec/sync-set.md §2 Carriers). Every reader of D' syncs D''s own unit, so is a bridge for it. D has no unit: its writes reach a holder only along a chain of units carrying D, linked by nodes reading two of them. I's unit, which Dependent entry brings to holders, carries D only while I's own strongs reach D. Two nodes hold D with no unit in common exactly when they hold it from different units (the local part counting as a one-node unit) and no chain of bridges links those, I's unit included.

## Cases
**1. Split units.** T1 and T2 each open D (read I, or sit up D's record chain) and reach it; I does not. Alice reads T1 only, Bob T2 only: Alice's writes never reach Bob. It arises by every way a unit's contents or readers change:
- a write adding the second strong (its writer bridges only while it reads both);
- a grant letting T2 open a D it already referenced;
- I dropping its strong, a thing on that path dropping, T losing read on I, a destroyed holder or keyless grant ending a chain;
- the last node reading both units releasing D or losing a role;
- promotion of a thing between D and I, making that thing D's independent, whose unit may not reach D;
- a unit reaching D that no bridge ever logged (issues/differential-classes.md, A dependent no reader of its unit can bridge): its readers hold nothing.

Who can act: no node can see it; a node sees only its own units, not who else reads them. The writer of the second strong needs only write on T2 and read on I, so it is often no admin of D; releases and role losses have no actor at all.
- (a) Only I and I's dependents may strongly reference D, and D is carried under I's unit alone, so every holder shares it. Costs: dependence enters the model (a strong allowed to D' is refused for D); checking needs D's record, which a writer from a bare tid lacks; promoting a thing between D and I turns valid strongs invalid; node roots and locators must hold I whole. Rejected variant: I's unit carries every D any strong reaches. I's readers cannot see strongs from outside the unit (notes/sync-unit-scope.md, problem 1), and it is carriage by the mint admin.
- (b) Promote D at the second strong: the writer may not be an admin and cannot see the first unit. Removals and releases leave no one to trigger it. Promoting at every strong from outside I's dependents is (a) with promotion as the way out, and needs an admin.
- (c) D roots a unit: a head, sync position and store rows per dependent at each holder (issues/many-units-cost.md), forbidden unless all derive from I's state; no derivation is known. Rooting only some needs a trigger, which this case lacks.
- (d) No dependents: every thing pays independent cost (about 1.4 KB today), unless independent things become near free, which is (c)'s problem.

**2. The local part.** D held from node roots: two nodes of one account each hold D only from their own root, or one from its root and the other by a unit. Case 1 with a unit only one node syncs. It arises by `hold`, minting into the root, and redeeming a locator (case 3). The node sees it holds D under no shared unit, but is an admin of D only sometimes.
- (a) Root strongs to D hold I's unit and need I to reach D, else they are refused: this holds more than was asked.
- (b) Promote on hold: a reader cannot.
- (c) A D held from a root roots a unit: a cost per root strong, not per thing; case 1 remains.

**3. A locator to D.** The redeemer follows I's unit and strongs D from its root. It gets D only while I's unit reaches D; otherwise it never holds D's record and gets nothing. Whoever made the locator need not be an admin. Promoting D first breaks the locator instead (issues/public-read-through-holders.md). Cases 2 and 1 together.

**4. A sync-only referrer.** G holds sync on I, and G strongly references D. The strong is not followed (issues/sync-only-reference.md); for D' a reader of G gets D''s unit kept unread. Holding D here needs I's whole unit kept unread, or (c). Under 1(a) such a strong is refused.

**5. A dependent holder.** A granter needs admin (or may-grant) on the target only, so the holder can be anyone's dependent thing. spec/permissions.md §3 makes a thing independent before it is granted a role ("A thing that is to be granted a role on anything becomes independent first"; notes/engine-roles.md: the grant makes "the rotations it may" on the holder first), since sealing to a holder seals at its keyset and a dependent thing has none; nothing says what happens when the granter may not promote the holder. And a dependent holder B on a chain A -> B -> C would have no unit of its own, so a node reading through B could not keep B's role data current from B's unit (spec/sync-set.md §2 Sync set, holders it reads through): the role-data side of D having no address. Promotion by a non-admin: issues/behaviour-depends-on-own-keys.md, Promotion needs an admin.

Related, not a split: Dependent entry brings I's whole unit for one strong, where D' brings nothing more.

Not cases (alike for D and D', or fixable locally): a grant on D (promotes it first), a unit kept unread, destroying I or D, an adminless D.

## What decides
Case 1. It arises from ordinary writes by non-admins and from releases, no node can see it, and often no one may promote. That rules out (b) as a general answer and leaves (a), (c) at near-zero cost (method unknown), or (d). Cases 2 to 5 follow from whichever is chosen. Root: D has no address of its own (notes/sync-unit-scope.md, One root). A study of giving every thing an address apart from keys: notes/thing-addresses.md.

On branch `cleat-addresses` (notes/thing-addresses.md) cases 1-4 are fixed by giving every thing an address apart from keys, with coverage by role (not by the record chain alone, which leaves case 1 unfixed: held-model `addresses`, `addresses_split_units_*`); each case is a hand world there. Case 5 stays open (issues/dependent-things.md, Sealing through the independent). Once built, move case 5 to issues/dependent-things.md and delete this issue.
