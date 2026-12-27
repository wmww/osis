# A rotation of an account's keys names every shared thing again to those outside it
> Summary: Who shares things with an account and was shown none of its nodes' grants counts them as it by key proof alone, so when its keys rotate, a node that has not the new key yet loses and regains every shared thing on that connection: names grow with the things.
> Priority: normal
> Tags: sync, keys, perm

A follower of an actor counted the actor's nodes as it by the actor's log (spec/sync-opens.md §3), so a rotation took nothing back. The log now shows only those who signed role commits of it (issues/permissions-unit.md, which ends this), so most count by their key proof, which ends when the keys change (spec/sync-opens.md §2). A node challenged before it holds the new key answers out of date, and the verifier takes back each thing the two share, then names each again once proven.

Counted by `rotation::a_removed_device_costs_the_others_the_same_at_n_and_10n` (osis-sync), disabled on this issue: removing a device names 35 units at 2 things and 97 at 20, 35 at both before. Messages, blobs fetched again and deliveries do not grow.

**Direction**: what rested on a proof made over keys that were current until now is not taken back at an answer out of date, but only held still, until the peer proves the new keys or a time passes; a removed device then learns by that time, not by the answer.
