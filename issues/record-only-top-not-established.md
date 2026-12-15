# A top thing's epochs are not established in one order test
> Summary: In one `order::` world the node holds a thing's rotation commits and two read secrets, yet records no rotation for them and counts the thing outside its closure, where the model counts it in. One of them is wrong; no test fails.
> Priority: low
> Tags: engine, keys, tests

World: `order::a_removal_ordered_before_a_forgery_is_evidence_on_two_record_linked_things`. Seen by a probe. Either the engine misses that the epochs are established (spec/keys.md §9; perhaps the trimmed delivery lacks a history box), or the secrets came from another commit's box and the model's `Walk` is too simple. Probe again first.
