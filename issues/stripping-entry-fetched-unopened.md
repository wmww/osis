# A stripping entry that gives a missing part may be fetched and dropped without end
> Summary: A body counting missing fetches an entry shown at a source where the entry carries a part counting as never received here, even one that strips here (spec/sync-judgement.md §4 Dropped bodies). If it arrives and does not open (no secret opens it now), it gives nothing, leaves again as must-not-hold and is fetched again. Read from the code, not reached by a test or a seed. The same loop through a loss as spare is closed (an entry giving a missing part loses to none).
> Priority: low
> Tags: sync

Cause guessed (read in core/sync/src/read/judge.rs: `would_leave` answers no for any blob `gives_missing` names, before it asks whether the blob strips; `body` then drops a held blob that strips whatever it gives). The rule assumes a fetched entry opens. Where it does not, the acts go Fetch, DropOwn, Lift and Fetch for as long as the connection stands, as world seed 127 did through a loss as spare.

Not closed like the spare case: a blob carrying a stripped part must leave (its bytes hold what a purge took), so it cannot wait unopened. Direction: fetch it only where it would open now, which needs the wrap the source shows it under (a row of a known blob keeps none, spec/sync-judgement.md §4 Rows), or have the arrival that did not open keep the entry's tombstone until a secret of its unit's thing arrives.
