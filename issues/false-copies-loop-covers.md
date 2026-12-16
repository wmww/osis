# A false copy in a snapshot makes every writer write covers without end
> Summary: A hostile writer's snapshot that carries another's write with altered content, or an expiring write as a lasting one, beside a replaced write purged on replace, is covered by no honest snapshot, so each other writer's node holding it hangs inside one transaction, an admin's too.
> Priority: critical
> Tags: security, engine, retention, spec, purge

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

So the rule changes no read while the author's node is there, and keeps the proof, and the way back, at every node. The last row is a fault of its own, and happens with today's rules: once an honest writer compacted, the altered text stands in the author's name after H's removal too, at nodes holding the original.

Both cases have one cause: a snapshot's copy of a write counts although the write's own commit, held here, says otherwise. If the copy had no effect wherever the commit is held, as a gone write's has none (spec/crdt.md §4.7):
- an honest snapshot would carry the true content, and the last row of the table would read true;
- reads would turn on whether the commit is held, as a late joiner holds only snapshots. That is the open choice of issues/forged-copy-undetected.md.

## What a model says
Every sequence of up to six acts (H's false snapshot, an honest one, dropping what is covered, history ended, H removed, the expiry passing) over one write, read at a node that compacts, one that never does and one that joins last; with history kept and without. Script: local branch `false-copies-model`.

| rule | loops | reads differ between nodes |
|---|---|---|
| today | yes, both kinds | yes: an expired write's lasting copy reads at a node without its header alone |
| **Candidate**: in history the held signed commit decides and a contradicting copy counts for nothing; without history the copy is H's edit and a cover is judged by the join alone | none | **yes, as a write leaves history** |
| the join alone, always: no payload rule, and an expired write's lasting copy stays | none | none |
| the latest snapshot that applied a write decides it, its silence too | none | none |

The candidate's smallest counterexamples:
- **Altered**: history kept, W writes `a`, H snapshots it as `b`, an honest snapshot carries `a`, node 1 drops H's as covered (its copy counts for nothing), a setting ends history. Node 1 reads `a`; node 2, which had not compacted, and a node joining now read `b`.
- **Lasting**: the same with W's write expiring at T and H's copy lasting; past T the commit decides nothing, so node 2 and the newcomer read the value, node 1 nothing.

So whether the commit decides may not change during a write's life, and history's does.

**The join alone** is the smallest rule that held: the payload rule goes, and with it the loop, as the state holds one copy, so an honest cover carries it and covers every holder. Its price:
- Without history every node but the author's drops the original under an altered copy, so removing H no longer heals the thing (the table above). With history every node holds the signed commits anyway.
- An expired write's lasting copy stays as H's edit, where spec/crdt.md §4.7 takes it away at nodes holding the header. A node without the header reads it already.

**Not chosen: it waits on when a replaced body may go at all** (notes/studies/removal-reach.md, a question for Tess). Under its Hold answer nothing is dropped under a write that can still be cancelled, and a snapshot carries only what is settled, which changes both what H's copy can do and when an original goes. Whether Hold ends the loops and the differing reads is not modelled: the script here has no receipts. Until then the payload rule stays.

**Wrong whatever is chosen**: with history kept, a user today reads H's `b` as the value while the listing shows W's `a`, with nothing saying H changed it (the table above, argued; not run through the listing).

Too narrow: leaving the copy out of the covered test alone loses `d` when H's snapshot, its only holder here, then drops; stopping after one cover still owes one at each other writer's cover arriving; letting a cover with another payload cover only at the node that wrote it has nodes judge one body differently, so one deletes at stores what another logs again (spec/sync-judgement.md §3).
