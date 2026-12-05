# A locator's found target is dropped before the locator reaches it
> Summary: osis-sync `public::a_locator_naming_no_sharing_point_finds_its_target_by_wanting_it_*` (ignored) fails at public.rs:364 `read by the locator` None: node 1 is found D within X, receives X's and D's commits, drops them all at a pass end before X's public grant arrives, never reaches D, and gives the locator up at its follow time.
> Priority: normal
> Tags: sync, engine, tests

Cause checked by `OSIS_SYNC_TRACE=1`: the batch holding D's record and X's role entries arrives, a complete pass ends (`settle_needs`), and nothing at node 1 needs X or D (a locator being redeemed roots nothing, spec/commits.md §5 What a held thing needs), so all four commits go; X's public grant arrives after, alone. Nothing brings the dropped commits again (no further pass; `SyncMemo::dropped`-like suppression guessed), so `Engine::reaches(D)` never holds. Related: issues/arrivals-judged-at-any-pass-end.md (the pass that ends is not the one that brought them).

A second gap, guessed: `Engine::wants` stops wanting a locator's target once its record is held, which drops the found chain (X) from the sync set; spec/sync-set.md §5 wants it until the locator reaches the target and the node closure holds it. Changing it alone did not make the test pass.

Once it passes, it is the positive half for opens' `the_public_finds_a_wanted_thing_by_its_role_on_the_thing_*` (the public's role judged on the thing, not on its sharing point) in a real world.
