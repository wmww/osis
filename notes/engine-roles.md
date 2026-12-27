# Engine: roles and keys
> Summary: How the engine keeps and writes role data and keys: where each part is, what is derived, when it opens and when it writes, addenda, own self-revokes.

Rules: spec/permissions.md, spec/keys.md; why: notes/keys.md, notes/permissions.md. The rules over plain facts are osis-perm's and osis-keys'; the engine gives them what is held and carries out what they ask.

**Principle**: what a node may open, whether a key counts and what it owes are read from the role commits held, never queued by arrival. Only opened secrets and what each role commit says of keys are stored.

## Where things are
- `engine/held.rs`, `engine/roles.rs`: the walk's timelines, grants, the node's own role.
- `keys/mod.rs`: the facts: what each role commit says of keys, what this node opened, which sealed keys proved false. `keys/read.rs`: what counts, what is due, who reads, derived keys. `keys/open.rs`: opening. `keys/act.rs`: rotations, re-seals, history entries. `keys/lost.rs`: notes/engine-lost-access.md.
- `flows/grants.rs`, `flows/links.rs`: granting, lowering, finalizing, links. `flows/addenda.rs`.
- `apply/mod.rs` (`examine`), `apply/validity.rs` (`taken`): which role commits are taken, whole.
- `closure/units.rs`: which permissions units are synced, what each has. `sync/peers.rs`, `sync/presented.rs`: the key actors this node proves, and the role a peer's give.

## Reading
- **An actor not held is read from its permissions unit** by the same functions as a thing held. The role commits kept for that are what `retention::needed` says, along the same grants.
- **Every function that reads keys takes a side or none**, so a blind store and a reader use the same rules (notes/forks.md, Blind stores).
- **A sealed key is opened whatever its commit's verdict**, for reading alone, and once: what it gave or failed to give is kept. A new secret opens the thing's other sealed keys again, and those of the things whose keys derive from it.
- A judgement about when a rotation is due never reads the clock (`State::reads_standing`).

- **A role commit is taken or refused** (`validity::taken`, `osis_perm` `could.rs`), read whole as it arrives: a refused one is stored nowhere, and says which grants it lacked (`Ingested::Refused`). One taken that waits, for one it names or a page, pends with what it says of keys noted (`Indexes::said`), so those are frozen; every other reader of `said` passes over commits not held.
- **A making** (spec/permissions.md §1.5) is held in osis-perm for what could have applied and for when its thing is an actor from: when a thing's first one moves, what the grants it holds give is judged again from there.
- **Reach** (`closure/units.rs`) walks the grant writes held that could have applied, and record chains. Whether a thing has a permissions unit turns on whether this node holds it, never on whether a strong names it.

## Writing
- **Before encrypting** under a thing, the node finalizes what ran out and makes the rotation that is due (`keys::act::ready`). Where it may not, the write is refused: another must act first. An ephemeral write does the same first, as a durable commit ahead of it.
- **At the end of a pass** it rotates the actors it writes, adds missing sealed keys and history entries, and goes on until nothing more is owed.
- A grant carries its sealed keys, a revoke its rotation, in one commit. A role commit writes one thing, so changes to several things are several commits of one transaction.
- A grant writes a new entry beside the reset of the last one, never into it: nested writes of two admins would combine, and a raise could lose an `until`.

## Addenda
Written at each input's end (notes/addenda.md). Which commits a revoke left out is one table, and whether this node should write is another, so a role or a key arriving decides again with no trigger kept.

## Own self-revokes
Applying one puts it in `held_wait`, at its author and at every node of the same actor, received or written. Until it is out, the node judges what it holds and shares as if it had not left, or it could not give the revoke to anyone (spec/keys.md §12 By its own self-removal).
