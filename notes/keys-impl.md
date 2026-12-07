# Keys: the osis-keys implementation
> Summary: How osis-keys holds epochs (`ActorEpochs`/`RoleEpochs`): establishment on read, history keys, rotation commits, derived epochs, `rotate`.

Principle: **epoch state is a function of the held commits**, recomputed on read; nothing about an epoch is stored that a verdict flip could leave behind.

## Epochs
- **Established** is computed on read (`RoleEpochs::establish(held)`, the engine's view `Core::epochs`), so it needs no invalidation when commits or verdicts change. Only a link key's first epochs (`Fixed`) are stored. Derived epochs follow the mint admin's establishment on read: stored at ingest, they froze it and reopen differed from rebuild (`derived_epoch_follows_base_establishment`). A snapshot basis set once outlived its snapshot's verdict (`invalid_snapshot_keys_nothing`). The rotator's own epochs fall with its commit: it applies locally before the secrets are stored.
- **History keys are opened whole**: names and the history-listed supersessions are what the live entries say, set per key opened (`RoleEpochs::set_history`), cleared first by an ingest whose read stands for that key. So an entry stripped with its invalid delta, or overwritten, names nothing, alike at a node that opened it while live and one that never did (`stripped_history_entry_leaves_nothing`).
- **A rotation commit** is told from a grant or re-seal by its `keys.0` write: only history boxes at epochs whose keyset the commit sets count (counting a re-seal's re-written history boxes was TLC R9). `keys.0` vouches for no secret, and epochs come only from boxes, history keys, rotation commits, snapshots and secrets, so the index does not depend on whether `keys.0` or `secrets.0` joined first.

## Reading-only secrets
- A secret known only from pending commits reads and opens but is never encrypted under (stamps and deletes check `is_established`); what it opens by history inherits its sources, supersedes nothing and records no names. It goes when its last source applies or is dropped (`apply::keys::forget_unchecked`).
- **Caps** (each secret costs a trial decrypt per wrap, since wraps name no epoch): per author, per role, and on things known through reading-only secrets alone; authors whose `created.0` the node lacks share one budget, so throwaway identities gain nothing. Which budget a source counts in is read from the chains held now (`ActorEpochs::set_chainless`), never fixed when it came. An insider's bogus pending commits can fill the unknown-author pool, so a genuine grant from an unknown granter reads only once it applies, one sync later; nothing is exposed or lost.
- **Refused, read again**: what the caps keep is what reading every pending commit's boxes in commit-ID order gives (`flows::reopen_all` at open). A refusal is listed under its cap (`waits::Refused`, in memory); a wake reads the lowest refused commits per cap as room frees, so the work is the room freed, never the commits refused (`budget_freed_by_a_source_or_its_authors_chain_reads_the_refused`).

## Derived epochs
- `ActorEpochs::derived` maps each held mint-admin epoch to the thing's epoch at the mint admin's n, capped at 2^62 − 1, and keeps a mint-admin epoch without a secret as a placeholder so what it supersedes stays superseded. Not n 0 for all: derived epochs must order as the mint admin's, or a mint admin rotation would leave a derived thing's head newer only by nonce luck. The cap stops a writer jumping n past the headroom line, where nothing at n − 1 could be established.

## Rotating
`rotate`: n+1 over the current epochs (held or not), named by the fresh secret, a history of established held secrets only with the names, removing the role's boxes at the epochs its history carries, listing every current epoch in the keyset. Writes are `SecretsWrite`/`KeysWrite`, turned into map deltas by the node. Names come from `rotation::departures::names`; `rotation_into` fixes the commit's `ts` first when it departs someone, and the named commits are logged with the rotation.

## Differentials
osis-keys `names::names_establish_by_the_held_set` (random histories with withheld commits, forgeries, invalid commits, snapshots, forks and flipping verdicts, against a direct reading of the rule); osis-engine `rotation::tests_property` (end to end: no departed peer opens an epoch whose rotator held its departure). The TLC traces: osis-keys `tests/it/established.rs`.
