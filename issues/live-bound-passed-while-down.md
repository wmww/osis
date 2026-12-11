# A live bound passing while the node is down is never weighed
> Summary: Bodies kept while live (a setting's `keep` until T, a role-class body's `ROLE_KEEP`) start to count for the compaction trigger when their bound passes; one passing while the node is closed is counted by nothing after the open, so a writer leaves the aspect over the trigger until its next write.
> Priority: normal
> Tags: engine

Cause (checked): the trigger's estimates and the trigger table's acted-on verdicts (`Trigger::found`) are memory only. The table's first judgement after an open (`compact::act`, no `found`) owes only aspects the node may not write; one it may write whose live bound passed while down is recorded as already passed, and its uncounted bodies never count. Repro: `retention::compact::tests::live_bodies_kept_until_a_time_count_once_it_passes` with `lp.peers[0].restart(3)` after `lp.advance(3_600_000)`: nothing weighed. The same held before the trigger table (its `at` list was memory too).

Direction: the first judgement needs to know which bounds passed since the trigger last acted. Weighing every multi-body writable aspect with a passed bound at each open is O(their bodies) per open (every role-class aspect past `ROLE_KEEP` at an admin); a persisted time the trigger last acted (or the persisted HLC, if a bound on it can be made sound against drift) lets the first judgement count only bodies whose bound lies after it.
