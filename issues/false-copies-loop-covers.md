# A false copy in a snapshot makes every writer write covers without end
> Summary: A hostile writer's snapshot that carries another's write with altered content, or an expiring write as a lasting one, beside a replaced write purged on replace, is covered by no honest snapshot, so each other writer's node holding it hangs inside one transaction, an admin's too.
> Priority: critical
> Tags: security, engine, retention, spec

Any writer can do it to every other writer, and a hung admin cannot remove it. Reproduced, both ignored: engine `retention::tests_carried::repro_a_false_copy_stops_every_cover` and `retention::tests_carried::repro_a_false_lasting_copy_stops_every_cover` (debug builds: `settle_none` "7 rounds, past its bound of 6"; by reading, a release build has no guard and loops on). False facts did the same and no longer do, as facts join.

Writer W's entry is `d`; hostile writer H's entry `k` is marked purge on replace. H writes a snapshot of both with a false copy of `d`. W sets `k`: H's snapshot now holds a dead marked write, so W owes a cover (spec/history.md §4), which never covers it:
- **Altered content**: W's state holds one copy of `d`, H's snapshot or W's own commit the other, and a cover must hold each live write with the body's payload (§5).
- **A lasting copy of an expiring write**: W's cover lasts, so it leaves `d` out (spec/crdt.md §8 Values, `snapshot::ending_before`); joining H's snapshot adds it.

## Why the payload rule stays
Run with admin, author, reader and another writer, none keeping history, H's altered copy winning the copy order (the longer text), H then removed by a list not naming its snapshot:

| | rule kept | rule dropped (covered by the join alone) |
|---|---|---|
| while H is a writer | all read the altered text; every node holds the original | all read the altered text; only the author's node holds the original |
| after H is removed | all read the true text again, each from its own copy | all read the true text again, fetched from the author's node: gone for good if that node is |
| after an honest writer compacts, then H is removed | all read the altered text, vouched for by the honest snapshot; every node holds the original | all read the altered text; only the author's node holds the original |

So the rule changes no read while the author's node is there, and keeps the proof, and the way back, at every node. The last row is a fault of its own: after one honest compaction the altered text stands in the author's name for good, at nodes holding the original.

**Direction** (argued, not built). Both cases have one cause: a snapshot's copy of a write counts although the write's own commit, held here, says otherwise. If the copy had no effect wherever the commit is held, as a gone write's has none (spec/crdt.md §4.7):
- an honest snapshot would carry the true content, and the last row of the table would read true;
- reads would turn on whether the commit is held, as a late joiner holds only snapshots. That is the open choice of issues/forged-copy-undetected.md.

Too narrow: leaving the copy out of the covered test alone loses `d` when H's snapshot, its only holder here, then drops; stopping after one cover still owes one at each other writer's cover arriving; letting a cover with another payload cover only at the node that wrote it has nodes judge one body differently, so one deletes at stores what another logs again (spec/sync-judgement.md §3).
