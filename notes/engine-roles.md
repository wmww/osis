# Engine: role commits, keys and rotation
> Summary: How the engine reads and writes role-class data: grant writes, addenda, `secrets.0` and established epochs, the role flows and the rotation cascade, own self-removals. Rules: spec/permissions.md, spec/crypto.md §4 Established and current; why: notes/keys.md.

## Principle
Role-class data is held data like any other: perm reads `roles.0` as grant writes from the held set, epochs are established only from held valid role commits, and everything the node owes because of roles (addenda, finalizes, rotations, re-seals) is derived from what it holds, never queued by arrival. Every encrypting path runs the rotation cascade first, so nothing is encrypted to a holder the timeline has removed.

## Grant writes from `roles.0` (spec/permissions.md §2.1)
- An entry a delta creates sets the grant it reads; a reset of a known entry dot removes it; a delta writing inside an entry it did not create is bad input (refused by the writer too).
- A reset whose creation is not held names no holder: the commit stays in `unresolved`, derived again when keys arrive and once after an open has read every commit.
- A grant writes a new entry beside the reset of the holder's current one, never into a held entry: nested field writes compose two changes wrongly (a raise losing an `until`).
- Perm consumes these as abstract grant-write records, persisted per commit in `node/perm` (notes/engine-store.md).

## Addenda (spec/validity.md §2.3 Addenda; notes/addenda.md)
- Written state-based and unasked at each durable transaction's end (`flows/addenda.rs`, at R's own node too). Nothing vouches for a role write (notes/removal.md).
- A removal R's judgement is a gathering (whether R applies, its candidates) and a decide (this node's roles, its own addenda, the node closure, whether it may write). The decide is a `memo::Effects` per removal (`Core::addenda_owed`), so it is followed by construction: entering the closure, a later grant of write, an own addendum ceasing to count, keys arriving each decide again with no trigger kept. This node's role per thing is read through a `Cutoff` row (`Core::own_roles`), so a role change leaving it as it was decides nothing; rows go with the last removal still reading them.
- The gathering is no `Effects` value (perm stamps per thing, not per grant and point): it is due again only when R's status in the walk moves, the walk's change report names a grant R writes (its history at or before R's `ts`, or a new delta stated through it in R's window), or a candidate leaves the held set. So a removed party's backdated content judges nothing.
- R's window closes at its arrival (received by R's `ts` and before R), so receipts are final once R is held. Nothing durable: an open re-derives all. Debug builds check every removal not due has a kept gathering equal to a fresh one and owes nothing by a fresh judgement (`Engine::check_missed_wakes`).

## `secrets.0`, `keys.0` and established epochs
- **Ingestion**, one derivation live and rebuilt: a join reads only the box entries its delta touched, then the history boxes of every epoch with a secret held. A thing whose secrets grew by any input (a state, an invalid or pending commit's boxes, a claim's sync secret) has everything they may open read again (`flows::reopen_from`: the thing, things with boxes keyed to it, things down its record chains holding boxes, pending commits with a box it opens), so the live index holds what reading every state and pending commit whole afterwards gives (held to a fresh load by `Engine::check_every_tx`).
- **Established epochs** (`apply/keys.rs`): a held valid role commit's `secrets.0` write is recorded with its `keys.0` write; an invalid commit's epochs never count, its boxes open for reading only (spec/crypto.md §4 Reading-only secrets). A delta turning invalid unsets only the rotations it made, never every epoch its history boxes name. A write whose removed keys are unknown waits, so a rotation received before the one it supersedes is not established. Epochs persist (`k/`), never re-inferred. A `secrets.0` snapshot carries only records at epochs verified here.
- Late `secrets.0` and `keys.0` parts establish with the commit's held other part, judged with every held part of the commit: judged alone a redemption's `secrets.0` overreached when its `roles.0` came first by a certificate copy.
- **Roles needed**: `secrets.0`/`keys.0` deltas need the highest role they rotate or box (at least write); admin for an admin box, history key or keyset, and for any delta that is not a plain struct.
- **May-grant grants** reset nothing: their one `secrets.0` delta must be put-only over its own dots with keys fitting its grantees, judged from the commit alone (an index of held boxes would make validity depend on arrival order).
- Epoch introduction (`Indexes::epoch_intro`): the earliest valid commit writing a keyset in `keys.0`; a flip rebuilds the thing's entries, so a backdated or forged write never introduces a keyset. A dropped `keys.0` body keeps its keysets and role; a forgotten commit takes them.
- A rotation boxing nobody writes no boxes field; a never-written map field reads as empty.

## Role flows (`flows/`, `rotation/`)
- A node signs as its node thing; accounts, pairing and node removal are osis-account's, over the API (notes/accounts.md). Held link keys (`Core::link_keys`, memory only) are held exactly while held by hand or named by a followed link; they sign in commit form and open their boxes.
- A grant gives the target secrets of its own, makes the rotations it may on holder and target first (sealing to a holder's keyset is encrypting under it), and boxes every granted role's current epochs. Authority: admin on the target, else a may-grant grant, judged by perm.
- A lowering of the author's own grant, or one where the author's authority comes only through the holder, is a self-removal; otherwise an explicit lowering with its frontier. A frontier above `CHUNK_THRESHOLD` is a large value the header links.
- Departures are a memo per thing from the timeline and state (a box at a current epoch whose holder now holds less), reading no clock: a grant past its `until` departs only once finalized.
- **Finalize**: a node with write about to encrypt under a thing first finalizes each grant there past its `until` (of role at most its own). A departure's commit rotates only what its writer can wrap now; otherwise it goes alone and the roles stay blocked until a re-seal lets a rotation cover it.
- **The cascade** (`ensure_rotated`): depth first, the holders `who` may rotate, then the thing, each with its finalizes first. It returns the roles still blocked; nothing encrypts under those (notes/keys-holders.md). Rotation authority is the signing key's. A self-removal carries no rotation; an explicit lowering carries the target's.
- A rotation boxes the timeline's current holders whose keys are held, and travels with the holder's claims, so a holder the rotator overlooked opens its re-seal by its claim. Rejected: holding the rotation until every holder is boxed (one that never shows stalls it).
- Boxes are written as remove + put, so a grant re-writing them unchanged still carries them and one live entry per key stays.
- Re-seal is a pull hook for sync at a complete pass's end (`pass_end`), which makes due rotations and finalizes first: a list read before them named holders a re-seal could no longer seal. Heads are the thing's current covering epochs, moved by any rotation.

## Own self-removals in the cover check (spec/crypto.md §4 Lost access)
- The node's own departures (its account's, its node's) block nothing. One whose newest grant write is its own self-removal of another holder (a thing it administers, a link key) blocks nothing while that commit is not out (spec/permissions.md §3 Own self-removal), so the leaver can still seal its removal under the units it leaves; counted, the removal blocked its own logging. Derived from stored commits, so a restart keeps it. The lost-access trigger waits for it (notes/engine-lost-access.md Self-removal drops).
- Other departures (a removal the node did not know of) hold back what it logs.
- A reading-only secret finds a head's epoch but never yields the write key (stamps and deletes are encrypting under).
