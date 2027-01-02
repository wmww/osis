# TLA+ models
> Summary: The model of a question still open, a thing's grants and who is served by it (spec/sync-opens.md): settings, results and controls, and what no model covers.

A model goes once the design it checks is built and tests carry its controls (notes/principles.md, Model before building). A pass is "no failure this small". osis-keys walks the worlds of the key models that went over the rules themselves (core/keys/src/tests/walks.rs).

**`GrantsServed.tla`**: four nodes, each holding part of one thing's grants. The rule (RS_full, RS_line, RS_star, RS_fork, RS_founder, RS_hostile, RS_line_shown) passes. Two nodes that each know the other as revoked never meet (RS_line_given **fails** `Converge`) unless each shows its newer grant (spec/sync-opens.md §6 Show); its cost is that a party truly revoked is shown one later grant (RSC_shown_later **fails** `NoLater`). Open finding: RSC_saw, an admin told of an end it cannot hand on writes a grant that a node not told serves to the revoked party. The controls: the comments in `run.sh`.

## What no model covers
- **Forks**: a ring of three revokes; a store taking a delete only where its author has the role on every side the stamp's does (spec/sync-store.md §4).
- **Whom a key is sealed to by a writer that heard half**: a small model of it is in git (`git show 03c98f14ba^:notes/studies/seal-basis-model.py`); floors and derived keys not.
- **Floors, derived keys and freezing**, and a history seal checked against an end behind an actor (spec/keys.md §7).
- **Actors with somebody behind them**: `GrantsServed` has one thing, and actors with keys that never change.
- **Several writers awake**: each rotates once per cause, so the work is times the nodes awake.
