# `keys::swapped::in_a_removal` passes by its random stream
> Summary: The engine test fails for most random streams: a node serves the thing's first admin a role that the test's own log gives it in no reading; untraced whether the node or the log is wrong.
> Priority: normal
> Tags: tests, perm, keys

A hostile admin's removal is signed again with each ID swapped for each other, all with one `ts`, so which of the many takes effect turns on their IDs. Drawing 1 to 6 more random bytes ahead of each commit, the test failed for 5 of 6 on the branch before grants were marked, and it fails with the stream as it is now:

`party 2 serves party 0 by Read on t, which it has in no reading` (core/engine/tests/it/keys.rs, `shared`).

Cause not traced. One guess: `Ears::served` tries the sides of crossed pairs alone, and with several crossed removals at one `ts` the node holds a reading that is none of those.
