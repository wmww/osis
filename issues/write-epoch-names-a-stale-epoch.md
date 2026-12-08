# A write's epoch is named at signing, sealed at logging
> Summary: The write-epoch header (spec/wire.md §4 field 7) is fixed when the commit is signed, but the writer's own encryption picks its epoch when it logs; epochs move between, so the header can name an epoch the parts are not under, and a reader gates them on the wrong one. Reachable for honest writers; must be settled before forks piece 4 relies on the header.
> Priority: normal
> Tags: engine, keys, spec

spec/wire.md §4 says a writer names the epoch its first encryption seals under. The engine (`write::write_epoch`) names what `wrap_epoch` gives when the commit is built; `epoch_under` picks the section's epoch again at log time. They differ when:
- **A rotation is due**: the newest held epoch is blocked (spec/keys.md §11: it does not cover a departure the writer knows). The header names it; logging waits for the rotation and seals under the new epoch. This is the case the header exists for: under a fork, a write made after learning the fight but before the writer's rotation names the shared pre-fight epoch, so on the other side it counts though its parts are under an epoch excluded there (ForkSeed `FS_open`, `Readable`). Repro: in `rotation::tests_left_out`'s world, Bob takes P's packages, writes on Y, then runs `role_duties`: his header names Y's epoch n=2, his parts go under n=3, and Dave, with n=3 waiting, applies the write.
- **A holder not boxed** in the current epoch names it, then seals under whatever it holds when it logs.
- **A rotation arrives** between the write and its logging (offline writes): the header names the older epoch, the parts go under the newer.

A writer that may not rotate has no epoch it can name at signing in the first case. Ways out to weigh: the writer's own sealing under the named epoch or not at all (then a write made while blocked is never logged); building the commit only once the thing's epoch is unblocked; or a reader rule gating on the epochs its sections opened under, the header only where none did (copies).

Related, hostile writers: the header is the writer's claim and nothing checks it against the sections. A false name (an unknown epoch, one established at the reader) lets a part apply under an epoch that waits, which is no worse than before the header. A part whose named epoch is unknown applies and is not judged again when that epoch later arrives waiting, so readers that held the same commits in another order differ while it waits.
