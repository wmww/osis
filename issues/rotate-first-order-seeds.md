# A covered drop of a waiting late part is missed
> Summary: `order::held_set_decides_plain` and `_exhaustive` fail at seed 158330171871: a covered drop of an applied commit's unheld slot, whose late part waits for its write epoch, wakes nothing (`retention::drop_body`), and a node that dropped the slot then shows the cover's copy of the waiting write. Receiver bugs; a write's rotations made first (spec/keys.md §11 Writing) only expose them.
> Priority: normal
> Tags: engine, tests

Replays (the first two listed in tools/known_failures.txt by their cause's words; the rest fail only with the test's general check text, too broad for a pattern, so they are kept here alone):
- `OSIS_ORDER_SEED=158330171871 OSIS_ORDER_LEN=60 cargo test -p osis-engine --test it -- --ignored --exact order::held_set_decides_plain`: order.rs `finish`, `applied by a full scan, missed by the wakes`.
- the same with `OSIS_ORDER_LEN=40 ... order::held_set_decides_exhaustive`: `shows other than the node keeping every body`.
- `OSIS_ORDER_SEED=578145537931 OSIS_ORDER_LEN=60 ... order::held_set_decides_plain` (also seeds ...935, ...936, 12208942455, 12208942459, 702001733916 (Lists), 702001733919, 525814030060 (Lists), 71228507547): `histories judged differently by what was held` (RecordOnly, Purges, Addenda shapes); failing on main before the bounds drop, not traced, perhaps another cause.

Shrunk (10 steps, `OSIS_ORDER_SHRINK=1`, about 15 min): node 1 writes t0; node 0 removes node 1 from t0; node 2 grants node 1 write again; node 1 writes (rotating t0 first). The lost commit's pending reason just before the scan is `Epoch(t0, n 3)`, node 1's rotation epoch.

```
vec![Write { by: 1, t: 0, op: 0, k: 0, v: 0 }, Sync { from: 1, to: 2 }, Advance { who: None, ms: 1000 }, Lower { by: 0, t: 0, holder: 1, at: 0, to_read: false }, Sync { from: 0, to: 2 }, SetGrant { by: 2, t: 0, holder: 1, role: Some(Role::Write) }, Aim(Box::new(Typed { by: 1, t: 1, op: 35, k: 1, v: 6 })), Aim(Box::new(GrantFlow { by: 1, t: 3, holder: 0, role: Role::Admin })), Aim(Box::new(Nested { by: 1, other: 2, t: 0, k: 1, text: true, compact: true, also: false })), Aim(Box::new(Typed { by: 1, t: 7, op: 8, k: 2, v: 4 }))]
```
with `check(158330171871, &h, Cfg { all_up_to: 4, every_held: false, random: 6, partial: 6, split: Twins::First(2), clock: 2, reopens: 2, withhold: true, every_seed: false, settled: false, model: true, addenda: true, away: false })`.

Cause of the missed wake (traced on the shrunk history): the commit is applied, its part on t0 a late part pending under it, waiting for epoch 3 (which still waits after the scan, so `epochs_due` is right). Sync's covered drops drop that unheld slot (`retention::drop_body`, `DropFor::Cover`; `coverable` lists unheld slots too). The stored copy's skip set grows (`apply::held_and_skip`), so the next look at it drops the pending entry, but nothing wakes it. Fix, checked to clear the missed wake on the shrunk history: where `drop_body` drops a slot of a commit in `ix.pending`, insert the part's thing into `waits.lists_moved` (`Wake::Thing`, which every pending commit is parked under). Not landed: it needs a focused test (an applied commit with a waiting late part, then a cover of that slot that does not wait itself), and the same history then fails for the second reason below.

Second, separate: with the wake fixed, the Addenda shape still differs (`t:docs.0`: the node keeping every body shows `{k1: v1}`, the node that dropped bodies `{k1: v7v1}`): the node that dropped the waiting slot shows the cover's copy of its write, which the keeper's waiting part withholds. Whether a cover of a waiting part shows that part's writes is the question to settle.
