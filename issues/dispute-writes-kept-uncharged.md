# A removed admin's backdated role commits are kept uncharged, and its disputes cap the listing
> Summary: A removed admin can sign any number of role commits backdated before its removal. Each its remover did not list applies in the first pass and is dropped (some pass applies it), and each lowering of its remover is a dispute (R, holder): both give (`Walk::gives`, `Sides::names`), so every node reading the thing keeps each whole, charged to nobody (spec/validity.md §4 What a node keeps). `Osis::disputes` lists at most `LIST_MAX` (64) open ones in commit ID order, so the flood pushes an open dispute with no recorded side past the cap (counted, not listed).
> Priority: normal
> Tags: security, engine, sync, perm, api, tess-call

## Storage
Some pass applies: in the roles-model, B (admin) writes n grant writes backdated before Z's removal of B, which lists none: all n give, though letting all n go reads alike (`let_go_moves` with the settled walk alone finds nothing). The rule over-keeps: a part some pass applies matters only where a drop or verdict that stands read it. Narrower: the least set holding the settled walk's applied parts and each dropped lowering a standing drop of which the reading needs, closed under the hops a standing verdict of a kept part read. In random tiny worlds (`tiny`, every commit held) commits some pass applies exceed those the settled walk applies by 3% at 12 commits, 16% at 30, 49% at 60.

Disputes: each R is kept whole with whatever else its commit carries. A bound must not depend on arrival order (which R is kept) and must leave each node able to list and choose a side; e.g. charge a dispute's R to its bringer like any entry once another R of the same author and holder is kept, if the sides read the same whichever one is held.

## Keeping every role commit (stopped for Tess)
Proposal (3a8f72f7ca review): keep every held role commit, charge what applies nowhere to its bringer (spec/sync-store.md §5 Peer budget), delete letting go.

What it gives: a role commit leaves only with its last entry (its charge gone, no other record takes it), whole, as never received: no header-only state, no missing-again triggers. Below the budget a node holds every role commit brought to it, so the let-go faces (issues/role-commit-let-go-needed.md, the livelock) cannot arise. One dropped comes back through rows and budget marks; marks must then also be owed when a role on S's things moves (sync `Ground::inputs` digests only the read secrets and the head write key).

Why it stops: past the budget the charge decides what goes, so every commit it charges must read alike held or not.
- **Charge by the settled walk** (bounds the flood): charges commits whose drops stand. roles-model `what_some_pass_applied_gives`: admins removing each other in a chain; B's removal of X applies in the first pass, drops X's removal of Z, and is then dropped by M's removal of B; without it Z is gone. Honest, and charged. Any party bringing entries can fill relays' budgets with junk until such a commit is refused at a node, and honest nodes read different rosters: breaks Convergence and "malicious readers can only waste storage".
- **Charge only what no pass applies**, nor what a giving commit waits for, a held keyset names or a recorded side holds (today's keep rule, deciding the charge alone): dropping one moves no reading (a later part on its hop turns unjudgeable rather than invalid; both apply nothing). No promise moves, storage as today, but the flood stays free: this issue stays open.
- **Between**: no cheap rule found. "A lowering whose drops stand is free" lets a chain of lowerings, each dropping the next, ride on one charged part. Exact is "the reading without it differs": a walk per commit dropped.

Either way, for fork exclusion: seeds are read without authority, so a part no pass applies can make a fight (spec/validity.md §5.2) and so move F and what is excluded (notes/forks-principle.md). F must not read charged parts, or the second option's "moves no reading" fails once exclusion lands.

Options:
1. Build the second: delete letting go, today's keep rule as the charge only, marks owed on role moves. Better than today at no storage cost; the flood bound stays here.
2. Build the first and weaken the promises: role readings converge only while no bringer's budget overflows.
3. The exact charge: a walk per dropped role commit, so work grows with the dropped role history.

Recommended: 1.

## Listing and detection
A face of issues/work-grows-past-change.md. Finding disputes walks once per contestable removal (no exact filter exists: notes/disputes.md, Scan bound); detection (engine `sides::after_update`) reads every open dispute. `Engine::disputes(max)` lists the first `LIST_MAX` in commit ID order and counts the rest; every recorded side is listed whatever the cap, so nothing hides silently. The cap is no parameter of the `osis` API or CLI. Options: the bound as a parameter of `Osis::disputes`, or listing the recently flipped candidates first as detection does.
