# Differential: a node reads a thing unlike the reference
> Summary: Sync differential seed 229264942808 (small size): a reader's unit holds a dependent through a strong that no node reading the unit can bridge, so by spec/sync-set.md §2 the node never learns the dependent's record and never enters its independent, while held-model, knowing the record from the whole history, has it read. The model is the wrong side; the fix is a model or spec choice (below).
> Priority: normal
> Tags: sync, tests

Replay: `OSIS_SYNC_START=229264942808 OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain` ("node 1 reads thing 0 unlike the reference": node 1 none, the reference "v2").

## The case
Accounts A0 (nodes 0, 2) and A1 (node 1). Node 0 mints thing 0, gives A1 read on it. Node 1, holding thing 0 by a strong from A1, mints thing 1 in it (a dependent of thing 0), then removes A1's strong to thing 0 and releases both. Node 2 writes a strong from thing 2 (independent, A1 has write) to thing 1; A1 then holds thing 2 by a strong.

- A1's unit holds thing 2 and thing 1 (spec/sync-set.md §2 Sync unit: A1's keys open thing 1, as A1 reads its independent, thing 0), and Dependent entry would enter thing 0 read. But a node reading A1 holds a dependent of its unit only once a bridge logged it under A1's sync ID (Carriers), and "a strong to a thing whose record the node does not hold makes nothing held". The only node reading A1 is node 1, which released thing 1; nodes 0 and 2 hold thing 1 but do not read A1. So node 1 never gets thing 1's record and keeps thing 0 as a stub (through a grant signal in its inbox). Checked: node 1 holds nothing of thing 1; nodes 0 and 2 hold it in their closures.
- held-model's entry and the reference take thing 1's kind from the whole history, so they have node 1 reading thing 0 and thing 1.

## Options
1. **Model**: held-model follows a strong in T's unit to a dependent only where a node reading T holds it (a bridge). It then needs, per unit, which of its readers hold which dependents: history-dependent state the model has avoided so far.
2. **Spec**: give a unit's readers the route the spec lacks: where a unit references a dependent D of X, the stub of X it carries also carries D's record (a certificate copy), so a reader learns D's independent and enters X by Dependent entry. One mechanism (stubs) covers it; the cost is a record per referenced dependent in the stub.
3. **Requirements**: state that a strong to another thing's dependent reaches its readers only through a node holding it (as Not carried already reports), and model that.

Option 2 keeps the property a user sees ("a strong to something I can read brings it"); 1 and 3 weaken it.
