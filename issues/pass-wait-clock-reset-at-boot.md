# A wait for an absent peer never ends where every boot sets the clock back
> Summary: A complete pass begun again after a restart is credited only the wall time since its row. A node whose clock reads the same time at every boot (none that runs on battery) and that restarts within `PASS_WAIT_MS` never ends one while a recorded peer is away.
> Priority: low
> Tags: sync

spec/sync-status.md §1. The monotonic clock restarts too, so nothing durable says how long a run lasted. A fix writes that down during the run, at a write per pass under way. Such a clock also stalls other rows dated by wall time (deletion marks, `ROLE_KEEP`).
