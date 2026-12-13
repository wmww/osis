# A fork's side reads unlike at quiet
> Summary: A pre-fork write valid on both sides of a fork can end up, on one side, held only by a node that may not log it (it unwrapped its blob only under the other side's epoch), while the other side dropped every passable copy as covered by its own snapshot: that side reads unlike for good. Cause checked; the fix needs a rule change.
> Priority: normal
> Tags: osis, engine, sync, keys

Found by the world driver, seed 505300658765 (`promises::promises_hold_of_any_history_plain`), failing up to 1d6bc92250:

`core/osis/tests/it/world/check.rs:103`: `forks: side of node 2 on wVmoXXhd_K1-m0sJSxd7 reads w:b.0 unlike: [(0, Some(22)), (2, Some(23))]`.

The seed passes from 2589525657 on only because that commit moves sync timing: from step 93 the history is another one. The class stands on main.

## Cause (checked, by node trace and probes on 1d6bc92250's code)
Parties 2 and 3 (`Fork(1, 2, 3, ..)`), node 1 a writer, node 0 a reader.
1. Before the fork node 1 writes 22 at `w:b.0` (commit 968473, a Thing-unit entry wrapped under read epoch 2); node 2 writes 23, ordered before it. The fork step cuts node 2's fetch of 968473, so party 2 never holds it. The write is valid on both sides (party 2 removes node 3, not node 1).
2. Node 0 holds the thing pending (a blind store: Thing unit a stub, its Kept unit opaque to it). It takes 968473 only from node 1's Kept-unit entry, wrapped under epoch 6, rotated on side 3. The commit pends (`Outside`).
3. On side 3, nodes 1 and 3 drop 968473 as covered by node 1's later snapshot (fd2a95, under epoch 6) and delete its entries; node 0's Kept entry goes too, its pending copy still carried by a source's showing.
4. Node 0 takes side 2 (`Log::answers`): the copy applies, valid there, and node 0 reads 22.
5. Node 0 may not log it: `may_log` fails at `wrap_secret`, since `HeaderPass::unwrapped_gone` holds. Its only unwrap was under epoch 6, which is not established on side 2 because it names the lowering side 2 defeats (spec/validity.md §5.4). That is spec/keys.md §17 Passing on, the header clause ("once it unwrapped an entry of a blob of a commit another wrote, while some read epoch it unwrapped one under is established at it"). The part itself passes: its section opened under epoch 2, established, floor 0. Its verdict is may-hold, "must-hold but not loggable here" (spec/sync-judgement.md §3 Loggable), so it is never relayed.
6. Node 2 can get 968473 from nobody: side 3 holds no body of it, and node 2 excludes the snapshot that covered it. Node 2 reads 23 for good.

Each step follows the spec as written. The gap is between the header clause, exclusion, and covers judged per side.

## Directions (to settle by model: both keep the promises; pick the one the fork model passes)
- Header clause: also accept a section of the commit genuinely opened under an established read epoch of its thing. Node 0's epoch-2 opening shows that the writer gave the content, header included, to epoch 2's holders.
- Or covers: a node that lists a fork keeps a body that is covered only by snapshots another side of that fork excludes.
- Either way, a reader on one side must never hold and read a body it may not pass on to its own side.

A focused test is owed with the fix. It needs a world in which a non-party writer writes before the fork, one party misses it, a pending reader receives it only under the other side's re-wrap, the other side covers it, and the reader then takes the missing party's side. Then it asserts the two readers on that side read alike.
