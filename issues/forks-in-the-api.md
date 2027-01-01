# The API says too little of a fork
> Summary: `Osis::forks` lists per revoke who would hold a role were it chosen, but not that the thing may stay pending all the same, nor which things a fork on an account holds up. Two questions for Tess on its shape.
> Priority: normal
> Tags: osis, tess-call

- **One answer of several.** Bob and Carol each revoked Alice, and she both of them. Choosing her revoke of Bob leaves her and Carol's revokes of each other open (spec/validity.md §5.2), yet `Taking::roles` of that answer names Alice and Carol as admins, as if it were settled (seen in `a_second_answer_withdraws_no_first`, core/osis/tests/it/promises.rs).
- **A fork on an account.** That everything reached through it is pending shows only as each read fails with `Error::Pending`.

**For Tess**, as both change the public API:
1. Say on `Taking` whether the thing would be readable once it is chosen, and on a fork whether it is open? Both are at hand in `State::forks` (core/engine/src/sides.rs).
2. Low: make forks a value on the node root, read and watched like any data, in place of the call `forks()`? Against it: every side taken becomes a commit, and it needs a limit, as a revoked admin can sign any number of forks.
