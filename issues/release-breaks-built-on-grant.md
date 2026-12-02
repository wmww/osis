# Letting go of a role commit giving nothing breaks a later grant write built on it
> Summary: `Meta::gives` judges a role commit alone, but a later held grant write's value can be read through its delta (same entry of `roles.0`), so letting it go (`release_entry`) leaves that write unresolved: the live index keeps the old reading, a fresh open differs. Blocks tern-readers-valid (readers now let go too).
> Priority: critical
> Tags: engine, sync, security

Found by `order::let_go_alike` (osis-engine, `held_set_decides_plain`, OSIS_ORDER_SEED=2): signer c's lowering b24b… of a `roles.0` entry on T gives nothing; c's next commit ba28… on the same entry gives (applied). After releasing b24b the index check fails: live `Held(T)` lists ba28, the store opened afresh does not (ba28's grant write no longer resolves without b24b's delta).

A commit whose delta another held grant write's value is read from gives that write; the rule (spec/sync-ids.md §5 Peer budget, spec/permissions.md §5.1 What a node keeps) and `Core::judge_applies` must say so, and `release_entry` must never leave a held commit resolved through what it forgot. Stores letting go had the same hole before readers did.
