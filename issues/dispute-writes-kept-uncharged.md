# A removed admin's disputes are unbounded: every counter-removal kept, charged to nobody, and the listing capped
> Summary: A removed admin can sign any number of backdated lowerings of its remover, each its own dispute (R, holder). A role commit holding a dispute's R gives (`Meta::gives`, `Sides::names`), so every node reading the thing keeps each whole, charged to nobody (spec/validity.md §4 What a node keeps); and `Osis::disputes` lists at most `LIST_MAX` (64) open ones in commit ID order, so the flood pushes an open dispute with no recorded side past the cap (counted, not listed).
> Priority: normal
> Tags: security, engine, sync, perm, api

## Storage
Each R is kept whole with whatever else its commit carries. A bound must not depend on arrival order (which R is kept) and must leave each node able to list and choose a side; e.g. charge a dispute's R to its bringer like any entry once another R of the same author and holder is kept, if the sides read the same whichever one is held.

## Listing and detection
A face of issues/work-grows-past-change.md. Finding disputes walks once per contestable removal (no exact filter exists: notes/disputes.md, Scan bound); detection (engine `sides::after_update`) reads every open dispute. `Engine::disputes(max)` lists the first `LIST_MAX` in commit ID order and counts the rest; every recorded side is listed whatever the cap, so nothing hides silently. The cap is no parameter of the `osis` API or CLI. Options: the bound as a parameter of `Osis::disputes`, or listing the recently flipped candidates first as detection does.
