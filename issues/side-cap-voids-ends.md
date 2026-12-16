# Past the cap on sides, an end that stands on one is taken for void for good
> Summary: `sides_stand` asks at most `SIDES_MAX` sides of a fork; an end that stands only on one not tried counts as void for good, and a history may then hand a key across the fork (spec/keys.md §7).
> Priority: normal
> Tags: security, keys, engine

Found by reading; not reached by a test. `State::void_for_good` is what lets a key be carried whose ends the new key does not rest on. With more than about 63 forks reaching a thing the sides that trust one removal alone are not all tried. Who can: a removed admin with many key actors, each pair removing each other. A writer that held the other side's keys and then takes this admin's side carries them in its next entry.

Below the cap the rule holds by argument: whoever opens a key n is boxed by it or through an actor, and every end a carried key rests on is one n rests on, so ended that party before n was made, or stands on no side held.

Direction: where the sides were not all tried, an end counts as standing. What it costs: while so many forks are open, the losing side's earlier content is handed on to nobody. `ForkKeys.tla` would need an end inside an actor, a writer that switches, and a side it does not know of.
