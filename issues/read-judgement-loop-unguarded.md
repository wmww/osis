# Read's inner judgement loop has no loop guard
> Summary: `Read::settle_on` judges bodies in an inner `loop { refresh; due }` that no `LoopGuard` bounds, so a judgement that never settles hangs the node at full CPU instead of panicking with its cause.
> Priority: low
> Tags: sync, tests

- Seen: a judgement reading the time whole (`may_rotate` before it read the time up to its next `until`) was due again after every engine read moved the memo clock; `cli::sharing_commands_local_plan_cli_4` spun there for minutes with no message.
- The outer loop of `settle_on` (a round of judgements with their acts) and `Node::settle` have guards; this one needs a bound of its own (each judgement moving once per thing it reads that moved), or a debug check that a key settled within the loop is not due again with nothing written.
