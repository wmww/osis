# An honest world notifies Stranded by a party that left the node out
> Summary: World seed 839734030843 fails on main. After a `Fork`, node 3 (removed earlier, its sync secrets dropped) is notified `Stranded { by: n0, did: LeftOut }` on thing iAvN6, which an honest run never notifies. Untraced.
> Priority: normal
> Tags: sync, tests

Replay: `OSIS_WORLD_START=839734030843 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (about 6 s). Failing assertion: core/osis/src/net.rs:730 `manual net: node uQDS67.. notified Stranded(Stranded { thing: Weak(iAvN6..), by: {StrandedBy { party: Weak(vwzZ0M..), did: LeftOut }} }) unexpected`. n3 is uQDS67, n0 is vwzZ0M.

Script (42 steps): `[Mint(1), Write(1, 0, 1), Write(1, 0, 1), Run, Offline(1), Device(1, 2, Unsynced), Write(1, 0, 0), Write(1, 0, 0), Write(1, 0, 1), Run, Device(2, 1, Fail), Clear(1, 0, 0), Write(1, 0, 1), Write(1, 0, 1), Write(1, 0, 1), Share(1, 0, 0, Write), Release, Hold(1, 3, 0), Device(0, 0, Crash), Share(1, 0, 1, Write), Quiet, Write(3, 0, 1), Offline(3), Device(1, 1, Fail), Quiet, Share(1, 0, 2, Write), Hold(1, 5, 0), Hold(0, 0, 0), Advance(3025831), Write(1, 0, 1), Share(1, 0, 1, Read), Remove(1, 0, 2), Share(1, 0, 3, Sync), Write(1, 0, 0), Clear(1, 0, 1), Share(1, 0, 1, Admin), Lose(3), Remove(1, 0, 3), Device(2, 1, Crash), Write(1, 0, 0), Write(1, 0, 0), Fork(0, 1, 0, 8977)]`

Facts from the trace: n3 lost access to iAvN6 at +13885831 ms (`secrets dropped sync[1,2]`, after `Remove(1, 0, 3)` and `Lose(3)`). The last step is `Fork(0, 1, 0, 8977)`, which makes n0 the second party. n3 is notified after that. A node removed before the fork that never heard the fork should not count as left out of a rotation it was never due: check whether the `did: LeftOut` judgement reads n3's role on n0's side, and whether that reading's removal counts.
