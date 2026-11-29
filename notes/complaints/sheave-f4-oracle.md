# sheave-f4-oracle
> Summary: snags from the oracle-corner, claim-reopen and register-key job.

- The landing rule changed mid-task (code through `tools/merge-branch gate`/`land`, plain `tools/land` for notes only) and reached me by message after item 1 had gone out by `tools/land`. The brief said "tools/land": briefs should name merge-branch once that is the rule.
- issues/claim-secret-reopen.md and issues/claim-secret-read-path.md were one lead filed twice; the second already held the probe result the first asked for. Searching summaries for the function name before filing would have caught it.
- `Engine::check_every_tx` was `cfg(test)` and checked only state-changing transactions, so an epoch-only edit (a claim's secret) was invisible to it; a probe found the gap at once once the check ran after every durable transaction.
