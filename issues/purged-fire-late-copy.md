# A late copy of a purged fire past its keep bound stays pending
> Summary: A stored late copy of a fire its admin purged stays pending (WaitBlobs) after the fire's keep bound passes, where the pend verdict says the copy brings nothing; cause not checked.
> Priority: normal
> Tags: engine, tests

Seen while reworking `apply::pend`'s test of a late copy of a fire going at its keep bound (deleted: its fixture set a drop by hand that the drop table, `retention::drops`, now fetches back). Reworked fixture: a thing keeping `t:log~0` an hour, a fire, the admin's purge of the fire (the part dropped `DropFor::Other`, gone), then a copy of the fire's part stored pending under the held commit with `Reason::WaitBlobs` by hand (`apply::pend`). Before the bound the verdict's part reads `Part::Gone` (purged, `takes_late` true); past it `Part::Skip`; the copy is examined (the verdicts differ) but stays pending `WaitBlobs`.

Cause guessed, not checked: the examination's purged-part path (`retention::pending::strip_purged`) keeps the copy, or the hand-stored `WaitBlobs` is the fixture's own artefact. The order seed 294126764479 face (a late copy of a fire dropped past its keep bound) is otherwise covered by construction (the pend verdict reads `takes_late` through the clock); a focused test of it reached through real drops is owed.
