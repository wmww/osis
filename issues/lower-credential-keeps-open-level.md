# A lower credential replaces an ended open in place and keeps its level
> Summary: spec/sync-opens.md §5 Opening lets a credential of the head replace an ended open's credential in place with no level condition (code: `x.level >= o.level` in `open_point`), so a holder lowered from read to sync Hits with its sync proof and its open stays at read, whole: it is served the thing units of P and of every child P covers at read. In flight on branch `epoch-serve`.
> Priority: critical
> Tags: security, sync, spec

Cause checked by reading (spec and `open_point`), not run.

Alice lowers Y from read to sync on folder P. The read rotation ends Y's read-level open at R. Y holds P's current sync epoch and Hits with its sync proof: "one on an ended open replaces the open's credential in place where that credential is of the head here (its members whole again)". The open stays at read under a sync credential. R names every thing unit P covers at read "where the open is at read" (§4 Finding units), so a hostile Y naming thing units in the reader class is served post-lowering ciphertext with its per-thing structure, plus whatever lagging writers put under epochs Y still holds. Breaks the open rule (an open at a level only by a credential of that level) and spec/sync.md §2 (keepers learn no structure).

Direction: an open's level is always its credential's. Replace in place only by a credential at the open's level or above; a lower one opens anew at its own level, so its units are listed again. NetMember has no credential replacement (no Hit on an ended open, the route of 1489f5b349).
