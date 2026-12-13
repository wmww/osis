# A thing wanted no more while away is never named so
> Summary: A node that stops wanting a thing while no connection holds a record (or whose Wants naming it "no longer wanted" is lost with its connection) never tells that record's peer: the peer keeps the ask until it can answer it, then sends a Found nobody wants. Cause read in the code, no repro.
> Priority: low
> Tags: sync

spec/sync-opens.md §4 Wanted: a thing is named once per record, and the record keeps only how far its held-set log's wanted entries were told (`Record::wants_at`). A thing wanted no more leaves the log, so nothing past that position says so: `Opens::follow_wanted` names it "no longer wanted" only on the connections up in that step, and `tell_wants` at a take names only entries still in the log. The same shape as a unit that left (issues/carriage-close-while-away-lists.md): what this side owes the peer is the difference between what it wants now and what the record was told, and the record keeps no image of the latter.

Cost: per such thing and record, one ask row at the peer until an open there covers the thing, then one Found (a sharing point and record chain of a thing the asker asked for and dropped), which the asker ignores and answers, ending the ask. Where no open ever covers it the ask stays as long as the record.

Direction: make the wanted set told a function the record can judge, as a unit's leaving is (notes/sync-opens.md, A unit's leaving is judged): a Wants that replaces the peer's asks (a whole naming, sent at the next take when the record's told set may hold a thing wanted no more: one bit per record, set in the step a wanted thing goes with no connection or a "no longer wanted" unanswered), which needs a wire form saying "these are all" (spec/wire.md §11.2 Wants carries changes only).
