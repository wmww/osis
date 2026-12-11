# A write two rotations back waits for good once the rotation between is covered
> Summary: spec/keys.md §9 takes a write in under an epoch listed by one taken in, but a `keys.0` compaction snapshot carries only current keysets, so a reader holding neither the superseded rotation commits nor any keyset of the epoch between has nothing listing the write's epoch, and an honest write there waits for good.
> Priority: normal
> Tags: engine, keys, spec

Cause checked: Carol rotates y's read to e0, Bob writes under it, Carol rotates to e1, then e2, and compacts `keys.0`. A reader holding e2's rotation commit, the snapshot and Bob's write, but not e0's or e1's rotation commit (superseded, so not kept for keys, spec/history.md §4, and covered by the snapshot), finds e1 listed by e2 and taken in, but no held keyset of e1 (`EpochInfo::listed` empty: the snapshot holds e2's keyset alone), so nothing takes e0 in. Reproducer: engine `rotation::tests_forks::repro_a_write_two_rotations_back_is_taken_in`. Today's peers keep those commits in practice (`drop_body` refuses them), so it shows only where a peer drops what the spec lets it.

The model passes where the build fails: `ForkIntake` `HSnap` writes a k0 record of every epoch ever recorded, each read with its true lists (`ep[f].lists`), so `TakenLive` (FI_taken) holds at MaxH 3. A k0 carrying only current records, and MaxH 4 (two rotations and both snapshots), should find it.

Direction: an epoch taken in for writes also takes in each epoch whose secret its rotation commit's own history box carries (the rotator's word in the same valid commit as its list, kept for keys with it), not waiting. An honest rotator's history box carries every established secret it holds, so the chain closes in one hop. A history add (any holder's) still takes nothing in.
