# A writer with no unblocked epoch is refused
> Summary: A content write is encrypted under its write epoch when made (spec/keys.md §11 Writing), so a writer holding no current read epoch that is unblocked at it, and unable to rotate to one, gets `Permission` instead of writing locally and logging later: a writer left unboxed at the current epoch, or one that may not rotate while a departure it knows stands uncovered.
> Priority: normal
> Tags: engine, keys, tess-call

Who is refused (engine `write::ready_to_write`):
- **A writer that may rotate** (write or above through a grant with key access): never for a due rotation or finalize; it rotates first in the write's step, offline too, ephemeral writes included (`an_ephemeral_write_with_a_rotation_due_rotates_first`). Cost: a rotation commit before the write.
- **A writer left unboxed** at the current epoch (a rotator that did not know its grant, a lockout rotation): holds no current epoch, and cannot rotate, since a rotation's wrap needs a read secret (spec/keys.md §4 Rotating needs only the role). Refused until a holder re-seals it or rotates boxing it, which a holder does before its own next write there (spec/keys.md §14 Re-seal; a Stranded message, spec/sync-status.md §4, asks it). Passes with role duties alone did not heal it in a LocalPeer probe. `a_writer_left_unboxed_waits_then_writes_through_different_holders_in_one_commit`.
- **A writer that may not rotate** (its role only through a keyless grant or a closed thing; a thing with derived epochs whose blocked mint admin it may not rotate): refused while a departure it knows is uncovered, until a rotator's epoch reaches it.
- A fresh grantee is boxed by its grant commit, so it has no window.

Before, each of these wrote locally and logged once unblocked; the header then named an epoch the parts were not under.

Options:
- Keep the refusal: `Permission` as for any input writing needs that has not arrived; apps retry. Simple; the header invariant holds.
- Defer building: hold the write as an unsigned local write, shown locally, built and signed once an unblocked epoch is held. Keeps both, at the cost of a new concept (stamp and commit ID set late, its order against later writes).
- Let an unboxed writer that may rotate rotate without a read secret: needs a rotation readable through its boxes alone; a spec change.
- Not an option: naming the blocked epoch and sealing later under another (forks exclude parts by the header).
