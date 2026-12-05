# Being dependent changes behaviour, not only cost
> Summary: Broken at the root: "Same thing, other cost" (spec/permissions.md, Properties). A dependent thing has no address of its own, so being dependent changes what users see: writes stop crossing between its holders, a public thing stops being public for strangers once it gets its own keys, a grant to or on it may be refused or wait on an admin, and its mint admin stays special. Users meet it as data that quietly stops syncing or sharing that quietly narrows. The umbrella of the faces below.
> Priority: normal
> Tags: tess-call, perm, sync, spec, engine

D a dependent thing, D' the same thing independent. The promise: which of the two a thing is changes cost, never behaviour, and an independent thing's mint admin is an admin like any other.

## Root cause
Four causes (notes/dependence-proposal.md): D has no address; D's keys are all-or-nothing and the switch (promotion) is an admin's; sealing to a holder needs keys only its rotators publish; the creation record works as authority. The spec writes the gaps as rules: interim (notes/dependence-proposal.md Build order): was Carriers (D's later writes reach its readers "through a bridge alone"), Dependent entry; spec/permissions.md §3 (a thing to be granted a role becomes independent first). The constraint that makes it hard (Tess): a dependent thing's near-zero overhead is itself a design property; millions of churning things under one admin must cost close to their content.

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
- **Writes concurrent with a promotion**: a writer that has not received it encrypts under derived epochs, read by the mint admin's holders and by none of D''s other holders until a rotation (spec/crypto.md §4 Established and current).
- **A locator to D names its independent's tid** in the clear (spec/wire.md §10).

## Not a problem
- Cost differences: bytes per thing, units per node, promotion cost growing with depth. That is what dependence is for; docs may state them without internal terms (issues/behaviour-depends-on-own-keys.md, Cost only).
- What behaves alike for D and D' (issues/dependent-carriage.md lists them under Not cases; issues/behaviour-depends-on-own-keys.md, No difference).
- Promotion as an internal event, where nothing a user sees changes with it.

## What deciding needs
- Where D's address comes from, within the near-zero cost. notes/thing-sync-study.md studies separating "has an address" from "has secrets of its own" and leaves two questions for Tess: what a node keeping data unread may learn, and sealing to a dependent holder.
- Each face rechecked against that choice; the locally fixable ones wait on it only where it changes them.
