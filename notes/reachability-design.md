# Reachability: granting to and signalling a thing without a role on it
> Summary: The approved design (Tess, to build before the alpha) that deletes cards: anyone may grant any thing a role, sealed later if it lacks the keys; a thing's keys are proven by its sync ID's step path; a stub for a reader with no role carries the thing's sync ID; signals stay gated by the thing's own setting, mirrored in its steps.

**Principle:** granting a role is the granter's unilateral act on its own thing; being told is a separate act the grantee's own setting gates. Nothing is published for being granted, and nothing ties reachability to who admins what or how a thing was minted.

## Design
- **Grants need no keys.** A granter seals to the keys it holds of X; without them X is left out, and once X's nodes learn of the grant (a signal or a reference) and report X's keys, a writer of the granted thing re-seals X (spec/crypto.md §4 Reported, Left out). The writer's checks "holds H's current `keys.0`" and "a grant that would leave a holder actor out of every role is refused" go.
- **The tid commits to the sync ID.** tid = hash(hash(creation record) || hash(sync ID)) (exact form in spec/wire.md §3 when built); the genesis seed derives from the record's nonce, not the tid. Without this a step path proves "the keys of some sync ID", not of X.
- **Steps bind keysets.** Each step carries a hash of X's current public keysets (per role: epoch and KEM key) as its issuing admin computes them; the read key in force and `keys.0`'s step keys merge into this. X's key record is its step path plus the head's keysets: no member evidence.
- **Forks.** A verifier moves its path as a store does (a child, or a branch off its head's delete key or endorsed by it); meeting a sibling no endorsement resolves, it judges both branches by their steps' evidence (`sync.0` writes and their evidence), supplied by a node holding X's role entries. Modelled (sheave-d4-reach): deepest-path and store-rule-alone both fail; store rule plus evidence on a sibling holds.
- **A stub for a reader with no role on X** holds X's sync ID, with the record hash that proves it is X's (48 B; the tid is checked from both). Readers with a role hold X's role entries as today. Following X's sync ID is unchanged: with no credential nothing opens, so the sync set leaves such sync IDs out.
- **`Head(S)`** serves the path and the head's keysets to anyone naming S; a party seals to them.
- **Signals.** Fires seal to the step-bound read keyset. The head step carries a bit set from X's setting ("takes outside fires"); stores refuse an outside deposit unless the head has it, on a separate budget. Readers still judge each fire by the setting. The deposit seed is members-only.
- **A grant fire is a locator delivered by fire:** while the inbox holds it, the node follows the named sync ID and tries the named holder's claim keys at the head; a role comes only by a claim opening. The extra stub clause for fires (spec/sync-set.md §2 Stubs) and `CutFrom::Fire` go.
- **Where X is found** is X's own content (a profile's `dial.0`), or peers that hold X: nothing new in core.
- **Account setup (libraries, not core):** the account takes no signals; its inbox enables `grant@~0`; the public profile weak-references both; a granter seals to the account and fires at the inbox naming the account.

## Deletes
Cards whole (the `:<A>:card.0` aspect, `card_entry`, entries, counting, standing, keeping, card validity and snapshot rules, `refresh_cards`, `put_card`/`remove_card`, CLI `card`, `Need::Card`, the KEM-key-by-card clause), `keys.0`'s `inbox` field, `set_inbox`, inbox moves, "externally grantable", the evidence-carrying public key record and evidence chains for keys, outsiders' use of the deposit seed and deposit-only steps, `UnknownKeys` refusals of grants, the fire stub clause.

## Owed before or with the build
A KemKeys.tla variant (holder-actor rules over step-bound keysets: Held keyset, Descends, Stale, Foreign); held-model's entry by a fire read as a locator, with a control counting the values as a cut; an engine test that a stranger takes and keeps X's keys from a stub; stranded reports from a new grantee with no roster.

## Costs
A key record is about 5 KB of keysets plus about 325 B per step, against 18 KB per card; the sync ID becomes known to anyone referencing X; a grant sealed later waits for a writer of the granted thing; outsiders lag a writer's rotation until an admin steps; KEM keygens at every admin step.
