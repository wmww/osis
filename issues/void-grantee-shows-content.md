# A void grant's grantee shows content written after the lowering
> Summary: A grantee that held a void grant before the lowering voiding it keeps fetching and applying the thing's new content under the epoch it now holds for reading only, and shows it; reached by the lowering first, it fetches none. spec/keys.md §9 says nothing under a reading-only secret is shown.
> Priority: normal
> Tags: engine, sync, keys

Shape (probe on `rotation::tests_property::lowered_granter(false, early)`, cause untraced): peer 0 lowers admin A of M to reader; A, unaware, grants X read of M; X gets the grant before the lowering (`early`). Once the lowering arrives X holds M's read epoch n2 for reading only, as with the lowering first (`a_void_grants_secrets_are_opening_only_once_the_lowering_arrives`). Peer 0 then sets `x:r.0` on M under n2 and all sync: with `early`, X holds that commit and `get(M, x:r.0)` returns it, with `role_on(M)` `None`; without it, X never holds the commit and reads `None`. M is in X's closure both times.

Spec: §9 Reading-only secrets: such a secret "opens entries so they can be judged and proves an open to fetch them; nothing under it is shown as a value". So both the order dependence and showing the value are wrong. issues/keys-strict-model-leaks.md (A lowered admin's void re-grant) covers a hostile X reading it, not an honest X showing it.

Direction: find what still has the early X fetching and applying M's content (the sync units' view of how it holds M, or apply's opening, which tries reading-only secrets) and judge it by secrets held for a role, as the lowering-first X is.

Unchecked neighbour: lowered to writer instead, A's boxes stay valid while the grant is void, so X keeps n2 held for its role though no role gives it (the forced rotation supersedes n2, but it still counts toward how X holds M).
