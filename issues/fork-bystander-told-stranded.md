# A reader is told stranded by a writer granted again, though that writer re-seals it at once
> Summary: World seed 622850199168 (a fork step whose second removal is refused, so no fork): writer node 0, removed and granted write again, rotates leaving reader node 1 out and re-seals it the next tick; node 1 is still notified `stranded` (`LeftOut` by node 0). Fails on main: the Interim in `World::fork` does not cover it (`fork` returns before it registers, the step forking nothing). Partly traced.
> Priority: normal
> Tags: sync, engine

**Replay** (on main, Interim in place): `OSIS_WORLD_START=622850199168 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`: `manual net: node <node 1> notified Stranded(.. by: {<node 0>, LeftOut} ..) unexpected` (`net.rs:646`). Fails alike at 050a3a7ab0; passed only at 5fd949733d, whose fork step ran the world before its cut-off (6490af3bde took that run out again). Shrunk on 050a3a7ab0, 3 nodes (`driver::world`, `driver::play`):

`[Mint(2), Share(2, 0, 0, Write), Device(0, 2, Fault::Unsynced), Offline(2), Lose(1), Fork(0, 2, 0, 102629), Lose(1), Quiet, Share(2, 0, 0, Write)]`

**Also, no fork step at all**: seed 712585353197 fails alike on main 5e4da6c323 (the cost-lines gate; `OSIS_WORLD_START=712585353197 OSIS_WORLD_SEEDS=1`, same replay): a reader `LeftOut` by a writer removed (`Remove(2, 0, 1)`) and granted write again (`Share(2, 0, 2, Write)`), after power losses and `Lose` steps. Unshrunk.

**What the replay shows** (probes at quiet, the notification expected away):
- The fork step makes no fork: node 0 is granted admin and node 1 read, then both parties are cut off; node 2 removes node 0, and node 0's removal of node 2 is refused (`Permission`: it had not heard its admin grant). The log has node 0 removed, node 1 reading.
- The last step grants node 0 write again. In the last quiet node 0 writes rotation `c64c..` on T (`keys.0`, `secrets.0`; read epoch 3), and at the next tick `847..` (`secrets.0` alone: a re-seal). At the end every node, node 1 included, holds epoch 3's secret.
- So node 1's stranding is real but short; the notification needs it to last through a complete pass begun after it was judged (d833240cc7). Not reproduced without the `Unsynced` power loss and the two `Lose(1)`: hand-written versions without them pass.

**Open**: (1) why node 0 rotates on being granted again before it holds node 1's keyset (spec/keys.md §12 Seal: no candidate, left out); (2) why its re-seal does not reach node 1 within the pass that judged it stranded (lost deliveries, or a pass counted complete without it). The first is honest-world behaviour to justify or remove; the second may be a settled-rule hole.

The Interim in `World::fork` (stranded allowed on every node of a fork step) is unrelated to this shape and untested since; drop it once a fork-step history needs it no longer.
