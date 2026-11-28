# sheave-v12-f1
> Summary: tools/mutate.py's per-mutation logs do not name their mutation, so a lost stdout (piped through tail) loses which row is which.

- I ran a 7-mutation batch through `| tail -20`; only the last row survived, and one mutation did not build so the logs were renumbered (`mutant-k.log` is the k-th built, not the k-th given). Nothing in a log names its plant, so I reran four mutations to attribute them (minutes). Would have prevented it: mutate.py writing the FILE/OLD/NEW of each mutation as the first line of its log (and the table to a `rows.md` in MUTATE_OUT).
