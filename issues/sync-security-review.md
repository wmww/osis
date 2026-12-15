# osis-sync has had no security review
> Summary: Nobody has read osis-sync through as an attacker: a hostile peer, reader, blind store or removed node. Single rules were reviewed as they were built, and the fuzzers cover decoding.
> Priority: normal
> Tags: security, sync

Wanted once the keys rethink has settled what opens and proofs are, since it will replace much of `opens`.

Read each entry point (`Node::handle`, each module's `on_message`) and ask, of every input: who can send it, what it makes the node store, send, dial or believe, and what it costs. Known weak spots, so not to be found again: issues/resource-limits.md, issues/stall-rule-reads-one-connection.md, issues/cert-blob-hostile-delete.md, issues/leaving-node-trusts-one-reader.md, issues/dial-candidates.md. Scenarios with hostile parties that no test runs: issues/sync-tests-owed.md.
