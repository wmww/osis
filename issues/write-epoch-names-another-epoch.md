# A write's epoch is named at the write, sealed at logging
> Summary: A content commit's write epoch (spec/wire.md §4 field 7) is fixed when the commit is made, but the writer's own encryptions choose their epoch at each logging (spec/crypto.md §4 Section), so the header can name an epoch the parts are not under and a reader gates them on the wrong one. Harmless until forks piece 4 reads the header to exclude parts; must be settled first.
> Priority: normal
> Tags: engine, keys, spec

A writer that may rotate rotates first when its newest held epoch is blocked (engine `write::ready_to_write`, spec/keys.md §11 Writing), so at the write it names the epoch it would seal under. The two still differ when:
- **The writer holds no current read epoch**: a grantee whose box or the thing's keyset has not arrived, or a writer left unboxed (a rotator that did not know its grant, a lockout rotation). It names the newest current epoch, or its newest held one, and seals under whatever it holds when it logs.
- **The writer may not rotate** (its role only through a keyless grant or a closed thing; a derived epoch whose mint admin it may not rotate) while a departure it knows is uncovered: it names the blocked epoch, and its logging waits for a rotator's newer one.
- **A rotation arrives** between the write and its logging (offline writes): the header names the older epoch, the parts go under the newer.

Not an option: refusing such writes (`Permission` until an unblocked epoch is held). Honest sim nodes and an account test hit it at once: writes on things a node may write must succeed locally.

Not an option alone: the writer's own sealing under the named epoch. Fine for the third case (the write predates what it learns), but in the first two it would seal a write made knowing a departure under an epoch the departed party holds.

Options:
- Defer building: hold the write as an unsigned local write, shown locally, built and signed once an unblocked epoch is held; sealed under what it names. A new concept (stamp and commit ID set late, its order against later writes).
- Readers gate on the epochs a part's sections opened under, the header only where none did (copies); forks piece 4 excludes by those.
- Let a writer holding no read secret rotate: needs a rotation readable through its boxes alone; a spec change, and leaves the may-not-rotate case.


## Choice (Tess)
A write the writer cannot yet seal under a current unblocked epoch is held as a local write, shown locally, and built, sealed and signed once the writer holds such an epoch, so the header always names the sealing epoch. Building: `davit-deferred-writes`.

Refined (Tess: eliminate the case structurally where possible): a writer that may rotate and holds no current epoch rotates first (a Before-encrypting trigger); a node holding no read secret of a thing does not hold its content, so its write is NotHeld until keys arrive (the existing can't-hold-what-it-can't-read rule); a keyless-path writer blocked by a known departure is refused (an accepted edge case, low issue). No held writes.
