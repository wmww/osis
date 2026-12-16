# A late part on a destroyed thing: no test of the spec's wait
> Summary: spec/history.md §11 counts a part stamped after a thing's destruction as a part on an unknown thing (wait, or throw out and fetch again); no engine test checks that the engine does so rather than dropping it for good while the creation is held.
> Priority: low
> Tags: tests, engine

The retired held-model gave such a part MustDrop(Destroyed) while the creation was held, for purge and expiry alike; reads are the same either way. Check what the engine does with a hand world (a part stamped after the destruction, arriving after it), and make engine and spec say one thing.

Not checked since 36f94f987a.
