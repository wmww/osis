# A removed admin's backdated role commits are kept uncharged, and its disputes cap the listing
> Summary: A removed admin can sign any number of role commits backdated before its removal. Each its remover did not list applies in the first pass and is dropped (some pass applies it), and each lowering of its remover is a dispute (R, holder): both give (`Walk::gives`, `Sides::names`), so every node reading the thing keeps each whole, charged to nobody (spec/validity.md §4 What a node keeps). `Osis::disputes` lists at most `LIST_MAX` (64) open ones in commit ID order, so the flood pushes an open dispute with no recorded side past the cap (counted, not listed).
> Priority: normal
> Tags: security, engine, sync, perm, api

## Storage
Some pass applies: in the roles-model, B (admin) writes n grant writes backdated before Z's removal of B, which lists none: all n give, though letting all n go reads alike (`let_go_moves` with the settled walk alone finds nothing). The rule over-keeps: a part some pass applies matters only where a drop or verdict that stands read it. Narrower: the least set holding the settled walk's applied parts and each dropped lowering a standing drop of which the reading needs, closed under the hops a standing verdict of a kept part read. In random tiny worlds (`tiny`, every commit held) commits some pass applies exceed those the settled walk applies by 3% at 12 commits, 16% at 30, 49% at 60.

Disputes: each R is kept whole with whatever else its commit carries. A bound must not depend on arrival order (which R is kept) and must leave each node able to list and choose a side; e.g. charge a dispute's R to its bringer like any entry once another R of the same author and holder is kept, if the sides read the same whichever one is held.

## Listing and detection
A face of issues/work-grows-past-change.md. Finding disputes walks once per contestable removal (no exact filter exists: notes/disputes.md, Scan bound); detection (engine `sides::after_update`) reads every open dispute. `Engine::disputes(max)` lists the first `LIST_MAX` in commit ID order and counts the rest; every recorded side is listed whatever the cap, so nothing hides silently. The cap is no parameter of the `osis` API or CLI. Options: the bound as a parameter of `Osis::disputes`, or listing the recently flipped candidates first as detection does.
