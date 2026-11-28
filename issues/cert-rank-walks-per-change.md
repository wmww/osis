# The certificate rank memo walks every giving commit's evidence on each change
> Summary: `Engine::cert_ranks` is one memo per read thing over every held commit giving read epochs (each grant, rotation, re-seal ever held); any new giver, or any change to one's evidence closure, reruns it whole, so a change costs O(givers) evidence walks and a thing's life O(givers²).
> Priority: normal
> Tags: engine, sync

Counted (osis-sync `holding::cert_rank_walks_grow_with_the_change_not_the_history_spec_crypto_5`, ignored on this issue): one more grant-and-removal of a holder after 3 such rounds walks 60 giving commits (5 reruns of 12), after 30 rounds 465 (5 of 93). Each walk is an `evidence_of` closure with its records closed; none of it is kept per commit.

The rank of a certificate is a min over the giving commits whose evidence holds it (spec/crypto.md §5 Who wraps under what), so it composes: keep each giving commit's evidence per commit (memo keyed by commit and parts, invalidated by its own closure rows), and the rank of a certificate as a min over the givers naming it (an index from certificate to the givers whose evidence holds it, kept as the per-commit evidence moves), so a new giver costs its own evidence and the certificates it names.
