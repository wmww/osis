# A reader founding a kept unit fetches blobs it keeps nowhere, per member
> Summary: since a reader keeps a store's naming of a kept unit until it comes to read the thing (spec/sync-opens.md §4 Asks), the new reader of `first.rs`'s closure founds the root's kept unit, and it and the minting node then fetch from each other blobs they hold no entry of at the end, more at 5n members than at n.
> Priority: normal
> Tags: sync, tests

`first::what_a_reader_fetches_and_drops_does_not_grow_spec_permissions_4` fails at first.rs:182 `fetched and not kept: {0: [4 blobs], 2: [2 blobs]} at n, {0: [11 blobs], 2: [9 blobs]} at 5n`. Node 0 fetched them from node 2, node 2 from node 0, each under a unit held read. Cause guessed: node 2 now holds the root's kept unit at readers (founded by node 1's naming, which it used to drop as it did not read the root yet), and what it logs or copies there makes both readers fetch and drop blobs per member. Which unit carries them, and whether the kept unit is dropped and founded again on the way (issues/kept-unit-at-reader-dropped-at-head-move.md), is unchecked.
