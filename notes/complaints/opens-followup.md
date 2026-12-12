# opens-followup
> Summary: A tool test that fails under load, and a model hold that ran past its limit at one worker.

- `tools/heavy_test.py` ("idle then busy: yields, stops, resumes") failed in a gate's checks at load 82 and passed alone a minute later. It runs whenever a change touches core/test/tla/run.sh. It should not depend on the box being quiet, or the gate should retry it once alone.
- `core/test/tla/run.sh` runs TLC at one worker unless `TLC_WORKERS` is set, so a config a README times "by hand" at a few million states holds the heavy lock for its whole single-threaded length: `OVB_forget_holder` held it 25 minutes past its limit and two gates waited. Either run.sh takes every core inside a hold (`HEAVY_HELD`), or one-worker runs stay out of the lock (notes/build.md says a one-worker TLC is unlocked; the brief said one config per hold).
