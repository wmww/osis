# The sync harness's end check skips worlds that moved after their last run
> Summary: osis-sync checks a whole world once, when it is dropped, but only if the world still stands where its last run left it. About twenty default tests end later, so what the cheaper per-unit check misses there goes unseen.
> Priority: low
> Tags: tests, sync

The whole check (`World::must_holds_at_end`, `harness/quiet.rs`) is there to catch an input the per-unit tracking does not follow. A test that ends on a commit, a clock jump or a disconnect skips it. Running such a world to quiet at drop does not work: it raises notifications the test never expects.

Directions: a whole check at the last quiet before such steps (keep what it needs, or check every quiet of such a world), or run a copy of the world and read no notifications. To list the tests, probe at drop.

Not checked since 4653748689.
