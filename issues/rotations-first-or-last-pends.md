# Whether a dropped signal waits depends on arrival order
> Summary: A signal dropped because the settings keep no history stays dropped when what arrives later shows that its part should wait (a grant of its path gone or undecided). Given that first, the node holds the same signal waiting. Reads are alike; what is pending is not.
> Priority: normal
> Tags: engine, tests, purge

Found while a part could wait for its key, which none does any more: check first whether a wait that is left shows it. No test.

The spec gives both outcomes: a fire's drop stands while it waits (spec/history.md §1), and only a purge or an expiry acts on a waiting part (§4). The convergent side: a waiting fire that is out of history goes, judged from its header and the settings alone. Tried in `apply::pend`: the part goes, but its commit stays pending; one left with only such parts has to go at once.
