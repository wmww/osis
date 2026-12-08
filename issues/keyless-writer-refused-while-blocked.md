# A writer whose write role runs through a keyless grant is refused while blocked
> Summary: A node reading a thing by keys whose write role on it comes only through a keyless grant may not rotate it (spec/keys.md §2 Who rotates), so while an epoch it would write under is blocked (a departure it knows uncovered) its write is refused with `Permission` until a rotator rotates (spec/keys.md §11 Writing); `role_on` reports read meanwhile. An accepted edge case of role cycles.
> Priority: low
> Tags: engine, keys

Shape: tag G holds write on T by a grant made keyless by T's earlier grant on G; a node of G reads T another way (a direct read grant, the public). A reader of T removes itself, carrying no rotation; the node learns it. Test: `role_paths::a_keyless_writer_blocked_by_a_known_departure_is_refused_until_a_rotation`. Where every write path into T is keyless, nobody rotates and the refusal lasts. An admin role so held reads read too, though its role commits are not refused.

Why not closed by a rule:
- Write implying key access makes validity read key access, which reads the walk (the loop notes/forks-principle.md rejects).
- Letting a keyless writer rotate leans on the rotator departure to cover its later removal (issues/role-snapshot-loses-key-inputs.md, Rotator unknown).

Option if it matters: hold such a write local, unsigned, and build it (stamp, counters, CRDT order behind any later write on the same aspect) once an unblocked epoch is held; persisted across restart, dropped with a status if the role goes first.
