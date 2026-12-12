# A node beside a fork's parties is told stranded
> Summary: A node beside a fork's parties is told `stranded` on the forked thing by a party's rotation (`LeftOut`), where it holds the other side's epoch excluded, not lost. Cause untraced.
> Priority: normal
> Tags: sync, engine

**Seen**: osis world driver seed 622850199168 (`OSIS_WORLD_START=622850199168 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`, with the Interim in `World::fork` taken out). Allowed by that Interim.

**Direction**: a node holding the epoch of the side it took is not stranded by the other side's rotation; then drop the Interim in `World::fork`.
