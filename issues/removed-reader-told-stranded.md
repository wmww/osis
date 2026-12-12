# A removed reader is told stranded before it holds its removal
> Summary: World seed 712585353197 fails on main: node 1, left out by a grant or rotation of node 2's and then removed by node 2, settles stranded and is notified `stranded` (`LeftOut` by node 2) before it holds its removal; at quiet it holds the removal (role none). Partly traced: the re-sealers refuse the ask (node 1 is no holder there), and a complete pass after their answers ends without the removal.
> Priority: normal
> Tags: sync, tests

**Replay**: `OSIS_WORLD_START=712585353197 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`: `manual net: node <node 1> notified Stranded(.. by: {<node 2>, LeftOut} ..) unexpected` (`net.rs`). Shrunk (4 nodes, `driver::world(712585353197, 4)` then `driver::play` each step, then `quiet`):

`[Mint(2), Share(2, 0, 3, Admin), Share(2, 0, 1, Read), Lose(2), Share(2, 0, 0, Sync), Share(2, 0, 1, Write), Remove(2, 0, 1), Remove(2, 0, 0), Remove(2, 0, 3), Device(2, 1, Fail), Share(2, 0, 3, Write)]`

**Checked** (probes in `status::judge_strandings`, `Reports`, `Engine::take_stranded`): node 1 is judged stranded at read epoch 2, `LeftOut` by node 2. Its Stranded messages go to nodes 2 and 3. Both take them with node 1 no longer a holder there (`may_reseal` false: removed), so no re-seal is asked, and both answer Ok. A complete pass begun after the answers ends with node 1 still stranded, so it is told. At quiet node 1 reads no role on t: it holds its removal by then.

**Guessed, not checked**: which of node 2's writes left node 1 out (likely the write grant `Share(2, 0, 1, Write)`, made without node 1's keyset after `Lose(2)`), and why the pass ends without the removal. Possibly the sources stop serving a removed node before it holds its removal, so its pass counts complete anyway.

**Direction**: a removed node should hear its removal (lost access) before any pass of the unit counts complete. Or a stranding should not settle while a source holds a removal of the node that the node lacks. Trace how a removed reader's sources serve it first.
