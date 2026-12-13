# Walk and story failures at gate seed 66445127310
> Summary: Three property failures the gate found on main at seed 66445127310: tiny world 43597505709 reads otherwise walked incrementally or by components than from scratch, and roles-model random world 66445130069 shows a node a removal that applies on no side it is shown.
> Priority: normal
> Tags: perm, tests

Found by the `forks-list` gate (a roles-model control only, no change under `Rules::fixed()`). Causes untraced.

- `paths::incremental::paths_incremental_agrees_large` (core/perm/tests/it/paths/incremental.rs:268): "world 43597505709 TinyMode { flags: false, detached: false, keys: false, honest: None }: incremental and from scratch differ", and the same with `honest: Lists`.
- `paths::single::paths_components_agree_large` (core/perm/tests/it/paths/single.rs:141): the same tiny world, walked by components.
- roles-model `paths::tests::random_worlds_hold_large` (`OSIS_ROLES_START=66445127310`): `fork` 6 in world 66445130069. Replay: `cargo run --bin roles-model -- 0 paths --only 66445130069`: "fork: node 7: removal 21 is not applied, nor where the forks shown are trusted {}" (also noted: "silent under the spec's fork rule").

Gate env for the perm pair: `OSIS_PERM_SEED=66445127310` (the world numbers above are what it prints).
