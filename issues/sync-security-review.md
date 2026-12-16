# Parts of osis-sync have had no security review
> Summary: Opens, proofs, sharing, the streams, taking entries, stamps and deletes were read as an attacker. Not read so: the judgements of `read` and compaction, status's counts, dials, redeeming, the transport.
> Priority: normal
> Tags: security, sync

Read each entry point and ask, of every input: who can send it, what it makes the node store, send, dial or believe, and what it costs. And wherever a node acts on what a peer says of a third party: is it checked, or is another source's word for it kept out?

Known, so not to be found again: issues/log-served-by-a-peers-word.md, issues/proof-evidence-shows-a-roster.md, issues/delete-replayed-at-another-store.md, issues/side-cap-voids-ends.md, issues/false-wrap-before-its-key.md, issues/resource-limits.md, issues/stall-rule-reads-one-connection.md, issues/cert-blob-hostile-delete.md, issues/leaving-node-trusts-one-reader.md, issues/dial-candidates.md. Scenarios with hostile parties that no test runs: issues/sync-tests-owed.md.
