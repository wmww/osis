# sheave-f1-evidence
> Summary: editing a file while tools/mutate.py builds folds its plants into the edit.

- I edited two engine files while `tools/mutate.py` was building with its plants in them: my script read the planted text and wrote it back, so the plants stayed in the source and the batch's build was of an unknown mix. I recovered by copying back mutate's `.orig` copies and redoing the edit. Would have prevented it: mutate.py refusing to start while the tree is dirty in its target files is not enough (they were mine to edit); a lock file it holds in the worktree that `Edit`-style tools or a pre-edit check honour, or simply a loud line in its usage: "edit nothing in the worktree until it prints its first row".
