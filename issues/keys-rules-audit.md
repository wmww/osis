# Keys: what could still be cut
> Summary: A few mechanisms of spec/keys.md that one change each might remove; every other rule of osis-keys, `State::read_roles` and `State::rests` has a test that fails without it.
> Priority: normal
> Tags: keys, tests, perm, spec

- **The bound on `n` and its case for a derived key recorded beside a new one** (spec/keys.md §14). Open first: what a floor above 0 on a thing whose only key is derived should do (`ThingKeys::within`).
- **A recorded derived key is current only while no key of the thing's own counts** (§4). It kept a node that could not judge the recording in step with one that could. Both hold the thing's grants and so judge it alike, so it may be needless. Read, not modelled.
- **Frozen** (a key that can be neither counted nor failed, §14) and **Freezing** (recording a derived key, §2) are two things under one word, in spec and code (`Counts::Frozen`, `KeyWriter::freeze`).
- **A false derived record** (§2 Freezing) does not count where the node derives another key at that base (§14). But a key's ID covers its check, a derived one's too (spec/wire.md §7), so a false record is of a key nobody opens, and the rule may be needless.

Looked at and staying: **held beside** (spec/commits.md §2; osis-keys `what_a_writer_read_by_is_held_beside_its_basis`).
