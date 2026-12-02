# flat_work counts a one-round spike as growth
> Summary: `growth::a_declined_grant_returns_storage_to_a_fresh_worlds_*` fails when a one-off spike of read's judgements lands in its late window; the spike is on main too, a round earlier.
> Priority: normal
> Tags: sync, tests

`growth::flat_work` compares read's judgements over rounds 2-4 with the last three and fails on any rise. The declined arm has a single-round spike: 6 bodies judged again on store blob rows (`read: judged <- store: blobs`, `read: judged unchanged <- store: local rows 0x45`), +12 judgements. On main (8581c80d15) it falls in round 7, outside both windows; with certificate copies keyed by cut (two copies per commit and thing where a store reads some parts) every round judges 8 fewer bodies and the spike moves to round 8:

`core/sync/tests/it/growth.rs:887`: `declined: read's judgements per round grow with the rounds played: rounds 2-4 570, the last three 580 ([[194, 1851, 22], ..])`

Cause guessed: a one-off event (not growth: no later round repeats it), such as the first round's tombstones or keeps ending. Fix: find the event; if it is a one-off, keep it out of the comparison by construction (the arm settles it before round 2, or the windows exclude it by what it is), never by a tolerance.
