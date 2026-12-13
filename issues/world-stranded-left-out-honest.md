# An honest world notifies Stranded by a party that left the node out
> Summary: World seed 839734030843 fails on main. After a `Fork`, node 3 (removed earlier, its sync secrets dropped) is notified `Stranded { by: n0, did: LeftOut }` on thing iAvN6, which an honest run never notifies. Cause guessed (traced to the fork step's shape).
> Priority: normal
> Tags: sync, engine, tests

Replay: `OSIS_WORLD_START=839734030843 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (about 10 s), or the shrunk script by hand: `OSIS_WORLD_START=839734030843 OSIS_WORLD_SCRIPT='[Mint(1), Write(1, 0, 1), Write(1, 0, 1), Offline(1), Quiet, Share(1, 0, 2, Write), Advance(11819), Write(1, 0, 1), Remove(1, 0, 2), Share(1, 0, 3, Sync), Remove(1, 0, 3), Device(2, 1, Crash), Fork(0, 1, 0, 8977)]' cargo test -p osis --test it -- --ignored --exact promises::replay_a_world_script_by_hand`. Failing assertion: core/osis/src/net.rs:730 `manual net: node uQDS67.. notified Stranded(Stranded { thing: Weak(iAvN6..), by: {StrandedBy { party: Weak(vwzZ0M..), did: LeftOut }} }) unexpected`. n0 is vwzZ0M, n3 is uQDS67, iAvN6 is n1's thing.

## What the shrunk script does
- n1 mints iAvN6, grants n2 write and removes it, grants n3 sync and removes it. n2 crashes.
- `Fork(0, 1, 0, 8977)`: n1 is the first party and n0 the second. The bits draw the bridged shape (core/osis/tests/it/world/driver.rs, `Step::Fork`): n2 is granted sync, a blind store holding n0's locator. n1 grants n3 read. n3 hears n0 first, through n2 only.
- The parties hear each other before n1's grant to n3. So n0 removes n1 without having received that grant. The driver logs n3 as dropped on n0's side (`World::fork`'s `unseen`, `Log::dropped`) and expects lost access there (`removed_from`).

## Cause (guessed)
n3 takes n0's side. Its engine still counts itself a reader there and finds n0's current read epoch with no box for it. `sync::stranded`'s `stranded_by` then names n0's rotation `LeftOut`. By the fork rule (spec/validity.md §5.2; notes/test-design.md, The world: "a party's side drops the other party's grants it had not received when it removed the other"), n3 holds no role on that side, so the honest outcome is lost access, not a stranding.
Next: check n3's reading of its own role on n0's side at the stranding. Does the side drop n1's grant that n0 never received? Is stranding judged before the side settles?
Forks semantics, not the delivering side.
