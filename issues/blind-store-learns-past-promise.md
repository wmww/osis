# What blind stores and readers learn beside what they should
> Summary: A node keeping things in a blind store sees which of them one commit touched, and a commit's header names every thing and aspect it wrote to a reader of any one of them. For Tess: hold to the promise and pay for it, or promise less?
> Priority: normal
> Tags: tess-call, security, sync, spec, crypto

The promise is that a blind store learns the grants, as which actor each entry was stamped, and counts, sizes and timing, "and nothing of the other things in the kept unit" (spec/sync-store.md, Properties). By reading the spec, more shows. No model checks it.

1. **Things linked at rest.** A commit on several things is one blob, kept once and wrapped under each thing's unit. So a store that keeps both things sees that one commit wrote both. To close it: encrypt anew for each unit, which costs that much more storage.
2. **Headers name everything.** Whoever reads one thing that a commit wrote sees the tids and aspects of all others it wrote. A purge request shows them even to an actor granted without history. To close it: **a header for each thing**. The signed part keeps what is of the whole commit and, for each thing, the salted hash of an entry (tid, aspects, purge items), sorted and padded; the entry goes sealed with that thing's copy. Open: a hostile writer could put in two entries for one thing, so that readers of different copies read different writes and nobody sees it. A tag equal for equal tids would show that, but lets whoever holds a copy and knows a tid test for it.
3. **An address is made of the tid alone**, so whoever knows a thing's tid, one put out of it among them, recognizes it wherever it is asked for.

**For Tess**, before alpha: hold the promise as written, and treat each of these as a fault to mend at its cost? Or promise less, and name what shows?
