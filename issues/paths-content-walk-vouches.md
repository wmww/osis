# The walk vouches for a content delta the model finds invalid
> Summary: osis-perm `paths::content::paths_content_agree_large` fails on main: a content delta is valid (vouched) by the walk, invalid by roles-model, at world 251915986366 (`OSIS_PERM_SEED=253297285010`, shard 0, delta 18) and 23067431336 (no seed variable, delta 9). Cause untraced.
> Priority: normal
> Tags: perm, tests

Seen in a gate at 8999834442 (core/perm/tests/it/paths/content.rs:154): "content world 251915986366: delta 18: model valid false, walk Some(Valid(Vouched))", every commit held, no trust. The world has `None` grants (commits 5, 6, 14) beside admin and write grants; the last closing-parts changes to the walk (109f77d53e, ad7128992d) are a guess, unchecked. The default seed fails too (world 23067431336, delta 9). Replay: `cargo test -p osis-perm --test it -- --ignored --exact paths::content::paths_content_agree_large` (about 5 s). Listed in tools/known_failures.txt (rate, at the gate seed). Fix with a hand-written world from the trace (notes/principles.md, Never pin a seed).
