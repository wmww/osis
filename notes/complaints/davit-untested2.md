# davit-untested2
> Summary: mutate.py has no per-test timeout, and sweeps hand-roll plant lists.

- A plant that makes a test hang (a loop that never ends, a transport test awaiting forever) stops a whole `tools/mutate.py` batch: nothing times it out, and `ulimit -t` misses a test that waits without CPU. Cost: three runs stalled until killed by hand. Wanted: a per-binary wall timeout in `run_bins` (a killed copy counts as a failure).
- Sweeping a crate means writing every plant by hand. A generator of plant sites (comparison boundaries and flips, `if` conditions never true, `&&`/`||` clauses dropped, `± 1`, `min`/`max`) feeding `mutate.py` made the osis-base, -store, -transport and part of the -crdt sweeps possible; it was a throwaway script. Worth a `tools/` home with a test.
- A by-hand TLC hold kept the heavy lock past 40 minutes (its `heavy` limit is about 10), so every mutate batch under `MUTATE_HEAVY` waited.
