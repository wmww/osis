# A grant signal whose timed grant has passed its until is followed until the finalize
> Summary: `flows::inbox::signal_ended` reads the holder's grant without its `until`, and signals are judged only as commits move, so a signal telling of a timed grant past its `until` (spec/permissions.md §2: removed from then) is followed, X's stub held, until a finalize of that grant is held here; spec/sync-inbox.md §5 lets it go once the grant gives none.
> Priority: low
> Tags: engine

Fix: judge the grant alive at the node's clock (`alive_at`, as `Core::grant_now`), and judge signals again when the earliest `until` among their grants passes (as `roster_of` reports its next `until`). With no writer to finalize, the stub stays until the fire leaves the inbox's held history.
