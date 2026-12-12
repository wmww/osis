# A node's followed certificates differ from those derived anew
> Summary: World seed 120 (`promises_hold_of_any_history_plain`) fails on main in engine's debug check `sync/certified.rs:240` ("the followed certificates differ from those derived anew"), after a lowering, removals, unsynced device faults and a lost connection on one thing. No fork in the script. Untraced.
> Priority: normal
> Tags: sync, tests

**Replay**: `OSIS_WORLD_START=120 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`; it fails at the driver of d3412c0074 too. Shrunk (`driver::replay(120, driver::nodes(120), &[...])`):

`[Mint(0), Share(0, 0, 1, Role::Write), Share(0, 0, 2, Role::Write), Lower(0, 0, 1), Mint(0), Device(2, 1, Unsynced), Device(0, 0, Unsynced), Remove(0, 0, 2), Lose(0), Write(0, 0, 1), Remove(0, 0, 1), Write(0, 0, 0), Write(0, 0, 0), Write(0, 1, 1), Write(0, 0, 1), Quiet, Share(0, 1, 1, Role::Write), Write(0, 0, 1), Write(1, 1, 0), Write(0, 0, 1), Write(1, 1, 1), Share(0, 1, 2, Role::Admin), Write(0, 0, 0), Share(0, 0, 1, Role::Sync), Share(0, 1, 1, Role::Admin), Write(0, 0, 0), Remove(0, 0, 1), Write(2, 1, 0), Contact(1, 0), Device(0, 1, Unsynced)]`

**Direction**: the incremental certificate following and the derivation from scratch disagree on some unit after this history; find which certificate and which input each read.
