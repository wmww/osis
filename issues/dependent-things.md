# Being dependent changes behaviour, not only cost
> Summary: Broken at the root: "Same thing, other cost" (spec/permissions.md, Properties). A dependent thing has no address of its own, so being dependent changes what users see: writes stop crossing between its holders, a public thing stops being public for strangers once it gets its own keys, a grant to or on it may be refused or wait on an admin, and its mint admin stays special. Users meet it as data that quietly stops syncing or sharing that quietly narrows. The umbrella of the faces below.
> Priority: normal
> Tags: tess-call, perm, sync, spec, engine

D a dependent thing, D' the same thing independent. The promise: which of the two a thing is changes cost, never behaviour, and an independent thing's mint admin is an admin like any other.

## Root cause (as far as known)
D has no address: no unit and no keyset of its own. Whatever must find, carry, seal to or judge D goes through its independent's unit and keys, and what those reach depends on strongs and roles that are not D's. The spec writes the gaps as rules: spec/sync-set.md §2 Carriers (D's later writes reach its readers "through a bridge alone"), Dependent entry; spec/permissions.md §3 (a thing to be granted a role becomes independent first). The constraint that makes it hard (Tess): a dependent thing's near-zero overhead is itself a design property; millions of churning things under one admin must cost close to their content.

## Faces
- **Carriage**: holders reaching D from different units share no unit carrying it, and writes on D stop crossing between them (issues/dependent-carriage.md, cases 1-4).
- **The public's read**: lost at promotion for strangers (issues/public-read-through-holders.md).
- **A dependent no reader of its unit can bridge**: a strong to it brings nothing (issues/differential-classes.md, the 229264942808 class).
- **A dependent holder**: a grant to D needs a promotion the granter may not make (issues/dependent-carriage.md, case 5).
- **Promotion needs an admin**: a may-grant writer is refused a grant on D, and a due promotion waits for an unrelated pass (issues/behaviour-depends-on-own-keys.md, Fixable locally; issues/own-secrets-waits.md).
- **Grants without history through the mint admin**: read D's state only but all of D''s history (issues/history-less-grant.md, From now through holders).
- **Adminless D, a weak to D, `Osis::keys`**: each answers differently for D and D' (issues/behaviour-depends-on-own-keys.md, Fixable locally).
- **The mint admin stays special**: the stub by the record, delete keys up the record chain, chain depth, the record naming it for good (issues/behaviour-depends-on-own-keys.md, The mint admin stays special).
- **A strong from a sync-only holder**: not followed to a dependent target at all (issues/sync-only-reference.md).

## Not a problem
- Cost differences: bytes per thing, units per node, promotion cost growing with depth. That is what dependence is for; docs may state them without internal terms (issues/behaviour-depends-on-own-keys.md, Cost only).
- What behaves alike for D and D' (issues/dependent-carriage.md lists them under Not cases; issues/behaviour-depends-on-own-keys.md, No difference).
- Promotion as an internal event, where nothing a user sees changes with it.

## The design on branch `cleat-addresses`
notes/thing-addresses.md (spec rewritten on that branch, not built): every thing syncs among its readers under an address of its own; keys stay derived; stores keep bags as today; a dependent holder is sealed to through its independent's keysets; the public's role reaches through holders.
- **Fixed by it**: carriage (every case of dependent-carriage), the public's read, a dependent no reader of its unit can bridge, a dependent holder, a strong from a sync-only holder, a weak to D (weaks bring nothing), M's grant gone (opens cover only while the role stands), the stub by the record.
- **Left**: promotion needs an admin (a may-grant writer is refused a grant on D; a due promotion waits), grants without history through the mint admin, `Osis::keys`, delete keys up the record chain, chain depth, the record naming the mint admin. One new difference toward keepers only: a kept unit gets stamps only through a writer meeting some keeper of it (notes/thing-addresses.md, What is left).
- Deciding needs Tess's word on the branch, then phase 2 (its build plan).
