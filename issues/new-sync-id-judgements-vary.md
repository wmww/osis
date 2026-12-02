# A new sync ID's judgements vary with the run
> Summary: osis-sync `read::a_new_sync_id_judges_nothing_again_under_the_others` (ignored) fails: the judgements for one more thing made, written and granted (told by a locator) after n others are (128, 12) at n = 1, 2, 10 but (180, 22) at n = 3 and (176, 22) at n = 6: not growth with n, but about 50 extra judgements in some runs.
> Priority: normal
> Tags: sync, tests

`judged_per_sync_id(n)` counts `read: judged` and `read: judged unchanged` at both nodes for `[New, Write, Grant(told), Run]` after n such rounds. Failing assertion: `(judgements, unchanged) for a new sync ID grow with the sync IDs read`, left `[128, 12]`, right `[126, 13]`. The extra judgements in some runs are the bug to find (a pair judged again when a row it read lands in a later follow, as `an_event_on_one_sync_id_judges_what_it_moved` describes, would be bounded, not +50); the grantee follows the new thing's sync ID from the locator before its grant arrives, which the grant signal it replaced did not.
