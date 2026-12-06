# A keeper learns which of its units share blobs
> Summary: One blob is wrapped under each unit that carries it (spec/crypto.md §5 Wrap), and a store holds one ciphertext store across its units, so a node keeping several units unread sees which share blobs: that units share a writer (allowed: spec/sync-store.md §2), and, where it keeps both T's and a carried D's kept units, D's entries as a subset of T's, the containment lattice of the things it keeps, which spec/sync.md §2 promises it does not learn. Encrypt per kept unit, or state the weaker property.
> Priority: normal
> Tags: security, sync, spec

A face of issues/keeper-learns-past-promise.md.

Cause checked by reading the spec, not run.

- **Allowed**: a node keeping units unread knows whom it works for, at least by account, for billing and abuse, and that its units share a writer: a writer's evidence copies (its public key record among them), carried under every unit its owner writes in, are the same blobs under each (spec/sync-store.md §2 What a sync holder learns).
- **Broken**: T holds read on D and reaches it by strongs, so each of D's blobs is also wrapped under T's kept unit (spec/permissions.md §4 Copies). A keeper of both sees D's entries as a subset of T's under identical blob IDs; with one kept unit per kept thing, a keeper holding an account's things reads off which carry which and which commits touched several. spec/sync.md §2 says it "learns of T's readable closure nothing but entry counts, sizes and timing: no thing's tid, structure or roles". Keepers learning a unit's structure, its dependents' included, is a dispreferred outcome of the carriage design (notes/dependence-proposal.md, Carriage).
- **Options**: a fresh encryption per kept unit, so no blob ID is shared (a storage cost per carrying unit at a keeper); or state the weaker property in spec/sync.md (the umbrella's call).
