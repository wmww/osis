# sheave-v18-f2: mutants that hang
> Summary: tools/mutate.py has no per-mutant timeout outside seeded tests; two mutants looping `Engine::reexamine` hung about 12 minutes each until killed by PID.

A mutant that makes a loop spin (here `reexamine`'s re-read loop) runs forever: OSIS_SEED_TIMEOUT_SECS covers seeded tests only. Each hang was found by watching `ps` and killed by hand. A default per-mutant wall cap (a multiple of the unmutated run's time), reporting the row as "timed out", would have saved about 25 minutes.
