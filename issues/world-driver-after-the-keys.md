# What the world driver finds after the keys design
> Summary: Four of the driver's 16 gate seeds fail: a wait on a store after a restart that never ends, a redemption that ends only at the next hourly tick, and two notifications that a node is stranded after a fork.
> Priority: normal
> Tags: tests, sync, osis

`promises_hold_of_any_history_plain`. Each shrunk story replays with `OSIS_WORLD_START=<seed> OSIS_WORLD_SCRIPT="[...]"` on `promises::replay_a_world_script_by_hand`; `OSIS_NODE_TRACE=all` shows the messages.

## A wait on a thing never ends (seed 8)
`[Mint(1), Mint(2), Write(2, 1, 0), Write(2, 1, 0), Offline(1), Advance(2754049), Share(2, 1, 0, Sync), Contact(0, 2), Restart(2)]`

"a call waits on nothing due within an hour": node 2, back, waits for its own thing to be synced with the one store, node 0. The two are connected and taken up by their record. Node 0 counts node 2 as a source of the kept unit; node 2, started again, has the kept unit with no source, its pass waiting on node 0's record, and two commits held nowhere else. Neither side says anything more. Untraced: why node 2 does not take the kept unit as shared from the record, where node 0 does.

## A redemption ends at the hourly tick (seed 11)
`[Mint(2), Share(2, 0, 3, Write), Write(3, 0, 0), Remove(2, 0, 3), Device(3, 1, Unsynced), Share(2, 0, 3, Write)]`

Node 3 hears of its removal, loses power before that is on its disk, and is granted the thing again. The locator's redemption has the roster, the keys and the content within the same instant, and returns an hour later, at the node's next tick. So something that ends the wait moves no event and asks for no wake. Not so without the power loss.

## Stranded by a fork (seeds 13 and 3)
`[Mint(0), Fork(0, 0, 1, 90229), Quiet, Switch(3, 0)]` and `[Mint(3), Share(3, 0, 2, Write), Share(3, 0, 0, Read), Run, Remove(3, 0, 0), Fork(0, 3, 0, 34551)]`

- Seed 13: node 3 holds the other party's removal as another reader passed it on, without its boxes (`secrets.0` missing), and switches to that side. It is told at once that the party left it out, though that commit has a box for it. `Engine::stranded` waits only for boxes asked for and not yet looked for through a pass (`ix.asks`, `ended`), and that ask ended while the commit was on the side not taken. Likely fix: a change of side asks again.
- Seed 3: node 3 (Alice) removed node 0 and the world made it an admin again to fork with; the notified node reads the thing. Whether the party could box it, so the notification is right and the world should expect it (`World::fork` does where the party lacks the reader's keys), is unchecked.
