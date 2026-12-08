# A writer with no unblocked epoch is refused
> Summary: A content write is encrypted under its write epoch when made (spec/keys.md §11 Writing), so a writer holding no current read epoch unblocked at it, and unable to rotate to one, gets `Permission` instead of writing locally and logging later: a grantee whose keys have not arrived, a writer left unboxed, one that may not rotate. Honest sim nodes hit it at once; four sim scenarios fail on it, and two `order` property seeds fail since it.
> Priority: critical
> Tags: engine, keys, tests, tess-call

Who is refused (engine `write::ready_to_write`):
- **A writer that may rotate** (write or above through a grant with key access) and holds a current read secret: never for a due rotation or finalize; it rotates first in the write's step, offline too, ephemeral writes included (`an_ephemeral_write_with_a_rotation_due_rotates_first`). Cost: a rotation commit before the write.
- **A grantee whose role arrived before its keys** (the grant applied, its box or the thing's keyset not yet received or opened): holds no current read epoch, so names none, and cannot rotate (a rotation's wrap needs a read secret, spec/keys.md §4 Rotating needs only the role). The sim's random writes pick things a node holds with role write: `two_nodes`, `three_random`, `crash_restart` and `remove_while_writing` fail with `needs Write` (tools/known_failures.txt).
- **A writer left unboxed** at the current epoch (a rotator that did not know its grant, a lockout rotation): as above, until a holder re-seals it or rotates boxing it, which a holder does before its own next write there (spec/keys.md §14 Re-seal; a Stranded message, spec/sync-status.md §4, asks it). Passes with role duties alone did not heal it in a LocalPeer probe (`a_writer_left_unboxed_waits_then_writes_through_different_holders_in_one_commit`).
- **A writer that may not rotate** (its role only through a keyless grant or a closed thing; a thing with derived epochs whose blocked mint admin it may not rotate): while a departure it knows is uncovered, until a rotator's epoch reaches it.

Since the refusal (f34ae07d13), `order::held_set_decides_plain` fails at seed 158330171871 (`applied by a full scan, missed by the wakes`) and `_exhaustive` there (`shows other than the node keeping every body`, addenda); untraced, listed in tools/known_failures.txt.

Each of these wrote locally and logged once unblocked while the header could name an epoch other than the one its parts went under.

Options:
- Keep the refusal: `Permission` as for any input writing needs that has not arrived; apps retry, and the sim's writes take it as they take `UnknownThing`. Simple; the header invariant holds. Users see writes fail on things they may write.
- Defer building: hold the write as an unsigned local write, shown locally, built and signed once an unblocked epoch is held. Keeps both, at the cost of a new concept (stamp and commit ID set late, its order against later writes).
- Let a writer holding no read secret rotate: needs a rotation readable through its boxes alone; a spec change.
- Not an option: naming one epoch and sealing under another (forks exclude parts by the header).
