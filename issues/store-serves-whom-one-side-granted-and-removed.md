# In an open fork a store serves a party that has a role on no side
> Summary: What may be on some side (spec/validity.md §5.3) reads each undecided act by itself, as helps the party. So acts that never stand together on one side add up to a role no side gives: a blind store serves by it, and the removed party's own node goes on keeping the thing. Three shapes, and what mending has to cover.
> Priority: critical
> Tags: perm, sync, security

What the party gets from a store is ciphertext and the roster, for as long as the fork stands, which a removed admin starts at will. spec/sync-store.md (Properties, A removed writer stops) says otherwise. The cause is traced: seven seeds, by the role commits held and who served whom.

Properties `bent::one_bend_plain` and `bent::two_bends_plain` (osis-sync) find it in the parts `Fork` and `Split`, so these two are left out of both (`parts` in core/sync/tests/it/bent.rs): no hostile node is played there in a fork meanwhile.

## Shapes
Each replay is `OSIS_SYNC_START=SEED OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact bent::one_bend_plain`, once both parts are put back: the seeds count the cases of all ten.

1. **Granted and removed by one side** (`Fork`, seed 393459573682: "party 2 serves party 3 by Sync on" the team, "which it has in no reading"). Alice and Eve remove each other from T, which a store keeps. Alice then grants Bob read on T, and removes him. On Alice's side he was removed, on Eve's never granted. Both acts are undecided: the grant is read as standing, the removal as fallen. Had he been given write, the store would take his stamps.
2. **The same party at its own node** (the same story and seed, hidden behind 1 until that is mended or muted: "node 3 has Some(Sync) on team, where the log gives None"). Bob's node took Alice's side, is not pending, and its roster of T is without him. But engine `State::role_here` gives sync wherever a node may have a role on some side.
3. **Cut off on each side by another removal** (`Split`, seed 393459573685: "party 2 serves party 4 by Sync on" the thing). Alice and Eve are admins of a team that is an admin of T. They remove each other from the team, and Eve takes the team off T. On Alice's side Eve is off the team, on Eve's the team is off T. The grants of the way are older than the fork and decided. The two removals are undecided, one of each side, on two things, and both are read as fallen.

With 1, 2 and 3 muted in the checker, 20 cases of the two properties passed (seeds 393459573681 to 393459573690 of each): nothing else was hidden behind them there.

One granted before the fork, and removed by one side since, is served by right: the other side keeps them.

## Direction
Tighten §5.3, modelled first in roles-model, with the check that every side is still enclosed (engine `keys::sides::what_is_owed_covers_every_side`). One way: an undecided taking strikes an undecided giving where whatever would fell the taking fells the giving too. By its text that covers 1 and 2 (not modelled), and misses 3, which has no undecided giving: there two takings of opposite sides must not both be read as fallen.

**Done when** both parts are put back and the two properties pass.
