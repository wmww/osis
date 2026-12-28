# Keys: what could still be cut
> Summary: A few mechanisms of spec/keys.md that one change each might remove; every other rule of osis-keys, `State::read_roles` and `State::rests` has a test that fails without it.
> Priority: normal
> Tags: keys, tests, perm, spec

- **The bound on `n` and its case for a derived key recorded beside a new one** (spec/keys.md §14). Open first: what a floor above 0 on a thing whose only key is derived should do (`ThingKeys::within`).
- **A recorded derived key is current only while no key of the thing's own counts** (§4). It kept a node that could not judge the recording in step with one that could. With grants open both judge it, so it may be needless. Read, not modelled.
- **Frozen** (a key that can be neither counted nor failed, §14) and **Freezing** (recording a derived key, §2) are two things under one word, in spec and code (`Counts::Frozen`, `KeyWriter::freeze`).
- **The direct mark** (spec/permissions.md §1.4) is a wire field for one ambiguity: issues/spec-rewrite.md, 49.
- **A false derived record** (§2 Freezing) is void only where the node can derive the key: a derived key's ID covers its check and base, not its `kem`. An ID covering the `kem` too would make a false one a key like any nobody opens, and the rule would go.
- **The key actor that signed a key counts as reading where an actor on the way has no record held** (`State::reads_standing`). The spec has no such rule. A grant to a thing whose making is not held gives nothing (spec/validity.md §1.4 Making), and a making is judged only with the record, so no such actor is among those that read. No test of osis-engine or osis-sync reaches the line. It can go.

Looked at and staying: **held beside** (spec/commits.md §2; osis-keys `what_a_writer_read_by_is_held_beside_its_basis`); **a path ends where it gives nothing** (§4 Unjudgeable), which keeps a stranger's junk path from pending for good.
