# An undo's debug check fails by what ran before it in the thread
> Summary: `history::paged::an_undo_reaches_into_a_fill` fails in `check_revert` (core/engine/src/undo/mod.rs, "the state before at its positions reads present otherwise") when the plain half of `check_in_pages` runs fewer ways first; the paged half is the same history either way.
> Priority: normal
> Tags: engine, tests

Seen on ballast-simple-keys: in `check_in_pages` (core/engine/tests/it/history/node.rs), check the plain history by `REORDERED` instead of `WAYS`. The paged history then fails in its node keeping every body, after `pass(LATER)`, at `Node::shown` -> `Engine::check_revertible` -> `check_revert` (left false, right true). With every way run on the plain history first it passes. Nothing the paged half plays differs, so its outcome depends on process or thread state left by earlier work: a guess, a memo read missed that the debug comparison (`Checks`) samples by a global counter, or something kept per thread (`stage()`, `PageParams::set_test`). Cause untraced. Direction: replay with the change above, compare the two reads `check_revert` makes, and find which one a fresh engine reads otherwise.
