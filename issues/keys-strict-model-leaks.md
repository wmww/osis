# A removed party reads new content until something else rotates
> Summary: Shapes where a removed party reads new content until something else rotates: a concurrently lowered admin's void re-grant, a remover sealing a holder at a keyset made without knowing its own removal, and roles in a cycle. Bugs that block nothing: fix each where a practical way appears; none is part of the design.
> Priority: low
> Tags: security, keys

## A lowered admin's void re-grant
Admin P, concurrently lowered to reader, re-grants removed reader X. Wherever the lowering is held the grant is void, and a write that does not count is not pinned (notes/keys-establishment.md, Coverage), yet X keeps the key P boxed it until something else rotates read, for reading only once the lowering reaches it (spec/keys.md §9 Reading-only secrets), though it took it for its role if the grant came first; a hostile X keeps the bytes. Lowered to writer instead, the void grant counts and forces a rotation. P, still a reader, could hand X the key anyway. The rotation oracle allows it (`left_reading`; tests `a_grant_reaching_its_grantee_before_its_lowering_leaves_it_reading`, `the_lowered_granters_removal_shuts_its_grantee_out`). The same holds for a reader's may-grant grant on a derived role made void (its freeze boxes are reader boxes, which count for nothing while the grant is void, and its frozen keyset counts for nothing, so the role stays derived, spec/keys.md §3 Derived and boxed roles). Model: Cover.tla C_regrant_reader (retired; git history) (fails `NoLeak`, run as the accepted case); test `invalid_grant_box_judges_nothing`.
- Rejected for cost: pinning void re-grants by readers (any reader forces one rotation per junk commit); one rotation per lowering (a recursive rule over how P got its roles).

## A remover sealing to an ignorant keyset
An admin of M through a keyless grant removes P from M, then seals A to a keyset of M made by another admin unaware of the removal but ordered after it. P reads A's new content, even after being removed from A directly, until M's knowing keyset reaches A's writers. The sealer cannot tell: rotation commits carry no frontier, and a rotation's names are inside its history box (notes/keys-holders.md, Judged by order).
- Unstudied option: compute the names digest of the lowerings on M ordered before the keyset with and without the departure; a match proves knowing or ignorance.

## Roles in a cycle
Things each holding a role on the next: a party removed from one may open the others' epochs until a writer holding every grant of the cycle and its keysets has rotated them (spec/keys.md §12 Role cycles).

## What is no bug
A writer that has not received a removal, or does not follow the holder the party left and has not yet received that holder's new keyset, seals where the removed party reads: no design without a coordinator avoids it, and Departures are covered binds a node only once it knows. A removal that goes without its rotation (a self-removal, an `until` passing, a remover that may not rotate) where no node that may rotate ever syncs lasts for good, stated in the property.
