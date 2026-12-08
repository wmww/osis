# davit-snapshot-3-review
> Summary: A `--base` gate of a job already on main blamed it for another job's regression.

The job was on main, so the gate ran with `--base` set to the commit before it. By then main also held reader boxing (885e05017d). That broke `rotation_holds_large` at one seed, and its follow-up b8c4d46b21 fixed it. The base replay compared against the old base, so the failure showed as NEW for this job. Bisecting it took about 30 minutes. What would have helped: the base replay (or `--base` itself) also running the seed on origin/main and saying when it fails there, or when it passes there and fails only in the gated tree.
