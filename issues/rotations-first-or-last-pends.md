# Whether a dropped signal waits depends on arrival order
> Summary: A signal taken in, then dropped because the settings keep no history, stays dropped when what arrives later shows that its part should wait (a record or grant of its path gone or undecided). Given that first, the node holds the same signal waiting. Reads are alike; what is pending is not.
> Priority: normal
> Tags: engine, tests, purge

Found while a part could wait for its key; a key no longer holds a part back (spec/commits.md §4 Apply), so whether any wait left shows it is to be checked first. No test.

The spec gives both outcomes: a fire's drop stands while it waits (spec/history.md §1), and only a purge or an expiry acts on a waiting part (§4). So settle the spec first. Fetching the part again cannot converge, as every holder drops it too. The convergent side: a waiting fire that is out of history goes, judged from its header and the settings alone. Tried in `apply::pend`: the part goes, but its commit stays pending. A pending commit left with only such parts has to go at once, as a purged one does.
