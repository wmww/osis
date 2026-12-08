# A part joined ahead of its epoch's rotation stays joined
> Summary: A part naming a write epoch not known here joins (`apply::epoch_waits`); when that epoch's rotation arrives and the epoch waits, the part stays joined, while a node that took the rotation first keeps it waiting (spec/commits.md §4). The main cause of `order::held_set_decides_plain`'s failures; two fixes tried, neither landable yet; options below.
> Priority: critical
> Tags: engine, tests

## Cause (checked)
`apply::epoch_waits` reads the named epoch only when a part is examined, and an epoch the node does not know "names nothing it lacks", so the part joins. A rotation arriving later can make that epoch wait (its keyset names something not held), and nothing looks at the joined parts again. A node holding the rotation first keeps them waiting. Reads then differ by arrival order: `shows other than the node keeping every body` (order.rs `node_checks`). By spec/commits.md §4 Pending (a part waits while its named epoch waits) the waiting node is right.

Checked on the shrunk history of seed 158330171871 (now the hand test below) and by `OSIS_ORDER_DUMP=1` at seeds 2388029949, ...952, ...953, ...955, ...957, ...960, ...961, ...967, 69027307855, ...861, 578145537931, ...935, ...936, 12208942455, ...459, 702001733919, 525814030060 and 71228507547: in each, the node keeping every body has commits pending on `Epoch(t, e)` that the failing node joined before `e`'s rotation came. Snapshots get caught too: a snapshot joined early covers and drops bodies, so the failure first looked like a question about covers (it is not).

It is why the rate rose: parts wait on their write epoch since forks piece 3 (6334fc175d), and writes rotating first (94b6b53021) made rotations much more common. Both are older than 607feef3fc, where the failures were first seen.

## Tried (branch `davit-order-wip`, worktree `.worktrees/wt3`, not pushed)
- **B, wait again** (1d9318305f): applied commits indexed by the epochs their headers name, each epoch followed (`Effects`). When one turns waiting, its held parts are un-held (dropped, then missing) and the commit is named for redelivery. At `OSIS_ORDER_START=2388029947 OSIS_ORDER_SEEDS=24` this took 10 failures down to 3 (the two sides seeds in issues/order-plain-fails-on-main.md, and a missed wake at ...967), and 69027307855 and ...861 passed. It breaks seed 69027307860 (shrunk: `Lower { by: 0, t: 1, holder: 2, at: 5 }`, `New { by: 0, admin: 4, write: true }`, `SetGrant { by: 0, t: 3, holder: 2, role: Some(Role::Write) }`). Un-holding a minting's `created.0` part leaves its record known, so a grant on the new thing applies, while held-model and a fresh node keep it pending (`UnknownCreated`). Un-holding also drops the bytes and depends on fetching them again, instead of keeping them as the part's pending copy.
- **A, wait until established** (38e8a44897): `named_waits` becomes `!is_established(e)`, and spec/commits.md §4 says "is not established, known or not". This clears the shows-other class but brings `applied by a full scan, missed by the wakes` at 6 of the 24 seeds. The lost commits wait on an epoch whose secret is held but which is not established here (no rotation held), and a full scan drops them as invalid. Adding `Wake::Moved` for `Reason::Epoch` (spec/commits.md §4 Examined again lists role inputs moving for a commit awaiting an epoch) did not clear 2388029963 or ...950. A also changes what an epoch known only by its secret admits. Whether a let-go rotation commit keeps its epoch established is not checked.

## Options
1. **Finish B.** Move a held part to its commit's pending copy, so the bytes stay and no fetch is needed. Forget a record known only from a creation part that now waits, and make what that record let apply pend again (as `atomic::pend_again` does for parts turning unjudgeable). Main needs this anyway since forks piece 4 (c4159652c3): an epoch taken in can now turn waiting when a lowering it names is defeated, and the writes already joined under it must wait again (notes/forks-principle.md, piece 3). Cost: an in-memory index of applied commits by named epoch, and one follow per epoch.
2. **A.** Change the spec, track down the wake gaps it exposes, and check let-go. Piece 4's exclusion would still need B's re-wait.
3. **Exempt creation parts** from the epoch wait. A record is not content, and it already travels apart from its minting as a record blob. This shrinks B's cascade, but it is a spec change.

Recommended: 1. Option 3 only if a record turns out to need no epoch.

## Covered drop of a waiting slot
A separate engine bug on the same history, fixed on the branch (b0248e5753) but not landed. In `retention::drop_body`, a covered drop of a slot whose late copy waits (the commit is in `ix.pending`) wakes nothing. The copy's skip set grows, so a full scan unpends it, but no wake does (`applied by a full scan, missed by the wakes`, seeds 158330171871 and 2388029952). Fix: insert the part's thing into `waits.lists_moved` (`Wake::Thing`). It lands with the epoch fix: its test, the shrunk history, passes only with both.

## Tests ready on the branch
In the commits above: an engine test where the write comes before its epoch's rotation (B's form: it joins, then waits once the rotation shows the epoch waiting; A's form: it waits from the start), and seed 158330171871's shrunk history as an `order` hand test (10 steps).

## Replays (tools/known_failures.txt)
- `OSIS_ORDER_SEED=158330171871 OSIS_ORDER_LEN=60 cargo test -p osis-engine --test it -- --ignored --exact order::held_set_decides_plain`: `missed by the wakes`; with the wake fixed, `shows other than the node keeping every body`.
- The same with `OSIS_ORDER_LEN=40 ... order::held_set_decides_exhaustive`: shows other.
- `OSIS_ORDER_SEED=69027307855`, `...861` (`OSIS_ORDER_LEN=60`, plain): shows other.
- `OSIS_ORDER_SEED=154629196524` (Lists, `retention^.0`), and `154629196523` (RecordOnly, `t:map.0`; not listed): shows other, found after this was traced; class not checked.
