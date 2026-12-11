# A node whose device fails keeps syncing, and a failed call may have taken effect
> Summary: With a power loss planted at a node's n-th durable write (`Fault::Crash`), the node keeps stepping inside a network run with every write failing (a storm in 10 of 32 world histories). Separately, any write call (`commit`, `grant_keys`, `set_role`, ...) can return `Err` after its commit is durable, and the API does not say what a failed call may have done. The world driver loses power only between calls and runs until both are settled.
> Priority: normal
> Tags: api, osis, engine, sync, tests

Two problems, found together by the world driver (notes/test-design.md, The world). `World::power_loss` is marked Interim on this issue.

**A failing store keeps syncing.** A node whose every durable write fails goes on answering peers and dialing. Some exchange retries without bound against a node that takes nothing in; spec/sync-streams.md bounds work per message, not a node that never progresses. Untraced. Direction: a step whose store write fails stops the node's sync and backs off, or the node goes down (issues/step-failure-closes-every-connection.md is about one failed step). Reproduce: a world test planting `Fault::Crash` on a node's device (`World` keeps each node's `Faults`) at its write 2, then `run`.

**A failed call may have taken effect.** Two causes, both general:
- `Engine::run` commits its transaction, then ends the writer step (`step_end`, `settle_outside`), whose failure turns the call's `Ok` into `Err`: every call through it can fail after its commit landed, a `Write`'s `commit` included. `grant_keys` also takes the holder's keys in a transaction of its own before the grant.
- A failed sync (`Unsynced`) leaves even a one-transaction commit's outcome unknown (notes/local-store.md, Failed writes). So "one batch per call" cannot make `Err` mean "nothing happened".

How serious: every write call is affected, but only on a failing device. A caller retrying a failed commit may write twice (a list insert, a counter). A caller told a grant failed may leave a party holding a role it believes the party lacks; a removal reported failed is the safe direction. Direction: the API states that `Err(Storage)` leaves the outcome unknown, and a caller reads to learn it (`Error::Storage` and notes/api-design.md say nothing now); every other `Err` means nothing changed, so work after a landed commit never fails the call (it is the node's own, retried at its next step).

What the world needs before it can lose power inside a call or a run: the storm fixed, and a log that takes a call answering `Err(Storage)` as unknown, settled by reading after the restart.

## Direction
One cause: the node goes on after its store failed. A failed durable write closes the node (no further steps, syncs or calls; the next open recovers from what is durable), so nothing storms. A write call returns `Err` only when its commit is not durable; work after the commit that fails is the node's, not the call's, and a store failure there closes the node. A failed fsync leaves the outcome unknown to the caller: the call says so (a distinct error), and the reopened node shows what committed. The in-place reload goes with it, and everything there only for it: `Engine::reload_owed`, `failed_seen`, `taken_failed`, `Event::Reloaded`, and `Engine::run_in_derivation` (a trial must not reload: the reload would replace the `Core` a derivation around it is settling, and the trial puts back copies of the old one). Until then, readings between a failed write and the next `run` read the in-memory `Core`, which may lack work taken outside the failed transaction; they are consistent with each other and replaced at the reload.
