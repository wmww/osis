# A top thing's epochs are not established in one order test
> Summary: In one `order::` world the node holds a thing's rotation commits and two read secrets, yet records no rotation for them and counts the thing outside its closure, where the model counts it in. One of them is wrong; no test fails.
> Priority: normal
> Tags: engine, keys, tests, keys-rethink

World: the test on two record-linked things in `git show 296dcb546f:core/engine/tests/it/order.rs` (deleted: its removal was refused, so it never ran what it named). Seen by a probe. Either the engine misses that the epochs are established (spec/keys.md §9; perhaps the trimmed delivery lacks a history box), or the secrets came from another commit's box and the model's `Walk` is too simple. Probe again first.

Not checked since cd98c8a456.
