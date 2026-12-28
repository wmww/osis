# An undo's debug check fails by what ran before it in the thread
> Summary: Engine `history::paged::an_undo_reaches_into_a_fill` fails in `check_revert` (core/engine/src/undo/mod.rs) when the plain half of its test runs fewer ways first, though the paged half plays the same history. Untraced.
> Priority: normal
> Tags: engine, tests

In `check_in_pages` (core/engine/tests/it/history/node.rs) check the plain history by `REORDERED` instead of `WAYS`: the paged one then fails at the node keeping every body, after `pass(LATER)`, in `Engine::check_revertible` -> `check_revert` (left false, right true). Guess: a memo read missed that the debug comparison (`Checks`) samples by a global counter, or something kept per thread (`stage()`, `PageParams::set_test`). Next: compare the two reads `check_revert` makes, and find which one a fresh engine reads otherwise.
