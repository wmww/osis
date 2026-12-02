# Writes through a destroyed holder stamped after its destruction stand
> Summary: Access through a destroyed thing G ends "as at a removal" (spec/commits.md §5 Destruction), but validity reads G's grant writes whatever the destruction, so a party holding A only through G still writes A validly (under an old epoch) with writes stamped after G's destruction; at a removal such writes fall.
> Priority: normal
> Tags: perm, engine

Fix: a write through G stamped after G's destruction point (an expiry's `wall_ms`, a purge request's `ts`) is invalid, as one stamped after a removal; earlier writes stand as their grant writes say. Keys already end there (notes/keys-holders.md, Destroyed holders). Check two cases compose: a destruction that later falls (a destruction is judged as any purge request, so a later removal not listing it cancels it; the cut must go with it, as at a removal that falls), and backdating (a purge's `ts` is its author's word). The fix also makes a dependent of a destroyed mint admin behave as an independent thing held only through it: readers keep the keys they hold, nobody can rotate it, no write through the destroyed thing counts.
