# Keys: what could still be cut
> Summary: Every rule of osis-keys, `State::read_roles` and `State::rests` has a test that fails without it but one (a leave's standing); a few mechanisms remain that one change each might remove.
> Priority: normal
> Tags: keys, tests, perm, spec

## Kept with no test
- **A leave stands by the grant it opens** (`State::leave`, in `read_roles`). It is the one definition of a standing end (spec/commits.md §2 Basis) for the end judged by its header; read as always standing, leaves would be the one end exempt. It decides only where a leave stands on one side of a fork alone, which no keys test builds. A test needs that fork: a grant put on one side only, left, then a rotation over the leave.

## What could still be cut
- **The bound on `n` and its case for a derived key recorded beside a new one** (spec/keys.md §1). A derived key's record with `n` 0 needs no case. Needs: what a floor above 0 on a thing whose only key is derived should do (`ThingKeys::within`), which is the open question of floors through an actor.
- **Held beside** (spec/commits.md §2) stays: held_beside.py fails with one list. No other answer to its case was found.
- **Frozen** (a key that can be neither counted nor failed, spec/keys.md §1) and **Freezing** (recording a derived key, §2) are two things under one word, in spec and code (`Counts::Frozen`, `RoleLog::freeze`, `KeyWriter::freeze`). For the renames.
- **`LOST_HEARD_WAIT_MS`** (spec/keys.md §12) is a picked time; **the direct mark** (spec/permissions.md §1.4) is a wire field for one ambiguity. Neither was studied.
- **A false derived record** (spec/keys.md §2 Freezing) is void only where the node can derive the key: a derived key's ID covers its check and base, not its `kem`. An ID covering the `kem` too would make a false one a key like any nobody opens, judged by Due alone, and the rule would go.
