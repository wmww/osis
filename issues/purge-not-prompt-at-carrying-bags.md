# A purge is not prompt at stores of other bags carrying the thing
> Summary: with deletes at a bag's stores by its current writers (notes/purge-options.md option (a)), a purge of thing D reaches the stores of another bag carrying D only once a writer of that bag passes, and never where that bag has no writer left (notes/adversarial-review-1.md, finding 6); until then its ciphertext stays there, and anyone later holding both that store's copy and a device's keys recovers the purged value. Prompt purge everywhere is the goal; candidate later: direct deletes through a lineage proof (notes/purge-options.md option (g)), once the system is stable.
> Priority: low
> Tags: security, sync, crypto

- Why (a) has it: a store follows only its own bag's thing's roles and must not learn which thing a blob serves; a purger who is no writer of the carrying bag cannot authenticate there (notes/purge-options.md).
- (g) gives purgers direct deletes at O(1) per removal without structure at rest, at the cost of a new proof system, a gap before a removal takes effect, and revealing a blob's lineage at delete time.
