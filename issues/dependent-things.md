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
notes/thing-addresses.md (spec rewritten on that branch, being built): every thing syncs among its readers under an address of its own; keys stay derived; stores keep bags as today; the public's role reaches through holders.
- **Fixed by it**: carriage (every case of dependent-carriage), the public's read, a dependent no reader of its unit can bridge, a strong from a sync-only holder, a weak to D (weaks bring nothing), M's grant gone (opens cover only while the role stands), the stub by the record.
- **Left, serious**: a grant to a dependent holder, and promotion needing an admin (a may-grant writer is refused a grant on D; a due promotion waits; nobody present may promote): no plan (Sealing through the independent, below, failed). Delete keys up the record chain: argued, unchecked; may let holders of the old mint admin's step keys delete D's dependent-era writes after the mint admin is removed.
- **Left, likely contained**: grants without history through the mint admin (designed, issues/history-less-grant.md), `Osis::keys`, chain depth, the record naming the mint admin. One new difference toward keepers only: a kept unit gets stamps only through a writer meeting some keeper of it (notes/thing-addresses.md, What is left).

### Sealing through the independent (built, dropped)
A grant to dependent B could leave B dependent and box it at its independent I's keysets (B's readers are exactly I's holders while B is dependent), the box going stale once B, or a thing between B and I, counts independent (DepHolder.tla, deleted after commit 3ec6e3a98a: NoLeak held with both clauses, failed without either). Built on the branch (commit 543704a639, reverted after), it fails on promotion: once B gets secrets of its own (any grant on B), B's new holders hold B's secrets, not I's, so every box to B naming I's keyset must be redone at B's own keyset, by a rotation (or re-seal) of each thing B holds a role on, by that thing's rotators. Whatever the stale rule, that is O(things B holds) per promotion, and B's new holders read none of them meanwhile; a writer reaching such a thing only through B is stranded there (its grants failed `Keys(NoSecret(Sync))`, `role_paths::finding_a_may_grant_grants_path_does_not_grow_with_history_spec_wire_4`; a link reader down a chain of such holders opened nothing past the first, `keys::link_key_opens_deep_holder_chain_spec_crypto_4`, until each target was rotated). Main's rule, a holder promoted before its first grant, costs nothing of the kind, but needs an admin of the holder. Open: a grant to a dependent holder stays unsolved on the branch.

