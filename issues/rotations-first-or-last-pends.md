# Whether a dropped signal waits for its epoch depends on arrival order
> Summary: A signal joined under an epoch, then dropped because the settings keep no history, stays dropped when the epoch's rotation later shows that the epoch waits. Given the rotation first, the node holds the same signal waiting. Reads are alike; what is pending is not.
> Priority: normal
> Tags: engine, tests, purge

Test: `order::a_signal_dropped_out_of_history_pends_alike_in_either_order`, ignored on this issue. Cause checked: `apply::atomic::wait_again` takes back only parts still held.

The spec gives both outcomes: a fire's drop stands while it waits (spec/history.md §1), and only a purge or an expiry acts on a waiting part (§4). So settle the spec first. Fetching the part again cannot converge, as every holder drops it too. The convergent side: a waiting fire that is out of history goes, judged from its header and the settings alone. Tried in `apply::pend`: the part goes, but its commit stays pending. A pending commit left with only such parts has to go at once, as a purged one does.
