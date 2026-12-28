# Engine: roles and keys
> Summary: How the engine keeps and writes role data and keys: where each part is, what is derived, when it opens and when it writes, vouches, own self-revokes.

Rules: spec/permissions.md, spec/keys.md; why: notes/keys.md, notes/permissions.md. The rules over plain facts are osis-perm's and osis-keys'; the engine gives them what is held and carries out what they ask.

**Principle**: what a node may open, whether a key counts and what it owes are read from the role commits held, never queued by arrival. Only opened secrets and what each role commit says of keys are stored.

## Where things are
- `engine/held.rs`, `engine/roles.rs`: the walk's timelines, grants, the node's own role.
- `keys/mod.rs`: what each role commit says of keys, what this node opened, which seals proved false. `keys/read.rs`: what counts, what is due, who reads, derived keys. `keys/open.rs`: opening. `keys/act.rs`: rotations, re-seals, history entries. `keys/lost.rs`: notes/engine-lost-access.md.
- `flows/grants.rs`, `flows/links.rs`, `flows/vouches.rs`: granting, lowering, links, vouches.
- `apply/mod.rs` (`examine`), `apply/validity.rs` (`taken`): which role commits are taken.
- `closure/units.rs`: which permissions units are synced, what each has. `sync/peers.rs`, `sync/presented.rs`: the key actors this node proves, and the role a peer's give.

## Reading
- **An actor not held is read from its permissions unit** by the same functions as a thing held.
- **Every function that reads keys takes a side or none**, so a blind store and a reader use the same rules (notes/forks.md, Blind stores).
- **A seal is opened whatever its commit's verdict**, for reading alone, and once: what it gave or failed to give is kept.
- A judgement about when a rotation is due never reads the clock (`State::reads_standing`).
- **A role commit is taken or refused whole** (osis-perm `could.rs`): a refused one is stored nowhere, and says which grants it lacked (`Ingested::Refused`). One taken that waits pends with what it says of keys noted (`Indexes::said`), so those are frozen; every other reader of `said` passes over commits not held.
- **Reach** (`closure/units.rs`) walks the grant writes held that could have applied, and record chains. Whether a thing has a permissions unit turns on whether this node holds it, never on whether a strong names it.

## Writing
- **Before encrypting** under a thing, the node makes the rotation that is due (`keys::act::ready`). Where it may not, the write is refused: another must act first. An ephemeral write does the same, as a durable commit ahead of it.
- **At the end of a pass** it rotates the actors it writes, adds missing history entries, until nothing more is owed. A missing seal it adds at once, but in a loop (`State::boxes_owed`).
- **What a commit that seals names** (`State::names_below`): the newest role commits held of each thing that reads its own. One that pends for a name is noted with whom it gives a role (`Indexes::pend_gives`), as reach counts it: else who holds the thing never asks for the permissions unit that brings what is named.
- A grant writes a new entry beside the reset of the last one, never into it: nested writes of two admins would combine.
- **Vouches** are written at each input's end (notes/vouches.md). What fell to a revoke is one table over the held commits, and what is owed on each thing is followed, so a role, a key or a revoke arriving settles it again with no trigger kept.
- **Own self-revokes** wait in `held_wait`, at every node of the same actor. Until one is out, the node judges and shares as if it had not left, or it could not give the revoke to anyone (spec/keys.md §12).
