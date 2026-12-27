# What a choice would do is not said whole
> Summary: `Osis::forks` lists per removal who would hold a role were it chosen, but not that the thing may stay pending all the same, with another question to answer, nor which things a fork inside an account holds up. An app cannot show those truthfully by it alone.
> Priority: normal
> Tags: osis, tess-call

Two people who removed each other, and a ring of three, can be shown as they are: each removal, by whom and of whom, and who would be in (in the ring, two are out). Two cases cannot:
- **One answer of several.** Bob and Carol each removed Alice, and she both of them. Choosing her removal of Bob leaves her and Carol's removals of each other open (spec/validity.md §5.2), so the thing stays pending. `Taking::roles` of that answer names Alice and Carol as admins, as if it were settled (seen in `a_second_answer_withdraws_no_first`, core/osis/tests/it/promises.rs). After it, `forks` lists the four removals as one fork, settled, and the two still open as another.
- **A fork inside an account.** `Taking::thing` is the account. That everything reached through it is pending shows only as each read fails with `Error::Pending`.

**Direction**: say on `Taking` whether the thing would be readable once it is chosen, and on a fork whether it is open. Both are at hand where `State::forks` tries each choice (core/engine/src/sides.rs). It changes the public API.
