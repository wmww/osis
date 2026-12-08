# davit-keep-roles2
> Summary: tools/mutate.py left a mutant in a file edited during its build, and I committed it.

- I edited core/engine/src/engine/mod.rs while `tools/mutate.py` was building. It then left the file alone (as documented), so the planted `();` stayed, beside a `.mod.rs.*.orig` copy, and `git add -A` committed both; a full test run passed with the mutant in. Prevention: mutate could refuse to start when the worktree has uncommitted edits to a target file and lock the files it plants, or `tools/policy.py` could reject `*.orig` files.
