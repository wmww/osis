# A record-only top's read epochs never establish at the order harness's node
> Summary: In `order::a_removal_ordered_before_a_forgery_is_evidence_on_two_record_linked_things` the node under test holds a top thing's record, its three valid role commits (`keys.0`, `roles.0`, `secrets.0`), two read secrets and a node-root strong to it, yet records no rotation for either read epoch, so the thing counts as having only derived epochs and outside its node closure, where `held::Walk` counts it in. Which is right needs spec/keys.md §9 Established and current read against those commits.
> Priority: low
> Tags: engine, keys, tests

No test fails either way: the model judges the thing's content absent. Seen by a probe in the held-model comparison (since removed) printing, per thing, the model's closure against the engine's, the held commits and the epochs (`rotations` empty at both read epochs).

To do: find whether the role commits are the rotations of the held epochs (then the engine misses establishment, perhaps because the trimmed delivery's `secrets.0` part lacks the keyset epoch's history box), or whether the held secrets came from another commit's box (then `Walk` must model establishment, or skip such things). Re-probe before working on it.
