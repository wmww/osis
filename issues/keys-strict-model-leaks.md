# A removed party reads new content until something else rotates
> Summary: Three shapes in which a removed party still gets a key: a void re-grant by an admin lowered at the same time, a seal to a keyset made without knowing the removal, and things holding roles in a ring. Bugs that block nothing; fix each where a practical way appears.
> Priority: low
> Tags: security, keys, keys-rethink

- **A lowered admin's void re-grant.** P, lowered to reader elsewhere at the same time, grants the removed reader X again. The grant is void where the lowering is held, and forces no rotation, so X keeps the key P gave it until read rotates for another reason. An honest X holds it for reading only; a hostile one keeps it (issues/void-grant-secret-status.md). P, still a reader, could pass on the key anyway. Rejected: a rotation for each void re-grant (any reader could force them); a rotation at every lowering.
- **A seal to an ignorant keyset.** An admin removes P from M, then seals A to a keyset of M that another admin made later without knowing of it. P reads A until M's knowing keyset reaches A's writers. The sealer cannot tell: a rotation's names are inside its history box. Not studied: comparing the digest of names with and without the departure.
- **Roles in a ring.** A party removed from one thing of a ring may open the others' epochs until a writer holding the whole ring has rotated them (spec/keys.md §12).

Not a bug: a writer that has not heard of a removal seals where the removed party reads. No design without a coordinator avoids that.
