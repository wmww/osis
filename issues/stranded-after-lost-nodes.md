# An honest history ends with a node stranded
> Summary: `promises_hold_of_any_history_plain` fails at one seed: a node is told it cannot read new changes of a thing until someone with access is online, in a run where nobody did anything wrong. Untraced.
> Priority: normal
> Tags: sync, keys

Replay: `OSIS_WORLD_START=125196728380 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`. It fails alike on the commit before the store became one file (da03ea74b5), so the store is not the cause.

The steps end: party 2 shares its thing with 1 (write) and 0 (admin), two failed syncs of a device, party 0 clears the thing, a device of party 2 is lost, party 0 writes, party 0 shares its own thing with party 2 as admin, another device of 2 is lost, party 0 clears, quiet. The stranded node cannot open the thing's newest key, written by one author.

Open: whether the lost node was the only holder of that key, so that the notification is right and the world should expect it, or whether a node at hand owed a box.
