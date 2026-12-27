# TLA+ and Python models
> Summary: The two models of a question still open, one read key per thing and its rosters (spec/keys.md, spec/sync-opens.md): settings, results and controls, and what no model covers.

A model goes once the design it checks is built and tests carry its controls (notes/principles.md, Model before building). A pass is "no failure this small". osis-keys walks the worlds of the key models that went over the rules themselves (core/keys/src/tests/walks.rs).

**`RosterServed.tla`**: four nodes, each holding part of one thing's roster. The rule (RS_full, RS_line, RS_star, RS_fork, RS_founder, RS_hostile, RS_line_shown) passes. Two nodes that each know the other as removed never meet (RS_line_given **fails** `Converge`) unless each shows its newer grant (spec/sync-opens.md §6 Show); its cost is that a party truly removed is shown one later grant (RSC_shown_later **fails** `NoLater`). Open finding: RSC_saw, an admin told of an end it cannot hand on writes a grant that a node not told serves to the removed party. The controls: the comments in `run.sh`.

**`told_of.py`** (about 12 CPU-minutes; `python3 told_of.py RULE WORLD` prints a failure's steps): things that read each other, role commits heard one by one or held back for good, each node acting at once on what it holds. A box is a leak (`Told`) where somebody its writer had something from knew that a removed party opens it. `Prompt`: all done and heard, a reader still waits for a pass. For issues/left-out-actor-sealed-to-an-old-key.md; it goes when that is built.

| rule | leaks (`Told`) in | else |
|---|---|---|
| today | 14 of 19 worlds | |
| `kept`, the one proposed | the four open: `given`, `regrant`, `beside`, `ring3-rotated` | `Prompt` fails under a false name alone |
| ... no rotation due for a key named | the four | readers shut out for good in `ring2-two`, `fork`, `lie` |
| ... parts dropped once a later one boxes the actor | the four | in `ring2`, `ring3`, `closed` too it leaks once a pass ends |
| ... names without what they are sealed to | the four | `Prompt` fails in 6 honest worlds |
| ... read from the commits of current keys alone | the four, `fork`, and five more | |
| ... names told on by each rotation; or read whoever wrote them | the four | removing the liar heals nothing (`lie-removed`) |
| ... names read for every thing | `given`, `regrant`, `beside` | who writes S alone shuts N out of M (`lie-other`) |
| ... read on the node's own side of a fork | the four, `fork` | |
| ... a closed actor's keys not named | the four | a key to a closed actor in `closed` |
| `told`: told on, for every thing, whoever wrote them | `given`, `regrant`, `beside` | `lie-removed` not healed; readers shut out in `fork` |
| the commits on every reading actor named | `given`, `regrant`, `fork` | the first case leaks once a pass ends without the remover |
| only an actor's keys made after the one boxed | `ring2-older`, `below`, `beside` | readers shut out for good in 14 worlds |

Every rule passes `Bounded`. Every world is played to its end but `fork`, cut at 31,000 states (`kept` once by hand at 500,000). What nobody told the boxer (`Any`) no rule keeps out. Not modelled: a node changing sides, floors, derived keys, a former writer of an actor signing its next key.

## What no model covers
- **Forks**: a ring of three removals; a store taking a delete only where its path holds on every side the stamp's does (spec/sync-store.md §4).
- **Floors, derived keys and freezing**, and a history box checked against an end inside an actor (spec/keys.md §7).
- **Permissions units at rest**: `RosterServed` has one thing and no actor above it.
- **Several writers awake**: each rotates once per cause, so the work is times the nodes awake.
