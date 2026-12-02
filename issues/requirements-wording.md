# spec/requirements.md lines that no longer match the design
> Summary: Keys through holding (cards, inboxes and grant notices by signal gone) and sync ID = tid (stores judge steps from the roster) landed; six requirements lines still describe the old design. Proposed wording below for Tess to approve, change or reject.
> Priority: normal
> Tags: spec, tess-call

Each line: current text in short, then the proposed text.

- **Line 15 (Account)**: "…and where others reach it: an ordinary thing its nodes hold roles on." → "…: an ordinary thing its nodes hold roles on."
- **Line 49 (what a node holds)**: "…it has learned where the thing is, from [the removed signal] or from something it already syncs." → "…it has learned where the thing is, by being told (a locator) or from something it already syncs."
- **New line (after 49)**: "One can grant a role to a thing only after reading something it holds a role on, or being handed its keys. Readers of a thing see its holders, their key changes and their nodes' removals."
- **Line 62 (what a node that cannot read learns)**: "A node granted sync on a thing learns that thing's identifier and who granted it. Never keys, values, what a thing is, or whom its role grants name." → "A node granted sync on a thing learns its identifier, how it was created and who holds roles on it. Never keys or values." (drops "a padded count" of holders, since such a node now holds the roster).
- **Line 64**: "…knows none of its role holders and never waits on their liveness." → "…never waits on its role holders' liveness."
- **Line 65**: drop "a grant from outside" from the list of parties using the per-thing budget.
- **Line 133**: "It takes external signals from others only where its admins allow; a grant to it from anyone reaches it by such a signal or by what it already syncs." → "It takes external signals from others only where its admins allow; a grantee learns of a grant by being told or by what it already syncs." (Revisit when external signals go.)
