# Landing the new judging of roles: a store serves one its granter removed
> Summary: The branch `grommet-judgement-spec` is built whole and its gate fails on one thing: in an open fork a blind store goes on serving whoever one side granted and then removed, as spec/validity.md §5.3 reads each undecided act by itself. What is decided there, and what else is left to land.
> Priority: critical
> Tags: perm, sync, spec, security, tess-call

## What holds the landing
Properties `bent::one_bend_plain` and `bent::two_bends_plain` (parts `Fork` and `Split`): "party 2 serves party 3 by Sync on the team, which it has in no reading". Replay: `OSIS_SYNC_START=393459573685 OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact bent::one_bend_plain`. All the gate's 7 failing seeds say the same of a party; one was traced.

**Smallest example**: Alice and Eve remove each other from T, which a store keeps. Alice then grants Bob read on T, and removes him.
- On Alice's side he was granted and removed. On Eve's he was never granted. So no side gives him a role.
- In the open reading both acts are undecided. The grant is read as standing and the removal as fallen, each as helps him, so the store serves him, and would take a stamp of his had he been given write.
- It lasts as long as the fork, which a removed admin starts at will. spec/sync-store.md (Properties, A removed writer stops) says otherwise. The walk of each side on main refuses him.
- What he gets is ciphertext and the roster: Alice's removal rotates.

One granted before the fork, and removed by one side since, is served by right: the other side keeps him.

**Ways out**, none modelled:
1. Leave it, say so in spec/sync-store.md, and let the tests' ear read stores by `Side::May`'s rule (core/engine/tests/it/common/ear.rs `served`). Reading each grant as any one side leaves it was tried there and does not cover this.
2. Tighten §5.3: an undecided taking strikes an undecided giving where whatever would fell the taking fells the giving too, as with two acts of one author along one path, the giving first. Needs roles-model first, and the check that every side is still enclosed (engine `keys::sides::what_is_owed_covers_every_side`).

## Left besides
- tools/test_cost.txt has no line for `roles-model/roles_model` (the gate prints 320); its default tests are new with `paths/loops/tests/`. Say so in the commit.
- Then `tools/merge-branch gate judgement-build` and land. All other steps of the last gate passed.
- issues/roles-model-old-walk.md, issues/readers-of-two-sides-share-nothing.md.
