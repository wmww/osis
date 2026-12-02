# No test reaches a blob section left unopened while its part is held
> Summary: `Engine::blob_awaits_secrets` counts every unopened section, held part or not, so an entry stays parked under a thing whose part it holds from another blob and later loses. No test fails with the held parts left out (`&& self.body_missing(..)`): not the sync suite's opens/deposits/keep/holding tests, not 6 seeds of the differential. A second blob of a commit opens every section it holds a secret for (a commit over T1 and T2, T1 read first, T2 granted later: the T2 blob opens both), so the corner needs a section the node cannot open while it holds that part (a certificate copy, a D epoch not yet established); build that by hand, or show it cannot happen and drop the clause.
> Priority: low
> Tags: sync, tests
