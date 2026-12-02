# A new unit's judgements vary with n
> Summary: osis-sync `read::a_new_unit_judges_nothing_again_under_the_others` (ignored) fails: the judgements for one more thing made, written and granted (told by a locator) after n others differ with n without growing with it: (128, 12) at n = 1, (126, 13) at n = 10, (180, 22) at n = 3 and (176, 22) at n = 6; n = 1 and 10 give the same on every run.
> Priority: normal
> Tags: sync, tests

`judged_per_unit(n)` counts `read: judged` and `read: judged unchanged` at both nodes for `[New, Write, Grant(told), Run]` after n such rounds. Failing assertion: `(judgements, unchanged) for a new unit grow with the units read`, left `[128, 12]`, right `[126, 13]`. The extra judgements at some n are the bug to find (a pair judged again when a row it read lands in a later follow, as `an_event_on_one_unit_judges_what_it_moved` describes, would be bounded, not +50); the grantee follows the new thing's unit from the locator before its grant arrives, which a grant announced by fire did not.
