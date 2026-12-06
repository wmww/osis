# A purge may never reach the stores of another bag carrying the thing
> Summary: Deletes at a bag's stores come from its current writers alone (notes/write-authority.md §4), so a purge of D reaches the stores of another bag T carrying D only once a writer of T passes, and never where T has no writer left (adminless, writers gone, owner dormant); anyone holding an old read secret of D who fetches from T's store recovers the purged value. spec/crypto.md Properties ("Nothing retained lets anyone, a reader included, confirm a guess of purged content"; "Deleted stays deleted") still claim more.
> Priority: normal
> Tags: security, sync, crypto, spec

Cause checked by reading the spec. The limit is stated in notes/dependence-proposal.md (Limits) but not in the spec.

- Why: a store follows only its own bag's thing's roles and must not learn which thing a blob serves; a purger who is no writer of T cannot authenticate at T's stores.
- Needed now: state the limit in spec/crypto.md Properties (ciphertext of a purged thing may stay at a carrying bag's stores until a writer of that bag syncs with them), and that the wait is on a designated set of nodes (issues/waits-on-a-designated-node.md). No test has a purge reaching another carrying bag's stores once that bag's writer passes.
- Prompt purge everywhere is the goal, later: the candidate is direct deletes through a lineage proof (option (g) of notes/write-authority.md §4): O(1) per removal without structure at rest, at the cost of a new proof system, a window until a writer of each carrying bag acts, and revealing a blob's lineage at delete time.
