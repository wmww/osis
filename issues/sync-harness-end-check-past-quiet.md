# The sync harness's end check skips worlds that moved after their last run
> Summary: osis-sync checks a whole world once, as it is dropped, but only if it still stands where its last run left it. About twenty default tests end on a commit, a clock jump or a disconnect, so what the per-unit check misses there goes unseen.
> Priority: low
> Tags: tests, sync

`World::must_holds` (`harness/quiet.rs`) catches an input the per-unit tracking does not follow. Running such a world to quiet at drop raises notifications the test never expects. Directions: a whole check at the last quiet before such steps, or run a copy and read no notifications.

Not checked since 4653748689.
