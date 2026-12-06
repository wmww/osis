# Concurrent first grants outside the mint admin: only one freeze counts
> Summary: Only the frozen keyset of the first grant write (by key order) making a role boxed counts (spec/crypto.md §4 Derived epochs, Freezing). Two grants freezing different derived epochs at once (the mint admin rotated between their views, a salt rotation, a fork of M) leave the losing grantee holding an epoch current nowhere, with its claim bound to a sync epoch no head holds: it learns and reads nothing until a writer re-seals it. On a random thing both grantees are boxed at the one current epoch and neither waits. A later-arriving earlier-keyed freeze also withdraws the epoch nodes already use.
> Priority: normal
> Tags: keys, crypto, spec, sync

## Scenario
D minted with M, sync and read derived. R1 and R2, readers of M with may-grant, grant g1 and g2 read on D concurrently. M rotates (e1 to e2) between R1's view and R2's: R1 freezes d(e1), R2 freezes d(e2). Both grants apply, so read and sync are boxed everywhere; say R1's grant is first by key order.
- d(e1) is frozen and current. d(e2) is a derived epoch of a boxed role, not frozen: current nowhere (Derived epochs, A boxed role).
- g2 holds boxes only at d(e2). Its claim in R2's commit is bound to d_sync(e2), which is no head epoch at any store (spec/sync-store.md §3 Bound), so g2, told only D's locator, cannot open D by its claim and never sees its own grant.
- g2 reads nothing until a node that may rotate read re-seals it at d(e1) or rotates (spec/permissions.md §3 Re-seal, at the end of a complete pass): a wait on a writer at a grant, which a random D never has (R1 and R2 box at the same random epoch).
- Order by key: a node holding R2's commit first uses d(e2) as the frozen epoch; R1's commit arriving later withdraws it there. The same if R2's grant is backdated by a hostile reader with may-grant: its freeze, at any derived epoch it holds, displaces the honest one wherever it sorts first, until a random rotation supersedes the zero salt.

## Promise broken
Same thing, other cost (spec/permissions.md §1): a grant gives its grantee the same reads, with the same waits, whatever D's epochs. No incidental dependence (notes/principles.md): what g2 reads depends on key order between two grants.

## Direction
Concurrent freezes fork, as concurrent rotations do: every frozen keyset written with a grant write that makes r boxed at its writer counts, each frozen epoch current until a rotation supersedes it (a random rotation lists the zero salt, so it supersedes every derived epoch of it, a late freeze's included). Holders are re-sealed at every current epoch already. Check that a late freeze by a hostile reader adds only a fork that the next rotation ends, and model a freeze concurrent with a rotation of M (notes/epoch-derivation.md, Models: not modelled).
