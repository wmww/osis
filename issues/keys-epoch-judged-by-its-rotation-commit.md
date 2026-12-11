# An epoch is judged by commits other than its rotation commit
> Summary: The path condition judges an epoch by whichever held commit makes it count, and finds its rotation commit by a record's dot a snapshot's writer chooses. Modelled (`ForkIntake`): a reader on a side its snapshot's writer never held waits for good, and (premise read, not probed) a keyless admin's `keys.0` snapshot forging a dot takes its own epoch in on its side or stalls an honest one. Direction: judge an epoch by its own rotation commit alone.
> Priority: normal
> Tags: keys, engine, security

spec/keys.md §1 (rotation commit of an epoch: the earliest record's dot), §9 Established (the path condition); `rotation::members::path_waits`, `apply::keys::refresh_intro`. Model: core/test/tla/forks/README.md (Which commits make an epoch count).

## Findings
- **A reader judging a snapshot apart from its writer waits for good** (modelled, `FI_built` fails `Live`). P, valid on a reader's side but holding admin there by a grant whose box keyset carries a lowering that side defeats (a second fight P never held), writes a `secrets.0` snapshot keying epoch 1; with an honest `keys.0` snapshot the pair covers epoch 1's rotation commit (spec/history.md §5), so the reader never fetches its header, judges P's path instead, and epoch 1 and every epoch listing it wait. No honest act owed unsticks it: nothing obliges a snapshot by the reader's side.
- **A forged dot picks the commit judged** (modelled under a premise read from code, not probed: a valid snapshot's copy of a record carries any dot its writer writes, and `refresh_intro` takes the earliest). Q, holding admin on its side by a grant across sides and no keys, writes a `keys.0` snapshot recording its own epoch with the dot of an earlier honest rotation commit the reader holds: that header is judged, rests, and Q's epoch is taken in (`FI_built_forge`, `NoGain` broken). Recording an honest epoch with the dot of a commit invalid there makes that epoch wait at its own rotator (`FI_built_forge_dos`). Q is valid on its side, so the snapshot is valid.
- Without forging the rule as built is safe at a reader on Q's side and at one with no side, and with write held before the fight Q's write rotations count (`FI_built_safe`, `FI_built_u`, `FI_built_w`).

## Direction
Judge an epoch by its own rotation commit alone, as `canon` does, which passes every invariant at all three readers with forged dots (`FI_canon*`); trusting the dot fails as built does (`FI_canonhdr`):
- The rotation commit of e is the earliest held commit whose own `keys.0` body writes e's record. A record's dot (a snapshot's copy) only names a commit to fetch; one whose body does not write e counts for nothing.
- e is established only with that commit's header held and its path resting. Re-writes and snapshots carry records and secrets and never stand in for it, so their stated paths decide nothing for keys.
- A snapshot covers that commit's header and `keys.0` part at a node only once an epoch established there supersedes e; until then it stays fetchable. Kept for keys (spec/history.md §4) already keeps its `secrets.0` part at holders meanwhile.

What goes: the "else of some other held commit" clause of §9; a snapshot's path stated for keys and the path half of `vouched_only` (spec/keys.md §9, "leaves out ... of a role for which its own stated path would not meet the path condition"); the per-snapshot-path question of issues/store-sides-found.md (an epoch's own side has one path).

Before building: probe the forged dot (an engine test: a hostile `keys.0` snapshot whose record names another commit's dot); if it reproduces, that part is critical. Check what else reads `epoch_intro` or a rotator by the record's dot (`Core::rotator`, floors, readers, certificates).
