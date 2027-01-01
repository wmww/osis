# An honest world tells a node it is stranded
> Summary: One history of the world driver, with failed writes, lost nodes and forks but no change of side, ends with a node told that it is stranded, which an honest run never should be. Untraced.
> Priority: normal
> Tags: sync, tests

Replay: `OSIS_WORLD_START=470246338093 OSIS_WORLD_SEEDS=1`, osis `promises::promises_hold_of_any_history_plain`, after 94 steps: "notified Stranded(..) unexpected (This device cannot read new changes of a thing until someone with access to it is online.): an honest run notifies nothing". Main at `bd1d54b448` fails alike.

**To trace**: which passes ended at the node named, and who shared the unit then. issues/stranded-in-two-histories.md has one cause of this notice, a source of the other side of a fork that cannot help; the driver draws no switch now, so either a fork alone brings the same about or the cause is another.
