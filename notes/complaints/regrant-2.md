# Complaints: regrant-2
> Summary: A storm can't be shrunk; a heavy-lock holder past its limit stalled the sweep and gate.

- A ManualNet storm fails only once its seed is marked hung (`testenv::hung`, once per job), so `OSIS_WORLD_SHRINK=1` cannot shrink one: every candidate runs to the CPU bound. I shrank world seed 52 (117 steps to 7) only with a local hack failing at 300 deliveries with the wall clock standing, kept across `until` calls. A storm bound of its own (deliveries at one instant, per run) would let shrinks work.
- An `epoch-model` run held the heavy lock about 40 minutes, past its limit, while the sweep and the gate waited.
