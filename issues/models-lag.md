# held-model lags the spec
> Summary: held-model lags the spec: it drops late parts on a destroyed thing where the spec waits, and judges no reads of `retention^.0` and `addenda.0`.
> Priority: normal
> Tags: tests, held-model

## held-model drops late parts on a destroyed thing
spec/history.md §11 counts a part stamped after a thing's destruction as a part on an unknown thing (wait, or throw out and fetch again); held-model gives `MustDrop(Destroyed)` while the creation is held, for purge and expiry alike. Reads are the same; the model and spec should still say one thing.

Decide which is the model's rule (the engine is the third party to check), make model, spec and engine agree, with a hand world for a late part on a destroyed thing.

## held-model does not judge `retention^.0` and `addenda.0` reads
held-model takes `retention^.0` bodies as settings and `addenda.0` bodies as entries, so their reads are compared by the same-engine keep-everything node only.

The order harness's held-model comparison (`core/engine/tests/it/held.rs`) compares every content aspect's read and every roster, but not the reads of `retention^.0` and `addenda.0`: `hm::Delta::Retention` and `hm::Delta::Addenda` carry the decoded setting and entries, which decide history and vouching, not the crdt fragments the read joins. A wrong join or un-merge on those aspects shows only through the effects that are compared (broken parts, counted addenda) or not at all.

Fix: carry each such body as a crdt-model fragment beside its setting or entries (the model derives them from the fragment), let `evaluate` read them like content, and compare their reads.
