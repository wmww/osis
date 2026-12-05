# Sync: unread
> Summary: osis-sync's `unread` module (core/sync/src/unread.rs): judgement for units this node keeps unread (keep while a held sync secret derives a head sync key, else drop the copy, keep nothing and test claims at the head); and the reasons behind its rules.

Spec: spec/sync-judgement.md §6, spec/sync-set.md §3, spec/sync-opens.md §4 (what it shows), spec/sync.md §3. Model: core/test/tla/net/NetKeep.tla. Overview: notes/sync.md.

**Principle:** a node keeping S unread holds S's sync secrets (from the box that gave its role, and from when it last read S), S's role entries, and S's head in its store (as its engine judges it from those role entries), nothing else of what S carries; it keeps S while a held secret derives a head sync key.

## The rule
`unread::judge`, over plain values (`Judged`):
- **Keep** while a held sync secret derives a head sync key. Credentials: every held secret's key and proof (the head's first), the head's deposit keys and head claim keys.
- **Stranded**: at a head no held secret derives, the store keeps nothing (`Store::set_unheld`: every entry dropped, durable and in memory, with no deletion event; head and tombstones kept; stamped entries, deposits and Deletes refused as with no head). It shows the held secrets (all of no head epoch) and tests its claim keys at the head's step keys (`Engine::unread_claim_keys`, `UnreadCredentials::claims`).
- **The way back in is the one open rule**: a grant or re-seal at the head carries its claim in a block bound to the head, so a source holding it shows that claim key; the stopped store's Hit opens S whole there, and of what the source then shows it tests each entry bound to its head (`Store::stopped_bound`, then `Ground::take_unread`), keeping none. The claim's sync secret derives the head's key, so the next judgement keeps S and it is fetched anew. No resume path of its own (`a_stopped_store_granted_again_reads_spec_sync_judgement_6`).
- **No head**: it shows every held secret.
- Credentials show every eligible secret, not the newest alone: a box at a self-made epoch would otherwise hide the grant's key.
- Leaving the sync set is `leave`'s one rule (notes/sync-leave.md): S stays synced, so judged here, until it stops.

## State
Per S kept unread a `Kept` (stranded, credentials), stamped; opens (`Unread::credentials`) and status (`stranded`) read it. Nothing durable of its own: the secrets are the engine's (`Engine::kept_sync_secrets`), the head is the store's. The store's mark of a drop is durable (`N/`, loaded at open as unheld), and a start judges every S before anything opens.

## What it reads
The units this node syncs kept unread (`set::SyncsFollow`), the sync secrets of S's thing, and the store's head; the head itself is the engine's judgement of S's role entries (`per_unit::actors::head_of`). `open_entry` is never called for a kept-unread S. Read and unread move by one predicate in the engine's sync set: a read secret held.

## Work follows change
The units by the store's feed (O(moved)); each S through one `Effects` key over its secrets and head, so a head move or a box judges only its own S. `set_unheld` runs when the verdict changes, and `set_unheld(false)` for every S that moves to read (also one not followed since a start: a copy dropped before a restart is fetched anew, notes/sync-streams.md Fetched anew).

Tests: core/sync/tests/it/keep.rs (end to end over connections: a removal judged and a copy dropped, a rotation while a store is away).

## Reasons
- **No removal message.** The head moving past every key the node holds is what a removal does to it (a removal rotates sync), and a store judges its removal from the role entries it holds. A late box costs a re-fetch, not data a reader holds (Tess: predictable over keeping "in case").
- **The head stays at a stop**: it makes the stop stable, and it is where the node tests its claim keys.
- **Shows its secrets at a stopped head**: a node removed and granted again after a further rotation would otherwise never move past its old head (no source opens S to a node that shows nothing).
- **Takes nothing at a head it holds no key of**: otherwise a node opened by such a secret would take what is stamped for a head past its removal.
