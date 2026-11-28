# Reading-only budget: a refused commit is never read again live
> Summary: a pending commit whose boxes the per-author or per-role reading-only budget refused is read again only by the open's sweep, so a budget freed live (a chainless source author's chain arriving, a source applying or dropping) leaves the live index short of what a restart gives; the debug index check fails.
> Priority: normal
> Tags: engine, keys, security

Epoch state is a function of the held commits (notes/keys-impl.md). The reading-only caps (`RoleEpochs::reading_room`: `MAX_READING_PER_AUTHOR`, the chainless authors one budget, and `MAX_READING`) refuse a new epoch silently; only the actor cap's refusals are noted for a retry (`waits::box_refused`, `waits::wake`). The open's sweep (`flows::reopen_all`, and the debug `check_index` reload) reads every pending commit again against the budget as it stands, so whatever freed room since a refusal shows there and not live.

Routes that free room live:
- A chainless source author's chain arrives: its sources leave the shared pool for its own budget (`ActorEpochs::set_chainless`, judged at each pending read). Test `apply::keys::tests::budget_freed_by_a_chain_reads_the_refused_spec_crypto_4` (ignored here): X's commits fill the pool, Y's are refused, X's chain comes; live holds 68, the reopen and the chain-first order 128.
- A source's commit applies, is judged bad or is forgotten (`keys::forget_unchecked`): its reading-only epochs go, freeing their slots.

Hostile reach: a node naming a chainless victim V as signer fills the pool; when V's chain arrives its forged commits count in V's own budget until each is examined and dropped for its signature, and the room they free is not reused, so V's genuine pending grant may read only once it applies (the accepted pool limit in notes/keys-impl.md, reached through V's own budget).

Fix direction: note budget refusals per actor (as the actor cap's are) and, when that actor's budget frees (an epoch leaving the reading-only set, a source author leaving the chainless set), read again in commit-id order as many refused commits as the freed room takes, so the live result is the sweep's. Count the re-reads at n and 10n refused commits: proportional to the room freed, never to the commits refused.
