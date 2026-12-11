# A node reads a write a later one replaced
> Summary: `promises_hold_of_any_history_plain` seed 109892737406 fails on main (before and after the notifications change): `crdt-ops: node 0 reads w:b.0 = 6 of .., which a later write replaced` (world/check.rs:75). Untraced; the history has a fork, removals, lost devices and a failed device.
> Priority: critical
> Tags: tests, engine

Replay: `OSIS_WORLD_START=109892737406 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`. Fails at 8a1cb76c12, 3ef3424979 and c8379b12d7; found by the `notify` gate. Not shrunk; the 68-step script the run prints:

`[Mint(0), Write(0, 0, 1), Contact(1, 2), Share(0, 0, 2, Write), Share(0, 0, 0, Admin), Write(2, 0, 0), Advance(2158050), Remove(0, 0, 2), Advance(1766029), Write(0, 0, 1), Offline(0), Share(0, 0, 0, Write), Offline(2), Advance(360415), Share(0, 0, 0, Admin), Write(0, 0, 0), Lose(0), Write(2, 0, 1), Offline(0), Share(0, 0, 2, Write), Write(0, 0, 0), Clear(0, 0, 1), Share(0, 0, 2, Admin), Mint(1), Write(1, 1, 1), Share(1, 1, 0, Admin), Write(0, 1, 0), Run, Lose(2), Share(1, 1, 0, Admin), Run, Advance(906452), Quiet, Share(0, 0, 0, Admin), Share(0, 0, 0, Write), Write(0, 0, 1), Device(0, 2, Fail), Share(1, 1, 0, Write), Write(0, 0, 1), Share(0, 0, 2, Sync), Lose(2), Remove(1, 1, 0), Share(1, 1, 1, Write), Share(1, 1, 0, Write), Lose(0), Fork(1, 1, 0, 55258), Write(0, 0, 0), Write(0, 0, 0), Remove(0, 0, 2), Write(0, 1, 1), Device(1, 2, Unsynced), Quiet, Share(0, 0, 0, Sync), Share(1, 1, 0, Write), Advance(1536148), Quiet, Share(0, 0, 1, Read), Write(0, 1, 0), Write(0, 1, 0), Write(0, 0, 0), Lower(1, 1, 0), Device(1, 1, Fail), Advance(950881), Device(1, 0, Unsynced), Share(1, 1, 0, Read), Share(1, 1, 1, Admin), Mint(2), Quiet]`

Disabled: `promises_hold_of_any_history_plain` (`#[ignore]` naming this issue); take the ignore out once fixed.

Direction: shrink (`driver::replay`), then decide whether the driver's expectation or the node is wrong (the fork on thing 1 and `Lower` after it are the likely parts; compare issues/regranted-on-a-fork.md).
