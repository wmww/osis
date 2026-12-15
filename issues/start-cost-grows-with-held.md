# A node start judges everything it holds
> Summary: Opening a store reads every commit and judges every held body again, because what each judgement read is known only in memory. Making a start cost only what changed is a large job: a question of cost goals first.
> Priority: low
> Tags: tess-call, sync, engine, performance

Asked in issues/work-grows-past-change.md. Cause checked: most of a start is sync read settling (`may_log` derives keys anew in each process) and the engine's `apply::load` (index rows, timelines, every header decoded).

Keeping the verdicts alone gains nothing: a value loaded without what it read would never come due again.

- **(a) A start costs what changed.** Every followed value keeps its reads under durable names, with durable change counts in every container, written in the transaction of what it causes. Sync's state in memory that judgements read has to become durable too. And the engine's open has to load per aspect and per component on first touch, or the gain stops at half.
- **(b) It stays as it is**, and is stated so.

Rejected: one coarse dependency per unit (the first write re-judges everything); a hand-written map from change to judgement (gives up exact reads); a kept walk of role history (its saved form could disagree with a fresh one).
