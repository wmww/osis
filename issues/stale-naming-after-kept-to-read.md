# A naming stated in the step a unit stops being kept unread stays shared at the peer
> Summary: A node that comes to read a thing it kept unread, in the same step a new sharing point opens (here by its own claim's secrets), states the kept unit within the new open as a store and retracts it only within the old one: its peer keeps the kept unit in the shared set, the node does not ("node 0 and node 1 hold different shared sets on their connection", history.rs:1437).
> Priority: normal
> Tags: sync

Cause guessed from a trace (`OSIS_SYNC_TRACE=0,1:t1,opens`), not checked in code. Repro (fails on worlds 8, 11, 14; passes on world 0): `differential::holds_on(8, 3, 3, &script, String::new(), false)` with
`[Partition(1, 2), New(0), New(0), Grant(0, 0, 1, Reads), Grant(0, 1, 1, Syncs), Rotate(0, 0), Give(0, 1, Holder::Thing(0), Reads), Run]`
(seeds 8, 11, 14 of `differential::a_grantee_meeting_rotations_past_its_grant_takes_its_claims_secrets_spec_permissions_3` reach it).

Node 1 keeps thing 1 unread (sync) and meets thing 0 (read) after its rotation, taking the rotation's claim's secrets (spec/permissions.md §3 No secret taken back), so it reads thing 0 and, through thing 0's grant on thing 1, thing 1. In one step (d89) it sends a Name stating the kept unit of thing 1 as `Store` (which node 0 reads as within thing 0's open), drops its kept-unit entries, and sends a Name retracting the kept unit within thing 1's open only. Its own member for the kept unit is then none; node 0's stays (within thing 0). Likely the statement for the new open was computed from the naming before the step's holding change and is not retracted by `moved_naming`, which walks only the opens where the naming was said before (spec/sync-opens.md §6: a change of naming is a statement in every open it touches). Not reproduced without the claim path, which is what puts both changes in one step.
