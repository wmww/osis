# Keys: what could still be cut
> Summary: Every rule of osis-keys, `State::read_roles` and `State::rests` has a test that fails without it; a few mechanisms remain that one change each might remove.
> Priority: normal
> Tags: keys, tests, perm, spec

## What could still be cut
- **The bound on `n` and its case for a derived key recorded beside a new one** (spec/keys.md §1). A derived key's record with `n` 0 needs no case. Needs: what a floor above 0 on a thing whose only key is derived should do (`ThingKeys::within`), which is the open question of floors through an actor.
- **Held beside** (spec/commits.md §2) stays: with one list a writer cannot say it read what a held role commit rests on (osis-keys `what_a_writer_read_by_is_held_beside_its_basis`). No other answer to its case was found.
- **A recorded derived key is current only while no key of the thing's own counts** (spec/keys.md §4). It kept a node that could not judge the recording counting the same keys as one that could. With grants open both judge it, so it may be needless: a recorded key beside a rotation would be one more concurrent key. Read, not modelled.
- **A path ends where it gives nothing** (spec/commits.md §4 Unjudgeable) was also there to hide grants. It still keeps a stranger's junk path from pending for good.
- **Frozen** (a key that can be neither counted nor failed, spec/keys.md §1) and **Freezing** (recording a derived key, §2) are two things under one word, in spec and code (`Counts::Frozen`, `KeyWriter::freeze`). For the renames.
- **`LOST_HEARD_WAIT_MS`** (spec/keys.md §12) is a picked time; **the direct mark** (spec/permissions.md §1.4) is a wire field for one ambiguity. Neither was studied.
- **A false derived record** (spec/keys.md §2 Freezing) is void only where the node can derive the key: a derived key's ID covers its check and base, not its `kem`. An ID covering the `kem` too would make a false one a key like any nobody opens, judged by Due alone, and the rule would go.
