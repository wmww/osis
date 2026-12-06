# Rules no test catches
> Summary: Rules whose plant (`tools/mutate.py`) fails no test, one section per crate: each wants a small test that fails without the rule, or the rule shown redundant and removed. A surviving plant shows the tests are blind, not that the rule is dead: decide by reading every path that reaches it.
> Priority: low
> Tags: tests, engine, sync, crdt

## osis-crdt
- `seq_lin` `follow_in` on a paged state: dropping `cuts` from the rows looked up ahead (`cuts.iter().chain(runs...)`) fails no `pages::tests::` test. Cost only (a cut's miss fails the follow, and the sequence rebuilds), and only where a cut's block is loaded by nothing else the follow looks up; a test counts the passes of a paged follow whose cut sits in a block no run, flag or move touches.

## osis-engine
- **`strips`** (sync/bodies.rs): a part dropped as covered strips only under purge on replace; planted to strip under any history, no osis-sync or engine test fails. `deletes::a_reader_receives_a_part_whose_cover_was_covered_whole_*` names it, but the reader counts the stripped part covered through its cover's cover. The observable loss is history (a reader keeping history should still fetch the replaced version from a store); an engine test needs the compaction that drops it (a plain own replace keeps the body).

## osis-sync
- **`deposits::held::judge`**: the clearing exemption of a deposit it would promote (spec/sync-deposits.md §2 Clearing) and "an own deposit offered only while S is held" survive: replacing Promote with Waiting, promoting on any verdict, or offering an own deposit of an unheld S fails nothing. The exemption matters only where held judges Promote before read stamped it (an engine change mid-round), since read runs first in a round; the offer rule needs a store source connected while S's holding is gone and its shred not yet run. The `Holding::opens` check before `deposit_commit` saves work only; the count `deposits: deposit opened` under an unopened S would pin it.
- **`Engine::blob_awaits_secrets`** counts every unopened section, held part or not; dropping the held-part clause (`&& self.body_missing(..)`) fails no sync test nor 6 differential seeds. A second blob of a commit opens every section it holds a secret for, so the corner needs a section the node cannot open while it holds that part (a certificate copy, an epoch not yet established): build it by hand, or show it cannot happen and drop the clause.
