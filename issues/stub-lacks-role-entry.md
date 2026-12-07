# A stub followed through a kept-unread thing lacks a role entry
> Summary: In osis-sync `reach::a_reader_holding_a_removal_on_the_path_logs_it_in_the_unit`, Carol (keeping T unread) follows O as a stub but at the end lacks X's grant of A on O (a `roles.0` part of O), so she never follows A as a stub, though spec/sync-set.md §2 Stubs has her follow O's role entries and every holder on O's roster.
> Priority: normal
> Tags: sync, engine, tests

**Seen** (a probe at the end of `thief(true)`, core/sync/tests/it/reach.rs): Eve and Alice hold 3 commits on O: its minting, X's grant of A write on O (`roles.0`, `secrets.0`) and O's rotation carrying the removal. Carol holds the minting and the rotation only; `why_kept(O)` at Carol: rooted as a stub (node root, reach, T, stub O). A at Carol: held only as what the pass brought.

**Why it matters.** A stub's role entries are what a node judges its roles and the roster below by; one missing leaves the things below it unfollowed. The removal itself now stays at Carol whatever she follows (spec/history.md §12: a thing naming a commit on it).

**Cause** not checked: whether O's stub unit is never served to Carol (her sources: Eve, Alice), or the entry arrives and goes.
