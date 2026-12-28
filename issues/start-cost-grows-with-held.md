# A node start judges everything it holds
> Summary: Opening a store reads every commit and judges every held body again, because what each judgement read is known only in memory. Making a start cost only what changed is a large job across crates.
> Priority: normal
> Tags: sync, engine, performance

A goal by vision/perf.md (tens of millions of things on a node). Cause checked: most of a start is sync read settling (`may_log` derives keys anew in each process) and the engine's `apply::load` (index rows, timelines, every header decoded).

**The way**: every followed value keeps its reads under durable names, with durable change counts in every container, written in the transaction of what it causes. Keeping the verdicts alone gains nothing: a value loaded without what it read would never come due. Sync's in-memory state that judgements read becomes durable too, and the engine's open loads per aspect on first touch, or the gain stops at half.

Rejected: one coarse dependency per unit (the first write re-judges everything); a hand-written map from change to judgement; a kept walk of role history (its saved form could disagree with a fresh one).
