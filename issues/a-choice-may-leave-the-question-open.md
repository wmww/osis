# What a choice in a fork would do is not said whole
> Summary: `Osis::forks` lists per revoke who would hold a role were it chosen, but not that the thing may stay pending all the same, with another question to answer, nor which things a fork on an account holds up.
> Priority: normal
> Tags: osis, tess-call

- **One answer of several.** Bob and Carol each revoked Alice, and she both of them. Choosing her revoke of Bob leaves her and Carol's revokes of each other open (spec/validity.md §5.2). `Taking::roles` of that answer names Alice and Carol as admins, as if it were settled (seen in `a_second_answer_withdraws_no_first`, core/osis/tests/it/promises.rs). After it, `forks` lists the four revokes as one fork, settled, and the two still open as another.
- **A fork on an account.** That everything reached through it is pending shows only as each read fails with `Error::Pending`.

**For Tess**, as it changes the public API: say on `Taking` whether the thing would be readable once it is chosen, and on a fork whether it is open. Both are at hand in `State::forks` (core/engine/src/sides.rs).
