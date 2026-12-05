# Found answers by the public's role on the sharing point, not on the thing
> Summary: A peer answers a Want with Found where the public holds a role on the thing's first sharing point (spec/sync-opens.md §4 Wanted; `Opens::answer_asks`). Where a record grant on the chain is lowered, the public reaches P but not the thing, and an asker with no role learns the thing is held and its record chain. Judging the public's role on the thing itself is equivalent wherever the thing is reachable and tighter otherwise.
> Priority: low
> Tags: security, sync, spec

Fix: `answer_asks` asks `answers_head` of the thing (its thing unit is synced there) and keeps P as the sharing point named; the spec says "on the thing". Untestable until `public::a_locator_naming_no_sharing_point_finds_its_target_by_wanting_it_*` (ignored) passes: a negative test passes as long as the public path is broken.
