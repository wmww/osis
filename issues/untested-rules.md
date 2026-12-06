# Rules no test catches
> Summary: Rules whose plant (`tools/mutate.py`) fails no test, one section per crate: each wants a small test that fails without the rule, or the rule shown redundant and removed. A surviving plant shows the tests are blind, not that the rule is dead: decide by reading every path that reaches it.
> Priority: low
> Tags: tests, engine, sync, crdt

## osis-crdt
- `seq_lin` `follow_in` on a paged state: dropping `cuts` from the rows looked up ahead (`cuts.iter().chain(runs...)`) fails no `pages::tests::` test. Cost only (a cut's miss fails the follow, and the sequence rebuilds), and only where a cut's block is loaded by nothing else the follow looks up; a test counts the passes of a paged follow whose cut sits in a block no run, flag or move touches.

## osis-sync
- **`deposits::held::judge`**: promoting on any verdict but `No` (a deposit read would not promote yet, `Promotion::Wait`, kept from clearing) fails nothing: the clearing tests' deposits either never open to a commit (junk) or promote. A test floods a writer's store past `DEPOSITS_WAITING` with deposits that open to commits still waiting (not applied here, or their evidence not under S) and checks they are cleared. The `Holding::opens` check before `deposit_commit` saves work only; the count `deposits: deposit opened` under an unopened S would pin it.
- **`Engine::blob_awaits_secrets`** parks an entry under every thing whose section of its blob did not open, held part or not; planting the old clause back (only parts counting missing, `body_missing`) fails no sync test nor 6 differential seeds. Its case: a part held from another blob (a certificate copy) goes missing with no move of the entry (dropped as access is lost), and the thing's secrets come back later: only the parking reopens the entry. A test builds that by hand.
