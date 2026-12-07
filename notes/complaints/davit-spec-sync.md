# davit-spec-sync
> Summary: tools/spec_remap.py half-rewrites a range it reports as not placed.

- A range `spec/x.md §2-§3` where both ends move is listed "not placed (a range with an end that moves)", yet the run still rewrote its far end as a bare `§3` (old §2-§3 became §3-§3, old §1-§2 stayed §1-§2 with the wrong far end). 17 ranges had to be found from git and set by hand. Prevented by: leave a not-placed range untouched, or map both ends when each is a whole-section move.
