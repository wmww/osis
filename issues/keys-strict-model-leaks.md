# Small key leaks accepted as strict-model violations
> Summary: Two shapes where a removed party reads new content until something else rotates: a concurrently lowered admin's void re-grant, and a remover sealing a holder at a keyset made without knowing its own removal. Accepted; fix if a way without significant trade-offs appears.
> Priority: low
> Tags: security, keys

## A lowered admin's void re-grant
Admin P, concurrently lowered to reader, re-grants removed reader X. Wherever the lowering is held the grant is void, and a write that does not count is not pinned (notes/keys-establishment.md, Coverage), yet X keeps the key P boxed it until something else rotates read, for reading only once the lowering reaches it (spec/keys.md §9 Reading-only secrets), though it took it for its role if the grant came first; a hostile X keeps the bytes. Lowered to writer instead, the void grant counts and forces a rotation. P, still a reader, could hand X the key anyway. The rotation property allows it (`left_reading`; tests `a_grant_reaching_its_grantee_before_its_lowering_leaves_it_reading`, `the_lowered_granters_removal_shuts_its_grantee_out`). The same holds for a reader's may-grant grant on a derived role made void (its freeze boxes are reader boxes, which count for nothing while the grant is void, and its frozen keyset counts for nothing, so the role stays derived, spec/keys.md §3 Derived and boxed roles). Model: Cover.tla C_regrant_reader (retired; git history) (fails `NoLeak`, run as the accepted case); test `invalid_grant_box_judges_nothing`.
- Rejected for cost: pinning void re-grants by readers (any reader forces one rotation per junk commit); one rotation per lowering (a recursive rule over how P got its roles).

## A remover sealing to an ignorant fork
An admin of M through a keyless grant removes P from M, then seals A to a keyset of M made by another admin unaware of the removal but ordered after it. P reads A's new content, even after being removed from A directly, until M's knowing keyset reaches A's writers. The sealer cannot tell: rotation commits carry no frontier, and a rotation's names are inside its history box (notes/keys-holders.md, Judged by order).
- Unstudied option: compute the names digest of the lowerings on M ordered before the keyset with and without the departure; a match proves knowing or ignorance.
