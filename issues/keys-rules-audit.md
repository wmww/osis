# Keys: rules with no test, and what could still be cut
> Summary: Removing each rule of osis-keys in turn left three with no failing test in osis-keys or the engine's key tests, and reading the design whole left a few mechanisms that one change each would remove.
> Priority: normal
> Tags: keys, tests, perm, spec

## Rules nothing tests
Each was removed alone; osis-keys' tests and the engine's `keys::` tests passed.
- **A record not held is not current only once a pass has ended without it** (spec/keys.md §4 Due; `judge::asked`, `Roster::passed`). Without the wait a node rotates on a record still on its way. Counting an unheard key as current for good is caught; the wait is not. Test: a write made in the middle of a pass that has brought a box and not yet the record it is sealed to makes no rotation.
- **A box sealed to a key that does not count is not there** (spec/keys.md §1; `ThingKeys::add`). core/test/tla/keys/fork_above.py shows the fault (`anybox`: a hostile writer's boxes sealed to the other side's keys cost a side a rotation each); no Rust test does.
- **A key whose record is gone has the floor of a key that carries it** (spec/keys.md §8; `ThingKeys::floor`). Without it a spent key made after a grant without history reads as floor 0, the next rotation carries only its roles secret, and a reader granted with history later loses what was written under it. Test: grant without history, two rotations, drop the spent parts, rotate, grant with history, read.

## What could still be cut
- **A removal that says retain** is a grant written anew with `until` 0 (spec/permissions.md §2.2), read back by `says_retain` in every function that reads a roster for keys (a dozen places in the engine). One bit beside the ended actor's name in the header would say it, and the second encoding would go. Needs: the wire field, osis-perm, a model with a liar only if the bit can disagree with the part.
- **The bound on `n` and its case for a derived key recorded beside a new one** (spec/keys.md §1). A derived key's record with `n` 0 needs no case. Needs: what a floor above 0 on a thing whose only key is derived should do (`ThingKeys::within`), which is the open question of floors through an actor.
- **Held beside** (spec/commits.md §2) stays: held_beside.py fails with one list. No other answer to its case was found.
- **Frozen** (a key that can be neither counted nor failed, spec/keys.md §1) and **Freezing** (recording a derived key, §2) are two things under one word, in spec and code (`Counts::Frozen`, `RoleLog::freeze`, `KeyWriter::freeze`). For the renames.
- **`LOST_HEARD_WAIT_MS`** (spec/keys.md §12) is a picked time; **the direct mark** (spec/permissions.md §1.4) is a wire field for one ambiguity. Neither was studied.

## Not done
The engine's keys/ was read, not taken apart. `State::rests` and `State::read_roles` each hold several rules (what a key rests on across things; valid, bounded, closed, frozen, false derived record) that no test reaches one by one.
