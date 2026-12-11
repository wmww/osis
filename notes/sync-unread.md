# Sync: units kept in a blind store
> Summary: osis-sync's `unread` module (keep S while a held sync secret derives a head sync key, else drop, and the way back in), why, and what a node keeping a unit in a blind store learns and must not.

Spec: spec/sync-judgement.md §6, spec/sync-set.md §3, spec/sync-opens.md §4, spec/sync.md §3, spec/sync-store.md §2 What a sync holder learns. Model: the NetKeep TLA model (removed; git history).

**Principle:** a node keeping S in a blind store holds S's sync secrets, S's role entries and S's head (its engine's judgement of their role parts), nothing else of what S carries; it keeps S while a held secret derives a head sync key.

## The rule (`unread::judge`)
- **Keep** while a held sync secret derives a head sync key. Credentials: every held secret's key and proof (the head's first), the head's deposit keys and claim keys. Every eligible secret, not the newest alone: a box at a self-made epoch would otherwise hide the grant's key.
- **Stranded**: at a head no held secret derives, the store keeps nothing (`Store::set_unheld`: every entry dropped with no deletion event; head and tombstones kept; stamped entries, deposits and Deletes refused). It shows its held secrets and tests its claim keys at the head's step keys (`Engine::unread_claim_keys`).
- **The way back in is the one open rule**: a grant or re-seal at the head carries its claim, so a source holding it shows that claim key; the stopped store's Hit opens S there, it tests each entry bound to its head (`Ground::take_unread`), and the claim's sync secret then keeps S, which is fetched anew. No resume path of its own.
- Leaving the sync set is `leave`'s rule (notes/sync-leave.md).

Nothing durable of its own: secrets are the engine's (`Engine::kept_sync_secrets`), the head and the drop mark (`N/`) the store's; a start judges every S before anything opens. Each S is one `Effects` key over its secrets and head, so a head move or a box judges only its own S.

## Reasons
- **No removal message.** The head moving past every key held is what a removal does to the node (a removal rotates sync), judged from role parts it holds. A late box costs a re-fetch, not data a reader holds (predictable over keeping "in case").
- **The head stays at a stop**: it makes the stop stable and is where the node tests its claim keys.
- **It shows its secrets at a stopped head**: a node removed and granted again after a further rotation would otherwise never move past its old head.
- **It takes nothing at a head it holds no key of**, else a node opened by such a secret would take what is stamped past its removal.

## What such a node learns
- Of each thing it keeps in a blind store: the tid, its unit and sync secrets. Overlaps between units (shared commit blobs and certificate copies), so nesting as far as overlap shows.
- Blob counts, padded sizes, each blob's class, which entries carry a filler wrap (pieces), expiry, arrival and deletion times; which entries were deposited (a grant or a non-writer's write).
- Which units a connection opens and client addresses; which things dial it (a dialer proves the things it acts for to every key it dials, spec/sync-opens.md §2), a node key only between nodes of one account.
- The padded roster bucket of each boxing commit's claim block and of a rotation; which claim keys open S toward it, and when.
- Header-only lasting blobs: one small stamped entry near a deletion it already sees (notes/sync-convergence.md, Purge).
- To a peer proving a role on S's thing: that it keeps S, its path and head moves (Head, HeadMoved; spec/sync-opens.md What a peer learns). A peer knowing only S learns nothing.

It does not learn AKs, tids beyond those, thing or aspect counts, authors, grants, rosters, another account's node identities or retention bounds. What it deleted it forgets: its store shreds every removal (notes/local-store.md).

## What keeps the list short
Opens gated by the head's credentials and outdated at a new sync key; refusals carrying a code alone (notes/stubs.md, Refusals); dummy claims as random bytes; no roster, chain, `keys.0` or commit held for S; a random cursor key per log (notes/local-store.md, Node log); an ephemeral transport key and UDP socket per dial (spec/sync-transport.md §1, §3, §5); push tokens, if built, must not link units (issues/push-wake-ups.md).

Costs: Padmé at most about 12% under 256 B, 1-4% on average; the wrap about 25% on a minimal commit, under 5% on typical edits; piece entries carry a filler wrap (57 random bytes) that hides nothing and could be dropped (a wire change); claims 1,233 B per boxed role per holder.
