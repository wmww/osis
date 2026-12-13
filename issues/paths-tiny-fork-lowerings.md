# paths_tiny_agree_large: fork lowerings unlike roles-model
> Summary: Since 8595af0c1d (roles-model's tiny views trust only fork candidates), `paths::paths_tiny_agree_large` fails on main: roles-model counts a fork lowering the perm walk does not.
> Priority: critical
> Tags: tests, perm

`OSIS_PERM_SEED=905852080326 cargo test -p osis-perm --test it -- --ignored --exact paths::paths_tiny_agree_large` fails on main as it stands (checked with the untested job's perm change reverted), world 947947363077, at core/perm/tests/it/paths/mod.rs:443:

`fork lowerings: model {WriteId(0000..08, 0), WriteId(0000..0a, 1)} defeated {}, walk {WriteId(0000..08, 0)} defeated {}`, trust {11}.

Cause untraced: either the walk's `Paths::fork_lowerings` is short of spec/validity.md §5.4 as 8595af0c1d and 7bd11de239 left it (issues/spec-code-gaps.md, §5.4 Fork lowerings count), or the model's new rule counts commit 10's part 1 (N5's write of Z := Read, beside its self-removal) wrongly. Owner: the forks line.
