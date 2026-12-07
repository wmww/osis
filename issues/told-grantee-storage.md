# A told grantee does not return to a fresh world's storage
> Summary: osis-sync's releasing-everything tests fail once the grantee is told by a locator: its account's and node root's `holds.0` snapshot records (`c/`) keep about 720 bytes a fresh node's lack, and a retained copy erased leaves its thing's record and commits held with nothing rooted needing them.
> Priority: normal
> Tags: sync, engine, tests

Ignored, each failing at `as_fresh`:
- `growth::granted_and_redeemed_things_return_storage_to_a_fresh_worlds`, `growth::releasing_a_purged_thing_returns_storage_to_a_fresh_worlds`, `growth::releasing_a_disputed_thing_returns_storage_to_a_fresh_worlds`, `growth::a_dependent_thing_leaving_goes_while_its_unit_stays`: `the other: c/ (18, 58812), a fresh node's (18, 58077), 2 removals`, the rows a fresh node lacks being the two `holds.0` snapshots (its account's and its node root's). Probed: the same world with the grantee told (`World::tell`) or not differs only there (58812 against 58094, a fresh node 58077); the snapshot commits themselves are the same size either way (488 B and 442 B), so the extra is in the record rows, not the commits; the sync set at the end is the same.
- `growth::releasing_a_retained_copy_returns_storage_to_a_fresh_worlds`: `retained: the other: rows by family`, the erased copy's thing kept whole (`c/`, `bp/`, `hf/`, `hr/`, `ou/`, `t/` rows) and `why_kept`: `nothing rooted needs it: it is in no queue (Core::pass_due, Core::lost_due): nothing will judge it, a missed note`.
