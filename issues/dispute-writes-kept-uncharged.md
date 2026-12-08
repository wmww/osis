# A removed admin's backdated role commits are kept uncharged, and its disputes cap the listing
> Summary: A removed admin can sign any number of role commits backdated before its removal. Each its remover did not list applies in the first pass and is dropped (some pass applies it), and each lowering of its remover is a dispute (R, holder): both give (`Walk::gives`, `Sides::names`), so every node reading the thing keeps each whole, charged to nobody (spec/validity.md §4 What gives). `Osis::disputes` lists at most `LIST_MAX` (64) open ones in commit ID order, so the flood pushes an open dispute with no recorded side past the cap (counted, not listed).
> Priority: normal
> Tags: security, engine, sync, perm, api, tess-call

## Storage
Some pass applies: in the roles-model, B (admin) writes n grant writes backdated before Z's removal of B, which lists none: all n give, though forgetting all n reads alike (`forget_moves` with the settled walk alone finds nothing). The rule over-keeps: a part some pass applies matters only where a drop or verdict that stands read it. Narrower: the least set holding the settled walk's applied parts and each dropped lowering a standing drop of which the reading needs, closed under the hops a standing verdict of a kept part read. In random tiny worlds (`tiny`, every commit held) commits some pass applies exceed those the settled walk applies by 3% at 12 commits, 16% at 30, 49% at 60.

Disputes: each R is kept whole with whatever else its commit carries. A bound must not depend on arrival order (which R is kept) and must leave each node able to list and choose a side; e.g. charge a dispute's R to its bringer like any entry once another R of the same author and holder is kept, if the sides read the same whichever one is held.

## Charging past the budget (Tess)
Built: every held role commit is kept whole; one of another's that gives nothing (what no pass applies, no giving commit reads through, no held keyset names and no recorded side holds: spec/validity.md §4 What gives) is charged to its bringer and goes whole with its last entry; a role move on its things owes the budget marks (spec/sync-store.md §5). Below the budget nothing is forgotten; storage is as before, and the flood stays free: a removed admin's backdated grants each apply in some pass, so they give and are charged to nobody.

Past the budget the charge decides what goes, so every commit it charges must read alike held or not. Charging by the settled walk alone (bounds the flood) charges honest commits whose drops stand: roles-model `what_some_pass_applied_gives` (admins removing each other in a chain; B's removal of X applies in the first pass, drops X's removal of Z, and is then dropped by M's removal of B; without it Z is gone). Any party bringing entries can fill relays' budgets with junk until such a commit is refused, and honest nodes read different rosters: that breaks Convergence and "malicious readers can only waste storage". No cheap rule between was found ("a lowering whose drops stand is free" lets a chain of lowerings ride on one charged part); exact is "the reading without it differs", a walk per commit dropped.

Options:
2. Charge by the settled walk and weaken the promises: role readings converge only while no bringer's budget overflows.
3. The exact charge: a walk per dropped role commit, so work grows with the dropped role history.
Or leave the flood open.

For fork exclusion: F reads only parts signed with authority (spec/validity.md §5.4 Signed with authority), so a part no pass applies makes no fight and joins none (`sides::tests::junk_signed_with_no_authority_joins_no_fight`); a charge rule for the backdated parts some pass applies must keep each fight's signed seed held, or F changes with what is let go. Past the budget a forgotten lowering can also become a dispute unseen (issues/refused-dispute-write-not-pulled.md).

## Listing and detection
A face of issues/work-grows-past-change.md. Finding disputes walks once per contestable removal (no exact filter exists: notes/disputes.md, Scan bound); detection (engine `sides::after_update`) reads every open dispute. `Engine::disputes(max)` lists the first `LIST_MAX` in commit ID order and counts the rest; every recorded side is listed whatever the cap, so nothing hides silently. The cap is no parameter of the `osis` API or CLI. Options: the bound as a parameter of `Osis::disputes`, or listing the recently flipped candidates first as detection does.
