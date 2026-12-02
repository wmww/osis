# Parties outside a thing hold its deposit seed
> Summary: A thing's deposit seed rides in its current `keys.0` commits, so every holder of its public key record (every reader of a thing it holds a role on) can sign Deposit items under its sync ID and fill its stores' deposit budgets, though no party outside the thing deposits anything.
> Priority: normal
> Tags: security, sync, keys

- Where it comes from: spec/crypto.md §3 (`keys.0` holds the deposit seed), spec/permissions.md §4 (Public key record: a holder's current `keys.0` commits go under every thing it holds a role on). A `keys.0` delta is signed whole, so a copy cut to keys cannot leave the seed out.
- Who needs it: the thing's own readers and writers (spec/sync-deposits.md §1: a non-writer deposits what it must log). Nobody outside the thing deposits under its sync ID.
- What an outsider can do with it: what any deposit-key holder can (notes/sync-inbox.md, What a deposit-key holder can still do): fill the budget with junk until a delete-key holder clears it.
- Candidate: derive the deposit key from a secret only the thing's holders hold (its sync secret, as the other role keys are, spec/sync-ids.md §2) and drop the seed from `keys.0`; then a deposit-only step (spec/permissions.md §3) has no reason left and goes too. To check: what a removed holder can still sign before the next sync rotation, and what that costs a store.
