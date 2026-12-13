# The walk and the tiny model disagree on a fork's lowerings
> Summary: `paths::paths_tiny_agree_large` fails on main at gate offset 837958846137 (world 847263059139, flags mode, trust {16}): the walk counts commit 1's two writes as fork lowerings, the model does not. Untraced.
> Priority: normal
> Tags: perm, tests

Replay: `OSIS_PERM_SEED=837958846137 cargo test -p osis-perm --test it -- --ignored --exact paths::paths_tiny_agree_large`. Fails at core/perm/tests/it/paths/mod.rs:466: "fork lowerings: model {5.0, 11.0} defeated {11.0}, walk {1.0, 1.1, 5.0, 11.0} defeated {11.0}". Commit 1 (H at ts 3: B := Read may grant, N6 := Write, H := Read, none listing) is a lowering only by the walk's count. Which side the spec (spec/validity.md §5) gives is not yet checked.
